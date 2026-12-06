//! 快捷键录制状态回归；不在测试进程里注册真实全局热键。

use std::future::ready;

use iced_runtime::task::into_stream;
use tokenscope_core::config::Config;
use tokenscope_core::store::Store;
use tokenscope_runtime::lock_rw;

use super::{test_app, test_db_path};
use crate::handlers::hotkey_admin::save_with;
use crate::hotkey::{BindingChange, BindingError};
use crate::Msg;

#[test]
fn hotkey_recording_toggles_and_ends_when_leaving_settings_or_focus() {
    let mut app = test_app("hotkey-record");
    assert!(!app.run.hotkey_recording);
    let _ = app.update(Msg::HotkeyRecordToggle);
    assert!(app.run.hotkey_recording);
    let _ = app.update(Msg::HotkeyRecordCancel);
    assert!(!app.run.hotkey_recording);

    let _ = app.update(Msg::HotkeyRecordToggle);
    app.win.manage_open = true;
    let _ = app.update(Msg::CloseManage);
    assert!(!app.run.hotkey_recording, "离开设置页必须结束录制");

    let _ = app.update(Msg::HotkeyRecordToggle);
    let _ = app.update(Msg::WindowEvent(iced::window::Event::Unfocused));
    assert!(!app.run.hotkey_recording, "窗口失焦必须结束录制");
}

#[test]
fn unbindable_recorded_chord_reports_failure_and_keeps_saved_hotkey() {
    let mut app = test_app("hotkey-record-invalid");
    let before = app.cfg.hotkey.clone();
    let _ = app.update(Msg::HotkeyRecordToggle);
    let task = app.update(Msg::HotkeyRecorded("Ctrl+NotAKey".into()));
    assert!(!app.run.hotkey_recording);
    assert!(into_stream(task).is_none(), "格式无效时不尝试系统注册");
    assert!(app.toast.current.as_ref().is_some_and(|t| t.is_error));
    assert_eq!(app.cfg.hotkey, before);
}

#[tokio::test]
async fn hotkey_write_failure_reports_actual_binding_and_restores_when_possible() {
    const OLD: &str = "Alt+KeyG";
    for (case, requested, refuse_restore) in [
        ("hk-change-failure", "Ctrl+KeyK", false),
        ("hk-clear-failure", "", false),
        ("hk-restore-failure", "Ctrl+KeyK", true),
    ] {
        let mut app = test_app(case);
        app.runtime
            .save_config_off_main(|c| c.hotkey = OLD.into())
            .await
            .expect("seed config");
        app.cfg.hotkey = OLD.into();
        app.run.hotkey = Some(OLD.into());
        *lock_rw(&app.runtime.store) =
            Store::open_readonly(&test_db_path(case)).expect("read-only writer");
        assert!(into_stream(app.update(Msg::SetHotkey(requested.into()))).is_some());
        assert!(into_stream(app.update(Msg::ClearHotkey)).is_none());
        assert!(app.toast.current.is_none(), "写盘前不能报成功");
        let mut registered = OLD.to_owned();
        let mut changes = Vec::new();
        let result = save_with(&app.runtime, requested.into(), |next| {
            changes.push(next.clone());
            if refuse_restore && next == OLD {
                return ready(Err(BindingError {
                    active: Some(registered.clone()),
                    message: "fixture binding occupied".into(),
                }));
            }
            let previous = std::mem::replace(&mut registered, next);
            ready(Ok(BindingChange {
                previous,
                active: registered.clone(),
            }))
        })
        .await;
        let _ = app.update(Msg::HotkeySaved(result));
        assert_eq!(changes, [requested, OLD]);
        assert_eq!(registered, if refuse_restore { requested } else { OLD });
        assert_eq!(app.run.hotkey.as_deref(), Some(registered.as_str()));
        assert_eq!(app.cfg.hotkey, OLD);
        assert_eq!(
            Config::try_load(&lock_rw(&app.runtime.read_store))
                .unwrap()
                .hotkey,
            OLD
        );
        assert!(!app.run.hotkey_pending);
        let toast = app.toast.current.as_ref().expect("write failure feedback");
        assert!(toast.is_error && toast.message.contains("保存快捷键失败"));
        assert_eq!(toast.message.contains("恢复原快捷键失败"), refuse_restore);
    }
}

#[tokio::test]
async fn hotkey_commit_accepts_retry_after_startup_failure_and_skips_equivalent_binding() {
    let mut app = test_app("hk-commit");
    app.run.hotkey_pending = true;
    app.cfg.hotkey = "Ctrl+KeyK".into();
    let failed = Msg::StartupHotkeyResult(Err(BindingError {
        active: Some(String::new()),
        message: "fixture startup registration failed".into(),
    }));
    assert!(into_stream(app.update(Msg::ClearHotkey)).is_none());
    let _ = app.update(failed);
    assert!(into_stream(app.update(Msg::SetHotkey("Ctrl+KeyK".into()))).is_some());
    let result = save_with(&app.runtime, "Ctrl+KeyK".into(), |active| {
        ready(Ok(BindingChange {
            previous: String::new(),
            active,
        }))
    })
    .await;
    assert!(result.error.is_none());
    let _ = app.update(Msg::HotkeySaved(result));
    assert_eq!(
        Config::try_load(&lock_rw(&app.runtime.read_store))
            .unwrap()
            .hotkey,
        "Ctrl+KeyK"
    );
    assert_eq!(app.run.hotkey.as_deref(), Some("Ctrl+KeyK"));
    assert!(into_stream(app.update(Msg::SetHotkey("Control+K".into()))).is_none());
}
