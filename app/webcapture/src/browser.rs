//! WebView2 登录窗：独立子进程内跑 tao + wry，登录完成后读 Cookie 并退出。
//!
//! 读 Cookie 必须走异步完成回调：Wry 的同步 Cookie API 会在 UI 线程跑嵌套消息循环，
//! 让导航回调重入（`AGENTS.md §8.7`，原版 `webview_cookies.rs` 已踩过）。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop, EventLoopBuilder};
use tao::window::WindowBuilder;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2CookieList, ICoreWebView2_2,
};
use webview2_com::{take_pwstr, GetCookiesCompletedHandler};
use windows::core::{Interface, HSTRING, PWSTR};
use wry::{WebViewBuilder, WebViewExtWindows};

use crate::JarCookie;

use crate::{CaptureMode, CaptureRequest, CaptureResult};

#[derive(Debug, Clone)]
pub struct RawCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
}

#[derive(Debug, Clone)]
enum UserEvent {
    Cookies(Result<Vec<RawCookie>, String>),
    ResultUrl(String),
    AuthRequired(String),
}

#[derive(Default)]
struct Shared {
    landed: bool,
    reading: bool,
    queued: Vec<String>,
    cookies: Vec<RawCookie>,
    result_url: Option<String>,
    cancelled: bool,
    error: Option<String>,
}

pub fn capture(mode: CaptureMode, request: &CaptureRequest) -> ! {
    match prepare(mode, request) {
        Ok(()) => std::process::exit(0),
        Err(e) => finish(CaptureResult::err(mode.as_arg(), e)),
    }
}

fn finish(result: CaptureResult) -> ! {
    let code = if result.ok { 0 } else { 1 };
    let _ = crate::write_ndjson_stdout(&result);
    std::process::exit(code);
}

