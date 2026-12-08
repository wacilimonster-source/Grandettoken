//! 手机同步：GitHub Device Flow、建组/入组、发布与找回。

use std::sync::Arc;

use serde::Serialize;
use tokenscope_core::fetch::now_ts;
use tokenscope_core::secrets;
use tokenscope_core::sync::{
    self, builder, code::SyncCode, crypto, device_flow::{self, DeviceSession},
    gist::GistClient, profile,
};
use tokio::sync::Mutex as AsyncMutex;

use crate::{lock_rw, AppRuntime};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncCreateResult {
    pub gist_id: String,
    pub sync_code: String,
    pub seq: u64,
    pub bytes: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPreview {
    pub code: String,
    pub qr_svg: String,
    pub channels: usize,
    pub last_upload_at: Option<i64>,
    pub github_login: Option<String>,
    pub enabled: bool,
    pub remote_links_enabled: bool,
    pub remote_links: Vec<tokenscope_core::remote_links::RemoteLinkEntry>,
    pub interval_sec: u64,
    pub pending_seq: Option<u64>,
    pub next_allowed_at: Option<i64>,
    pub last_error: Option<String>,
    pub key_error: Option<String>,
}

#[derive(Default)]
pub struct SyncFlow {
    pub oauth: AsyncMutex<Option<DeviceSession>>,
    pub publish: AsyncMutex<()>,
    pub last_remote_fp: std::sync::Mutex<Option<String>>,
    pub remote_links_cache: std::sync::Mutex<remote_pull::RemoteLinksSnapshot>,
    pub remote_links_gen: std::sync::atomic::AtomicU64,
}

pub(crate) fn oauth_client_id(cfg: &tokenscope_core::config::Config) -> String {
    device_flow::desktop_client_id(
        cfg.sync_oauth_client_id.as_deref(),
        option_env!("GRANDETTOKEN_DESKTOP_CLIENT_ID"),
    )
    .to_string()
}

pub(crate) fn github_token() -> Result<String, String> {
    secrets::sync_get(secrets::SYNC_OAUTH_ACCOUNT)?
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "SYNC_NEEDS_OAUTH: 请先用 GitHub 授权".into())
}

fn master_of(cfg: &tokenscope_core::config::Config) -> Result<([u8; crypto::KEY_LEN], [u8; crypto::RELAY_ID_LEN], String), String> {
    let gist_id = cfg
        .sync_relay_id
        .clone()
        .ok_or_else(|| "还没有同步组".to_string())?;
    let relay_id = sync::code::parse_gist_id_hex(&gist_id).map_err(|e| e.message)?;
    let key_hex = secrets::sync_get(&secrets::sync_key_account(&gist_id))?
        .ok_or_else(|| "本机没有这个同步组的密钥".to_string())?;
    let bytes = crypto::hex_decode(key_hex.trim()).ok_or_else(|| "同步组密钥格式不正确".to_string())?;
    let master: [u8; crypto::KEY_LEN] = bytes
        .try_into()
        .map_err(|_| "同步组密钥长度不正确".to_string())?;
    Ok((master, relay_id, gist_id))
}

pub(crate) fn build_for(
    cfg: &tokenscope_core::config::Config,
    views: &[tokenscope_core::fetch::ChannelView],
    store: &tokenscope_core::store::Store,
    source: &str,
) -> Result<sync::model::SyncSnapshot, String> {
    builder::build_preview(cfg, views, store, source, now_ts(), env!("CARGO_PKG_VERSION"))
        .map_err(|e| e.message)
}

#[cfg(test)]
mod forget_tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[tokio::test]
    async fn forget_keeps_local_key_if_saving_fails() {
        let path = std::env::temp_dir().join(format!("gt-rt-forget-{}.db", std::process::id()));
        let rt = AppRuntime::open(&path).expect("open runtime");
        let gist = "00112233445566778899aabbccddeeff";
        rt.save_sync_fields(move |cfg| cfg.sync_relay_id = Some(gist.into()))
            .await
            .expect("seed active group");
        assert!(rt.forget_with("different-group", |_| panic!("不能删除未确认的组")).await.is_err());
        rt.config_broken.store(true, Ordering::Relaxed);
        let mut deleted = false;
        let result = rt.forget_with(gist, |_| {
            deleted = true;
            Ok(())
        }).await;
        assert!(result.is_err());
        assert!(!deleted, "保存失败时不能删除本机主密钥");
        assert_eq!(rt.get_config().sync_relay_id.as_deref(), Some(gist));

        rt.config_broken.store(false, Ordering::Relaxed);
        rt.forget_with(gist, |account| {
            assert_eq!(account, secrets::sync_key_account(gist));
            let saved = tokenscope_core::config::Config::try_load(&lock_rw(&rt.store)).unwrap();
            assert!(saved.sync_relay_id.is_none() && !saved.sync_enabled);
            Ok(())
        }).await.expect("只在退出已落盘后清理主密钥");
        drop(rt);
        let _ = std::fs::remove_file(path);
    }
}

