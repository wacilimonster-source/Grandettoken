//! 注册与 SQLite 保存必须同时成功；只在两边一致时更新已保存的快捷键。

use std::future::Future;
use std::sync::Arc;

use iced::Task;
use tokenscope_runtime::AppRuntime;

use crate::hotkey::{self, BindingChange, BindingError};
use crate::{DesktopApp, Msg};

#[derive(Debug, Clone)]
pub struct HotkeySaved {
    pub(crate) saved: Option<String>,
    pub(crate) active: Option<String>,
    pub(crate) error: Option<String>,
}

pub(crate) async fn save_with<F, Fut>(
    rt: &AppRuntime,
    requested: String,
    mut bind: F,
) -> HotkeySaved
where
    F: FnMut(String) -> Fut,
    Fut: Future<Output = Result<BindingChange, BindingError>>,
{
    let persisted = rt.get_config().hotkey;
    let BindingChange { previous, active } = match bind(requested.clone()).await {
        Ok(binding) => binding,
        Err(e) => {
            return HotkeySaved {
                saved: None,
                active: e.active,
                error: Some(e.message),
            }
        }
    };
    if hotkey::same_chord(&persisted, &requested) {
        return HotkeySaved {
            saved: Some(persisted),
            active: Some(active),
            error: None,
        };
    }
    match rt.save_config_off_main(move |c| c.hotkey = requested).await {
        Ok(cfg) => HotkeySaved {
            saved: Some(cfg.hotkey),
            active: Some(active),
            error: None,
        },
        Err(e) => {
            let mut message = format!("保存快捷键失败：{e}");
            let active = if hotkey::same_chord(&previous, &active) {
                Some(active)
            } else {
                match bind(previous).await {
                    Ok(restored) => Some(restored.active),
                    Err(e) => {
                        message.push_str(&format!("；恢复原快捷键失败：{}", e.message));
                        e.active
                    }
                }
            };
            HotkeySaved {
                saved: None,
                active,
                error: Some(message),
            }
        }
    }
}

impl DesktopApp {
    pub(super) fn set_hotkey(&mut self, requested: String) -> Task<Msg> {
        if self.run.hotkey_pending {
            return Task::none();
        }
        let requested = requested.trim().to_owned();
        if !requested.is_empty() {
            if let Err(e) = hotkey::parse(&requested) {
                self.toast(e, true);
                return Task::none();
            }
        }
        if self
            .run
            .hotkey
            .as_deref()
            .is_some_and(|active| hotkey::same_chord(active, &requested))
            && hotkey::same_chord(&self.cfg.hotkey, &requested)
        {
            return Task::none();
        }
        self.run.hotkey_recording = false;
        self.run.hotkey_pending = true;
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move { save_with(&rt, requested, hotkey::set).await },
            Msg::HotkeySaved,
        )
    }

    pub(super) fn hotkey_saved(&mut self, result: HotkeySaved) {
        if !self.run.hotkey_pending {
            return;
        }
        self.run.hotkey_pending = false;
        self.run.hotkey = result.active;
        if let Some(saved) = result.saved {
            self.cfg.hotkey = saved;
        }
        if let Some(e) = result.error {
            self.toast(e, true);
        } else if self.cfg.hotkey.is_empty() {
            self.toast("快捷键已清除", false);
        } else {
            self.toast("快捷键已更新", false);
        }
    }
}
