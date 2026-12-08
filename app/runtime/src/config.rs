//! 配置合并落盘、凭据写删与自定义渠道增删改（无 Tauri 依赖）。

use tokenscope_core::config::Config;
use tokenscope_core::custom::{fetch_custom, CustomChannel};
use tokenscope_core::fetch::{now_ts, ProbeReport};
use std::sync::Arc;

use tokenscope_core::secrets;

use crate::{lock_rw, AppRuntime};
/// 分配下一个自定义渠道 id（最小空号）。
pub fn next_custom_id(cfg: &Config) -> String {
    let mut n = 1u32;
    loop {
        let id = format!("custom-{n}");
        if !cfg.custom_channels.iter().any(|c| c.id == id) {
            return id;
        }
        n += 1;
    }
}

/// 将前端/UI 提交的配置与后端单方面推进的字段合并，防止覆盖进度。
pub fn merge_backend_fields(cur: &Config, mut incoming: Config) -> Config {
    if incoming.skipped_version.is_none() {
        incoming.skipped_version = cur.skipped_version.clone();
    }
    if incoming.last_check_at.is_none() {
        incoming.last_check_at = cur.last_check_at;
    }
    incoming.diag_verbose = cur.diag_verbose;
    if incoming.win_x.is_none() {
        incoming.win_x = cur.win_x;
    }
    if incoming.win_y.is_none() {
        incoming.win_y = cur.win_y;
    }

    let now = now_ts();
    let mut ck = cur.checkin.clone();
    for (id, inc) in &incoming.checkin {
        match ck.get_mut(id) {
            Some(c) => {
                if inc.enabled && !c.enabled {
                    c.enabled_since = Some(now);
                } else if !inc.enabled && c.enabled {
                    c.enabled_since = None;
                }
                c.enabled = inc.enabled;
                c.auto = inc.auto;
            }
            None => {
                let mut fresh = inc.clone();
                fresh.enabled_since = fresh.enabled.then_some(now);
                ck.insert(id.clone(), fresh);
            }
        }
    }
    incoming.checkin = ck;

    // 自定义渠道只能由 custom_add / custom_remove 改：UI 提交的是开机快照，
    // 整份覆盖会把刚加的渠道删掉、把刚删的复活（密钥成孤儿）。
    incoming.custom_channels = cur.custom_channels.clone();

    // 同步进度由后台推进，普通设置保存（主题/窗口/签到等）不得用 UI 的旧快照覆盖它。
    // UI 可改的同步字段只有平台标签与自定义 Client ID，这两项尊重 incoming。
    incoming.sync_enabled = cur.sync_enabled;
    incoming.sync_remote_links = cur.sync_remote_links;
    incoming.sync_relay_kind = cur.sync_relay_kind.clone();
    incoming.sync_relay_id = cur.sync_relay_id.clone();
    incoming.sync_source = cur.sync_source.clone();
    incoming.sync_key_epoch = cur.sync_key_epoch;
    incoming.sync_publish_interval_sec = cur.sync_publish_interval_sec;
    incoming.sync_channels = cur.sync_channels.clone();
    incoming.sync_last_upload_at = cur.sync_last_upload_at;
    incoming.sync_last_error = cur.sync_last_error.clone();
    incoming.sync_last_error_at = cur.sync_last_error_at;
    incoming.sync_next_allowed_at = cur.sync_next_allowed_at;
    incoming.sync_github_login = cur.sync_github_login.clone();
    incoming.sync_github_user_id = cur.sync_github_user_id;

    incoming.sanitize();
    incoming
}

impl AppRuntime {
    pub fn get_config(&self) -> Config {
        lock_rw(&self.config).clone()
    }

    pub async fn set_config(&self, incoming: Config) -> Result<Config, String> {
        let mut sync_profile_changed = false;
        let saved = self.save_config_off_main(|cur| {
            let mut merged = merge_backend_fields(cur, incoming);
            // 普通设置快照不参与热键注册和保存；必须在写锁内保留已提交值。
            merged.hotkey.clone_from(&cur.hotkey);
            sync_profile_changed = merged.sync_platform_labels != cur.sync_platform_labels
                || merged.sync_oauth_client_id != cur.sync_oauth_client_id;
            *cur = merged;
        }).await?;
        if sync_profile_changed {
            if let Err(e) = self.persist_sync_profile().await {
                self.emit(crate::RuntimeEvent::Toast {
                    message: format!("同步设置已写入配置，但独立同步档案保存失败：{e}"),
                    is_error: true,
                });
            }
        }
        self.fetcher.invalidate();
        Ok(saved)
    }

