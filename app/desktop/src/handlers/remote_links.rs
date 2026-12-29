//! 多 PC 远程访问覆盖层、设备备注/置顶持久化与 ETag 拉取消息处理。

use std::sync::Arc;

use iced::Task;

use crate::remote_state::{sanitize_alias, REMOTE_ALIASES_KEY, REMOTE_PINNED_KEY};
use crate::{DesktopApp, Msg};

impl DesktopApp {
    pub(super) fn update_remote_links(&mut self, msg: Msg) -> Result<Task<Msg>, Msg> {
        Ok(match msg {
            Msg::OpenRemoteOverlay => {
                self.show_remote = true;
                self.show_promo = false;
                self.show_update_card = false;
                self.run.hotkey_recording = false;
                self.remote.renaming = None;
                self.remote.links = self.runtime.cached_remote_links();
                let now = tokenscope_core::fetch::now_ts();
                let stale = self.remote.links.pulled_at == 0
                    || now.saturating_sub(self.remote.links.pulled_at) >= 60;
                if self.remote.links.synced_group && stale && !self.remote.pulling {
                    return Ok(self.update(Msg::RemoteLinksPull(false)));
                }
                Task::none()
            }
            Msg::CloseRemoteOverlay => {
                self.show_remote = false;
                self.remote.renaming = None;
                Task::none()
            }
            Msg::RemoteLinksPull(force) => {
                if self.remote.pulling {
                    return Ok(Task::none());
                }
                self.remote.pulling = true;
                let rt = Arc::clone(&self.runtime);
                Task::perform(
                    async move { rt.sync_pull_remote_links(force).await },
                    Msg::RemoteLinksPulled,
                )
            }
            Msg::RemoteLinksPulled(res) => {
                self.remote.pulling = false;
                match res {
                    Ok(snap) => self.remote.links = snap,
                    Err(e) => {
                        self.remote.links = self.runtime.cached_remote_links();
                        self.toast(format!("拉取远程链接失败：{e}"), true);
                    }
                }
                Task::none()
            }
            Msg::RemoteLinksFilter(idx) => {
                self.remote.filter = idx;
                Task::none()
            }
            Msg::RemoteLinksToggleSelf => {
                self.remote.show_self = !self.remote.show_self;
                Task::none()
            }
            Msg::RemoteLinkOpen(kind, url) => {
                if tokenscope_core::remote_links::validate_remote_url(kind, &url).is_err() {
                    self.toast("链接未通过安全域名校验，已拦截", true);
                    return Ok(Task::none());
                }
                if let Err(e) = open::that(&url) {
                    self.toast(format!("无法打开浏览器：{e}"), true);
                }
                Task::none()
            }
            Msg::RemoteDeviceToggleCollapse(key) => {
                if !self.remote.collapsed.remove(&key) {
                    self.remote.collapsed.insert(key);
                }
                Task::none()
            }
            Msg::RemoteDeviceTogglePin(key) => {
                let prev = self.remote.pinned.clone();
                if !self.remote.pinned.remove(&key) {
                    self.remote.pinned.insert(key);
                }
                let list: Vec<&String> = self.remote.pinned.iter().collect();
                let raw = serde_json::to_string(&list).unwrap_or_else(|_| "[]".into());
                let rt = Arc::clone(&self.runtime);
                Task::perform(
                    async move { rt.set_ui_setting(REMOTE_PINNED_KEY.into(), raw).await },
                    move |result| Msg::RemoteDevicePinSaved {
                        result,
                        prev: prev.clone(),
                    },
                )
            }
            Msg::RemoteDevicePinSaved { result, prev } => {
                if let Err(e) = result {
                    self.remote.pinned = prev;
                    self.toast(format!("保存置顶状态失败：{e}"), true);
                }
                Task::none()
            }
            Msg::RemoteDeviceStartRename(key, current) => {
                self.remote.collapsed.remove(&key);
                self.remote.renaming = Some((key, current));
                Task::none()
            }
            Msg::RemoteDeviceRenameDraft(value) => {
                if let Some((_, draft)) = &mut self.remote.renaming {
                    *draft = value.chars().take(crate::remote_state::MAX_ALIAS_CHARS).collect();
                }
                Task::none()
            }
            Msg::RemoteDeviceCancelRename => {
                self.remote.renaming = None;
                Task::none()
            }
            Msg::RemoteDeviceSaveRename => {
                let Some((key, draft)) = self.remote.renaming.take() else {
                    return Ok(Task::none());
                };
                let prev = self.remote.aliases.clone();
                let clean = sanitize_alias(&draft);
                if clean.is_empty() {
                    self.remote.aliases.remove(&key);
                } else {
                    self.remote.aliases.insert(key, clean);
                }
                let raw = serde_json::to_string(&self.remote.aliases)
                    .unwrap_or_else(|_| "{}".into());
                let rt = Arc::clone(&self.runtime);
                Task::perform(
                    async move { rt.set_ui_setting(REMOTE_ALIASES_KEY.into(), raw).await },
                    move |result| Msg::RemoteDeviceAliasSaved {
                        result,
                        prev: prev.clone(),
                    },
                )
            }
            Msg::RemoteDeviceAliasSaved { result, prev } => {
                if let Err(e) = result {
                    self.remote.aliases = prev;
                    self.toast(format!("保存设备备注失败：{e}"), true);
                }
                Task::none()
            }
            other => return Err(other),
        })
    }
}
