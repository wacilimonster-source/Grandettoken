//! Desktop Commander 代理：嵌入式引导脚本 + kill-on-close Job + 12 态状态机。
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Instant;
use serde::Serialize;
use crate::lock_rw;

const LAUNCH: &str = include_str!("../assets/commander-launch.cjs");
const LAUNCH_PKG: &str = "@wonderwhy-er/desktop-commander";
const PAIRING_CODE_LINES: u8 = 12;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CommanderPhase {
    #[default] Stopped, Starting, Preparing, Connecting, Pairing, Online, Reconnecting, NeedsNode, Failed,
}

impl CommanderPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stopped => "stopped", Self::Starting => "starting", Self::Preparing => "preparing",
            Self::Connecting => "connecting", Self::Pairing => "pairing", Self::Online => "online",
            Self::Reconnecting => "reconnecting", Self::NeedsNode => "needs-node", Self::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommanderSnapshot {
    pub active: bool, pub phase: String, pub status: String, pub direct_mode: bool,
    pub code: Option<String>, pub verification_url: Option<String>,
    pub logs: Vec<String>, pub elapsed_secs: Option<u64>,
}

/// `verify()` 的只读摘要：固定版本、Node、Job 托管、配对码与最近运行状态。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommanderVerifyReport {
    pub ok: bool, pub pinned_version: Option<String>, pub node_version: Option<String>,
    pub node_ok: bool, pub job_managed: bool, pub pairing_redacted: bool,
    pub last_run: Option<String>, pub issues: Vec<String>,
}

#[derive(Debug, Clone, Default)]
struct Info {
    active: bool, phase: CommanderPhase, status: String,
    code: Option<String>, verify: Option<String>, pairing_code_lines: u8, logs: Vec<String>,
}

impl Info {
    fn mark(&mut self, phase: CommanderPhase, message: &str) {
        self.code = None; self.verify = None; self.pairing_code_lines = 0;
        self.phase = phase; self.status = message.into(); self.record(message);
    }

    fn record(&mut self, message: &str) {
        if self.logs.last().is_some_and(|last| last == message) { return; }
        if self.logs.len() == 40 { self.logs.remove(0); }
        self.logs.push(message.into());
    }

    fn observe_line(&mut self, raw: &str) {
        use CommanderPhase::*;
        let payload = without_timestamp(raw);
        let line = payload.trim_start();
        if line.is_empty() || matches!(self.phase, NeedsNode | Failed) { return; }
        let expecting_code = self.pairing_code_lines > 0;
        self.pairing_code_lines = self.pairing_code_lines.saturating_sub(1);
        match line {
            "DC_PREPARING" => self.mark(Preparing, "正在安装代理依赖"),
            "DC_NODE_TOO_OLD" | "DC_NPM_MISSING" => self.mark(NeedsNode, "需要 Node.js 22.12 或更新版本（含 npm）"),
            "DC_PREPARE_TIMEOUT" => self.mark(Failed, "下载代理依赖超时。检查网络后重试。"),
            "DC_NPM_FAILED" => self.mark(Failed, "无法准备代理依赖。检查 Node.js、npm 和网络后重试。"),
            "🚀 Starting MCP Device..." => self.mark(Connecting, "正在连接 Desktop Commander"),
            "1. Verify this device in your browser:" => self.mark(Pairing, "等待设备验证"),
            "2. Make sure the code matches:" if self.phase == Pairing && self.code.is_none() => {
                self.pairing_code_lines = PAIRING_CODE_LINES;
            }
            "✅ Device verified" => self.mark(Connecting, "设备已验证，正在连接"),
            "✅ Device ready:" | "✅ Desktop Commander Remote is connected" => self.mark(Online, "设备已在线"),
            "⚠️  Remote session expired and could not be renewed." => self.mark(Failed, "设备会话已过期。请停止代理后重新启动。"),
            "🔌 Device marked as offline" if self.phase == Online => self.mark(Reconnecting, "连接中断，正在重连"),
            "🔌 Device marked as online" if self.phase == Reconnecting => self.mark(Online, "设备已在线"),
            line if line.starts_with("✅ Device ready (device ") => self.mark(Online, "设备已在线"),
            line if line.starts_with("❌ Channel error:")
                || line.starts_with("⏱️ Channel subscription timed out")
                || line.starts_with("⚠️ Channel closed —")
                || line.starts_with("- Retrying in the background;") => self.mark(Reconnecting, "连接中断，正在重连"),
            line if line.starts_with("- ❌ Device startup failed:") => {
                let message = if self.phase == Pairing
                    || line.contains("Authorization timeout")
                    || line.ends_with("expired_token")
                {
                    "设备验证未完成。重试可获取新的配对码。"
                } else {
                    "无法连接 Desktop Commander。检查网络后重试。"
                };
                self.mark(Failed, message);
            }
            line if self.phase == Pairing
                && line.starts_with("https://mcp.desktopcommander.app/")
                && line.bytes().all(|b| b.is_ascii_graphic()) => self.verify = Some(line.into()),
            line if line.starts_with("Code expires in ") => self.pairing_code_lines = 0,
            line if expecting_code && payload.starts_with("      ") && (4..=16).contains(&line.len())
                && line.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') => {
                self.code = Some(line.into()); self.pairing_code_lines = 0;
            }
            _ => {}
        }
    }

    fn snapshot(&self) -> CommanderSnapshot {
        let pairing = self.active && self.phase == CommanderPhase::Pairing;
        CommanderSnapshot {
            active: self.active, phase: self.phase.as_str().into(), status: self.status.clone(),
            direct_mode: matches!(self.phase, CommanderPhase::Online | CommanderPhase::Reconnecting),
            code: pairing.then(|| self.code.clone()).flatten(),
            logs: self.logs.iter().rev().take(12).rev().cloned().collect(), elapsed_secs: None,
            verification_url: pairing.then(|| self.verify.clone()).flatten().filter(|_| self.code.is_some()),
        }
    }
}

