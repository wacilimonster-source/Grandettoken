//! Desktop Commander 代理：嵌入式引导脚本 + kill-on-close Job + 12 态状态机。
use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};
use serde::Serialize;
#[cfg(windows)]
use crate::commander_policy::bind_kill_on_close;
use crate::commander_policy::{
    classify_startup_failure, diag, final_failure_message, find_node_exe, floating_pkg_literal,
    launcher_version, node_version, pairing_secret_leaked, retry_wait_message, StartupFailureKind,
    DEFAULT_RETRY_BACKOFF,
};
#[cfg(test)]
use crate::commander_policy::{node_is_supported, LAUNCH_PKG};
use crate::lock_rw;

const LAUNCH: &str = include_str!("../assets/commander-launch.cjs");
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
    ever_online: bool, can_retry: bool, retry_attempt: usize, retry_reason: Option<&'static str>,
}

impl Info {
    fn mark(&mut self, phase: CommanderPhase, message: &str) {
        self.code = None; self.verify = None; self.pairing_code_lines = 0;
        self.phase = phase; self.status = message.into(); self.record(message);
    }

    fn mark_online(&mut self) {
        self.ever_online = true; self.retry_reason = None;
        self.mark(CommanderPhase::Online, "设备已在线");
        diag("state", "设备已在线");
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
            "DC_NODE_TOO_OLD" | "DC_NPM_MISSING" => {
                self.mark(NeedsNode, "需要 Node.js 22.12 或更新版本（含 npm）");
                diag("env", "需要 Node.js 22.12 或更新版本（含 npm）");
            }
            "DC_PREPARE_TIMEOUT" => {
                self.mark(Failed, "下载代理依赖超时。检查网络后重试。");
                diag("prepare", "下载代理依赖超时");
            }
            "DC_NPM_FAILED" => {
                self.mark(Failed, "无法准备代理依赖。检查 Node.js、npm 和网络后重试。");
                diag("prepare", "无法准备代理依赖（npm 失败）");
            }
            "🚀 Starting MCP Device..." => self.mark(Connecting, "正在连接 Desktop Commander"),
            "1. Verify this device in your browser:" => self.mark(Pairing, "等待设备验证"),
            "2. Make sure the code matches:" if self.phase == Pairing && self.code.is_none() => {
                self.pairing_code_lines = PAIRING_CODE_LINES;
            }
            "✅ Device verified" => self.mark(Connecting, "设备已验证，正在连接"),
            "✅ Device ready:" | "✅ Desktop Commander Remote is connected" => self.mark_online(),
            "⚠️  Remote session expired and could not be renewed." => {
                self.mark(Failed, "设备会话已过期。请停止代理后重新启动。");
                diag("session", "设备会话已过期");
            }
            "🔌 Device marked as offline" if self.phase == Online => {
                self.mark(Reconnecting, "连接中断，正在重连");
                diag("state", "连接中断，正在重连");
            }
            "🔌 Device marked as online" if self.phase == Reconnecting => self.mark_online(),
            line if line.starts_with("✅ Device ready (device ") => self.mark_online(),
            line if line.starts_with("❌ Channel error:")
                || line.starts_with("⏱️ Channel subscription timed out")
                || line.starts_with("⚠️ Channel closed —")
                || line.starts_with("- Retrying in the background;") => {
                self.mark(Reconnecting, "连接中断，正在重连");
            }
            line if line.starts_with("- ❌ Device startup failed:")
                || line.starts_with("❌ Device startup failed:") =>
            {
                let kind = classify_startup_failure(line, self.phase == Pairing);
                match kind {
                    StartupFailureKind::NetworkTransient(tag) if !self.ever_online && self.can_retry => {
                        self.retry_reason = Some(tag);
                        self.mark(Reconnecting, &format!("连接失败（{tag}），准备自动重试…"));
                        diag("startup-fail", &format!("启动期网络失败（{tag}），准备自动重试"));
                    }
                    other => {
                        let message = final_failure_message(other, self.retry_attempt);
                        self.mark(Failed, &message);
                        diag("startup-fail", &message);
                    }
                }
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

#[derive(Clone)]
struct LaunchSpec {
    script: String,
    cwd: Option<PathBuf>,
    retry_backoff: Vec<Duration>,
}

impl Default for LaunchSpec {
    fn default() -> Self {
        Self {
            script: LAUNCH.to_string(),
            cwd: None,
            retry_backoff: DEFAULT_RETRY_BACKOFF.to_vec(),
        }
    }
}

struct Session {
    child: Option<Child>,
    #[cfg(windows)] _job: Option<std::os::windows::io::OwnedHandle>,
    info: Arc<Mutex<Info>>, started: Option<Instant>,
    generation: u64, retry_attempt: usize, retry_pending: bool,
    spec: LaunchSpec,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            child: None,
            #[cfg(windows)] _job: None,
            info: Arc::new(Mutex::new(Info::default())),
            started: None, generation: 0, retry_attempt: 0, retry_pending: false,
            spec: LaunchSpec::default(),
        }
    }
}

/// 进程内所有代理会话的弱引用：安装前保护闸据此优雅停止代理。
pub struct CommanderService {
    session: Arc<Mutex<Session>>,
    notify: Arc<Condvar>,
}

type RegEntry = (Weak<Mutex<Session>>, Weak<Condvar>);

fn registry() -> &'static Mutex<Vec<RegEntry>> {
    static REGISTRY: OnceLock<Mutex<Vec<RegEntry>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(Vec::new()))
}

