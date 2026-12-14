//! 网页登录抓包与 Google Cloud 赠金：登录窗由独立子进程承载，用完即退。

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use base64::Engine;
use serde::{Deserialize, Serialize};
use tokenscope_core::weblogin;
use tokenscope_webcapture::{spawn_capture, CaptureMode, CaptureRequest};

use crate::{lock_rw, AppRuntime};

#[path = "web_google_cloud.rs"]
mod web_google_cloud;

pub const WEB_SESSION_KEY: &str = "web_session_v1";

/// Qoder 换号：只清当前站点的本地存储，`window.name` 保证只执行一次。
const QODER_SWITCH_CLEAR_SCRIPT: &str = r#"
(function () {
  try {
    var h = (location.hostname || '').toLowerCase();
    var isQoder = h === 'qoder.com' || /\.qoder\.com$/.test(h) || h === 'qoder.com.cn' || /\.qoder\.com\.cn$/.test(h);
    if (isQoder && window.name !== 'gt-qoder-switch') {
      try { localStorage.clear(); } catch (e) {}
      try { sessionStorage.clear(); } catch (e) {}
      window.name = 'gt-qoder-switch';
    }
  } catch (e) {}
})();
"#;

/// 同一渠道同时只能拉起一个 WebView2 子进程（登录按钮连点 / 后台刷新撞车）。
static WEB_LOGIN_GATE: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

struct WebLoginGuard {
    key: String,
}

fn capture_profile_key(mode: CaptureMode) -> &'static str {
    match mode {
        CaptureMode::GoogleCloudLogin | CaptureMode::GoogleCloudRefresh => CaptureMode::GoogleCloudLogin.as_arg(),
        _ => mode.as_arg(),
    }
}

impl WebLoginGuard {
    fn acquire(mode: CaptureMode) -> Result<Self, String> {
        let key = capture_profile_key(mode);
        let gate = WEB_LOGIN_GATE.get_or_init(|| Mutex::new(HashSet::new()));
        let mut active = gate.lock().unwrap_or_else(|p| p.into_inner());
        if !active.insert(key.to_string()) { return Err("该渠道的网页登录已在进行中，请等它结束".into()); }
        Ok(Self { key: key.to_string() })
    }
}

