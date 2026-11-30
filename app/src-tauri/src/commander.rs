//! Only this application's agent belongs to the kill-on-close job.
mod state;

use self::state::{Info, Phase};
use std::{
    io::{self, BufRead, BufReader, PipeReader, Write},
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::PathBuf,
    process::{Child, Command, ExitStatus, Stdio},
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
    time::Instant,
};
use tauri::State;
use windows_sys::Win32::System::JobObjects::*;

#[derive(Default)]
pub(crate) struct Commander(Mutex<Session>);
#[derive(Default)]
struct Session {
    run: Option<Run>,
    started: Option<Instant>,
    info: Arc<Mutex<Info>>,
}
struct Run {
    child: Child,
    job: OwnedHandle,
    reader: JoinHandle<()>,
}

impl Run {
    fn finish(self) -> Result<ExitStatus, String> {
        let Self {
            mut child,
            job,
            reader,
        } = self;
        drop(job);
        let exit = child.wait().map_err(|e| format!("无法确认代理已退出。{e}"));
        // Drain the closed job's output before deciding why it stopped.
        // 观察线程异常不能丢掉真实退出码；把退出码写进错误里，便于用户排查。
        let drained = reader.join();
        match exit {
            Ok(status) if drained.is_ok() => Ok(status),
            Ok(status) => Err(format!("无法读取代理的运行输出；进程已退出（{status}）")),
            Err(e) => Err(e),
        }
    }
}
impl Session {
    fn refresh(&mut self) -> Result<(), String> {
        if let Some(run) = &mut self.run {
            if run.child.try_wait().map_err(|e| e.to_string())?.is_some() {
                return self.finish(false);
            }
        }
        Ok(())
    }

    fn finish(&mut self, stopped_by_user: bool) -> Result<(), String> {
        let exit = self.run.take().map(Run::finish).transpose();
        self.started = None;
        let mut info = self.info.lock().map_err(|e| e.to_string())?;
        info.active = false;
        match exit {
            Ok(Some(exit)) if !stopped_by_user => info.exited(exit),
            Ok(Some(_)) => info.mark(Phase::Stopped, "代理已停止"),
            // 没有运行中的进程时，用户点「停止」不应抹掉刚记录的具体失败原因。
            Ok(None) => {
                if !matches!(info.phase(), Phase::NeedsNode | Phase::Failed) {
                    info.mark(Phase::Stopped, "代理已停止");
                }
            }
            Err(e) => {
                info.mark(Phase::Failed, &e);
                return Err(e);
            }
        }
        Ok(())
    }

    fn fail_start(&mut self, phase: Phase, message: String) -> Result<(), String> {
        let mut info = Info::default();
        info.mark(phase, &message);
        self.info = Arc::new(Mutex::new(info));
        Err(message)
    }
}
fn make_job(child: &Child) -> std::io::Result<OwnedHandle> {
    // The bootstrap waits on stdin until the entire process tree is contained.
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return Err(std::io::Error::last_os_error());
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
            return Err(std::io::Error::last_os_error());
        }
        Ok(owner)
    }
}
fn observe(stream: PipeReader, state: Arc<Mutex<Info>>) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut next_code = false;
        for raw in BufReader::new(stream).split(b'\n').map_while(Result::ok) {
            let Ok(mut info) = state.lock() else { break };
            info.observe_line(&String::from_utf8_lossy(&raw), &mut next_code);
        }
    })
}
#[tauri::command]
pub(crate) fn commander_status(state: State<Commander>) -> Result<Info, String> {
    let mut s = state.0.lock().map_err(|e| e.to_string())?;
    let refresh_error = s.refresh().err();
    let mut info = s.info.lock().map_err(|e| e.to_string())?.clone();
    info.elapsed = s.started.map_or(0, |t| t.elapsed().as_secs());
    if let Some(error) = refresh_error {
        // 进程已退出等失败路径会先把 Info 标成 Failed；此时把快照交给界面，
        // 比只显示“读取失败”更能保留真实原因。其它刷新异常照常报错。
        if !matches!(info.phase(), Phase::Failed | Phase::NeedsNode) {
            return Err(error);
        }
    }
    Ok(info)
}

/// 底栏轮询只取阶段，不序列化日志、配对码和验证地址。
pub(crate) fn runtime_phase(state: &State<'_, Commander>) -> Result<&'static str, String> {
    let mut s = state.0.lock().map_err(|e| e.to_string())?;
    let refresh_error = s.refresh().err();
    let info = s.info.lock().map_err(|e| e.to_string())?;
    if let Some(error) = refresh_error {
        if !matches!(info.phase(), Phase::Failed | Phase::NeedsNode) {
            return Err(error);
        }
    }
    Ok(info.runtime_phase())
}
#[tauri::command]
pub(crate) fn commander_start(state: State<Commander>) -> Result<(), String> {
    let mut s = state.0.lock().map_err(|e| e.to_string())?;
    s.refresh()?;
    if s.run.is_some() {
        return Ok(());
    }
    let node = std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join("node.exe"))
            .find(|file| file.is_file())
    });
    let Some(node) = node else {
        return s.fail_start(
            Phase::NeedsNode,
            "需要安装 Node.js 22.12 或更新版本（含 npm）".into(),
        );
    };
    let mut info = Info::default();
    info.active = true;
    info.mark(Phase::Starting, "正在启动代理");
    let info = Arc::new(Mutex::new(info));
    let run = match launch(node, info.clone()) {
        Ok(run) => run,
        Err(e) => return s.fail_start(Phase::Failed, e),
    };
    s.info = info;
    s.run = Some(run);
    s.started = Some(Instant::now());
    Ok(())
}