impl AppRuntime {
    pub(crate) async fn save_sync_fields(
        &self,
        mutate: impl FnOnce(&mut tokenscope_core::config::Config) + Send + 'static,
    ) -> Result<(), String> {
        self.save_config_and_sync_profile(mutate).await?;
        Ok(())
    }

    pub async fn sync_create(&self, allow_existing: bool) -> Result<SyncCreateResult, String> {
        let _guard = self.sync_flow.publish.lock().await;
        let cfg = lock_rw(&self.config).clone();
        if cfg.sync_relay_id.is_some() {
            return Err("已有同步组；要换新的用「重新生成同步码」".into());
        }
        if !allow_existing && !secrets::sync_list_relay_ids()?.is_empty() {
            return Err("SYNC_OLD_GROUP_FOUND: 本机保留着旧同步组，请先尝试找回".into());
        }
        let token = github_token()?;
        let user = device_flow::github_user(&token).await?;
        let views = self.get_channels(false).await;
        let source = crypto::random_source().map_err(|e| e.message)?;
        let master = crypto::random_master_key().map_err(|e| e.message)?;
        let snapshot = {
            let store = lock_rw(&self.store);
            build_for(&cfg, &views, &store, &source)?
        };
        let client = GistClient::new(Some(token)).map_err(|e| e.message)?;
        let now = now_ts();
        let outcome = sync::create_relay(sync::CreateRelayInput {
            client: &client,
            master: &master,
            snapshot,
            now,
            description: "Grandettoken sync relay",
        })
        .await
        .map_err(|e| e.message)?;
        secrets::sync_set(
            &secrets::sync_key_account(&outcome.gist_id),
            &crypto::hex_encode(&master),
        )?;
        {
            let store = lock_rw(&self.store);
            sync::init_relay_state(&store, &outcome, now).map_err(|e| e.message)?;
        }
        let gist_id = outcome.gist_id.clone();
        let source = outcome.source.clone();
        let login = user.login.clone();
        let user_id = user.id;
        self.save_sync_fields(move |c| {
            c.sync_enabled = true; c.sync_relay_kind = "gist".into();
            c.sync_relay_id = Some(gist_id.clone()); c.sync_source = Some(source.clone());
            c.sync_key_epoch = 0; c.sync_last_upload_at = Some(now); c.sync_last_error = None;
            c.sync_github_login = Some(login.clone()); c.sync_github_user_id = Some(user_id);
        })
        .await?;
        self.clear_remote_links_cache();
        Ok(SyncCreateResult {
            gist_id: outcome.gist_id,
            sync_code: outcome.code_text,
            seq: outcome.seq,
            bytes: outcome.bytes,
        })
    }

    pub async fn sync_join(&self, code: String) -> Result<SyncCreateResult, String> {
        let _guard = self.sync_flow.publish.lock().await;
        let cfg = lock_rw(&self.config).clone();
        if cfg.sync_relay_id.is_some() {
            return Err("已有同步组；要切换用「找回旧同步组」".into());
        }
        let code = SyncCode::decode(&code).map_err(|e| e.message)?;
        let token = github_token()?;
        let user = device_flow::github_user(&token).await?;
        let gist_id = code.gist_id_hex();
        let views = self.get_channels(false).await;
        let source = crypto::random_source().map_err(|e| e.message)?;
        let snapshot = {
            let store = lock_rw(&self.store);
            build_for(&cfg, &views, &store, &source)?
        };
        let client = GistClient::new(Some(token)).map_err(|e| e.message)?;
        let fetched = sync::fetch_sources(
            &client,
            &gist_id,
            &code.key,
            &code.relay_id,
            code.key_epoch,
            None,
        )
        .await
        .map_err(|e| e.message)?;
        let (has_sources, owner_id) = match fetched {
            sync::FetchedSources::Loaded { sources, owner_id, .. } => {
                (!sources.is_empty(), owner_id)
            }
            sync::FetchedSources::NotModified { .. } => (false, None),
        };
        if !has_sources {
            return Err("同步组还没有可验证快照；请先在已建组的电脑上发布一次".into());
        }
        if owner_id != Some(user.id) {
            return Err("SYNC_ACCOUNT_MISMATCH: 请使用创建该同步组的 GitHub 账号重新授权".into());
        }
        secrets::sync_set(
            &secrets::sync_key_account(&gist_id),
            &crypto::hex_encode(&code.key),
        )?;
        let now = now_ts();
        let prepared = {
            let store = lock_rw(&self.store);
            sync::prepare_publish(&code.key, &code.relay_id, code.key_epoch, &store, snapshot, now)
                .map_err(|e| e.message)?
        };
        sync::send_prepared(&client, &gist_id, &prepared)
            .await
            .map_err(|e| e.message)?;
        let out = {
            let store = lock_rw(&self.store);
            sync::commit_publish(&store, &prepared, now).map_err(|e| e.message)?
        };
        let login = user.login.clone();
        let user_id = user.id;
        let save_gist = gist_id.clone();
        let save_source = source.clone();
        let epoch = code.key_epoch;
        self.save_sync_fields(move |c| {
            c.sync_enabled = true; c.sync_relay_id = Some(save_gist.clone());
            c.sync_source = Some(save_source.clone()); c.sync_key_epoch = epoch;
            c.sync_last_upload_at = Some(now); c.sync_last_error = None;
            c.sync_github_login = Some(login.clone()); c.sync_github_user_id = Some(user_id);
        })
        .await?;
        self.clear_remote_links_cache();
        Ok(SyncCreateResult {
            gist_id,
            sync_code: code.encode(),
            seq: out.seq,
            bytes: out.bytes,
        })
    }