impl Drop for WebLoginGuard {
    fn drop(&mut self) {
        if let Some(gate) = WEB_LOGIN_GATE.get() {
            let mut active = gate.lock().unwrap_or_else(|p| p.into_inner());
            active.remove(&self.key);
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredSession {
    credential: String,
    at: i64,
}

fn seal_session(credential: &str, at: i64) -> Result<String, String> {
    let raw = serde_json::to_vec(&StoredSession {
        credential: credential.to_string(),
        at,
    })
    .map_err(|e| format!("序列化网页会话失败: {e}"))?;
    let sealed = tokenscope_core::backup_crypto::seal(&raw)?;
    Ok(base64::engine::general_purpose::STANDARD.encode(sealed))
}

fn open_session(raw: &str) -> Option<StoredSession> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(raw.trim())
        .ok()?;
    let plain = tokenscope_core::backup_crypto::unseal(&bytes).ok()?;
    serde_json::from_slice(&plain).ok()
}

/// 供 `Fetcher::set_web_credential_source` 同步读取的网页会话（只读连接）。
pub fn credential_source(store: &tokenscope_core::store::Store, id: &str) -> Option<String> {
    let key = format!("{WEB_SESSION_KEY}:{id}");
    let raw = store.get_setting(&key).ok().flatten()?;
    open_session(&raw).map(|s| s.credential)
}

fn web_session_present(store: &tokenscope_core::store::Store, id: &str) -> bool {
    credential_source(store, id).is_some()
}

impl AppRuntime {
    /// 拉起 `--capture <mode>` 子进程完成网页登录；Cookie 只经匿名管道回内存。
    pub async fn web_login(&self, id: &str) -> Result<(), String> {
        self.web_login_with_switch(id, false).await
    }

    /// `switch = true` 仅用于 Qoder 换号：清旧 Cookie/profile 并注入 localStorage 清理脚本。
    pub async fn web_login_with_switch(&self, id: &str, switch: bool) -> Result<(), String> {
        let mode = match id {
            "qoder" => CaptureMode::Qoder,
            "qoder-cn" => CaptureMode::QoderCn,
            "google-cloud" | "google-cloud-login" => CaptureMode::GoogleCloudLogin,
            "workbuddy" => CaptureMode::Workbuddy,
            "doubao" => CaptureMode::Doubao,
            other => return Err(format!("{other} 不支持网页登录")),
        };
        if mode == CaptureMode::GoogleCloudLogin {
            self.ensure_google_cloud_visible("连接")?;
        }
        let _gate = WebLoginGuard::acquire(mode)?;
        let account = match id {
            "google-cloud" | "google-cloud-login" => self.google_cloud_account()?,
            _ => None,
        };
        let mut request = self.capture_request(mode, account.as_deref());
        if switch
            && matches!(
                mode,
                CaptureMode::Qoder | CaptureMode::QoderCn | CaptureMode::Workbuddy | CaptureMode::Doubao
            )
        {
            if matches!(mode, CaptureMode::Qoder | CaptureMode::QoderCn) {
                request.inject_script = Some(QODER_SWITCH_CLEAR_SCRIPT.into());
            }
            // profile 只属于该区域/渠道；整目录清掉才能让旧 Cookie 彻底失效（R2-P2-04）。
            match std::fs::remove_dir_all(&request.profile_dir) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("清理旧网页登录数据失败: {e}")),
            }
        }
        let exe = std::env::current_exe().map_err(|e| format!("找不到自身可执行文件: {e}"))?;
        std::fs::create_dir_all(&request.profile_dir)
            .map_err(|e| format!("创建登录配置目录失败: {e}"))?;
        let provider = id.to_string();
        let mode_for_task = mode;
        let result =
            tokio::task::spawn_blocking(move || spawn_capture(&exe, mode_for_task, &request))
                .await
                .map_err(|e| format!("登录任务失败: {e}"))??;
        if result.cancelled {
            self.emit(crate::RuntimeEvent::WebLoginFinished {
                provider,
                ok: false,
                cancelled: true,
                detail: None,
                reason: None,
            });
            // 桌面端把 Ok 一律显示“登录已完成”，取消必须走错误分支。
            return Err("已取消网页登录".into());
        }
        let outcome = if result.ok {
            self.apply_capture(id, mode, result, account).await
        } else {
            Err(result
                .error
                .unwrap_or_else(|| "网页登录没有返回结果".into()))
        };
        self.emit(crate::RuntimeEvent::WebLoginFinished {
            provider,
            ok: outcome.is_ok(),
            cancelled: false,
            detail: outcome.as_ref().err().cloned(),
            reason: None,
        });
        if outcome.is_ok() {
            self.fetcher.invalidate();
        }
        outcome
    }

