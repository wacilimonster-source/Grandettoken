//! 更新/退出回执；不执行安装程序，也不把退出动作交给窗口。

use iced_runtime::task::into_stream;
use tokenscope_runtime::RuntimeEvent;

use super::test_app;
use crate::overlay_state::UpdatePhase;
use crate::Msg;

#[test]
fn maintenance_quit_failure_never_dispatches_exit() {
    let mut app = test_app("quit-drain-timeout");
    let task = app.update(Msg::QuitReady(Err("等待客户端写入超时".into())));
    assert!(into_stream(task).is_none());
    let toast = app
        .toast
        .current
        .as_ref()
        .expect("quit refusal must be visible");
    assert!(toast.is_error && toast.message.contains("写入超时"));
}

#[test]
fn maintenance_quit_reserves_before_dispatch_and_rejects_a_second_request() {
    let mut app = test_app("quit-reserve");
    let quit = into_stream(app.update(Msg::Quit)).expect("first shutdown task");
    assert!(app.runtime.begin_maintenance().is_err());
    assert!(into_stream(app.update(Msg::Quit)).is_none());
    drop(quit);
    assert!(app.runtime.begin_maintenance().is_ok());
}

#[test]
fn maintenance_download_progress_does_not_override_failure_or_signal_install() {
    let mut app = test_app("late-download-progress");
    let progress = Msg::Runtime(RuntimeEvent::UpdateProgress {
        received: 1024,
        total: Some(1024),
    });
    app.update_phase = UpdatePhase::Downloading;
    let _ = app.update(progress.clone());
    assert_eq!(app.update_phase, UpdatePhase::Downloading);
    assert_eq!(app.update_progress, Some((1024, Some(1024))));
    let failed = app.update(Msg::UpdateInstalled(Err("fixture launch rejected".into())));
    assert!(into_stream(failed).is_none());
    let _ = app.update(progress);
    assert_eq!(app.update_phase, UpdatePhase::Failed);
    assert!(app.update_progress.is_none());
    assert!(app.toast.current.as_ref().is_some_and(|t| t.is_error));
}