fn prepare(mode: CaptureMode, request: &CaptureRequest) -> Result<(), String> {
    if mode == CaptureMode::Doubao && request.required_cookie_names.is_empty() {
        return Err("豆包登录请求缺少会话 Cookie 判据".into());
    }
    let required_cookie_names = request.required_cookie_names.clone();
    let defaults = crate::sites::site(mode);
    let login_url = if request.login_url.is_empty() {
        defaults.login_url.to_string()
    } else {
        request.login_url.clone()
    };
    let success: Vec<String> = if request.success_prefixes.is_empty() {
        defaults.success_prefixes.iter().map(|s| s.to_string()).collect()
    } else {
        request.success_prefixes.clone()
    };
    let cookie_urls: Vec<String> = if request.cookie_urls.is_empty() {
        defaults.cookie_urls.iter().map(|s| s.to_string()).collect()
    } else {
        request.cookie_urls.clone()
    };
    let result_prefix = request
        .result_prefix
        .clone()
        .or_else(|| defaults.result_prefix.map(str::to_string));
    let auth_redirect_prefixes: Vec<String> = if request.auth_redirect_prefixes.is_empty() {
        defaults
            .auth_redirect_prefixes
            .iter()
            .map(|s| s.to_string())
            .collect()
    } else {
        request.auth_redirect_prefixes.clone()
    };

    let event_loop: EventLoop<UserEvent> = EventLoopBuilder::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let mut window_builder = WindowBuilder::new()
        .with_title(
            request
                .window_title
                .clone()
                .unwrap_or_else(|| "Grandettoken 网页登录".into()),
        )
        .with_inner_size(tao::dpi::LogicalSize::new(980.0, 760.0))
        .with_min_inner_size(tao::dpi::LogicalSize::new(560.0, 480.0));
    if mode.is_interactive() {
        // 主面板默认置顶，交互登录窗必须置顶以免被主面板遮挡（R2-P2-01）。
        window_builder = window_builder.with_always_on_top(true);
    } else {
        // 后台刷新没有用户可操作；窗口必须不可见，绝不能在桌面弹出来。
        window_builder = window_builder.with_visible(false);
    }
    let window = window_builder
        .build(&event_loop)
        .map_err(|e| format!("创建登录窗口失败: {e}"))?;

    let shared = Arc::new(Mutex::new(Shared::default()));
    let nav_state = Arc::clone(&shared);
    let nav_proxy = proxy.clone();
    let mut web_context = wry::WebContext::new(Some(request.profile_dir.clone()));
    let mut builder = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_url(&login_url)
        .with_navigation_handler(move |url: String| {
            if let Some(prefix) = &result_prefix {
                if url.starts_with(prefix) {
                    let _ = nav_proxy.send_event(UserEvent::ResultUrl(url));
                    return false;
                }
            }
            if !mode.is_interactive() && matches_auth_redirect(&url, &auth_redirect_prefixes) {
                let _ = nav_proxy.send_event(UserEvent::AuthRequired(auth_required_error(mode)));
                return false;
            }
            // 结构化抓取只等页面结果；已登录并不代表表格已经加载完成。
            if result_prefix.is_none() && success.iter().any(|p| url.starts_with(p)) {
                let mut state = lock(&nav_state);
                state.landed = true;
            }
            true
        });
    if let Some(script) = &request.inject_script {
        builder = builder.with_initialization_script(script);
    }
    if let Some(ua) = &request.user_agent {
        builder = builder.with_user_agent(ua);
    }
    let webview = builder
        .build(&window)
        .map_err(|e| format!("创建 WebView2 失败: {e}"))?;

    let timeout_sec = request.timeout_sec.max(2);
    let deadline = Instant::now() + Duration::from_secs(timeout_sec);
    let mut next_poll = Instant::now() + Duration::from_millis(400);
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::WaitUntil(next_poll);
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                lock(&shared).cancelled = true;
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::ResultUrl(url)) => {
                lock(&shared).result_url = Some(url);
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::AuthRequired(message)) => {
                let mut state = lock(&shared);
                if state.result_url.is_none() && state.error.is_none() {
                    state.error = Some(message);
                }
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::Cookies(Ok(list))) => {
                let mut state = lock(&shared);
                state.cookies.extend(list);
                if !required_cookie_names.is_empty() {
                    state.error = None;
                }
                state.reading = false;
            }
            Event::UserEvent(UserEvent::Cookies(Err(e))) => {
                let mut state = lock(&shared);
                state.error = Some(e);
                state.reading = false;
            }
            Event::MainEventsCleared => {
                if Instant::now() >= deadline {
                    let mut state = lock(&shared);
                    if state.result_url.is_none() && !state.cancelled && state.error.is_none() {
                        state.error = Some(format!(
                            "网页登录超时（{} 秒）",
                            timeout_sec
                        ));
                    }
                    *control_flow = ControlFlow::Exit;
                    return;
                }
                let mut state = lock(&shared);
                if state.landed && !state.reading {
                    if state.queued.is_empty() && state.cookies.is_empty() {
                        state.queued = cookie_urls.clone();
                    }
                    if let Some(url) = state.queued.first().cloned() {
                        state.queued.remove(0);
                        state.reading = true;
                        drop(state);
                        if let Err(e) = read_cookies(&webview, &url, &proxy) {
                            let mut state = lock(&shared);
                            state.error = Some(e);
                            state.reading = false;
                            drop(state);
                            *control_flow = ControlFlow::Exit;
                            return;
                        }
                    } else if cookies_ready(&state.cookies, &required_cookie_names) {
                        drop(state);
                        *control_flow = ControlFlow::Exit;
                    } else {
                        // SPA 的首页本身是成功前缀；匿名 Cookie 只意味着页面已加载。
                        state.cookies.clear();
                    }
                }
                next_poll = Instant::now() + Duration::from_millis(300);
            }
            Event::LoopDestroyed => {
                let state = lock(&shared);
                let result = final_result(mode, &state, &required_cookie_names);
                drop(state);
                finish(result);
            }
            _ => {}
        }
    });
}

