//! 手机同步动作：OAuth 轮询、建组/入组、发布、载荷预览、找回（扫描+粘贴旧码）、本地核对与最低 1 渠道防线。

use std::sync::Arc;

use iced::Task;
use tokenscope_core::fetch::ChannelView;

use crate::{DesktopApp, Msg};

pub(crate) fn sync_error_text(raw: &str) -> &str {
    match raw.split_once(": ") {
        Some((code, message)) if code.starts_with("SYNC_") => message,
        _ => raw,
    }
}

pub(crate) fn sync_eligible_channel(c: &ChannelView) -> bool {
    !c.hidden && !c.auto_hidden
}

pub(crate) fn is_sync_channel_selected(id: &str, selected: &[String]) -> bool {
    if selected.is_empty() {
        return true;
    }
    selected.iter().any(|x| {
        x == id || (id.starts_with("antigravity:") && x == "antigravity")
    })
}

impl DesktopApp {
    pub fn load_sync(&self) -> Task<Msg> {
        let rt = Arc::clone(&self.runtime);
        Task::perform(async move { rt.sync_preview().await }, Msg::SyncLoaded)
    }

    /// 同步概要读取 SQLite 与凭据管理器，不能在界面线程上等待。
    pub fn load_sync_brief(&mut self) -> Task<Msg> {
        self.sync.brief_gen += 1;
        let gen = self.sync.brief_gen;
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || rt.sync_brief())
                    .await
                    .map_err(|e| format!("读取同步状态失败：{e}"))
            },
            move |result| Msg::SyncRefreshed(gen, result),
        )
    }

    pub fn sync_oauth_start(&mut self) -> Task<Msg> {
        if self.sync.oauth_busy {
            return Task::none();
        }
        self.sync.oauth_busy = true;
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move { rt.sync_oauth_start().await },
            Msg::SyncOauthStarted,
        )
    }

    pub fn sync_oauth_poll(&mut self) -> Task<Msg> {
        if self.sync.oauth_busy {
            return Task::none();
        }
        self.sync.oauth_busy = true;
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move { rt.sync_oauth_poll().await },
            Msg::SyncOauthPolled,
        )
    }

    pub fn sync_copy_oauth_and_open(&mut self) -> Task<Msg> {
        let Some(oauth) = self.sync.oauth.clone() else {
            return Task::none();
        };
        if let Err(e) = open::that(&oauth.verification_uri) {
            self.toast(format!("打开浏览器失败：{e}"), true);
        }
        self.copy_plain_text(oauth.user_code)
    }

    pub fn sync_create(&mut self) -> Task<Msg> {
        if self.sync.busy {
            return Task::none();
        }
        self.sync.busy = true;
        let allow_existing = self.sync.create_confirm;
        self.sync.create_confirm = false;
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move { rt.sync_create(allow_existing).await },
            Msg::SyncCreated,
        )
    }

    pub fn sync_join(&mut self) -> Task<Msg> {
        if self.sync.busy {
            return Task::none();
        }
        let code = self.sync.join_code.trim().to_string();
        if code.is_empty() {
            self.toast("先粘贴同步码", true);
            return Task::none();
        }
        self.sync.busy = true;
        let rt = Arc::clone(&self.runtime);
        Task::perform(async move { rt.sync_join(code).await }, Msg::SyncJoined)
    }

    pub fn sync_publish(&mut self) -> Task<Msg> {
        if self.sync.busy {
            return Task::none();
        }
        self.sync.busy = true;
        let rt = Arc::clone(&self.runtime);
        Task::perform(async move { rt.sync_publish_now().await }, Msg::SyncPublished)
    }

    pub fn sync_preview_payload(&self) -> Task<Msg> {
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move { rt.sync_preview_payload().await },
            Msg::SyncPayloadLoaded,
        )
    }

    pub fn sync_compare_run(&mut self) {
        let code = self.sync.compare_code.trim().to_string();
        if code.is_empty() {
            self.sync.compare_result = "先粘贴一段 GT1.… 同步码".into();
            return;
        }
        match self.runtime.sync_compare_code(&code) {
            Ok(msg) => self.sync.compare_result = msg,
            Err(e) => self.sync.compare_result = format!("✗ {}", sync_error_text(&e)),
        }
    }

    pub fn sync_forget(&mut self, expected_gist: String) -> Task<Msg> {
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move {
                rt.sync_forget(expected_gist).await?;
                rt.sync_preview().await
            },
            |res| match res {
                Ok(preview) => Msg::SyncLoaded(Ok(preview)),
                Err(e) => Msg::SyncLoaded(Err(e)),
            },
        )
    }

    pub fn sync_rotate(&mut self) -> Task<Msg> {
        if self.sync.busy {
            return Task::none();
        }
        if !self.sync.rotate_confirm {
            self.sync.rotate_confirm = true;
            self.toast("再点一次「确认重新生成同步码」；手机端需重新扫码", true);
            return Task::none();
        }
        self.sync.rotate_confirm = false;
        self.sync.busy = true;
        let rt = Arc::clone(&self.runtime);
        Task::perform(async move { rt.sync_rotate().await }, Msg::SyncRotated)
    }

    pub fn sync_restore_id(&mut self, id: String) -> Task<Msg> {
        if self.sync.busy {
            return Task::none();
        }
        self.sync.busy = true;
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move {
                rt.sync_restore(id.clone()).await?;
                Ok(tokenscope_runtime::sync_group::SyncRestoreResult {
                    gist_id: id,
                    has_local_source: true,
                })
            },
            Msg::SyncRestored,
        )
    }

    pub fn sync_restore_code(&mut self, code: String) -> Task<Msg> {
        if self.sync.busy {
            return Task::none();
        }
        self.sync.busy = true;
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move { rt.sync_restore_by_code(&code).await },
            Msg::SyncRestored,
        )
    }

    pub fn sync_recovery(&mut self) -> Task<Msg> {
        self.sync.recovery_open = true;
        let ids = self.runtime.sync_recovery_ids().unwrap_or_default();
        Task::done(Msg::SyncRecoveryLoaded(ids))
    }

    pub fn sync_toggle_channel(&mut self, id: String) -> Task<Msg> {
        let available: Vec<String> = self
            .snapshot
            .channels
            .iter()
            .filter(|c| sync_eligible_channel(c))
            .map(|c| c.id.clone())
            .collect();
        let mut ids: Vec<String> = if self.cfg.sync_channels.is_empty() {
            available.clone()
        } else {
            let mut expanded = Vec::new();
            for cur in &self.cfg.sync_channels {
                if cur == "antigravity" {
                    for av in available.iter().filter(|a| a.starts_with("antigravity:")) {
                        if !expanded.contains(av) {
                            expanded.push(av.clone());
                        }
                    }
                } else if !expanded.contains(cur) {
                    expanded.push(cur.clone());
                }
            }
            expanded
        };
        if ids.iter().any(|x| x == &id) {
            if ids.len() <= 1 {
                self.toast("至少保留 1 个同步渠道", true);
                return Task::none();
            }
            ids.retain(|x| x != &id);
        } else {
            ids.push(id);
        }
        self.cfg.sync_channels = ids.clone();
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move {
                rt.sync_set_channels(ids).await?;
                rt.sync_preview().await
            },
            |res| match res {
                Ok(p) => Msg::SyncLoaded(Ok(p)),
                Err(e) => Msg::SyncLoaded(Err(e)),
            },
        )
    }
}
