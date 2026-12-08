//! 渠道默认密钥同步到密钥箱索引与网关缓存失效（无 Tauri 依赖）。

use std::sync::{Arc, Mutex, OnceLock};

use tokenscope_core::config::Config;
use tokenscope_core::fetch::now_ts;
use tokenscope_core::gateway::Gateway;
use tokenscope_core::models;
use tokenscope_core::secrets;
use tokenscope_core::store::{Store, VaultItem};
use tokenscope_core::vault::transaction::{self, CredentialStore, ImportResult, NativeVault};

use crate::lock_rw;

const DEFAULT_CHANNELS: [(&str, &str, &str); 4] = [
    ("4sapi", "4SAPI", "https://4sapi.com"),
    ("hapi", "Hapi", "https://ai.yuchuantest.com"),
    ("opencode-go", "OpenCode Go", "https://opencode.ai"),
    ("deepseek", "DeepSeek", "https://platform.deepseek.com"),
];

pub(crate) fn vault_defaults_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn source_endpoint(cfg: &Config, cache: Option<&models::ModelCache>, id: &str) -> String {
    if id == "deepseek" {
        return "https://api.deepseek.com/v1".into();
    }
    let Some(def) = models::find_source(id) else {
        return String::new();
    };
    if def.id != "4sapi" {
        return def.base_url.to_string();
    }
    if let Some(u) = cfg.model_base_url.as_deref() {
        let t = u.trim().trim_end_matches('/');
        if !t.is_empty() {
            return t.to_string();
        }
    }
    match cache {
        Some(c) => c.base_url(),
        None => def.base_url.to_string(),
    }
}

fn with_invalidation<T>(
    gateway: Option<&Arc<Gateway>>,
    id: &str,
    op: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    if let Some(g) = gateway {
        g.invalidate_vault(id);
    }
    let res = op();
    if let Some(g) = gateway {
        g.invalidate_vault(id);
    }
    res
}

fn import_one_with(
    store: &Arc<Mutex<Store>>,
    cfg: &Config,
    gateway: Option<&Arc<Gateway>>,
    creds: &dyn CredentialStore,
    resolve_channel_key: &dyn Fn(&str) -> Result<secrets::Resolved, String>,
    id: &str,
    platform: &str,
    website: &str,
) -> Result<Option<String>, String> {
    let mapping = format!("vault_default_channel:{id}");
    let (mut existing_id, items, legacy_marker) = {
        let s = lock_rw(store);
        (
            s.get_setting(&mapping)?,
            s.vault_list()?,
            s.get_setting(&format!("vault_channel_import_v1:{id}"))?
                .is_some(),
        )
    };
    let legacy: Vec<_> = items
        .iter()
        .filter(|v| {
            legacy_marker && v.platform.eq_ignore_ascii_case(platform) && v.label == "渠道当前密钥"
        })
        .collect();
    if existing_id.is_none() && legacy.len() == 1 {
        lock_rw(store).set_setting(&mapping, &legacy[0].id)?;
        existing_id = Some(legacy[0].id.clone());
    }
    let existing = existing_id
        .as_ref()
        .and_then(|vid| items.iter().find(|v| &v.id == vid))
        .cloned();
    // 只有直接手填的渠道密钥才投影为只读默认条目；已引用密钥箱自建条目时直接复用原条目，避免一钥两条。
    let key = match resolve_channel_key(id)? {
        secrets::Resolved::Inline(key) if !key.trim().is_empty() => key,
        secrets::Resolved::Vault { id: ref_id, .. }
            if existing.as_ref().is_some_and(|item| item.id == ref_id) =>
        {
            // 渠道自引用默认投影条目时，绝不能按冗余副本清空唯一密文。
            return Ok(None);
        }
        _ => {
            if let Some(mut item) = existing {
                if creds.get(&item.id)?.is_some() {
                    item.hint.clear();
                    item.updated_at = now_ts().max(item.updated_at.saturating_add(1));
                    with_invalidation(gateway, &item.id, || {
                        transaction::commit(creds, &item.id, None, || {
                            lock_rw(store).vault_upsert(&item)
                        })
                    })?;
                    return Ok(Some(item.id));
                }
            }
            return Ok(None);
        }
    };
    let mut item = if let Some(v) = existing {
        v
    } else if legacy.len() == 1 {
        legacy[0].clone()
    } else {
        let now = now_ts();
        VaultItem {
            id: tokenscope_core::vault::new_id(),
            platform: platform.into(),
            label: "渠道当前密钥".into(),
            hint: String::new(),
            note: String::new(),
            api_endpoint: String::new(),
            website: website.into(),
            api_kind: String::new(),
            manual_models: String::new(),
            created_at: now,
            updated_at: now,
        }
    };
    let is_new = !items.iter().any(|v| v.id == item.id);
    let old_key = creds.get(&item.id)?;
    let cache = {
        let s = lock_rw(store);
        models::ModelCache::load(&s)
    };
    let endpoint = source_endpoint(cfg, cache.as_ref(), id);
    let mask = secrets::mask_of(&key);
    let changed = old_key.as_deref() != Some(key.as_str())
        || item.api_endpoint != endpoint
        || item.hint != mask;
    if changed || is_new {
        item.hint = mask;
        item.api_endpoint = endpoint;
        if !is_new {
            item.updated_at = now_ts().max(item.updated_at.saturating_add(1));
        }
        with_invalidation(gateway, &item.id, || {
            transaction::commit(creds, &item.id, Some(&key), || {
                lock_rw(store).vault_upsert_default(&item, &mapping)
            })
        })?;
        return Ok(Some(item.id));
    }
    lock_rw(store).set_setting(&mapping, &item.id)?;
    Ok(None)
}