    async fn apply_capture(
        &self,
        id: &str,
        mode: CaptureMode,
        result: tokenscope_webcapture::CaptureResult,
        selected_at_start: Option<String>,
    ) -> Result<(), String> {
        if matches!(
            mode,
            CaptureMode::GoogleCloudLogin | CaptureMode::GoogleCloudRefresh
        ) {
            return self.apply_google_cloud(result, selected_at_start, mode).await;
        }
        let pairs: Vec<(String, String)> = result
            .jar
            .iter()
            .map(|c| (c.name.clone(), c.value.clone()))
            .collect();
        let credential = match mode {
            CaptureMode::Workbuddy => weblogin::cookie_credential(
                pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())),
            ),
            CaptureMode::Doubao => weblogin::doubao_cookie_credential(
                pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())),
            ),
            CaptureMode::Qoder | CaptureMode::QoderCn => weblogin::qoder_cookie_credential(
                pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())),
            ),
            _ => None,
        };
        let Some(credential) = credential else {
            return Err("登录完成，但没有读到可用的会话 Cookie".into());
        };
        // 登录收尾真打接口校验会话有效性，避免旧 Cookie 误报“登录成功”（R2-P2-06）。
        match mode {
            CaptureMode::Qoder | CaptureMode::QoderCn => {
                match self.fetcher.probe_qoder_web(id, &credential).await {
                    tokenscope_core::fetch::QoderWebProbe::Packed
                    | tokenscope_core::fetch::QoderWebProbe::Unrecognized(_) => {}
                    tokenscope_core::fetch::QoderWebProbe::Rejected => {
                        return Err("登录态被平台拒绝，请重新登录".into());
                    }
                    tokenscope_core::fetch::QoderWebProbe::Failed(detail) => {
                        return Err(format!("验证登录态失败：{detail}"));
                    }
                }
            }
            CaptureMode::Workbuddy | CaptureMode::Doubao => {
                if let Some(def) = tokenscope_core::providers::PROVIDERS
                    .iter()
                    .find(|p| p.id == id)
                {
                    if !self.fetcher.probe(def, &credential).await {
                        return Err("登录态校验未通过，请确认账号已登录且有效".into());
                    }
                }
            }
            _ => {}
        }
        let now = tokenscope_core::fetch::now_ts();
        let sealed = seal_session(&credential, now)?;
        let key = format!("{WEB_SESSION_KEY}:{id}");
        let store = self.store.clone();
        let session_at = match mode {
            CaptureMode::Workbuddy => Some(weblogin::WEB_SESSION_AT_KEY),
            CaptureMode::Doubao => Some(weblogin::DOUBAO_WEB_SESSION_AT_KEY),
            CaptureMode::Qoder => Some(weblogin::QODER_WEB_SESSION_AT_KEY),
            CaptureMode::QoderCn => Some(weblogin::QODER_CN_WEB_SESSION_AT_KEY),
            _ => None,
        };
        tokio::task::spawn_blocking(move || {
            let store = lock_rw(&store);
            store.set_setting(&key, &sealed)?;
            if let Some(at_key) = session_at {
                store.set_setting(at_key, &now.to_string())?;
            }
            Ok::<(), String>(())
        })
        .await
        .map_err(|e| format!("保存网页会话失败: {e}"))??;
        // WorkBuddy 网页复登成功后清除当天 auth 封锁，允许当天立即重新签到（R2-P2-03）。
        if mode == CaptureMode::Workbuddy {
            let _ = self
                .save_config_off_main(|live| {
                    if let Some(entry) = live.checkin.get_mut("workbuddy") {
                        if entry.last_code.as_deref() == Some("auth") {
                            entry.last_code = None;
                            entry.last_day = None;
                            entry.next_try_at = None;
                            entry.last_alert_key = None;
                            entry.last_message = None;
                        }
                    }
                })
                .await;
        }
        Ok(())
    }

    fn capture_request(&self, mode: CaptureMode, account: Option<&str>) -> CaptureRequest {
        self.capture_request_in(mode, account, &capture_root())
    }

    fn capture_request_in(
        &self,
        mode: CaptureMode,
        account: Option<&str>,
        root: &std::path::Path,
    ) -> CaptureRequest {
        let profile_dir = root.join(capture_profile_key(mode));
        let mut request = CaptureRequest {
            account: account.map(str::to_string),
            timeout_sec: 180,
            profile_dir,
            login_url: String::new(),
            success_prefixes: Vec::new(),
            cookie_urls: Vec::new(),
            required_cookie_names: Vec::new(),
            inject_script: None,
            result_prefix: None,
            auth_redirect_prefixes: Vec::new(),
            window_title: None,
            user_agent: None,
        };
        match mode {
            CaptureMode::Workbuddy => {
                request.login_url = "https://www.workbuddy.cn/login?platform=usercenter&state=0&redirect_uri=https%3A%2F%2Fwww.workbuddy.cn%2Fprofile%2Fplans-usage".into();
                request.window_title = Some("登录 WorkBuddy".into());
                for host in weblogin::SITE_HOSTS {
                    for path in weblogin::POST_LOGIN_PATHS {
                        request.success_prefixes.push(format!("https://{host}{path}"));
                    }
                    request.cookie_urls.push(format!("https://{host}/"));
                }
            }
            CaptureMode::Doubao => {
                request.login_url = format!("https://{}/chat/", weblogin::DOUBAO_HOST);
                request.window_title = Some("登录豆包".into());
                request.user_agent = Some(tokenscope_core::doubao::app_ua().to_string());
                request.required_cookie_names = weblogin::DOUBAO_SESSION_COOKIES
                    .into_iter()
                    .map(str::to_owned)
                    .collect();
                request
                    .success_prefixes
                    .push(format!("https://{}/chat", weblogin::DOUBAO_HOST));
                request
                    .cookie_urls
                    .push(format!("https://{}/", weblogin::DOUBAO_HOST));
            }
            CaptureMode::Qoder | CaptureMode::QoderCn => {
                let site = if mode == CaptureMode::Qoder {
                    &weblogin::QODER_SITE
                } else {
                    &weblogin::QODER_CN_SITE
                };
                request.login_url = site.login_url.to_string();
                request.window_title = Some(format!("登录 {}", site.id));
                for path in weblogin::QODER_POST_LOGIN_PATHS {
                    request
                        .success_prefixes
                        .push(format!("https://{}{path}", site.host));
                }
                request.cookie_urls.push(format!("https://{}/", site.host));
            }
            CaptureMode::GoogleCloudLogin | CaptureMode::GoogleCloudRefresh => {
                let nonce = format!("{:032x}", tokenscope_core::fetch::now_ts());
                let path = match account {
                    Some(id) if tokenscope_core::google_cloud::valid_account(id) => {
                        format!("{id}/credits/all")
                    }
                    Some(_) => "credits".to_string(),
                    None => "credits".to_string(),
                };
                request.login_url =
                    format!("https://console.cloud.google.com/billing/{path}?hl=en");
                request.window_title = Some("连接 Google Cloud 赠金".into());
                request.result_prefix =
                    Some("https://grandettoken.invalid/google-cloud/".to_string());
                let script = include_str!("../assets/google_cloud_capture.js")
                    .replace("__CAPTURE_NONCE__", &nonce);
                request.inject_script = Some(script);
            }
        }
        request
    }

    /// 网页会话是否已存在（登录按钮的展示状态）。
    pub fn has_web_session(&self, id: &str) -> bool {
        let store = lock_rw(&self.read_store);
        web_session_present(&store, id)
    }
}

/// 清除指定网页登录渠道的 WebView2 profile 目录，确保退出/换号时旧 Cookie 彻底失效（R2-P2-04）。
pub(crate) fn clear_web_profile_dir(id: &str) {
    let mode = match id {
        "workbuddy" => CaptureMode::Workbuddy,
        "doubao" => CaptureMode::Doubao,
        "qoder" => CaptureMode::Qoder,
        "qoder-cn" => CaptureMode::QoderCn,
        _ => return,
    };
    let dir = capture_root().join(capture_profile_key(mode));
    let _ = std::fs::remove_dir_all(dir);
}

fn capture_root() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(|d| {
            PathBuf::from(d)
                .join("com.wacil.tokenscope")
                .join("webcapture")
        })
        .unwrap_or_else(|| std::env::temp_dir().join("grandettoken-webcapture"))
}

#[cfg(test)]
#[path = "web_tests.rs"]
mod tests;
