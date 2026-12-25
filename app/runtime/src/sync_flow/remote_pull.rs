//! 多 PC 端远程访问链接拉取：复用同步组 Gist + ETag 条件请求 + E2E 解密合并。

use std::sync::atomic::Ordering;
use std::sync::Arc;

use serde::Serialize;
use tokenscope_core::fetch::now_ts;
use tokenscope_core::sync::{
    self, gist::GistClient, merge::retain_missing_remote_links, model::RemoteLinkSnapshot,
    FetchedSources,
};

use super::{github_token, master_of};
use crate::{lock_rw, AppRuntime, RuntimeEvent};

/// 后台静默拉取间隔（5 分钟；ETag 304 零解密开销）。
const PULL_INTERVAL_SEC: i64 = 300;

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteLinksSnapshot {
    pub links: Vec<RemoteLinkSnapshot>,
    pub local_source: Option<String>,
    pub synced_group: bool,
    pub pulled_at: i64,
    #[serde(skip_serializing)]
    pub etag: Option<String>,
    #[serde(skip_serializing)]
    pub gist_id: Option<String>,
    #[serde(skip_serializing)]
    pub key_epoch: u8,
    pub error: Option<String>,
}

impl AppRuntime {
    /// 清空远程链接缓存并递增代际，避免切换/退出/轮换组后被在途 pull 覆盖（R3-P2-02）。
    pub(crate) fn clear_remote_links_cache(&self) {
        *lock_rw(&self.sync_flow.last_remote_fp) = None;
        {
            let mut cache = lock_rw(&self.sync_flow.remote_links_cache);
            self.sync_flow
                .remote_links_gen
                .fetch_add(1, Ordering::SeqCst);
            *cache = RemoteLinksSnapshot::default();
        }
        self.emit(RuntimeEvent::RemoteLinksUpdated);
    }

    /// 读取内存中缓存的多端远程链接快照（供首页风险带与远程浮层零阻塞渲染）。
    pub fn cached_remote_links(&self) -> RemoteLinksSnapshot {
        let cfg = self.get_config();
        let mut snap = lock_rw(&self.sync_flow.remote_links_cache).clone();
        if snap.gist_id.as_deref() != cfg.sync_relay_id.as_deref()
            || snap.key_epoch != cfg.sync_key_epoch
        {
            snap = RemoteLinksSnapshot::default();
        }
        snap.synced_group = cfg.sync_relay_id.is_some();
        snap.local_source = cfg.sync_source;
        snap
    }