fn cookie_map(cookies: &[RawCookie]) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for cookie in cookies {
        out.insert(cookie.name.clone(), cookie.value.clone());
    }
    out
}

fn jar_of(cookies: &[RawCookie]) -> Vec<JarCookie> {
    cookies
        .iter()
        .map(|c| JarCookie {
            name: c.name.clone(),
            value: c.value.clone(),
            domain: c.domain.clone(),
            path: c.path.clone(),
        })
        .collect()
}

fn read_cookies(
    webview: &wry::WebView,
    url: &str,
    proxy: &tao::event_loop::EventLoopProxy<UserEvent>,
) -> Result<(), String> {
    let controller = webview.controller();
    let core = unsafe { controller.CoreWebView2() }.map_err(|e| e.to_string())?;
    let manager = core
        .cast::<ICoreWebView2_2>()
        .and_then(|v| unsafe { v.CookieManager() })
        .map_err(|e| e.to_string())?;
    let reply = proxy.clone();
    let completed = GetCookiesCompletedHandler::create(Box::new(
        move |status, list: Option<ICoreWebView2CookieList>| {
            let result = status
                .and_then(|()| collect(list))
                .map_err(|e| format!("读取 Cookie 失败: {e}"));
            let _ = reply.send_event(UserEvent::Cookies(result));
            Ok(())
        },
    ));
    unsafe { manager.GetCookies(&HSTRING::from(url), &completed) }.map_err(|e| e.to_string())
}

fn collect(list: Option<ICoreWebView2CookieList>) -> windows::core::Result<Vec<RawCookie>> {
    let Some(list) = list else {
        return Ok(Vec::new());
    };
    let mut count = 0;
    unsafe {
        list.Count(&mut count)?;
        (0..count)
            .map(|index| {
                let cookie = list.GetValueAtIndex(index)?;
                let field = |read: &dyn Fn(*mut PWSTR) -> windows::core::Result<()>| {
                    let mut value = PWSTR::null();
                    read(&mut value)?;
                    Ok::<_, windows::core::Error>(take_pwstr(value))
                };
                Ok(RawCookie {
                    name: field(&|out| cookie.Name(out))?,
                    value: field(&|out| cookie.Value(out))?,
                    domain: field(&|out| cookie.Domain(out))?,
                    path: field(&|out| cookie.Path(out))?,
                })
            })
            .collect()
    }
}

fn cookies_ready(cookies: &[RawCookie], required: &[String]) -> bool {
    if required.is_empty() {
        return !cookies.is_empty();
    }
    cookies.iter().any(|cookie| {
        required.iter().any(|name| name == &cookie.name)
            && !cookie.value.is_empty()
            && !cookie.value.chars().any(|c| c.is_control() || c == ' ')
    })
}

fn final_result(mode: CaptureMode, state: &Shared, required: &[String]) -> CaptureResult {
    if state.cancelled {
        return CaptureResult {
            ok: false,
            provider: mode.as_arg().into(),
            cancelled: true,
            cookies: HashMap::new(),
            jar: Vec::new(),
            payload: None,
            error: None,
        };
    }
    if let Some(error) = &state.error {
        return CaptureResult::err(mode.as_arg(), error.clone());
    }
    if let Some(url) = &state.result_url {
        return CaptureResult {
            ok: true,
            provider: mode.as_arg().into(),
            cancelled: false,
            cookies: cookie_map(&state.cookies),
            jar: jar_of(&state.cookies),
            payload: Some(serde_json::json!({ "resultUrl": url })),
            error: None,
        };
    }
    if !state.landed || !cookies_ready(&state.cookies, required) {
        return CaptureResult::err(mode.as_arg(), "登录窗已关闭，但没有检测到登录会话");
    }
    CaptureResult {
        ok: true,
        provider: mode.as_arg().into(),
        cancelled: false,
        cookies: cookie_map(&state.cookies),
        jar: jar_of(&state.cookies),
        payload: None,
        error: None,
    }
}

