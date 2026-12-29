//! 后台精确唤醒轮询、首页统一视图构建与快照归档清理。

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use tokenscope_core::config::Config;
use tokenscope_core::fetch::{local_tz_offset, now_ts, ChannelView};
use tokenscope_core::view::{self, HomeView};

use crate::checkin::checkin_inputs_of;
use crate::{lock_rw, AppRuntime};

/// 将当前取数结果算成首页统一视图（与 `src-tauri::home_view_of` 同口径）。
pub fn home_view_of(cfg: &Config, views: &[ChannelView], now: i64, app_version: &str) -> HomeView {
    let checks = checkin_inputs_of(cfg, now, app_version);
    view::build_home(views, &checks, &view::ViewInput::from_cfg(cfg, now))
}

impl AppRuntime {
    /// 挂载取数进度回调：仅冷启动首屏渐进推送，避免首屏干等整轮 `join_all`；
    /// 稳态后台轮询由整轮结束时一次推送，避免单轮刷新触发十余次界面重建与软渲染。
    pub fn attach_progress_sink(self: &Arc<Self>, app_version: String) {
        let weak = Arc::downgrade(self);
        self.fetcher.set_progress_sink(Arc::new(move |views| {
            if let Some(rt) = weak.upgrade() {
                if rt.last_refresh.load(Ordering::Relaxed) == 0 {
                    rt.push_views(&views, &app_version);
                }
            }
        }));
    }

    pub fn cached_channels(&self, app_version: &str) -> Option<(Vec<ChannelView>, HomeView)> {
        let views = self.fetcher.last_views()?;
        let cfg = lock_rw(&self.config).clone();
        let home = home_view_of(&cfg, &views, now_ts(), app_version);
        Some((views, home))
    }

    pub async fn get_channels(&self, force: bool) -> Vec<ChannelView> {
        if force {
            self.fetcher.request_refresh();
        }
        self.fetcher
            .fetch_shared_using(&self.store, &self.read_store)
            .await
    }

    pub async fn home_view(&self, app_version: &str) -> HomeView {
        let views = match self.fetcher.last_views() {
            Some(v) => v,
            None => self.get_channels(false).await,
        };
        let cfg = lock_rw(&self.config).clone();
        home_view_of(&cfg, &views, now_ts(), app_version)
    }

    /// 推送一轮最新视图到 `UiSnapshot`（`watch` 通道）并通知观察者。
    pub fn push_views(&self, views: &[ChannelView], app_version: &str) {
        let cfg = lock_rw(&self.config).clone();
        let now = now_ts();
        let home = home_view_of(&cfg, views, now, app_version);
        if cfg.notify_on_crit {
            for row in &home.rows {
                if row.tone == tokenscope_core::view::Tone::Bad
                    && self.crit_notify_gate(&row.id, now)
                {
                    let name = views
                        .iter()
                        .find(|v| v.id == row.id)
                        .map(|v| v.name.clone())
                        .unwrap_or_else(|| row.id.clone());
                    let body = row
                        .secondary
                        .clone()
                        .unwrap_or_else(|| "额度已低于警戒线或已限流".into());
                    self.emit(crate::RuntimeEvent::CritAlert {
                        id: row.id.clone(),
                        name,
                        body,
                    });
                }
            }
        }
        let views_arc: Arc<[ChannelView]> = Arc::from(views.to_vec());
        let home_arc = Arc::new(home);
        self.modify_snapshot(|snap| {
            snap.channels = views_arc;
            snap.home = Some(home_arc);
        });
    }

    /// 不重新发网，直接用当前渠道快照与最新配置（如签到状态变更后）重算并推送 `HomeView`。
    pub fn refresh_home_snapshot(&self, app_version: &str) {
        let views: Vec<ChannelView> = self
            .fetcher
            .last_views()
            .unwrap_or_else(|| self.subscribe_snapshot().borrow().channels.to_vec());
        self.push_views(&views, app_version);
    }

