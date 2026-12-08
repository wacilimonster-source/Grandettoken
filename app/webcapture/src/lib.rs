//! 独立网页登录与赠金抓包子进程协议（`--capture <mode>`）。
//!
//! 安全红线：Cookie/Token 只经匿名 `stdout` 管道返回内存 JSON，绝不走命令行参数、
//! 环境变量、临时文件或日志文件。

use std::collections::HashMap;
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

mod sites;
#[cfg(windows)]
mod browser;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CaptureMode {
    Workbuddy,
    Doubao,
    Qoder,
    QoderCn,
    GoogleCloudLogin,
    GoogleCloudRefresh,
}

impl CaptureMode {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "workbuddy" => Some(Self::Workbuddy),
            "doubao" => Some(Self::Doubao),
            "qoder" => Some(Self::Qoder),
            "qoder-cn" => Some(Self::QoderCn),
            "google-cloud-login" => Some(Self::GoogleCloudLogin),
            "google-cloud-refresh" => Some(Self::GoogleCloudRefresh),
            _ => None,
        }
    }

    pub fn as_arg(self) -> &'static str {
        match self {
            Self::Workbuddy => "workbuddy",
            Self::Doubao => "doubao",
            Self::Qoder => "qoder",
            Self::QoderCn => "qoder-cn",
            Self::GoogleCloudLogin => "google-cloud-login",
            Self::GoogleCloudRefresh => "google-cloud-refresh",
        }
    }

    pub fn is_interactive(self) -> bool {
        !matches!(self, Self::GoogleCloudRefresh)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureRequest {
    #[serde(default)]
    pub account: Option<String>,
    #[serde(default = "default_timeout_sec")]
    pub timeout_sec: u64,
    pub profile_dir: PathBuf,
    /// 登录页地址；由父进程按 mode 传入，缺省走内置站点表。
    #[serde(default)]
    pub login_url: String,
    /// 页面落到这些前缀才开始读 Cookie，不代表已登录。
    #[serde(default)]
    pub success_prefixes: Vec<String>,
    /// 读 Cookie 的地址（同一 profile 的 Cookie 罐按域名取）。
    #[serde(default)]
    pub cookie_urls: Vec<String>,
    /// 父进程提供的会话 Cookie 名单；豆包必须至少拿到其中一个非空值。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_cookie_names: Vec<String>,
    /// 注入到每个页面的脚本（Google Cloud 抓取用）。
    #[serde(default)]
    pub inject_script: Option<String>,
    /// 导航到此前缀时把整条 URL 作为 payload 返回（Google Cloud 抓取桥）。
    #[serde(default)]
    pub result_prefix: Option<String>,
    /// 非交互模式下命中这些前缀视为登录态失效，立即报错退出而不空等超时。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auth_redirect_prefixes: Vec<String>,
    #[serde(default)]
    pub window_title: Option<String>,
    /// 可选覆盖 WebView2 User-Agent（豆包需与取数侧桌面 UA 一致，R2-P2-05）。
    #[serde(default)]
    pub user_agent: Option<String>,
}

fn default_timeout_sec() -> u64 {
    90
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JarCookie {
    pub name: String,
    pub value: String,
    #[serde(default)]
    pub domain: String,
    #[serde(default)]
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureResult {
    pub ok: bool,
    pub provider: String,
    #[serde(default)]
    pub cancelled: bool,
    #[serde(default)]
    pub cookies: HashMap<String, String>,
    #[serde(default)]
    pub jar: Vec<JarCookie>,
    #[serde(default)]
    pub payload: Option<serde_json::Value>,
    #[serde(default)]
    pub error: Option<String>,
}

impl CaptureResult {
    pub fn err(provider: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            ok: false,
            provider: provider.into(),
            cancelled: false,
            cookies: HashMap::new(),
            jar: Vec::new(),
            payload: None,
            error: Some(message.into()),
        }
    }
}

/// 子进程入口：从 `stdin` 读单行 JSON 请求，向 `stdout` 写单行 JSON 响应后立即退出。
pub fn run_cli(mode_arg: &str) -> i32 {
    let Some(mode) = CaptureMode::parse(mode_arg) else {
        let out = CaptureResult::err(mode_arg, format!("不支持的抓包模式: {mode_arg}"));
        let _ = write_ndjson_stdout(&out);
        return 2;
    };
    let mut line = String::new();
    if let Err(e) = io::stdin().lock().read_line(&mut line) {
        let out = CaptureResult::err(mode.as_arg(), format!("读取抓包参数失败: {e}"));
        let _ = write_ndjson_stdout(&out);
        return 1;
    }
    let req: CaptureRequest = match serde_json::from_str(line.trim()) {
        Ok(r) => r,
        Err(e) => {
            let out = CaptureResult::err(mode.as_arg(), format!("抓包参数 JSON 无效: {e}"));
            let _ = write_ndjson_stdout(&out);
            return 2;
        }
    };
    #[cfg(windows)]
    {
        browser::capture(mode, &req);
    }
    #[cfg(not(windows))]
    {
        let _ = &req;
        let out = CaptureResult::err(mode.as_arg(), "网页登录仅支持 Windows WebView2");
        let _ = write_ndjson_stdout(&out);
        1
    }
}

pub(crate) fn write_ndjson_stdout(result: &CaptureResult) -> io::Result<()> {
    let json = serde_json::to_string(result)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let mut out = io::stdout().lock();
    out.write_all(json.as_bytes())?;
    out.write_all(b"\n")?;
    out.flush()
}

/// 父进程拉起子命令并经匿名管道收发 NDJSON（带 `CREATE_NO_WINDOW` 与 `KILL_ON_JOB_CLOSE`）。
pub fn spawn_capture(
    exe: &Path,
    mode: CaptureMode,
    request: &CaptureRequest,
) -> Result<CaptureResult, String> {
    let payload = serde_json::to_string(request).map_err(|e| format!("序列化请求失败: {e}"))?;
    let mut cmd = Command::new(exe);
    cmd.args(["--capture", mode.as_arg()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd.spawn().map_err(|e| format!("拉起抓包子进程失败: {e}"))?;
    #[cfg(windows)]
    let _job = match assign_kill_on_close(&child) {
        Some(job) => job,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            return Err("绑定抓包子进程保护失败，已终止子进程".into());
        }
    };

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(payload.as_bytes())
            .and_then(|()| stdin.write_all(b"\n"))
            .map_err(|e| format!("写入抓包管道失败: {e}"))?;
    }
    // 父进程侧超时：子进程被网页对话框/脚本卡住时，必须收尸，不能无限等 stdout。
    let stdout = child.stdout.take();
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        const MAX_CAPTURE_RESULT_BYTES: u64 = 2 * 1024 * 1024;
        let mut buf = String::new();
        if let Some(out) = stdout {
            let _ = out.take(MAX_CAPTURE_RESULT_BYTES).read_to_string(&mut buf);
        }
        let _ = tx.send(buf);
    });
    let deadline = std::time::Instant::now()
        + std::time::Duration::from_secs(request.timeout_sec.saturating_add(20));
    let stdout_buf = loop {
        match rx.recv_timeout(std::time::Duration::from_millis(200)) {
            Ok(buf) => break buf,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break String::new(),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "抓包子进程超时未退出（{} 秒），已强制结束",
                        request.timeout_sec
                    ));
                }
            }
        }
    };
    let _ = child.wait();
    let line = stdout_buf
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .ok_or_else(|| "抓包子进程未返回结果".to_string())?;
    serde_json::from_str::<CaptureResult>(line).map_err(|e| format!("解析抓包结果失败: {e}"))
}

