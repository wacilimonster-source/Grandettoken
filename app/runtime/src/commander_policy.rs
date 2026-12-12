//! Desktop Commander 启动失败分类、白名单脱敏文案与诊断日志落盘。
//!
//! 绝不把上游原始输出直接拼进 UI 状态或 `diag.log`，只记录白名单错误标签，
//! 防止配对码、验证链接、会话令牌或邮箱泄露。

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

pub(crate) const LAUNCH_PKG: &str = "@wonderwhy-er/desktop-commander";

/// 默认启动期瞬时网络失败退避序列（秒）：最多自动重试 3 次。
pub(crate) const DEFAULT_RETRY_BACKOFF: [Duration; 3] = [
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(30),
];

/// 上游 `- ❌ Device startup failed: ...` 的结构化归类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StartupFailureKind {
    /// 浏览器配对超时或配对令牌过期：必须由用户重新验证，不可自动重试。
    PairingTimeout,
    /// 启动握手期瞬时网络/连接错误：附带白名单安全标签，可自动退避重试。
    NetworkTransient(&'static str),
    /// 其它未知启动错误：不盲目自动重试。
    Other,
}

/// 将 `- ❌ Device startup failed:` 后的原始行归类为白名单原因。
pub(crate) fn classify_startup_failure(line: &str, in_pairing: bool) -> StartupFailureKind {
    if in_pairing
        || line.contains("Authorization timeout")
        || line.ends_with("expired_token")
    {
        return StartupFailureKind::PairingTimeout;
    }
    let lower = line.to_ascii_lowercase();
    let tag = if lower.contains("fetch failed") {
        Some("fetch failed")
    } else if lower.contains("terminated") {
        Some("connection terminated")
    } else if lower.contains("etimedout") || lower.contains("timeout") || lower.contains("aborted")
    {
        Some("timeout")
    } else if lower.contains("econnreset") || lower.contains("socket hang up") {
        Some("connection reset")
    } else if lower.contains("econnrefused") {
        Some("connection refused")
    } else if lower.contains("enotfound") || lower.contains("eai_again") {
        Some("dns lookup failed")
    } else if lower.contains("network") {
        Some("network error")
    } else {
        None
    };
    match tag {
        Some(t) => StartupFailureKind::NetworkTransient(t),
        None => StartupFailureKind::Other,
    }
}

/// 最终进入 `Failed` 状态时展示给用户的中文文案（仅含白名单标签）。
pub(crate) fn final_failure_message(kind: StartupFailureKind, retries_done: usize) -> String {
    match kind {
        StartupFailureKind::PairingTimeout => "设备验证未完成。重试可获取新的配对码。".into(),
        StartupFailureKind::NetworkTransient(tag) if retries_done > 0 => {
            format!("已自动重试 {retries_done} 次仍无法连接 Desktop Commander（{tag}）。检查网络后重试。")
        }
        StartupFailureKind::NetworkTransient(tag) => {
            format!("无法连接 Desktop Commander（{tag}）。检查网络后重试。")
        }
        StartupFailureKind::Other => "无法连接 Desktop Commander。检查网络后重试。".into(),
    }
}

/// 退避等待期间展示给用户的中文文案。
pub(crate) fn retry_wait_message(tag: &str, attempt: usize, max: usize, delay: Duration) -> String {
    let secs = delay.as_secs().max(1);
    format!("网络连接失败（{tag}），{secs} 秒后第 {attempt}/{max} 次自动重试…")
}

/// 写入 `diag.log`（仅接收已脱敏的白名单状态文案）。
pub(crate) fn diag(key: &str, msg: &str) {
    tokenscope_core::diaglog::write_keyed("commander", key, msg);
}

pub(crate) fn launcher_version(launch: &str) -> Option<String> {
    launch.lines().find_map(|line| {
        line.trim()
            .strip_prefix("const VERSION = \"")?
            .strip_suffix("\";")
            .filter(|v| !v.is_empty())
            .map(str::to_string)
    })
}

pub(crate) fn floating_pkg_literal(launch: &str) -> bool {
    launch.match_indices(LAUNCH_PKG).any(|(at, _)| {
        launch[at + LAUNCH_PKG.len()..]
            .strip_prefix('@')
            .and_then(|rest| rest.as_bytes().first())
            .is_some_and(u8::is_ascii_digit)
    })
}

pub(crate) fn node_version(path: &Path) -> Result<String, String> {
    let out = Command::new(path)
        .arg("--version")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| format!("无法运行 {}：{e}", path.display()))?;
    let version = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || version.is_empty() {
        return Err(format!("{} 无法报告版本，需要 Node.js 22.12 或更新版本", path.display()));
    }
    if !node_is_supported(&version) {
        return Err(format!("Node.js {version} 低于 22.12"));
    }
    Ok(version)
}

pub(crate) fn node_is_supported(version: &str) -> bool {
    let mut parts = version.trim().trim_start_matches('v').split('.');
    let major = parts.next().and_then(|p| p.parse::<u32>().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|p| p.parse::<u32>().ok()).unwrap_or(0);
    major > 22 || (major == 22 && minor >= 12)
}

pub(crate) fn pairing_secret_leaked(logs: &[String], code: Option<&str>, url: Option<&str>) -> bool {
    let secrets: Vec<&str> = [code, url].into_iter().flatten().filter(|s| s.len() >= 4).collect();
    logs.iter().any(|line| secrets.iter().any(|secret| line.contains(secret)))
}

pub(crate) fn find_node_exe() -> Option<PathBuf> {
    if let Some(local) = std::env::var_os("ProgramFiles")
        .map(|p| PathBuf::from(p).join("nodejs").join("node.exe"))
    {
        if local.is_file() {
            return Some(local);
        }
    }
    std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join("node.exe"))
            .find(|file| file.is_file())
    })
}

#[cfg(windows)]
pub(crate) fn bind_kill_on_close(child: &Child) -> Option<std::os::windows::io::OwnedHandle> {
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