    /// 在 `cfg_write` 锁内从最新主配置重建并写回独立同步档案，避免旧快照覆盖新同步组。
    async fn persist_sync_profile(&self) -> Result<(), String> {
        let _ser = self.cfg_write.lock().await;
        let latest = lock_rw(&self.config).clone();
        self.write_sync_profile_locked(&latest).await
    }

    /// 保存渠道密钥：**先写新值再清引用**，写失败时旧引用仍有效（N03）。
    pub async fn set_key(&self, id: String, key: String) -> Result<(), String> {
        self.refuse_while_updating("保存密钥")?;
        let cid = id.clone();
        let store = Arc::clone(&self.store);
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            secrets::set(&cid, &key)?;
            secrets::link_clear(&cid)?;
            let _ = lock_rw(&store).vault_ref_clear(&cid);
            Ok(())
        })
        .await
        .map_err(|e| format!("保存密钥任务失败: {e}"))??;
        self.fetcher.invalidate();
        Ok(())
    }

    /// 删除渠道密钥：连同引用、网页会话与账号级缓存一起清掉。
    pub async fn delete_key(&self, id: String) -> Result<(), String> {
        self.refuse_while_updating("删除密钥")?;
        let cid = id.clone();
        let fetcher = Arc::clone(&self.fetcher);
        let store = Arc::clone(&self.store);
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            secrets::delete(&cid)?;
            secrets::link_clear(&cid)?;
            let setting = format!("web_session_v1:{cid}");
            let guard = crate::lock_rw(&store);
            let _ = guard.vault_ref_clear(&cid);
            guard.delete_setting(&setting).map_err(|e| format!("清除网页会话失败：{e}"))?;
            crate::web::clear_web_profile_dir(&cid);
            fetcher.forget_channel(&guard, &cid)
        })
        .await
        .map_err(|e| format!("删除密钥任务失败: {e}"))??;
        self.fetcher.invalidate();
        Ok(())
    }

    /// 让渠道引用密钥箱条目（只写指针，不复制密钥值），并即时同步 SQLite 反向引用索引（R2-P2-18）。
    pub async fn set_key_ref(&self, id: String, vault_id: String) -> Result<(), String> {
        self.refuse_while_updating("设置密钥引用")?;
        let store = Arc::clone(&self.store);
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            secrets::link_set(&id, &vault_id)?;
            lock_rw(&store).vault_ref_set(&id, &vault_id)?;
            Ok(())
        })
        .await
        .map_err(|e| format!("设置引用任务失败: {e}"))??;
        self.fetcher.invalidate();
        Ok(())
    }

    pub async fn clear_key_ref(&self, id: String) -> Result<(), String> {
        self.refuse_while_updating("清除密钥引用")?;
        let store = Arc::clone(&self.store);
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            secrets::link_clear(&id)?;
            let _ = lock_rw(&store).vault_ref_clear(&id);
            Ok(())
        })
        .await
        .map_err(|e| format!("清除引用任务失败: {e}"))??;
        self.fetcher.invalidate();
        Ok(())
    }

    /// 明文密钥（界面点「显示」才取，8 秒后隐藏）。
    pub async fn reveal_channel_key(&self, id: String) -> Result<String, String> {
        tokio::task::spawn_blocking(move || {
            secrets::channel_key(&id)?.ok_or_else(|| "这个渠道还没有保存密钥".to_string())
        })
        .await
        .map_err(|e| format!("读取密钥任务失败: {e}"))?
    }

    /// 渠道密钥尾号（只回显后四位，读失败要能区分「未配置」与「凭据库坏了」）。
    pub async fn key_hints(&self, ids: Vec<String>) -> Vec<(String, Result<Option<String>, String>)> {
        tokio::task::spawn_blocking(move || {
            ids.into_iter()
                .map(|id| {
                    let hint = secrets::resolve(&id).map(|r| r.key().map(secrets::mask_of));
                    (id, hint)
                })
                .collect()
        })
        .await
        .unwrap_or_default()
    }

    /// 密钥箱引用映射：逐渠道读指针（keyring 没有枚举接口）。
    pub async fn key_links(&self, ids: Vec<String>) -> Vec<(String, String)> {
        tokio::task::spawn_blocking(move || {
            ids.into_iter()
                .filter_map(|id| secrets::link_get(&id).ok().flatten().map(|v| (id, v)))
                .collect()
        })
        .await
        .unwrap_or_default()
    }

    pub async fn custom_test(&self, ch: CustomChannel, key: String) -> Result<ProbeReport, String> {
        ch.validate()?;
        if key.trim().is_empty() {
            return Err("先填密钥再测试".into());
        }
        let http = self.fetcher.http.clone();
        let started = std::time::Instant::now();
        let r = fetch_custom(&http, &ch, &key).await;
        Ok(ProbeReport {
            id: ch.id.clone(),
            name: ch.name.clone(),
            ok: r.valid,
            auth_label: if ch.probe_only {
                "探活模式".into()
            } else {
                format!("字段 {}(scale {})", ch.path, ch.normalized_scale())
            },
            url_used: r.url_used,
            elapsed_ms: started.elapsed().as_millis() as u64,
            remaining: r.remaining,
            used: None,
            total: None,
            unit: ch.normalized_unit(),
            error: r.error,
            snapshot_last_at: None,
            snapshot_count_7d: 0,
            accounts: 1,
        })
    }

    pub async fn custom_add(&self, ch: CustomChannel, key: String) -> Result<String, String> {
        self.refuse_while_updating("添加自定义渠道")?;
        ch.validate()?;
        if key.trim().is_empty() {
            return Err("密钥不能为空".into());
        }
        self.refuse_if_config_broken()?;
        let _catalog = self.fetcher.lock_catalog_change().await;
        let mut saved = ch.clone();
        saved.unit = ch.normalized_unit();
        let mut assigned = String::new();
        // 单调递增编号，不复用历史已删 id，避免同 key 改定义后旧账被当本账（R2-P2-10）。
        let next_seq = {
            let s = lock_rw(&self.store);
            let stored = s
                .get_setting("custom_channel_seq_v1")
                .ok()
                .flatten()
                .and_then(|v| v.trim().parse::<u32>().ok())
                .unwrap_or(0);
            let max_cur = lock_rw(&self.config)
                .custom_channels
                .iter()
                .filter_map(|c| c.id.strip_prefix("custom-")?.parse::<u32>().ok())
                .max()
                .unwrap_or(0);
            let seq = stored.max(max_cur).saturating_add(1);
            s.set_setting("custom_channel_seq_v1", &seq.to_string())?;
            seq
        };
        self.save_config_off_main(|c| {
            let id = format!("custom-{next_seq}");
            saved.id = id.clone();
            c.custom_channels.push(saved);
            assigned = id;
        })
        .await?;

        let cid = assigned.clone();
        let fetcher = Arc::clone(&self.fetcher);
        let store = Arc::clone(&self.store);
        let write_res = tokio::task::spawn_blocking(move || -> Result<(), String> {
            // 最小空号可能曾属于另一条定义；历史保留，当前余额与引用不能沿用。
            {
                let store = lock_rw(&store);
                store.vault_ref_clear(&cid)?;
                fetcher.forget_channel(&store, &cid)?;
            }
            secrets::link_clear(&cid)?;
            secrets::set(&cid, &key)
        })
        .await
        .unwrap_or_else(|e| Err(format!("写密钥任务失败: {e}")));

        if let Err(e) = write_res {
            let rollback_id = assigned.clone();
            return match self
                .save_config_off_main(|c| c.custom_channels.retain(|x| x.id != rollback_id))
                .await
            {
                Ok(_) => Err(e),
                Err(rollback) => Err(format!("{e}；撤回未完成的渠道定义失败：{rollback}")),
            };
        }
        Ok(assigned)
    }

    /// 定义删除后，清理失败作为部分成功提示，不谎报定义还在。
    pub async fn custom_remove(&self, id: String) -> Result<Option<String>, String> {
        self.refuse_while_updating("删除自定义渠道")?;
        let _catalog = self.fetcher.lock_catalog_change().await;
        if !lock_rw(&self.config).custom_channels.iter().any(|ch| ch.id == id) {
            return Err("只可删除已存在的自定义渠道".into());
        }
        let cid = id.clone();
        self.save_config_off_main(|c| {
            c.custom_channels.retain(|x| x.id != cid);
            c.hidden_channels.retain(|x| x != &cid);
            c.pill_channels.retain(|x| x != &cid);
            c.channel_order.retain(|x| x != &cid);
        })
        .await?;
        let fetcher = Arc::clone(&self.fetcher);
        let store = Arc::clone(&self.store);
        let warning = tokio::task::spawn_blocking(move || {
            let mut failures = Vec::new();
            for res in [secrets::delete(&id), secrets::link_clear(&id)] {
                if let Err(e) = res {
                    failures.push(e);
                }
            }
            let store = lock_rw(&store);
            for res in [store.vault_ref_clear(&id), fetcher.forget_channel(&store, &id)] {
                if let Err(e) = res {
                    failures.push(e);
                }
            }
            (!failures.is_empty()).then(|| failures.join("；"))
        })
        .await
        .unwrap_or_else(|e| Some(format!("清理任务失败：{e}")));
        self.fetcher.invalidate();
        Ok(warning)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_preserves_backend_progress_fields() {
        let mut cur = Config::default();
        cur.skipped_version = Some("0.9.0".into());
        cur.last_check_at = Some(123456);
        cur.diag_verbose = true;
        cur.win_x = Some(100);
        let mut inc = Config::default();
        inc.theme = "light".into();
        inc.diag_verbose = false;
        let merged = merge_backend_fields(&cur, inc);
        assert_eq!(merged.theme, "light");
        assert_eq!(merged.skipped_version.as_deref(), Some("0.9.0"));
        assert_eq!(merged.last_check_at, Some(123456));
        assert!(merged.diag_verbose);
        assert_eq!(merged.win_x, Some(100));
    }

    #[test]
    fn merge_preserves_runtime_custom_channels() {
        let mut cur = Config::default();
        cur.custom_channels.push(CustomChannel {
            id: "custom-1".into(),
            name: "中转站".into(),
            ..Default::default()
        });
        let mut inc = Config::default();
        inc.custom_channels.push(CustomChannel {
            id: "custom-9".into(),
            ..Default::default()
        });
        let merged = merge_backend_fields(&cur, inc);
        assert_eq!(merged.custom_channels.len(), 1);
        assert_eq!(merged.custom_channels[0].id, "custom-1");
    }

    #[tokio::test]
    async fn startup_migrates_legacy_sync_profile() {
        let dir = std::env::temp_dir().join(format!(
            "gt-runtime-sync-profile-{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("tokenscope.db");
        let _ = std::fs::remove_file(&path);
        {
            let store = tokenscope_core::store::Store::open(&path).expect("open store");
            let mut legacy = Config::default();
            legacy.sync_enabled = true;
            legacy.sync_relay_id = Some("00112233445566778899aabbccddeeff".into());
            legacy.sync_source = Some("s_00112233445566778899aabbccddeeff".into());
            legacy.sync_channels = vec!["codex".into()];
            legacy.save(&store).expect("save legacy config");
        }
        let rt = AppRuntime::open(&path).expect("open runtime");
        let cfg = rt.get_config();
        assert!(cfg.sync_enabled);
        assert_eq!(
            cfg.sync_relay_id.as_deref(),
            Some("00112233445566778899aabbccddeeff")
        );
        assert_eq!(cfg.sync_channels, vec!["codex".to_string()]);
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn stale_settings_save_cannot_replace_the_committed_hotkey() {
        let dir = tempfile::tempdir().expect("isolated config directory");
        let rt = AppRuntime::open(&dir.path().join("tokenscope.db")).expect("open runtime");
        rt.save_config_off_main(|cfg| cfg.hotkey = "Alt+KeyG".into())
            .await.expect("set initial hotkey");
        let mut stale = rt.get_config();
        stale.money_floor = 42.0;
        rt.save_config_off_main(|cfg| cfg.hotkey = "Ctrl+KeyK".into())
            .await.expect("commit new hotkey");
        rt.set_config(stale).await.expect("save unrelated setting");
        let saved = Config::try_load(&lock_rw(&rt.read_store)).expect("read disk config");
        assert_eq!(saved.money_floor, 42.0);
        assert_eq!(saved.hotkey, "Ctrl+KeyK", "普通设置不能还原已经提交的快捷键");
    }

    #[tokio::test]
    async fn set_config_persists_ui_sync_fields_into_profile() {
        let path = std::env::temp_dir().join(format!(
            "gt-runtime-sync-ui-{}.db",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let rt = AppRuntime::open(&path).expect("open runtime");
        let mut next = rt.get_config();
        next.sync_platform_labels
            .insert("workbuddy".into(), "工作伙伴".into());
        next.sync_oauth_client_id = Some("client-123".into());
        rt.set_config(next).await.expect("save config");
        let loaded = {
            let store = lock_rw(&rt.read_store);
            tokenscope_core::sync::profile::load(&store).expect("load profile")
        };
        let mut roundtrip = Config::default();
        loaded.apply_to(&mut roundtrip);
        assert_eq!(
            roundtrip
                .sync_platform_labels
                .get("workbuddy")
                .map(String::as_str),
            Some("工作伙伴")
        );
        assert_eq!(roundtrip.sync_oauth_client_id.as_deref(), Some("client-123"));
        let _ = std::fs::remove_file(&path);
    }
}