    pub async fn sync_preview(&self) -> Result<SyncPreview, String> {
        let cfg = lock_rw(&self.config).clone();
        let mut code = String::new();
        let mut key_error = None;
        if cfg.sync_relay_id.is_some() {
            match master_of(&cfg) {
                Ok((master, relay_id, _)) => {
                    let mut c = SyncCode::new(relay_id, master);
                    c.key_epoch = cfg.sync_key_epoch;
                    code = c.encode();
                }
                Err(e) => key_error = Some(e),
            }
        }
        let pending_seq = cfg.sync_source.as_deref().and_then(|source| {
            let store = lock_rw(&self.store);
            sync::publish::load_state(&store, source)
                .ok()
                .and_then(|s| s.pending.map(|p| p.seq))
        });
        let svg = if code.is_empty() {
            String::new()
        } else {
            sync::qr::svg(&code).map_err(|e| e.message)?
        };
        Ok(SyncPreview {
            code,
            qr_svg: svg,
            channels: cfg.sync_channels.len(),
            last_upload_at: cfg.sync_last_upload_at,
            github_login: cfg.sync_github_login.clone(),
            enabled: cfg.sync_enabled,
            remote_links_enabled: cfg.sync_remote_links,
            remote_links: tokenscope_core::remote_links::probe_local(now_ts()),
            interval_sec: cfg.sync_publish_interval_sec,
            pending_seq,
            next_allowed_at: cfg.sync_next_allowed_at,
            last_error: cfg.sync_last_error.clone(),
            key_error,
        })
    }

    pub async fn sync_publish_now(&self) -> Result<SyncCreateResult, String> {
        let _guard = self.sync_flow.publish.lock().await;
        self.publish_and_record_locked(self.publish_locked()).await
    }

    async fn publish_and_record_locked(
        &self,
        publish: impl std::future::Future<Output = Result<SyncCreateResult, String>>,
    ) -> Result<SyncCreateResult, String> {
        let result = publish.await;
        if let Err(error) = &result {
            // 失败也必须落盘：界面要显示原因；授权失效不设退避冷却，重授权后即刻恢复。
            let (at, text) = (now_ts(), error.clone());
            let is_auth = text.split(':').next() == Some(sync::error::AUTH);
            let _ = self
                .save_sync_fields(move |c| {
                    c.sync_last_error = Some(text.clone());
                    c.sync_last_error_at = Some(at);
                    if !is_auth {
                        c.sync_next_allowed_at = Some(at + 300);
                    }
                })
                .await;
        } else {
            self.record_remote_links_fingerprint();
        }
        result
    }

    async fn publish_locked(&self) -> Result<SyncCreateResult, String> {
        let cfg = lock_rw(&self.config).clone();
        let (master, relay_id, gist_id) = master_of(&cfg)?;
        let source = cfg
            .sync_source
            .clone()
            .ok_or_else(|| "同步组缺少本机来源".to_string())?;
        let token = github_token()?;
        // 自动发布优先复用最近一轮内存视图，避免托盘驻留时绕过 idle 降载每分钟强制全量取数（R1-P2-30）。
        let views = match self.fetcher.last_views() {
            Some(v) => v,
            None => self.get_channels(false).await,
        };
        let snapshot = {
            let store = lock_rw(&self.store);
            build_for(&cfg, &views, &store, &source)?
        };
        let client = GistClient::new(Some(token)).map_err(|e| format!("{}: {}", e.code, e.message))?;
        let now = now_ts();
        let prepared = {
            let store = lock_rw(&self.store);
            sync::prepare_publish(&master, &relay_id, cfg.sync_key_epoch, &store, snapshot, now)
                .map_err(|e| format!("{}: {}", e.code, e.message))?
        };
        sync::send_prepared(&client, &gist_id, &prepared)
            .await
            .map_err(|e| format!("{}: {}", e.code, e.message))?;
        let out = {
            let store = lock_rw(&self.store);
            sync::commit_publish(&store, &prepared, now)
                .map_err(|e| format!("{}: {}", e.code, e.message))?
        };
        self.save_sync_fields(move |c| {
            c.sync_last_upload_at = Some(now);
            c.sync_last_error = None; c.sync_last_error_at = None;
            c.sync_next_allowed_at = None;
        })
        .await?;
        Ok(SyncCreateResult {
            gist_id,
            sync_code: String::new(),
            seq: out.seq,
            bytes: out.bytes,
        })
    }