fn without_timestamp(line: &str) -> &str {
    let trimmed = line.trim_start();
    match trimmed.as_bytes() {
        [b'[', h1, h2, b':', m1, m2, b':', s1, s2, b']', b' ', ..]
            if [h1, h2, m1, m2, s1, s2].iter().all(|b| b.is_ascii_digit()) => &trimmed[11..],
        _ => line,
    }
}

#[derive(Default)]
struct Session {
    child: Option<Child>,
    #[cfg(windows)] _job: Option<std::os::windows::io::OwnedHandle>,
    info: Arc<Mutex<Info>>, started: Option<Instant>,
}

/// 进程内所有代理会话的弱引用：安装前保护闸据此优雅停止代理。
pub struct CommanderService(Arc<Mutex<Session>>);

fn registry() -> &'static Mutex<Vec<Weak<Mutex<Session>>>> {
    static REGISTRY: OnceLock<Mutex<Vec<Weak<Mutex<Session>>>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(Vec::new()))
}

impl Default for CommanderService {
    fn default() -> Self {
        let session = Arc::new(Mutex::new(Session::default()));
        let mut reg = lock_rw(registry());
        reg.retain(|w| w.strong_count() > 0); reg.push(Arc::downgrade(&session));
        Self(session)
    }
}

impl CommanderService {
    pub fn status(&self) -> CommanderSnapshot {
        status_session(&self.0)
    }

    /// 只读校验摘要：固定版本、Node 可用性、Job 托管、配对码与最近运行记录。
    pub fn verify(&self) -> CommanderVerifyReport {
        let (running, job_managed, info) = {
            let s = lock_rw(&self.0);
            let info = lock_rw(&s.info).clone();
            #[cfg(windows)]
            let job_managed = s._job.is_some() || s.child.is_none();
            #[cfg(not(windows))]
            let job_managed = true;
            (s.child.is_some(), job_managed, info)
        };
        let node = find_node_exe().map_or_else(
            || Err("未找到 node.exe（需要 Node.js 22.12 或更新版本）".into()),
            |path| node_version(&path),
        );
        build_verify_report(LAUNCH, node, running, job_managed, &info)
    }