impl Default for CommanderService {
    fn default() -> Self {
        let svc = Self::with_spec(LaunchSpec::default());
        let mut reg = lock_rw(registry());
        reg.retain(|(w, _)| w.strong_count() > 0);
        reg.push((Arc::downgrade(&svc.session), Arc::downgrade(&svc.notify)));
        svc
    }
}

impl CommanderService {
    fn with_spec(spec: LaunchSpec) -> Self {
        let session = Arc::new(Mutex::new(Session { spec, ..Session::default() }));
        let notify = Arc::new(Condvar::new());
        Self { session, notify }
    }

    pub fn status(&self) -> CommanderSnapshot {
        status_session(&self.session)
    }

    /// 只读校验摘要：固定版本、Node 可用性、Job 托管、配对码与最近运行记录。
    pub fn verify(&self) -> CommanderVerifyReport {
        let (running, job_managed, info) = {
            let s = lock_rw(&self.session);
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
        let mut s = lock_rw(&self.session);
        if s.child.is_some() || s.retry_pending { return Ok(()); }
        s.generation = s.generation.wrapping_add(1);
        s.retry_attempt = 0;
        self.notify.notify_all();
        let res = spawn_child_locked(&mut s, &self.session, &self.notify);
        if let Err(e) = &res { diag("start-err", e); }
        res
    }

    pub fn stop(&self) {
        stop_session(&self.session, &self.notify);
    }
}

fn spawn_child_locked(
    s: &mut Session,
    shared: &Arc<Mutex<Session>>,
    notify: &Arc<Condvar>,
) -> Result<(), String> {
    let Some(node) = find_node_exe() else {
        lock_rw(&s.info).mark(CommanderPhase::NeedsNode, "需要 Node.js 22.12 或更新版本（含 npm）");
        return Err("需要安装 Node.js 22.12 或更新版本".to_string());
    };
    let cwd = match &s.spec.cwd {
        Some(dir) => dir.clone(),
        None => std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
            .ok_or_else(|| "无法定位 LOCALAPPDATA".to_string())?
            .join("Grandettoken").join("commander"),
    };
    let _ = std::fs::create_dir_all(&cwd);
    let mut cmd = Command::new(node);
    cmd.args(["-e", &s.spec.script]).current_dir(&cwd)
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
    let max_retries = s.spec.retry_backoff.len();
    let initial_status = if s.retry_attempt > 0 {
        format!("正在第 {}/{max_retries} 次自动重试…", s.retry_attempt)
    } else {
        "正在启动代理".into()
    };
    let info = Arc::new(Mutex::new(Info {
        active: true, phase: CommanderPhase::Starting, status: initial_status,
        can_retry: s.retry_attempt < max_retries, retry_attempt: s.retry_attempt,
        ..Default::default()
    }));
    let out = child.stdout.take();
    let err = child.stderr.take();
    let pipe_count = u8::from(out.is_some()) + u8::from(err.is_some());
    let remaining = Arc::new(AtomicU8::new(pipe_count));
    let my_gen = s.generation;
    if let Some(stream) = out {
        spawn_reader(stream, Arc::clone(&info), Arc::clone(&remaining),
            Arc::downgrade(shared), Arc::clone(notify), my_gen);
    }
    if let Some(stream) = err {
        spawn_reader(stream, Arc::clone(&info), Arc::clone(&remaining),
            Arc::downgrade(shared), Arc::clone(notify), my_gen);
    }
    s.child = Some(child);
    #[cfg(windows)]
    { s._job = job; }
    s.info = info;
    s.started = Some(Instant::now());
    Ok(())
}

/// 停止进程内所有仍存活的代理会话（安装前保护闸用）；返回处理的会话数。
pub fn shutdown_all() -> usize {
    let sessions: Vec<(Arc<Mutex<Session>>, Arc<Condvar>)> = {
        let mut reg = lock_rw(registry());
        reg.retain(|(w, _)| w.strong_count() > 0);
        reg.iter().filter_map(|(s, n)| Some((s.upgrade()?, n.upgrade()?))).collect()
    };
    for (session, notify) in &sessions { stop_session(session, notify); }
    sessions.len()
}

fn stop_session(shared: &Mutex<Session>, notify: &Condvar) {
    // 先结算已退出的子进程，避免把刚发生的失败覆盖成“已停止”。
    let _ = status_session(shared);
    let mut s = lock_rw(shared);
    s.generation = s.generation.wrapping_add(1);
    s.retry_pending = false;
    s.retry_attempt = 0;
    notify.notify_all();
    #[cfg(windows)]
    { s._job = None; }
    if let Some(mut child) = s.child.take() { let _ = child.kill(); let _ = child.wait(); }
    {
        let mut info = lock_rw(&s.info);
        info.active = false;
        info.retry_reason = None;
        if !matches!(info.phase, CommanderPhase::NeedsNode | CommanderPhase::Failed) {
            info.mark(CommanderPhase::Stopped, "代理已停止");
        }
    }
    s.started = None;
}

fn status_session(shared: &Mutex<Session>) -> CommanderSnapshot {
    let mut s = lock_rw(shared);
    let pending_retry = s.retry_pending || lock_rw(&s.info).retry_reason.is_some();
    if let Some(child) = &mut s.child {
        if let Ok(Some(exit)) = child.try_wait() {
            s.child = None;
            #[cfg(windows)]
            { s._job = None; }
            s.started = None;
            if !pending_retry {
                let mut info = lock_rw(&s.info);
                info.active = false;
                if !matches!(info.phase, CommanderPhase::NeedsNode | CommanderPhase::Failed) {
                    let msg = format!("代理已退出（{exit}）。请重试。");
                    info.mark(CommanderPhase::Failed, &msg);
                    diag("exit", &msg);
                }
            }
        }
    }
    if s.child.is_none() { s.started = None; }
    let mut info = lock_rw(&s.info);
    if info.phase == CommanderPhase::Stopped && info.status.is_empty() { info.status = "代理未启动".into(); }
    let mut snap = info.snapshot();
    snap.active = s.child.is_some() || s.retry_pending || info.active;
    snap.elapsed_secs = s.started.map(|t| t.elapsed().as_secs());
    snap
}

fn on_readers_done(weak: Weak<Mutex<Session>>, notify: Arc<Condvar>, my_gen: u64) {
    let Some(shared) = weak.upgrade() else { return };
    let mut s = lock_rw(&shared);
    if s.generation != my_gen { return; }
    let (retry_reason, ever_online) = {
        let info = lock_rw(&s.info);
        (info.retry_reason, info.ever_online)
    };
    let Some(tag) = retry_reason.filter(|_| !ever_online) else { return };
    let max_retries = s.spec.retry_backoff.len();
    if s.retry_attempt >= max_retries { return; }
    let delay = s.spec.retry_backoff[s.retry_attempt];
    s.retry_attempt += 1;
    let attempt = s.retry_attempt;
    #[cfg(windows)]
    { s._job = None; }
    if let Some(mut child) = s.child.take() {
        if child.try_wait().ok().flatten().is_none() { let _ = child.kill(); }
        let _ = child.wait();
    }
    s.started = None;
    s.retry_pending = true;
    let wait_msg = retry_wait_message(tag, attempt, max_retries, delay);
    {
        let mut info = lock_rw(&s.info);
        info.active = true; info.retry_reason = None;
        info.mark(CommanderPhase::Reconnecting, &wait_msg);
    }
    diag("retry", &wait_msg);
    let wait_res = notify.wait_timeout_while(s, delay, |st| st.generation == my_gen);
    let mut s = match wait_res { Ok((g, _)) => g, Err(p) => p.into_inner().0 };
    if s.generation != my_gen { return; }
    s.retry_pending = false;
    if let Err(e) = spawn_child_locked(&mut s, &shared, &notify) {
        let mut info = lock_rw(&s.info);
        info.active = false;
        if info.phase != CommanderPhase::NeedsNode {
            info.mark(CommanderPhase::Failed, &e);
        }
        diag("start-err", &e);
    }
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

fn spawn_reader<R: std::io::Read + Send + 'static>(
    stream: R, info: Arc<Mutex<Info>>, remaining: Arc<AtomicU8>,
    weak: Weak<Mutex<Session>>, notify: Arc<Condvar>, my_gen: u64,
) {
    std::thread::spawn(move || {
        use std::io::BufRead;
        for raw in std::io::BufReader::new(stream).split(b'\n').map_while(Result::ok) {
            let Ok(mut info) = info.lock() else { break };
            info.observe_line(&String::from_utf8_lossy(&raw));
        }
        if remaining.fetch_sub(1, Ordering::AcqRel) == 1 {
            on_readers_done(weak, notify, my_gen);
        }
    });
}

#[cfg(test)]
#[path = "commander_tests.rs"]
mod tests;