fn launch(node: PathBuf, info: Arc<Mutex<Info>>) -> Result<Run, String> {
    let cwd =
        std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("无法定位本地应用目录")?)
            .join("Grandettoken")
            .join("commander");
    std::fs::create_dir_all(&cwd).map_err(|e| format!("无法准备代理工作目录：{e}"))?;
    let mut command = Command::new(node);
    command
        .args(["-e", include_str!("commander-launch.cjs")])
        .current_dir(cwd)
        .env("NO_COLOR", "1");
    start_job(command, info)
}

fn start_job(mut command: Command, info: Arc<Mutex<Info>>) -> Result<Run, String> {
    // The CLI sends status changes to both streams. Read them in the order they were written.
    let (reader, stdout) = io::pipe().map_err(|e| format!("无法准备代理输出：{e}"))?;
    let stderr = stdout
        .try_clone()
        .map_err(|e| format!("无法准备代理输出：{e}"))?;
    let mut child = command
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr))
        .spawn()
        .map_err(|e| format!("启动失败，请检查 Node.js 22.12+ 是否已安装：{e}"))?;
    drop(command);
    let job = match make_job(&child) {
        Ok(job) => job,
        Err(e) => {
            drop(child.stdin.take());
            let _ = child.wait();
            return Err(format!("无法管理代理进程：{e}"));
        }
    };
    child
        .stdin
        .take()
        .ok_or("无法唤起代理")?
        .write_all(b"1")
        .map_err(|e| e.to_string())?;
    Ok(Run {
        child,
        job,
        reader: observe(reader, info),
    })
}
#[tauri::command]
pub(crate) fn commander_stop(state: State<Commander>) -> Result<(), String> {
    let mut s = state.0.lock().map_err(|e| e.to_string())?;
    // 先结算已退出的子进程：否则“异常退出后 1.5 秒内点停止”会把失败原因覆盖成已停止。
    s.refresh()?;
    s.finish(true)
}
#[tauri::command]
pub(crate) fn commander_verify(
    app: tauri::AppHandle,
    state: State<Commander>,
) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let info = commander_status(state)?;
    let url = info.verification_url().ok_or("暂无待验证的设备")?;
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
    };

    #[test]
    fn stopping_without_a_process_preserves_the_failure_phase() {
        let mut session = Session::default();
        session
            .info
            .lock()
            .map_err(|e| e.to_string())
            .unwrap()
            .mark(Phase::Failed, "模拟失败");
        session.finish(true).unwrap();
        let info = session.info.lock().map_err(|e| e.to_string()).unwrap();
        assert_eq!(info.phase(), Phase::Failed);
        assert!(!info.active);
    }

    #[test]
    fn process_exit_drains_the_final_failure() -> Result<(), Box<dyn std::error::Error>> {
        let mut command = Command::new("node.exe");
        command.args([
            "-e",
            r#"process.stdin.once('data', () => {
            process.stdin.destroy();
            console.log('DC_PREPARING');
            console.error('DC_PREPARE_TIMEOUT');
            process.exitCode = 1;
        })"#,
        ]);
        let mut session = Session::default();
        session.info.lock().map_err(|e| e.to_string())?.active = true;
        let mut run = start_job(command, session.info.clone())?;
        run.child.wait()?;
        session.run = Some(run);
        session.refresh()?;
        let snapshot =
            serde_json::to_value(session.info.lock().map_err(|e| e.to_string())?.clone())?;
        assert_eq!(snapshot["phase"], "failed");
        assert_eq!(snapshot["active"], false);
        assert_eq!(snapshot["logs"][0], "正在安装代理依赖");
        assert_eq!(snapshot["logs"][1], "下载代理依赖超时。检查网络后重试。");
        Ok(())
    }

    #[test]
    fn closing_job_stops_the_launcher_and_its_descendant() -> Result<(), Box<dyn std::error::Error>>
    {
        // Offline fixture: exercise job containment without connecting a real account.
        let mut child = Command::new("node.exe").args(["-e",
            "process.stdin.once('data',()=>{let c=require('node:child_process').spawn(process.execPath,['-e','setInterval(()=>{},5000)'],{windowsHide:true,stdio:'ignore'}); console.log(c.pid)})"
        ]).creation_flags(0x08000000).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
        let job = make_job(&child)?;
        child.stdin.take().ok_or("missing stdin")?.write_all(b"1")?;
        let mut pid = String::new();
        BufReader::new(child.stdout.take().ok_or("missing stdout")?).read_line(&mut pid)?;
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid.trim().parse()?) };
        if handle.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
        assert_eq!(
            unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) },
            258
        );
        drop(job);
        assert_eq!(
            unsafe { WaitForSingleObject(handle.as_raw_handle(), 5000) },
            0
        );
        child.wait()?;
        Ok(())
    }
}