/// 同步 4SAPI / Hapi / OpenCode Go 默认渠道密钥到密钥箱索引，并触发已初始化网关的同步。
pub(crate) fn sync_channel_defaults(
    store: &Arc<Mutex<Store>>,
    cfg: &Config,
    gateway: Option<&Arc<Gateway>>,
) -> ImportResult {
    let revision = gateway.map(|g| g.begin_sync("import"));
    let imported = {
        let _guard = lock_rw(vault_defaults_lock());
        transaction::import_batch(DEFAULT_CHANNELS, |(id, platform, website)| {
            import_one_with(
                store,
                cfg,
                gateway,
                &NativeVault,
                &secrets::resolve,
                id,
                platform,
                website,
            )
        })
    };
    if let Some(g) = gateway {
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            for vid in &imported.changed_ids {
                let gw = Arc::clone(g);
                let id = vid.clone();
                handle.spawn(async move {
                    let rev = gw.begin_sync(&id);
                    let res = gw.sync_vault(&id).await;
                    let _ = gw.finish_sync(rev, res);
                });
            }
        }
        if let Some(rev) = revision {
            let res = imported
                .error
                .as_ref()
                .map_or(Ok(()), |e| Err(format!("默认密钥部分导入失败：{e}")));
            let _ = g.finish_sync(rev, res);
        }
    }
    imported
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[derive(Default)]
    struct MemCreds {
        map: Mutex<HashMap<String, String>>,
    }

    impl CredentialStore for MemCreds {
        fn get(&self, id: &str) -> Result<Option<String>, String> {
            Ok(lock_rw(&self.map).get(id).cloned())
        }
        fn set(&self, id: &str, value: &str) -> Result<(), String> {
            lock_rw(&self.map).insert(id.to_string(), value.to_string());
            Ok(())
        }
        fn delete(&self, id: &str) -> Result<(), String> {
            lock_rw(&self.map).remove(id);
            Ok(())
        }
    }

    #[test]
    fn import_one_creates_and_clears_default_channel_item() {
        let path = std::env::temp_dir().join(format!(
            "gt-rt-vault-sync-{}.db",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let store = Arc::new(Mutex::new(Store::open(&path).expect("open store")));
        let cfg = Config::default();
        let creds = MemCreds::default();

        let created = import_one_with(
            &store,
            &cfg,
            None,
            &creds,
            &|_| Ok(secrets::Resolved::Inline("sk-live-secret-9999".into())),
            "4sapi",
            "4SAPI",
            "https://4sapi.com",
        )
        .expect("import create")
        .expect("changed id");

        assert_eq!(
            creds.get(&created).expect("cred").as_deref(),
            Some("sk-live-secret-9999")
        );
        let mapped = lock_rw(&store)
            .get_setting("vault_default_channel:4sapi")
            .expect("mapping");
        assert_eq!(mapped.as_deref(), Some(created.as_str()));

        // 渠道自引用默认投影条目本身时，不得误删唯一密文（R3-P2-07）。
        let self_ref = import_one_with(
            &store,
            &cfg,
            None,
            &creds,
            &|_| Ok(secrets::Resolved::Vault { id: created.clone(), key: "sk-live-secret-9999".into() }),
            "4sapi",
            "4SAPI",
            "https://4sapi.com",
        )
        .expect("self ref ok");
        assert!(self_ref.is_none());
        assert_eq!(
            creds.get(&created).expect("cred preserved").as_deref(),
            Some("sk-live-secret-9999")
        );

        // 渠道改为引用密钥箱条目时，清除冗余默认密文副本，避免一钥两条。
        let cleared = import_one_with(
            &store,
            &cfg,
            None,
            &creds,
            &|_| Ok(secrets::Resolved::Vault { id: "user-vault-1".into(), key: "sk-live-secret-9999".into() }),
            "4sapi",
            "4SAPI",
            "https://4sapi.com",
        )
        .expect("import clear")
        .expect("cleared id");
        assert_eq!(cleared, created);
        assert!(creds.get(&created).expect("cred").is_none());
        let item = lock_rw(&store)
            .vault_get(&created)
            .expect("item")
            .expect("exists");
        assert!(item.hint.is_empty());

        // DeepSeek 默认渠道也能正确同步端点。
        let ds_id = import_one_with(
            &store,
            &cfg,
            None,
            &creds,
            &|_| Ok(secrets::Resolved::Inline("sk-ds-1234".into())),
            "deepseek",
            "DeepSeek",
            "https://platform.deepseek.com",
        )
        .expect("import deepseek")
        .expect("deepseek id");
        let ds_item = lock_rw(&store).vault_get(&ds_id).unwrap().unwrap();
        assert_eq!(ds_item.api_endpoint, "https://api.deepseek.com/v1");

        let _ = std::fs::remove_file(&path);
    }
}