    pub fn start(&self) -> Result<(), String> {
        let mut s = lock_rw(&self.0);
        if s.child.is_some() { return Ok(()); }
        let Some(node) = find_node_exe() else {
            lock_rw(&s.info).mark(CommanderPhase::NeedsNode, "需要 Node.js 22.12 或更新版本（含 npm）");
            return Err("需要安装 Node.js 22.12 或更新版本".to_string());
        };
        let cwd = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
            .ok_or_else(|| "无法定位 LOCALAPPDATA".to_string())?
            .join("Grandettoken").join("commander");
        let _ = std::fs::create_dir_all(&cwd);
        let mut cmd = Command::new(node);
        cmd.args(["-e", LAUNCH]).current_dir(&cwd)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let mut child = cmd.spawn().map_err(|e| format!("启动代理失败: {e}"))?;
        // 先入 Job 再放行：引导脚本在 stdin 上等着，逃不掉。
        #[cfg(windows)]
        let job = match bind_kill_on_close(&child) {
            Some(job) => Some(job),
            None => {
                // Job 绑定失败时不能继续放行：否则退出后进程树会脱离 kill-on-close。
                let _ = child.kill(); let _ = child.wait();
                return Err("无法把代理进程加入 kill-on-close Job，已终止启动".into());
            }
        };
        if let Some(mut stdin) = child.stdin.take() { let _ = stdin.write_all(b"1\n"); }
        let info = Arc::new(Mutex::new(Info {
            active: true, phase: CommanderPhase::Starting, status: "正在启动代理".into(), ..Default::default()
        }));
        if let Some(out) = child.stdout.take() { spawn_reader(out, Arc::clone(&info)); }
        if let Some(err) = child.stderr.take() { spawn_reader(err, Arc::clone(&info)); }
        s.child = Some(child);
        #[cfg(windows)]
        { s._job = job; }
        s.info = info;
        s.started = Some(Instant::now());
        Ok(())
    }

    pub fn stop(&self) {
        stop_session(&self.0);
    }
}

/// 停止进程内所有仍存活的代理会话（安装前保护闸用）；返回处理的会话数。
pub fn shutdown_all() -> usize {
    let sessions: Vec<Arc<Mutex<Session>>> = {
        let mut reg = lock_rw(registry());
        reg.retain(|w| w.strong_count() > 0);
        reg.iter().filter_map(Weak::upgrade).collect()
    };
    for session in &sessions { stop_session(session); }
    sessions.len()
}

fn stop_session(shared: &Mutex<Session>) {
    // 先结算已退出的子进程，避免把刚发生的失败覆盖成“已停止”。
    let _ = status_session(shared);
    let mut s = lock_rw(shared);
    #[cfg(windows)]
    { s._job = None; }
    if let Some(mut child) = s.child.take() { let _ = child.kill(); let _ = child.wait(); }
    {
        let mut info = lock_rw(&s.info);
        info.active = false;
        if !matches!(info.phase, CommanderPhase::NeedsNode | CommanderPhase::Failed) {
            info.mark(CommanderPhase::Stopped, "代理已停止");
        }
    }
    s.started = None;
}

fn status_session(shared: &Mutex<Session>) -> CommanderSnapshot {
    let mut s = lock_rw(shared);
    if let Some(child) = &mut s.child {
        if let Ok(Some(exit)) = child.try_wait() {
            s.child = None;
            #[cfg(windows)]
            { s._job = None; }
            s.started = None;
            let mut info = lock_rw(&s.info);
            info.active = false;
            if !matches!(info.phase, CommanderPhase::NeedsNode | CommanderPhase::Failed) {
                info.mark(CommanderPhase::Failed, &format!("代理已退出（{exit}）。请重试。"));
            }
        }
    }
    if s.child.is_none() { s.started = None; }
    let mut info = lock_rw(&s.info);
    if info.phase == CommanderPhase::Stopped && info.status.is_empty() { info.status = "代理未启动".into(); }
    let mut snap = info.snapshot();
    snap.active = s.child.is_some() || info.active;
    snap.elapsed_secs = s.started.map(|t| t.elapsed().as_secs());
    snap
}

fn launcher_version(launch: &str) -> Option<String> {
    launch.lines().find_map(|line| line.trim().strip_prefix("const VERSION = \"")?
        .strip_suffix("\";").filter(|v| !v.is_empty()).map(str::to_string))
}

