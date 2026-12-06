//! 日志复制回归：不运行写系统剪贴板的任务。

use iced_runtime::task::into_stream;

use super::test_app;
use crate::Msg;

#[test]
fn diag_log_copy_defers_the_read_and_preview_update() {
    let mut app = test_app("diag-log-copy");
    app.log_tail = "此前预览".into();
    let task = app.update(Msg::CopyDiagLog);
    assert!(into_stream(task).is_some());
    assert!(
        app.log_tail == "此前预览",
        "在后台读取完成以前，不应在界面消息中读盘或替换预览"
    );
    assert!(into_stream(app.update(Msg::CopyDiagLog)).is_none());
    let gen = app.run.log_copy_gen;
    let lines: Vec<_> = (0..600).map(|i| format!("合成日志 {i}")).collect();
    let copy = app.update(Msg::DiagLogCopyLoaded(gen, Ok(lines.clone())));
    assert!(into_stream(copy).is_some());
    assert_eq!(app.log_tail, lines[480..].join("\n"));
    assert!(!app.run.log_copy_busy);
}

#[test]
fn diag_log_copy_does_not_copy_an_empty_log_and_reports_read_failure() {
    let mut app = test_app("diag-log-empty");
    let _ = app.update(Msg::CopyDiagLog);
    let gen = app.run.log_copy_gen;
    assert!(into_stream(app.update(Msg::DiagLogCopyLoaded(gen, Ok(Vec::new())))).is_none());
    let toast = app.toast.current.as_ref().expect("empty log feedback");
    assert!(toast.is_error && toast.message.contains("没有可复制"));
    assert!(!app.run.log_copy_busy);

    let _ = app.update(Msg::CopyDiagLog);
    let gen = app.run.log_copy_gen;
    let reply = Msg::DiagLogCopyLoaded(gen, Err("fixture read failure".into()));
    assert!(into_stream(app.update(reply)).is_none());
    let toast = app
        .toast
        .current
        .as_ref()
        .expect("log read failure feedback");
    assert!(toast.is_error && toast.message.contains("fixture read failure"));
    assert!(into_stream(app.update(Msg::CopyDiagLog)).is_some());
}

#[test]
fn diag_log_copy_rejects_a_snapshot_read_before_clear() {
    let mut app = test_app("diag-log-late-copy");
    let _ = app.update(Msg::CopyDiagLog);
    let stale = app.run.log_copy_gen;
    app.clear_diag_log_preview();
    let _ = app.update(Msg::CopyDiagLog);
    let reply = Msg::DiagLogCopyLoaded(stale, Ok(vec!["清空前的合成日志".into()]));
    assert!(into_stream(app.update(reply)).is_none());
    assert!(app.log_tail.is_empty());
    assert!(app.run.log_copy_busy, "旧读取不能解除新请求的忙碌状态");
}