#[cfg(windows)]
fn assign_kill_on_close(child: &std::process::Child) -> Option<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::JobObjects::*;
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return None;
        }
        let owner = OwnedHandle::from_raw_handle(job);
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of_val(&limits) as u32,
        ) == 0
            || AssignProcessToJobObject(job, child.as_raw_handle()) == 0
        {
            return None;
        }
        Some(owner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_roundtrip_and_unknown_rejected() {
        for m in [
            CaptureMode::Workbuddy,
            CaptureMode::Doubao,
            CaptureMode::Qoder,
            CaptureMode::QoderCn,
            CaptureMode::GoogleCloudLogin,
            CaptureMode::GoogleCloudRefresh,
        ] {
            assert_eq!(CaptureMode::parse(m.as_arg()), Some(m));
        }
        assert_eq!(CaptureMode::parse("invalid"), None);
        assert!(!CaptureMode::GoogleCloudRefresh.is_interactive());
        assert!(CaptureMode::Workbuddy.is_interactive());
    }

    #[test]
    fn ndjson_protocol_roundtrips() {
        let req = CaptureRequest {
            account: Some("012345-ABCDEF".into()),
            timeout_sec: 90,
            profile_dir: PathBuf::from("C:\\tmp\\profile"),
            login_url: String::new(),
            success_prefixes: Vec::new(),
            cookie_urls: Vec::new(),
            required_cookie_names: vec!["fixture_session".into()],
            inject_script: None,
            result_prefix: None,
            auth_redirect_prefixes: Vec::new(),
            window_title: None,
            user_agent: None,
        };
        let encoded = serde_json::to_string(&req).expect("encode req");
        let decoded: CaptureRequest = serde_json::from_str(&encoded).expect("decode req");
        assert_eq!(decoded.timeout_sec, 90);
        assert_eq!(decoded.account.as_deref(), Some("012345-ABCDEF"));
        assert_eq!(decoded.required_cookie_names, ["fixture_session"]);

        let res = CaptureResult::err("workbuddy", "cancelled");
        let r_enc = serde_json::to_string(&res).expect("encode res");
        let r_dec: CaptureResult = serde_json::from_str(&r_enc).expect("decode res");
        assert!(!r_dec.ok);
        assert_eq!(r_dec.provider, "workbuddy");
    }
}