fn matches_auth_redirect(url: &str, prefixes: &[String]) -> bool {
    prefixes.iter().any(|p| {
        url.len() >= p.len()
            && url
                .get(..p.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(p))
    })
}

fn auth_required_error(mode: CaptureMode) -> String {
    match mode {
        CaptureMode::GoogleCloudRefresh => {
            "Google 登录已失效，请点击「连接 / 切换结算账号」重新登录".into()
        }
        _ => "网页登录已失效，请重新登录".into(),
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doubao_landing_without_a_session_cookie_does_not_complete_login() {
        let expected = ["fixture_session".into()];
        let mut state = Shared { landed: true, ..Default::default() };
        for (name, value, accepts) in [
            ("guest", "fixture", false),
            ("fixture_session", "", false),
            ("fixture_session", "invalid value", false),
            ("fixture_session", "fixture", true),
        ] {
            state.cookies = vec![RawCookie {
                name: name.into(), value: value.into(), domain: "localhost".into(), path: "/".into(),
            }];
            let result = final_result(CaptureMode::Doubao, &state, &expected);
            assert_eq!(result.ok, accepts, "{name}");
            assert_eq!(result.jar.len(), usize::from(accepts));
        }
    }

    #[test]
    fn google_cloud_auth_redirect_matches_interactive_signin_only() {
        let prefixes: Vec<String> = crate::sites::site(CaptureMode::GoogleCloudRefresh)
            .auth_redirect_prefixes
            .iter()
            .map(|s| s.to_string())
            .collect();
        for blocked in [
            "https://accounts.google.com/v3/signin/accountchooser?continue=...",
            "https://accounts.google.com/v3/signin/identifier?hl=en",
            "https://accounts.google.com/signin/v2/identifier",
            "https://accounts.google.com/AccountChooser?service=cloudconsole",
            "https://ACCOUNTS.GOOGLE.COM/v3/signin/accountchooser",
        ] {
            assert!(
                matches_auth_redirect(blocked, &prefixes),
                "interactive sign-in URL must fail fast: {blocked}"
            );
        }
        for allowed in [
            "https://console.cloud.google.com/billing/014751-1617A9-B05C4C/credits/all?hl=en",
            "https://accounts.google.com/ServiceLogin?passive=true",
            "https://accounts.google.com/CheckCookie?continue=...",
            "https://grandettoken.invalid/google-cloud/abc#payload",
        ] {
            assert!(
                !matches_auth_redirect(allowed, &prefixes),
                "non-interactive or console URL must not false-positive: {allowed}"
            );
        }
    }

    #[test]
    fn google_cloud_refresh_final_result_covers_success_auth_error_and_empty_exit() {
        let ok_state = Shared {
            result_url: Some("https://grandettoken.invalid/google-cloud/nonce#abc".into()),
            ..Default::default()
        };
        let ok_res = final_result(CaptureMode::GoogleCloudRefresh, &ok_state, &[]);
        assert!(ok_res.ok);
        assert_eq!(
            ok_res.payload.as_ref().and_then(|v| v["resultUrl"].as_str()),
            Some("https://grandettoken.invalid/google-cloud/nonce#abc")
        );

        let auth_state = Shared {
            error: Some(auth_required_error(CaptureMode::GoogleCloudRefresh)),
            ..Default::default()
        };
        let auth_res = final_result(CaptureMode::GoogleCloudRefresh, &auth_state, &[]);
        assert!(!auth_res.ok);
        assert!(auth_res.payload.is_none());
        assert!(auth_res.error.as_deref().unwrap_or("").contains("登录已失效"));

        let empty_res = final_result(CaptureMode::GoogleCloudRefresh, &Shared::default(), &[]);
        assert!(!empty_res.ok);
        assert!(empty_res.payload.is_none());
        assert!(empty_res.error.is_some());
    }
}
