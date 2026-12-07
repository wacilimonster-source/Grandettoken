//! 手机同步的远程访问链接开关、本机变更检测与防抖即时发布。

use std::future::Future;
use std::sync::Arc;

use tokenscope_core::fetch::now_ts;
use tokenscope_core::remote_links;
use tokenscope_core::sync::profile;

use crate::{lock_rw, AppRuntime};

use super::{github_token, SyncCreateResult};

impl AppRuntime {
    pub async fn sync_set_remote_links(&self, on: bool) -> Result<(), String> {
        self.save_sync_fields(move |c| c.sync_remote_links = on).await?;
        if !on {
            *lock_rw(&self.sync_flow.last_remote_fp) = None;
        }
        let cfg = self.get_config();
        // 关闭共享时即使处于暂停自动同步状态，只要组与令牌有效也立即发一次空列表撤销远端链接。
        let should_publish = (cfg.sync_enabled || !on)
            && cfg.sync_relay_id.is_some()
            && cfg.sync_source.is_some()
            && !profile::github_needs_reauth(&cfg)
            && github_token().is_ok();
        if should_publish {
            let _ = self.sync_publish_now().await;
            let _ = self.sync_pull_remote_links(true).await;
        }
        Ok(())
    }

    pub(crate) fn record_remote_links_fingerprint(&self) {
        let cfg = self.get_config();
        let fp = if cfg.sync_remote_links {
            Some(remote_links::links_fingerprint(&remote_links::probe_local(
                now_ts(),
            )))
        } else {
            None
        };
        *lock_rw(&self.sync_flow.last_remote_fp) = fp;
    }

    pub(crate) async fn remote_links_change_tick(
        &self,
        now: i64,
        current_fp: String,
        publish: impl Future<Output = Result<SyncCreateResult, String>>,
    ) {
        let _guard = self.sync_flow.publish.lock().await;
        let cfg = self.get_config();
        if !cfg.sync_enabled
            || !cfg.sync_remote_links
            || cfg.sync_relay_id.is_none()
            || cfg.sync_source.is_none()
            || profile::github_needs_reauth(&cfg)
            || cfg.sync_next_allowed_at.is_some_and(|at| at > now)
        {
            return;
        }
        let changed = {
            let prev = lock_rw(&self.sync_flow.last_remote_fp);
            prev.as_deref() != Some(current_fp.as_str())
        };
        if !changed {
            return;
        }
        if self.publish_and_record_locked(publish).await.is_ok() {
            *lock_rw(&self.sync_flow.last_remote_fp) = Some(current_fp);
        }
    }

    pub(crate) async fn poll_remote_links_change(self: &Arc<Self>) {
        let cfg = self.get_config();
        if !cfg.sync_enabled || !cfg.sync_remote_links {
            return;
        }
        let fp1 = remote_links::links_fingerprint(&remote_links::probe_local(now_ts()));
        let changed = {
            let prev = lock_rw(&self.sync_flow.last_remote_fp);
            prev.as_deref() != Some(fp1.as_str())
        };
        if !changed {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        let now2 = now_ts();
        let fp2 = remote_links::links_fingerprint(&remote_links::probe_local(now2));
        self.remote_links_change_tick(now2, fp2, self.publish_locked())
            .await;
    }
}
