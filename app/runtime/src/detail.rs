//! 行详情需要按需拉取的数据：变动台账、积分到账记录与单渠道试打。

use std::sync::Arc;
use std::sync::Mutex;

use tokenscope_core::fetch::{now_ts, ProbeReport};
use tokenscope_core::grants::Grant;
use tokenscope_core::store::{ChangeEntry, Store};
use tokenscope_core::{fetch, providers, secrets};

use crate::{lock_rw, AppRuntime};

fn fp_of_any(id: &str) -> String {
    if let Some(def) = providers::find(id) {
        return fetch::current_key_fp(def);
    }
    match secrets::channel_key(id) {
        Ok(Some(k)) if !k.trim().is_empty() => fetch::key_fp(&k),
        _ => String::new(),
    }
}

impl AppRuntime {
    /// 最近变动台账（详情展开时按需取，不占轮询）。
    pub async fn channel_changes(
        &self,
        id: String,
        days: i64,
    ) -> Result<Vec<ChangeEntry>, String> {
        let days = days.clamp(1, 90);
        let store: Arc<Mutex<Store>> = self.read_store.clone();
        Self::with_store(store, move |s| {
            let fp = fp_of_any(&id);
            let fpo = if fp.is_empty() { None } else { Some(fp.as_str()) };
            Ok(s.recent_changes(&id, fpo, now_ts() - days * 86_400, 12)
                .unwrap_or_default())
        })
        .await
    }

    /// 近 N 天积分到账记录。
    pub async fn credit_grants(&self, id: String, days: i64) -> Result<Vec<Grant>, String> {
        let days = days.clamp(1, 90);
        let store = self.read_store.clone();
        Self::with_store(store, move |s| s.grants_since(&id, now_ts() - days * 86_400)).await
    }

    /// 单渠道真打一次（内置走 `probe_report`，自定义走自己的定义）。
    pub async fn probe_channel(&self, id: String) -> Result<ProbeReport, String> {
        if let Some(def) = providers::find(&id) {
            return Ok(self.fetcher.probe_report(def, &self.store).await);
        }
        let ch = {
            let cfg = lock_rw(&self.config);
            cfg.custom_channels
                .iter()
                .find(|x| x.id == id)
                .cloned()
                .ok_or_else(|| format!("没有这个渠道：{id}"))?
        };
        let cid = id.clone();
        let key = tokio::task::spawn_blocking(move || secrets::channel_key(&cid))
            .await
            .map_err(|e| format!("读取凭据失败: {e}"))?;
        let key = match key {
            Ok(Some(k)) => k,
            Ok(None) => return Err("还没填密钥".into()),
            Err(e) => return Err(format!("凭据管理器读取失败: {e}")),
        };
        let started = std::time::Instant::now();
        let r = tokenscope_core::custom::fetch_custom(&self.fetcher.http, &ch, &key).await;
        Ok(ProbeReport {
            id: ch.id.clone(),
            name: ch.name.clone(),
            ok: r.valid,
            auth_label: "自定义渠道 · 密码管理器".into(),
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
}