    pub async fn sync_forget(&self, expected_gist: String) -> Result<(), String> {
        self.forget_with(&expected_gist, secrets::sync_delete).await
    }

    async fn forget_with(
        &self,
        expected_gist: &str,
        delete_key: impl FnOnce(&str) -> Result<(), String>,
    ) -> Result<(), String> {
        let _guard = self.sync_flow.publish.lock().await;
        let cfg = self.get_config();
        if cfg.sync_relay_id.as_deref() != Some(expected_gist) {
            return Err("当前同步组已变化，请确认后重试".into());
        }
        // 失败时宁可留下可找回的本机密钥，也不能留下指向已删密钥的同步组。
        self.save_sync_fields(|c| {
            c.sync_relay_id = None;
            c.sync_source = None;
            c.sync_enabled = false;
            c.sync_remote_links = false;
            c.sync_key_epoch = 0;
            c.sync_last_error = None;
            c.sync_last_error_at = None;
            c.sync_last_upload_at = None;
            c.sync_next_allowed_at = None;
        })
        .await?;
        self.clear_remote_links_cache();
        if let Some(source) = cfg.sync_source.as_deref() {
            sync::publish::clear_state(&lock_rw(&self.store), source)
                .map_err(|e| format!("已退出同步组，但清理发布状态失败：{}", e.message))?;
        }
        delete_key(&secrets::sync_key_account(expected_gist))
            .map_err(|e| format!("已退出同步组，但清理本机主密钥失败：{e}"))
    }

    pub async fn sync_set_enabled(&self, on: bool) -> Result<(), String> {
        if on {
            let cfg = lock_rw(&self.config).clone();
            if cfg.sync_relay_id.is_none() || cfg.sync_source.is_none() {
                return Err("请先创建或找回同步组，再开启自动同步".into());
            }
            github_token()?; // 没有令牌时开启只会让后台每分钟失败一次。
        }
        self.save_sync_fields(move |c| c.sync_enabled = on).await
    }

    pub async fn sync_set_channels(&self, ids: Vec<String>) -> Result<(), String> {
        self.save_sync_fields(move |c| c.sync_channels = ids).await
    }

    pub async fn sync_set_interval(&self, secs: u64) -> Result<(), String> {
        let secs = secs.clamp(30, 3600);
        self.save_sync_fields(move |c| c.sync_publish_interval_sec = secs).await
    }

    pub fn sync_recovery_ids(&self) -> Result<Vec<String>, String> {
        secrets::sync_list_relay_ids()
    }

    pub(crate) async fn auto_publish_tick(
        &self,
        now: i64,
        publish: impl std::future::Future<Output = Result<SyncCreateResult, String>>,
    ) {
        let _guard = self.sync_flow.publish.lock().await;
        // 排队时可能已切换同步组或暂停；只按拿到发布锁之后的状态决定是否发。
        if !profile::automatic_publish_due(&self.get_config(), now) {
            return;
        }
        let _ = self.publish_and_record_locked(publish).await;
    }

    /// 后台定时发布：到期才发；开启远程链接同步时每 20 秒轻量检测本地链接变更并防抖即时发布；
    /// 已加入同步组时启动 5 秒后首次 ETag 拉取多 PC 远程链接，此后每 5 分钟静默拉取。
    pub fn spawn_sync_loop(self: &Arc<Self>) {
        let rt = Arc::clone(self);
        tokio::spawn(async move {
            let mut last_pull = 0i64;
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            rt.poll_remote_links_pull(&mut last_pull).await;
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(20)).await;
                rt.auto_publish_tick(now_ts(), rt.publish_locked()).await;
                rt.poll_remote_links_change().await;
                rt.poll_remote_links_pull(&mut last_pull).await;
            }
        });
    }
}

mod remote_links;
mod remote_pull;
pub use remote_pull::RemoteLinksSnapshot;

#[cfg(test)]
mod publish_tests;