    /// 仅变更纯本地展示配置（如渠道排序、Antigravity 账号备注）时落盘并就地重算视图，
    /// 不清空 `Fetcher` 缓存、不触发任何网络请求。
    pub async fn set_config_local(
        &self,
        incoming: Config,
        app_version: &str,
    ) -> Result<Config, String> {
        let saved = self
            .save_config_off_main(|cur| {
                let mut merged = crate::config::merge_backend_fields(cur, incoming);
                merged.hotkey.clone_from(&cur.hotkey);
                *cur = merged;
            })
            .await?;
        let store = Arc::clone(&self.store);
        let fetcher = Arc::clone(&self.fetcher);
        let cfg_clone = saved.clone();
        let refreshed = tokio::task::spawn_blocking(move || {
            let guard = lock_rw(&store);
            fetcher.refresh_antigravity_views(&guard, &cfg_clone)
        })
        .await
        .ok()
        .flatten();
        let mut views = refreshed
            .or_else(|| self.fetcher.last_views())
            .unwrap_or_else(|| self.subscribe_snapshot().borrow().channels.to_vec());
        // 无缓存（如冷启动或单测）时同步把最新的 Antigravity 账号备注直接投影到内存快照。
        let mut ag_idx = 0usize;
        for v in &mut views {
            if v.id.starts_with("antigravity:") {
                let alias = saved
                    .antigravity_account_names
                    .get(&v.id)
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty());
                v.name = format!(
                    "Antigravity · {}",
                    alias
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("账号 {}", ag_idx + 1))
                );
                ag_idx += 1;
            }
        }
        self.push_views(&views, app_version);
        Ok(saved)
    }

    pub async fn refresh_now(&self, app_version: &str) -> Vec<ChannelView> {
        let views = self.get_channels(true).await;
        self.last_refresh.store(now_ts(), Ordering::Relaxed);
        self.push_views(&views, app_version);
        self.settle_arrivals().await;
        views
    }

    /// 窗口唤回时按 `max_age_sec` 决定是否补一轮刷新。
    pub fn refresh_if_stale(self: &Arc<Self>, max_age_sec: i64, app_version: String) {
        let last = self.last_refresh.load(Ordering::Relaxed);
        if last != 0 && (0..max_age_sec).contains(&now_ts().saturating_sub(last)) {
            return;
        }
        let rt = Arc::clone(self);
        tokio::spawn(async move {
            let views = rt.get_channels(false).await;
            rt.last_refresh.store(now_ts(), Ordering::Relaxed);
            rt.push_views(&views, &app_version);
        });
    }

    pub async fn prune_snapshots(&self) {
        let store = self.store.clone();
        if let Err(e) = tokio::task::spawn_blocking(move || {
            let s = lock_rw(&store);
            if let Err(e) = s.prune(now_ts() - 90 * 86_400, local_tz_offset()) {
                tokenscope_core::diaglog::write_keyed("store", "prune", &e);
            }
            if let Err(e) = s.wal_checkpoint() {
                tokenscope_core::diaglog::write_keyed("store", "checkpoint", &e);
            }
        })
        .await
        {
            tokenscope_core::diaglog::write_keyed("store", "prune-task", &e.to_string());
        }
    }

    pub fn wal_checkpoint_blocking(&self) {
        let s = lock_rw(&self.store);
        if let Err(e) = s.wal_checkpoint() {
            tokenscope_core::diaglog::write_keyed("store", "shutdown", &e);
        }
    }

    /// 启动精确唤醒后台轮询循环：`is_visible` 回调由宿主窗口层注入。
    pub fn spawn_poll_loop(
        self: &Arc<Self>,
        app_version: String,
        is_visible: impl Fn() -> bool + Send + Sync + 'static,
    ) {
        let rt = Arc::clone(self);
        tokio::spawn(async move {
            let mut failures = 0u32;
            // 不在启动瞬间跑 prune_snapshots，避免与首屏 refresh_now 抢占 store 锁；
            // 首轮取数完成后在下一个周期再执行日常归档清理。
            let mut last_prune = 0i64;
            let mut maintenance = rt.maintenance.subscribe();
            loop {
                if rt.maintenance.maintenance() {
                    tokio::time::sleep(Duration::from_secs(10)).await;
                    continue;
                }
                let (active_sec, idle_sec, backoff_sec) = {
                    let c = lock_rw(&rt.config);
                    (
                        c.active_interval_sec,
                        c.idle_interval_sec,
                        c.backoff_interval_sec,
                    )
                };
                let base = if is_visible() { active_sec } else { idle_sec };
                let wait = if failures >= 3 { backoff_sec } else { base };
                let jitter = (now_ts() % 5) as u64;
                let deadline = tokio::time::Instant::now() + Duration::from_secs(wait + jitter);

                loop {
                    if tokio::time::Instant::now() >= deadline || rt.maintenance.maintenance() {
                        break;
                    }
                    let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
                    let until_retry = rt
                        .fetcher
                        .next_retry_at()
                        .map(|at| Duration::from_secs((at - now_ts()).max(1) as u64));
                    let sleep_for = match until_retry {
                        Some(d) if d < remaining => d,
                        _ => remaining,
                    };
                    if sleep_for.is_zero() {
                        break;
                    }
                    tokio::select! {
                        _ = tokio::time::sleep(sleep_for) => {}
                        _ = maintenance.wait_for(|phase| phase.maintenance()) => {}
                    }
                    if rt.maintenance.maintenance() {
                        break;
                    }
                    if let Some(views) = rt
                        .fetcher
                        .fetch_retries_using(&rt.store, &rt.read_store)
                        .await
                    {
                        rt.push_views(&views, &app_version);
                    }
                }
                if rt.maintenance.maintenance() {
                    continue;
                }
                if now_ts() - last_prune >= 86_400 {
                    last_prune = now_ts();
                    rt.prune_snapshots().await;
                }
                let views = rt.get_channels(false).await;
                if views.iter().any(|v| v.valid) {
                    failures = 0;
                } else if views.iter().any(|v| v.has_key) {
                    failures += 1;
                }
                rt.last_refresh.store(now_ts(), Ordering::Relaxed);
                rt.push_views(&views, &app_version);
                rt.settle_arrivals().await;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn set_config_local_updates_order_and_ag_alias_without_network() {
        let dir = std::env::temp_dir().join(format!(
            "gt-runtime-local-cfg-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let rt = AppRuntime::open(&dir.join("tokenscope.db")).expect("open runtime");

        let ag_id = "antigravity:0123456789abcdef01234567".to_string();
        let initial_views = vec![
            ChannelView {
                id: "codex".into(),
                name: "Codex".into(),
                has_key: true,
                valid: true,
                ..Default::default()
            },
            ChannelView {
                id: ag_id.clone(),
                name: "Antigravity · 账号 1".into(),
                has_key: true,
                valid: true,
                ..Default::default()
            },
        ];
        rt.push_views(&initial_views, "0.4.17");

        let mut next = rt.get_config();
        next.channel_order = vec![ag_id.clone(), "codex".into()];
        next.antigravity_account_names
            .insert(ag_id.clone(), "工作号".into());
        let saved = rt
            .set_config_local(next, "0.4.17")
            .await
            .expect("local config save");
        assert_eq!(saved.channel_order, vec![ag_id.clone(), "codex".into()]);

        let snap = rt.subscribe_snapshot().borrow().clone();
        let ag = snap
            .channels
            .iter()
            .find(|c| c.id == ag_id)
            .expect("ag channel in snapshot");
        assert_eq!(ag.name, "Antigravity · 工作号");
        let home = snap.home.as_ref().expect("recomputed home view");
        let ids: Vec<&str> = home.rows.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, vec![ag_id.as_str(), "codex"]);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
