//! 手机同步只读状态与二维码 SVG 生成（无 Tauri 依赖）。

use tokenscope_core::config::Config;
use tokenscope_core::secrets;
use tokenscope_core::sync::{code, crypto, profile, qr};

use crate::{lock_rw, AppRuntime};

#[derive(Debug, Clone, Default)]
pub struct SyncBrief {
    pub configured: bool,
    pub enabled: bool,
    pub relay_id: Option<String>,
    pub interval_sec: u64,
    pub last_error: Option<String>,
    pub has_github: bool,
    pub has_key: bool,
    pub has_source: bool,
    pub last_upload_at: Option<i64>,
    pub next_allowed_at: Option<i64>,
    pub needs_reauth: bool,
    pub load_error: Option<String>,
}

fn keyring_has_github() -> bool {
    secrets::sync_get(secrets::SYNC_OAUTH_ACCOUNT)
        .ok()
        .flatten()
        .is_some_and(|s| !s.trim().is_empty())
}

fn keyring_has_group_key(relay_id: Option<&str>) -> bool {
    let Some(gist_id) = relay_id else {
        return false;
    };
    if code::parse_gist_id_hex(gist_id).is_err() {
        return false;
    }
    secrets::sync_get(&secrets::sync_key_account(gist_id))
        .ok()
        .flatten()
        .and_then(|hex| crypto::hex_decode(hex.trim()))
        .is_some_and(|bytes| bytes.len() == crypto::KEY_LEN)
}

fn build_sync_brief(
    cfg: &Config,
    has_github: bool,
    has_key: bool,
    load_error: Option<String>,
) -> SyncBrief {
    let has_source = cfg
        .sync_source
        .as_deref()
        .is_some_and(|s| crypto::normalize_source(s).is_some());
    SyncBrief {
        configured: cfg.sync_relay_id.is_some(),
        enabled: cfg.sync_enabled,
        relay_id: cfg.sync_relay_id.clone(),
        interval_sec: cfg.sync_publish_interval_sec,
        last_error: cfg.sync_last_error.clone(),
        has_github,
        has_key,
        has_source,
        last_upload_at: cfg.sync_last_upload_at,
        next_allowed_at: cfg.sync_next_allowed_at,
        needs_reauth: profile::github_needs_reauth(cfg),
        load_error,
    }
}

impl AppRuntime {
    pub fn sync_brief(&self) -> SyncBrief {
        // 全局锁序：先 store 后 config；keyring RPC 一律在锁外执行。
        let loaded = {
            let store = lock_rw(&self.read_store);
            profile::load(&store)
        };
        let mut cfg = lock_rw(&self.config).clone();
        let load_error = match loaded {
            Ok(p) => {
                p.apply_to(&mut cfg);
                None
            }
            Err(e) => Some(e),
        };
        let has_github = keyring_has_github();
        let has_key = keyring_has_group_key(cfg.sync_relay_id.as_deref());
        build_sync_brief(&cfg, has_github, has_key, load_error)
    }

    pub fn sync_qr_svg(&self, code: &str) -> Result<String, String> {
        qr::svg(code).map_err(|e| e.message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_sync_brief_populates_all_summary_fields() {
        let mut cfg = Config::default();
        cfg.sync_enabled = true;
        cfg.sync_relay_id = Some("00112233445566778899aabbccddeeff".into());
        cfg.sync_source = Some("s_00112233445566778899aabbccddeeff".into());
        cfg.sync_publish_interval_sec = 120;
        cfg.sync_last_upload_at = Some(1_700_000_000);
        cfg.sync_next_allowed_at = Some(1_700_000_300);
        cfg.sync_last_error = Some("SYNC_AUTH: 401".into());

        let b = build_sync_brief(&cfg, true, true, None);
        assert!(b.configured);
        assert!(b.enabled);
        assert_eq!(b.interval_sec, 120);
        assert!(b.has_github);
        assert!(b.has_key);
        assert!(b.has_source);
        assert_eq!(b.last_upload_at, Some(1_700_000_000));
        assert_eq!(b.next_allowed_at, Some(1_700_000_300));
        assert!(b.needs_reauth);
        assert!(b.load_error.is_none());

        cfg.sync_source = Some("invalid-source".into());
        cfg.sync_last_error = Some("SYNC_NETWORK: timeout".into());
        let b2 = build_sync_brief(&cfg, false, false, Some("broken".into()));
        assert!(!b2.has_github);
        assert!(!b2.has_key);
        assert!(!b2.has_source);
        assert!(!b2.needs_reauth);
        assert_eq!(b2.load_error.as_deref(), Some("broken"));
    }

    #[tokio::test]
    async fn sync_brief_reflects_persisted_profile_and_reports_corrupted_profile() {
        let path = std::env::temp_dir().join(format!(
            "gt-rt-sync-brief-{}.db",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let rt = AppRuntime::open(&path).expect("open runtime");
        rt.save_sync_fields(|c| {
            c.sync_enabled = true;
            c.sync_relay_id = Some("00112233445566778899aabbccddeeff".into());
            c.sync_source = Some("s_00112233445566778899aabbccddeeff".into());
            c.sync_last_upload_at = Some(1_700_000_111);
            c.sync_next_allowed_at = Some(1_700_000_222);
            c.sync_last_error = Some("SYNC_AUTH: revoked".into());
        })
        .await
        .expect("save sync fields");

        let brief = rt.sync_brief();
        assert!(brief.configured);
        assert!(brief.enabled);
        assert!(brief.has_source);
        assert!(brief.needs_reauth);
        assert_eq!(brief.last_upload_at, Some(1_700_000_111));
        assert_eq!(brief.next_allowed_at, Some(1_700_000_222));
        assert!(brief.load_error.is_none());

        lock_rw(&rt.store)
            .set_setting(profile::PROFILE_KEY, "{broken-json")
            .expect("corrupt profile");
        let broken = rt.sync_brief();
        assert!(broken.load_error.is_some());
        let _ = std::fs::remove_file(&path);
    }
}
