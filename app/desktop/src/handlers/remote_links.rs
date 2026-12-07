//! 多 PC 远程访问覆盖层与 ETag 拉取消息处理。

use std::sync::Arc;

use iced::Task;

use crate::{DesktopApp, Msg};

impl DesktopApp {
    pub(super) fn update_remote_links(&mut self, msg: Msg) -> Result<Task<Msg>, Msg> {
        Ok(match msg {
            Msg::OpenRemoteOverlay => {
                self.show_remote = true;
                self.show_promo = false;
                self.detail_id = None;
                self.remote_links = self.runtime.cached_remote_links();
                let now = tokenscope_core::fetch::now_ts();
                let stale = self.remote_links.pulled_at == 0
                    || now.saturating_sub(self.remote_links.pulled_at) >= 60;
                if self.remote_links.synced_group && stale && !self.remote_pulling {
                    return Ok(self.update(Msg::RemoteLinksPull(false)));
                }
                Task::none()
            }
            Msg::CloseRemoteOverlay => {
                self.show_remote = false;
                Task::none()
            }
            Msg::RemoteLinksPull(force) => {
                if self.remote_pulling {
                    return Ok(Task::none());
                }
                self.remote_pulling = true;
                let rt = Arc::clone(&self.runtime);
                Task::perform(
                    async move { rt.sync_pull_remote_links(force).await },
                    Msg::RemoteLinksPulled,
                )
            }
            Msg::RemoteLinksPulled(res) => {
                self.remote_pulling = false;
                match res {
                    Ok(snap) => self.remote_links = snap,
                    Err(e) => {
                        self.remote_links = self.runtime.cached_remote_links();
                        self.toast(format!("拉取远程链接失败：{e}"), true);
                    }
                }
                Task::none()
            }
            Msg::RemoteLinksFilter(idx) => {
                self.remote_filter = idx;
                Task::none()
            }
            Msg::RemoteLinksToggleSelf => {
                self.remote_show_self = !self.remote_show_self;
                Task::none()
            }
            other => return Err(other),
        })
    }
}
