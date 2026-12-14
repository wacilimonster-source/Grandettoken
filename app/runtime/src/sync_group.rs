//! 同步组换码与找回（复用 sync_flow 的密钥/构建口径）。


use tokenscope_core::fetch::now_ts;
use tokenscope_core::secrets;
use tokenscope_core::sync::{self, code::SyncCode, crypto, device_flow, gist::GistClient};

use crate::sync_flow::{build_for, github_token, SyncCreateResult};
use crate::{lock_rw, AppRuntime};

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncGroupPreview {
    pub gist_id: String,
    pub sources: usize,
    pub channels: usize,
    pub files: usize,
    pub generated_at: i64,
    pub failed_sources: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncRestoreResult {
    pub gist_id: String,
    pub has_local_source: bool,
}

impl AppRuntime {
    /// 只读预览一个同步组的内容（不写水位、不改本地组）。
    pub async fn sync_read_group(&self, gist_id: String) -> Result<SyncGroupPreview, String> {
        let relay_id = sync::code::parse_gist_id_hex(&gist_id).map_err(|e| e.message)?;
        let key_hex = secrets::sync_get(&secrets::sync_key_account(&gist_id))?
            .ok_or_else(|| "本机没有这个同步组的密钥".to_string())?;
        let bytes = crypto::hex_decode(key_hex.trim())
            .ok_or_else(|| "同步组密钥格式不正确".to_string())?;
        let master: [u8; crypto::KEY_LEN] = bytes
            .try_into()
            .map_err(|_| "同步组密钥长度不正确".to_string())?;
        let epoch = lock_rw(&self.config).sync_key_epoch;
        let token = github_token()?;
        let client = GistClient::new(Some(token)).map_err(|e| e.message)?;
        let fetched = sync::publish::fetch_sources(
            &client,
            &gist_id,
            &master,
            &relay_id,
            epoch,
            None,
        )
        .await
        .map_err(|e| e.message)?;
        let (sources, failed_sources, files) = match fetched {
            sync::publish::FetchedSources::Loaded {
                sources,
                failed_sources,
                files,
                ..
            } => (sources, failed_sources, files),
            sync::publish::FetchedSources::NotModified { .. } => {
                return Err("同步组没有变化，未读取到新快照".into());
            }
        };
        let snapshots: Vec<_> = sources.iter().map(|s| s.snapshot.clone()).collect();
        let merged = sync::merge::merge_snapshots(&snapshots, failed_sources.clone())
            .map_err(|e| e.message)?;
        Ok(SyncGroupPreview {
            gist_id,
            sources: merged.sources,
            channels: merged.channels.len(),
            files,
            generated_at: merged.generated_at,
            failed_sources,
        })
    }

    pub async fn sync_rotate(&self) -> Result<SyncCreateResult, String> {
        let _guard = self.sync_flow.publish.lock().await;
        let cfg = lock_rw(&self.config).clone();
        let Some(expected) = cfg.sync_relay_id.clone() else {
            return Err("还没有同步组".into());
        };
        let token = github_token()?;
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
            description: "Grandettoken sync relay (rotated)",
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
        self.save_sync_fields(move |c| {
            // 保留用户原有的 sync_enabled 开关，避免暂停自动同步时因轮换密钥而静默恢复上传。
            c.sync_relay_id = Some(gist_id.clone());
            c.sync_source = Some(source.clone());
            c.sync_key_epoch = 0;
            c.sync_last_upload_at = Some(now);
            c.sync_last_error = None;
        })
        .await?;
        self.clear_remote_links_cache();
        let _ = expected;
        Ok(SyncCreateResult {
            gist_id: outcome.gist_id,
            sync_code: outcome.code_text,
            seq: outcome.seq,
            bytes: outcome.bytes,
        })
    }

    /// 预览下一次发布到手机的明文载荷（脱敏 JSON，不含任何凭据）。
    pub async fn sync_preview_payload(&self) -> Result<String, String> {
        let cfg = lock_rw(&self.config).clone();
        let views = self.get_channels(false).await;
        let source = cfg
            .sync_source
            .clone()
            .unwrap_or_else(|| "preview".to_string());
        let mut snap = {
            let store = lock_rw(&self.store);
            build_for(&cfg, &views, &store, &source)?
        };
        // 载荷预览强制脱敏：绝不把完整 sid/mid 或明文邮箱打印到桌面预览区。
        for link in &mut snap.remote_links {
            link.url = tokenscope_core::remote_links::display_summary(&link.url);
        }
        serde_json::to_string_pretty(&snap).map_err(|e| format!("序列化载荷失败：{e}"))
    }

    /// 本地核对一段旧同步码与当前本机同步组是否一致（不发网）。
    pub fn sync_compare_code(&self, candidate: &str) -> Result<String, String> {
        let parsed = SyncCode::decode(candidate.trim()).map_err(|e| e.message)?;
        let cand_gist = parsed.gist_id_hex();
        let cfg = lock_rw(&self.config);
        let cur_gist = cfg.sync_relay_id.as_deref();
        let prefix10 = |s: &str| -> String { s.chars().take(10).collect() };
        match cur_gist {
            None => Ok(format!(
                "格式有效（中继 {}…），但本机当前未配置同步组；如需加入请点「加入同步组」。",
                prefix10(&cand_gist)
            )),
            Some(cur) if cur != cand_gist => Ok(format!(
                "不一致：待核对码的中继为 {}…，当前本机为 {}…（不同同步组）。",
                prefix10(&cand_gist),
                prefix10(cur)
            )),
            Some(cur) => {
                let key_match = secrets::sync_get(&secrets::sync_key_account(cur))?
                    .and_then(|hex| crypto::hex_decode(hex.trim()))
                    .is_some_and(|b| b.as_slice() == parsed.key);
                if key_match {
                    Ok(format!(
                        "✓ 完全一致：中继（{}…）与解密主密钥均与当前本机匹配。",
                        prefix10(cur)
                    ))
                } else {
                    Ok("✗ 中继 ID 相同，但主密钥不一致（可能已轮换或损坏）。".into())
                }
            }
        }
    }

    /// 找回旧组（按本机留存的旧组 ID）：允许在已有同步组时直接切换，保留原组密钥，恢复后暂停自动发布。
    pub async fn sync_restore(&self, gist_id: String) -> Result<SyncRestoreResult, String> {
        let _guard = self.sync_flow.publish.lock().await;
        let code = stored_code(&gist_id, 0)?;
        self.restore_with_code_locked(code).await
    }

    /// 粘贴 `GT1.…` 旧同步码远端验证并恢复：允许在已有同步组时直接切换，保留原组密钥，恢复后暂停自动发布。
    pub async fn sync_restore_by_code(&self, code: &str) -> Result<SyncRestoreResult, String> {
        let trimmed = code.trim();
        if trimmed.is_empty() {
            return Err("请粘贴旧同步码（GT1.…）".into());
        }
        let parsed = SyncCode::decode(trimmed).map_err(|e| format!("{}: {}", e.code, e.message))?;
        let _guard = self.sync_flow.publish.lock().await;
        self.restore_with_code_locked(parsed).await
    }

    async fn restore_with_code_locked(&self, code: SyncCode) -> Result<SyncRestoreResult, String> {
        let token = github_token()?;
        let user = device_flow::github_user(&token).await?;
        let gist_id = code.gist_id_hex();
        let client = GistClient::new(Some(token)).map_err(|e| format!("{}: {}", e.code, e.message))?;
        let fetched = sync::fetch_sources(
            &client,
            &gist_id,
            &code.key,
            &code.relay_id,
            code.key_epoch,
            None,
        )
        .await
        .map_err(|e| format!("{}: {}", e.code, e.message))?;
        let verified = {
            let store = lock_rw(&self.store);
            sync::recovery::verify(&store, fetched, user.id)?
        };
        secrets::sync_set(
            &secrets::sync_key_account(&gist_id),
            &crypto::hex_encode(&code.key),
        )?;
        self.commit_restored_group(gist_id, code.key_epoch, verified, user.login, user.id)
            .await
    }

    async fn commit_restored_group(
        &self,
        gist_id: String,
        key_epoch: u8,
        verified: sync::recovery::VerifiedRecovery,
        login: String,
        user_id: i64,
    ) -> Result<SyncRestoreResult, String> {
        let source = verified.source.clone();
        let has_local_source = source.is_some();
        let last_upload_at = verified.last_upload_at;
        let save_id = gist_id.clone();
        self.save_sync_fields(move |c| {
            c.sync_enabled = false;
            c.sync_relay_id = Some(save_id);
            c.sync_source = source;
            c.sync_key_epoch = key_epoch;
            c.sync_last_upload_at = last_upload_at;
            c.sync_last_error = None;
            c.sync_last_error_at = None;
            c.sync_next_allowed_at = None;
            c.sync_github_login = Some(login);
            c.sync_github_user_id = Some(user_id);
        })
        .await?;
        self.clear_remote_links_cache();
        Ok(SyncRestoreResult {
            gist_id,
            has_local_source,
        })
    }
}

fn stored_code(gist_id: &str, key_epoch: u8) -> Result<SyncCode, String> {
    let relay = sync::code::parse_gist_id_hex(gist_id).map_err(|e| e.message)?;
    let key_hex = secrets::sync_get(&secrets::sync_key_account(gist_id))?
        .ok_or_else(|| "本机没有这个旧组的密钥".to_string())?;
    let bytes = crypto::hex_decode(key_hex.trim())
        .ok_or_else(|| "旧组密钥格式不正确".to_string())?;
    let key: [u8; crypto::KEY_LEN] = bytes
        .try_into()
        .map_err(|_| "旧组密钥长度不正确".to_string())?;
    let mut code = SyncCode::new(relay, key);
    code.key_epoch = key_epoch;
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_rt(name: &str) -> (std::sync::Arc<AppRuntime>, std::path::PathBuf) {
        let path = std::env::temp_dir().join(format!(
            "gt-rt-sync-group-{name}-{}.db",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        (AppRuntime::open(&path).expect("open runtime"), path)
    }

    #[tokio::test]
    async fn restore_by_code_rejects_empty_and_invalid_codes() {
        let (rt, path) = open_rt("invalid");
        assert!(rt.sync_restore_by_code("").await.is_err());
        assert!(rt.sync_restore_by_code("not-a-gt1-code").await.is_err());
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn restore_switches_directly_from_existing_group_and_pauses_auto_publish() {
        let (rt, path) = open_rt("switch");
        let old_id = "00112233445566778899aabbccddeeff";
        let new_id = "ffeeddccbbaa99887766554433221100";
        rt.save_sync_fields(move |c| {
            c.sync_enabled = true;
            c.sync_relay_id = Some(old_id.into());
            c.sync_source = Some("s_00112233445566778899aabbccddeeff".into());
            c.sync_last_error = Some("SYNC_NETWORK: stale".into());
            c.sync_last_error_at = Some(123);
            c.sync_next_allowed_at = Some(456);
        })
        .await
        .expect("seed active group");

        let verified = sync::recovery::VerifiedRecovery {
            source: Some("s_ffeeddccbbaa99887766554433221100".into()),
            last_upload_at: Some(1_700_000_555),
        };
        let res = rt
            .commit_restored_group(new_id.into(), 2, verified, "alice".into(), 7)
            .await
            .expect("switch group");
        assert_eq!(res.gist_id, new_id);
        assert!(res.has_local_source);

        let cfg = lock_rw(&rt.config).clone();
        assert!(!cfg.sync_enabled, "恢复后应暂停自动发布");
        assert_eq!(cfg.sync_relay_id.as_deref(), Some(new_id));
        assert_eq!(
            cfg.sync_source.as_deref(),
            Some("s_ffeeddccbbaa99887766554433221100")
        );
        assert_eq!(cfg.sync_key_epoch, 2);
        assert_eq!(cfg.sync_last_upload_at, Some(1_700_000_555));
        assert!(cfg.sync_last_error.is_none());
        assert!(cfg.sync_last_error_at.is_none());
        assert!(cfg.sync_next_allowed_at.is_none());
        let _ = std::fs::remove_file(&path);
    }
}