fn floating_pkg_literal(launch: &str) -> bool {
    launch.match_indices(LAUNCH_PKG).any(|(at, _)| {
        launch[at + LAUNCH_PKG.len()..].strip_prefix('@')
            .and_then(|rest| rest.as_bytes().first()).is_some_and(u8::is_ascii_digit)
    })
}

fn node_version(path: &Path) -> Result<String, String> {
    let out = Command::new(path).arg("--version").stdout(Stdio::piped()).stderr(Stdio::null())
        .output().map_err(|e| format!("无法运行 {}：{e}", path.display()))?;
    let version = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || version.is_empty() {
        return Err(format!("{} 无法报告版本，需要 Node.js 22.12 或更新版本", path.display()));
    }
    if !node_is_supported(&version) { return Err(format!("Node.js {version} 低于 22.12")); }
    Ok(version)
}

fn node_is_supported(version: &str) -> bool {
    let mut parts = version.trim().trim_start_matches('v').split('.');
    let major = parts.next().and_then(|p| p.parse::<u32>().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|p| p.parse::<u32>().ok()).unwrap_or(0);
    major > 22 || (major == 22 && minor >= 12)
}

fn pairing_secret_leaked(logs: &[String], code: Option<&str>, url: Option<&str>) -> bool {
    let secrets: Vec<&str> = [code, url].into_iter().flatten().filter(|s| s.len() >= 4).collect();
    logs.iter().any(|line| secrets.iter().any(|secret| line.contains(secret)))
}

fn build_verify_report(
    launch: &str, node: Result<String, String>, running: bool, job_managed: bool, info: &Info,
) -> CommanderVerifyReport {
    let pinned_version = launcher_version(launch);
    let mut issues = Vec::new();
    if pinned_version.is_none() { issues.push("launcher 缺少固定版本号".into()); }
    if !launch.contains("`${PKG}@${VERSION}`") { issues.push("launcher 安装规格未使用 PKG@VERSION 固定版本".into()); }
    if floating_pkg_literal(launch) { issues.push("launcher 出现带版本号的包名字面量".into()); }
    let (node_version, node_ok) = match node {
        Ok(v) => (Some(v), true),
        Err(e) => { issues.push(e); (None, false) }
    };
    if running && !job_managed { issues.push("代理进程未纳入 kill-on-close Job".into()); }
    let pairing_redacted = !pairing_secret_leaked(&info.logs, info.code.as_deref(), info.verify.as_deref());
    if !pairing_redacted { issues.push("配对码或验证链接出现在运行日志里".into()); }
    let last_run = if info.active {
        Some(format!("{}：{}", info.phase.as_str(), info.status))
    } else {
        info.logs.last().cloned()
    };
    CommanderVerifyReport {
        ok: issues.is_empty(), pinned_version, node_version, node_ok,
        job_managed, pairing_redacted, last_run, issues,
    }
}

fn spawn_reader<R: std::io::Read + Send + 'static>(stream: R, info: Arc<Mutex<Info>>) {
    std::thread::spawn(move || {
        use std::io::BufRead;
        for raw in std::io::BufReader::new(stream).split(b'\n').map_while(Result::ok) {
            let Ok(mut info) = info.lock() else { break };
            info.observe_line(&String::from_utf8_lossy(&raw));
        }
    });
}

fn find_node_exe() -> Option<PathBuf> {
    if let Some(local) = std::env::var_os("ProgramFiles")
        .map(|p| PathBuf::from(p).join("nodejs").join("node.exe"))
    {
        if local.is_file() { return Some(local); }
    }
    std::env::var_os("PATH").and_then(|path| std::env::split_paths(&path)
        .filter(|dir| dir.is_absolute()).map(|dir| dir.join("node.exe")).find(|file| file.is_file()))
}

#[cfg(windows)]
fn bind_kill_on_close(child: &Child) -> Option<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::JobObjects::*;
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() { return None; }
        let owner = OwnedHandle::from_raw_handle(job);
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(job, JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of_val(&limits) as u32) == 0
            || AssignProcessToJobObject(job, child.as_raw_handle()) == 0 { return None; }
        Some(owner)
    }
}

#[cfg(test)]
#[path = "commander_tests.rs"]
mod tests;