    /// 拉取同组所有 PC 的远程访问链接（`force = true` 跳过 ETag 强制重拉）。
    pub async fn sync_pull_remote_links(&self, force: bool) -> Result<RemoteLinksSnapshot, String> {
        let gen = self.sync_flow.remote_links_gen.load(Ordering::SeqCst);
        let cfg = self.get_config();
        let Some(gist_id) = cfg.sync_relay_id.clone() else {
            let empty = RemoteLinksSnapshot {
                synced_group: false,
                ..Default::default()
            };
            let updated = {
                let mut cache = lock_rw(&self.sync_flow.remote_links_cache);
                if self.sync_flow.remote_links_gen.load(Ordering::SeqCst) == gen {
                    *cache = empty.clone();
                    true
                } else {
                    false
                }
            };
            if updated {
                self.emit(RuntimeEvent::RemoteLinksUpdated);
            }
            return Ok(empty);
        };
        let (master, relay_id, _) = master_of(&cfg)?;
        let raw_prev = lock_rw(&self.sync_flow.remote_links_cache).clone();
        // 仅当 gist_id 与 key_epoch 均匹配时才复用旧链接与 ETag（R3-P2-02）。
        let same_group = raw_prev.gist_id.as_deref() == Some(gist_id.as_str())
            && raw_prev.key_epoch == cfg.sync_key_epoch;
        let prev = if same_group {
            raw_prev
        } else {
            RemoteLinksSnapshot::default()
        };
        let etag = if force { None } else { prev.etag.clone() };
        let token = github_token().ok();
        let client = GistClient::new(token).map_err(|e| format!("{}: {}", e.code, e.message))?;
        let now = now_ts();
        let fetched = match sync::fetch_sources(
            &client,
            &gist_id,
            &master,
            &relay_id,
            cfg.sync_key_epoch,
            etag.as_deref(),
        )
        .await
        {
            Ok(f) => f,
            Err(e) => {
                let msg = format!("{}: {}", e.code, e.message);
                let updated = {
                    let mut cache = lock_rw(&self.sync_flow.remote_links_cache);
                    if self.sync_flow.remote_links_gen.load(Ordering::SeqCst) == gen {
                        let mut err_snap = prev;
                        err_snap.synced_group = true;
                        err_snap.local_source = cfg.sync_source;
                        err_snap.gist_id = Some(gist_id);
                        err_snap.key_epoch = cfg.sync_key_epoch;
                        err_snap.error = Some(msg.clone());
                        *cache = err_snap;
                        true
                    } else {
                        false
                    }
                };
                if updated {
                    self.emit(RuntimeEvent::RemoteLinksUpdated);
                }
                return Err(msg);
            }
        };

        let next = match fetched {
            FetchedSources::NotModified { etag } => RemoteLinksSnapshot {
                links: prev.links,
                local_source: cfg.sync_source,
                synced_group: true,
                pulled_at: now,
                etag: etag.or(prev.etag),
                gist_id: Some(gist_id),
                key_epoch: cfg.sync_key_epoch,
                error: None,
            },
            FetchedSources::Loaded {
                sources,
                failed_sources,
                etag,
                ..
            } => {
                let snaps: Vec<_> = sources.into_iter().map(|s| s.snapshot).collect();
                let ag_updated = {
                    let store = lock_rw(&self.store);
                    match tokenscope_core::antigravity_accounts::merge_remote_snapshots(
                        &store,
                        &cfg,
                        cfg.sync_source.as_deref(),
                        &snaps,
                    ) {
                        Ok(true) => self.fetcher.refresh_antigravity_views(&store, &cfg),
                        Ok(false) => None,
                        Err(e) => {
                            tokenscope_core::diaglog::write_keyed(
                                "antigravity",
                                "sync",
                                &format!("远程同步合并失败 · {e}"),
                            );
                            None
                        }
                    }
                };
                if let Some(views) = ag_updated {
                    self.push_views(&views, env!("CARGO_PKG_VERSION"));
                }
                let merged = sync::merge_snapshots(&snaps, failed_sources.clone())
                    .map_err(|e| format!("{}: {}", e.code, e.message))?;
                let links = retain_missing_remote_links(
                    merged.remote_links,
                    &prev.links,
                    &failed_sources,
                );
                RemoteLinksSnapshot {
                    links,
                    local_source: cfg.sync_source,
                    synced_group: true,
                    pulled_at: now,
                    etag,
                    gist_id: Some(gist_id),
                    key_epoch: cfg.sync_key_epoch,
                    error: None,
                }
            }
        };
        let updated = {
            let mut cache = lock_rw(&self.sync_flow.remote_links_cache);
            if self.sync_flow.remote_links_gen.load(Ordering::SeqCst) == gen {
                *cache = next.clone();
                true
            } else {
                false
            }
        };
        if updated {
            self.emit(RuntimeEvent::RemoteLinksUpdated);
        }
        Ok(next)
    }

    /// 后台同步循环调用：已加入同步组且距上次拉取满 5 分钟时静默 ETag 拉取。
    pub(crate) async fn poll_remote_links_pull(self: &Arc<Self>, last_pull: &mut i64) {
        let cfg = self.get_config();
        if cfg.sync_relay_id.is_none() {
            return;
        }
        let now = now_ts();
        if *last_pull != 0 && now.saturating_sub(*last_pull) < PULL_INTERVAL_SEC {
            return;
        }
        *last_pull = now;
        let _ = self.sync_pull_remote_links(false).await;
    }
}
