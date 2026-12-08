//! 密钥箱：新建/编辑、引用拦截删除、索引对账与引用映射。

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokenscope_core::secrets;
use tokenscope_core::store::VaultItem;
use tokenscope_core::vault;

use crate::{lock_rw, AppRuntime};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultInput {
    pub id: Option<String>,
    pub platform: String,
    pub label: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub api_endpoint: String,
    #[serde(default)]
    pub website: String,
    #[serde(default)]
    pub api_kind: String,
    #[serde(default)]
    pub manual_models: String,
    #[serde(default)]
    pub key: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultDeleteResult {
    pub deleted: bool,
    pub referrers: Vec<String>,
    pub gateway_referrers: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct VaultSnapshot {
    pub items: Vec<VaultItem>,
    pub default_channels: HashMap<String, String>,
    pub referrers: HashMap<String, Vec<String>>,
    /// 每把密钥正被哪些本地网关渠道别名使用。
    pub gateway_refs: HashMap<String, Vec<String>>,
    /// 凭据实际不可用（未配置或为空）的渠道默认条目 id 列表。
    pub unavailable_defaults: Vec<String>,
}

impl AppRuntime {
    pub async fn vault_list(&self) -> Result<Vec<VaultItem>, String> {
        Self::with_store(self.read_store.clone(), |s| s.vault_list()).await
    }

    /// 一次性同步渠道默认密钥索引并返回条目、默认只读标记、不可用默认条目与反向引用。
    pub async fn vault_snapshot(&self) -> Result<VaultSnapshot, String> {
        let store = Arc::clone(&self.store);
        let cfg = lock_rw(&self.config).clone();
        let gateway = self
            .gateway_slot
            .get()
            .and_then(|slot| slot.as_ref().ok().cloned());
        tokio::task::spawn_blocking(move || {
            let _ = crate::vault_sync::sync_channel_defaults(&store, &cfg, gateway.as_ref());
            let (mut items, mut default_channels, referrers, gateway_refs) = {
                let s = lock_rw(&store);
                let items = s.vault_list()?;
                let mut default_channels = HashMap::new();
                for it in &items {
                    if let Ok(Some(ch)) = vault::vault_default_channel(&s, &it.id) {
                        default_channels.insert(it.id.clone(), ch);
                    }
                }
                let mut referrers: HashMap<String, Vec<String>> = HashMap::new();
                if let Ok(pairs) = s.vault_ref_pairs() {
                    for (ch, vid) in pairs {
                        referrers.entry(vid).or_default().push(ch);
                    }
                }
                let gateway_refs = load_gateway_vault_refs(&s);
                (items, default_channels, referrers, gateway_refs)
            };
            // 若渠道已改为引用另一条自建密钥箱条目，其默认投影密文已被清空，不再展示为冗余/未配置条目（R2-P2-16）。
            let mut shadowed_defaults: HashSet<String> = HashSet::new();
            let mut unavailable_defaults: Vec<String> = Vec::new();
            for (item_id, ch) in &default_channels {
                match secrets::resolve(ch) {
                    Ok(secrets::Resolved::Inline(k)) if !k.trim().is_empty() => {}
                    Ok(secrets::Resolved::Vault { id: ref_id, key }) => {
                        if ref_id != *item_id {
                            shadowed_defaults.insert(item_id.clone());
                        } else if key.trim().is_empty() {
                            unavailable_defaults.push(item_id.clone());
                        }
                    }
                    _ => {
                        unavailable_defaults.push(item_id.clone());
                    }
                }
            }
            unavailable_defaults.sort();
            if !shadowed_defaults.is_empty() {
                items.retain(|it| !shadowed_defaults.contains(&it.id));
                default_channels.retain(|id, _| !shadowed_defaults.contains(id));
            }
            Ok(VaultSnapshot {
                items,
                default_channels,
                referrers,
                gateway_refs,
                unavailable_defaults,
            })
        })
        .await
        .map_err(|e| format!("读取密钥箱失败: {e}"))?
    }

    pub async fn vault_reveal(&self, id: String) -> Result<String, String> {
        tokio::task::spawn_blocking(move || {
            secrets::vault_get(&id)?
                .ok_or_else(|| "Windows 凭据管理器里找不到这把密钥".to_string())
        })
        .await
        .map_err(|e| format!("读取密钥任务失败: {e}"))?
    }

    /// 新建或编辑；索引写失败时回滚凭据的写入前状态。
    pub async fn vault_save(&self, input: VaultInput) -> Result<VaultItem, String> {
        self.refuse_while_updating("保存密钥")?;
        let store = Arc::clone(&self.store);
        tokio::task::spawn_blocking(move || -> Result<VaultItem, String> {
            let existing = match input.id.as_deref() {
                Some(id) => {
                    let s = lock_rw(&store);
                    let item = s.vault_get(id)?;
                    // 渠道默认条目由渠道管理维护，密钥箱只能查看。
                    if item.is_some() {
                        vault::ensure_vault_mutable(&s, id)?;
                    }
                    item
                }
                None => None,
            };
            if input.id.is_some() && existing.is_none() {
                return Err("这条已经不在密钥箱里了（可能刚被删过）".into());
            }
            let platform = vault::valid_platform(&input.platform)?;
            let label = vault::valid_label(&input.label)?;
            let api_endpoint = vault::vault_url(&input.api_endpoint)?;
            let website = vault::vault_url(&input.website)?;
            let api_kind = vault::valid_api_kind(&input.api_kind)?;
            let manual_models = vault::normalize_manual_models(&input.manual_models);
            let key = input.key.trim().to_string();
            if existing.is_none() && key.is_empty() {
                return Err("新建时要填密钥".into());
            }
            let now = tokenscope_core::fetch::now_ts();
            let id = existing
                .as_ref()
                .map(|e| e.id.clone())
                .unwrap_or_else(vault::new_id);
            let hint = if key.is_empty() {
                existing
                    .as_ref()
                    .map(|e| e.hint.clone())
                    .unwrap_or_else(|| "••••".into())
            } else {
                secrets::mask_of(&key)
            };
            let out = VaultItem {
                id: id.clone(),
                platform,
                label,
                hint,
                note: input.note.trim().to_string(),
                api_endpoint,
                website,
                api_kind,
                manual_models,
                created_at: existing.as_ref().map(|e| e.created_at).unwrap_or(now),
                updated_at: now,
            };
            if key.is_empty() {
                lock_rw(&store).vault_upsert(&out)?;
                return Ok(out);
            }
            let previous = secrets::vault_get(&id)?;
            if let Err(e) = secrets::vault_set(&id, &key) {
                return Err(format!("写入密钥失败：{e}"));
            }
            if let Err(e) = lock_rw(&store).vault_upsert(&out) {
                match previous {
                    Some(old) => {
                        let _ = secrets::vault_set(&id, &old);
                    }
                    None => {
                        let _ = secrets::vault_delete(&id);
                    }
                }
                return Err(format!("保存索引失败：{e}"));
            }
            Ok(out)
        })
        .await
        .map_err(|e| format!("保存密钥失败: {e}"))?
    }

    /// 删除：先扫真实指针拦引用；`force` 时才强删并清引用。
    pub async fn vault_delete(
        &self,
        id: String,
        channel_ids: Vec<String>,
        force: bool,
    ) -> Result<VaultDeleteResult, String> {
        self.refuse_while_updating("删除密钥")?;
        {
            let store = lock_rw(&self.store);
            vault::ensure_vault_mutable(&store, &id)?;
        }
        let scan_id = id.clone();
        let referrers = tokio::task::spawn_blocking(move || -> Vec<String> {
            channel_ids
                .into_iter()
                .filter(|channel| {
                    secrets::link_get(channel)
                        .ok()
                        .flatten()
                        .is_some_and(|v| v == scan_id)
                })
                .collect()
        })
        .await
        .map_err(|e| format!("检查引用失败: {e}"))?;
        let gateway_referrers = {
            let store = lock_rw(&self.store);
            load_gateway_vault_refs(&store)
                .remove(&id)
                .unwrap_or_default()
        };
        if (!referrers.is_empty() || !gateway_referrers.is_empty()) && !force {
            return Ok(VaultDeleteResult {
                deleted: false,
                referrers,
                gateway_referrers,
            });
        }
        let store = Arc::clone(&self.store);
        let refs = referrers.clone();
        // 已初始化的网关要同步下架引用这条密钥的渠道；未初始化则无需新建实例。
        let gateway = self
            .gateway_slot
            .get()
            .and_then(|slot| slot.as_ref().ok().cloned());
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            for channel in &refs {
                secrets::link_clear(channel)?;
            }
            lock_rw(&store).vault_delete(&id)?;
            let gateway_cleanup = gateway.map(|g| g.remove_vault(&id)).transpose();
            if let Err(e) = secrets::vault_delete(&id).or_else(|e| {
                std::thread::sleep(std::time::Duration::from_millis(200));
                secrets::vault_delete(&id).map_err(|_| e)
            }) {
                return Err(format!(
                    "条目已从列表移除，但密文没能从 Windows 凭据管理器删掉：{e}"
                ));
            }
            gateway_cleanup.map_err(|e| {
                format!("条目和密文已删除，但网关映射清理失败，请刷新网关：{e}")
            })?;
            Ok(())
        })
        .await
        .map_err(|e| format!("删除失败: {e}"))??;
        self.fetcher.invalidate();
        Ok(VaultDeleteResult {
            deleted: true,
            referrers,
            gateway_referrers,
        })
    }

    pub async fn vault_ref_pairs(&self) -> Vec<(String, String)> {
        Self::with_store(self.read_store.clone(), |s| s.vault_ref_pairs())
            .await
            .unwrap_or_default()
    }

    /// 启动后 3 秒重抄引用索引（不挡首屏）。
    pub fn spawn_vault_ref_rebuild(self: &Arc<Self>) {
        let rt = Arc::clone(self);
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            let _ = rt.rebuild_vault_refs(rt.known_channel_ids()).await;
        });
    }

    /// 用真实指针重抄索引：索引读不准时以 keyring 为准。
    pub async fn rebuild_vault_refs(&self, ids: Vec<String>) -> Result<(), String> {
        let pairs = tokio::task::spawn_blocking(move || {
            ids.into_iter()
                .filter_map(|id| secrets::link_get(&id).ok().flatten().map(|v| (id, v)))
                .collect::<Vec<_>>()
        })
        .await
        .map_err(|e| format!("重抄引用索引失败: {e}"))?;
        Self::with_store(self.store.clone(), move |s| {
            s.vault_ref_rebuild(&pairs).map_err(|e| e.to_string())
        })
        .await
    }

    fn known_channel_ids(&self) -> Vec<String> {
        let cfg = lock_rw(&self.config);
        let mut ids: Vec<String> = cfg.custom_channels.iter().map(|c| c.id.clone()).collect();
        ids.extend(cfg.hidden_channels.iter().cloned());
        ids.extend(known_provider_ids());
        ids.sort();
        ids.dedup();
        ids
    }
}

fn load_gateway_vault_refs(store: &tokenscope_core::store::Store) -> HashMap<String, Vec<String>> {
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    let Some(raw) = store.get_setting("local_gateway_v1").ok().flatten() else {
        return out;
    };
    let Ok(settings) = serde_json::from_str::<tokenscope_core::gateway::Settings>(&raw) else {
        return out;
    };
    for ch in settings.channels {
        if !ch.no_upstream_key && !ch.vault_id.trim().is_empty() {
            let entry = out.entry(ch.vault_id).or_default();
            if !entry.iter().any(|a| a == &ch.alias) {
                entry.push(ch.alias);
            }
        }
    }
    out
}

#[cfg(test)]
fn find_unavailable_defaults(
    default_channels: &HashMap<String, String>,
    is_available: impl Fn(&str) -> bool,
) -> Vec<String> {
    let mut out: Vec<String> = default_channels
        .iter()
        .filter(|(_, ch)| !is_available(ch))
        .map(|(id, _)| id.clone())
        .collect();
    out.sort();
    out
}

fn known_provider_ids() -> Vec<String> {
    [
        "workbuddy",
        "trae",
        "qoder",
        "qoder-cn",
        "doubao",
        "codex",
        "antigravity",
        "minimax",
        "deepseek",
        "4sapi",
        "hapi",
        "opencode-go",
    ]
    .into_iter()
    .map(str::to_string)
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn default_vault_items_cannot_be_edited_or_deleted() {
        let path = std::env::temp_dir().join(format!(
            "gt-runtime-vault-default-{}.db",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let rt = AppRuntime::open(&path).expect("open runtime");
        {
            let store = lock_rw(&rt.store);
            store
                .set_setting("vault_default_channel:4sapi", "default-1")
                .expect("mark default");
            store
                .vault_upsert(&VaultItem {
                    id: "default-1".into(),
                    platform: "4sapi".into(),
                    label: "默认密钥".into(),
                    hint: "••••".into(),
                    note: String::new(),
                    api_endpoint: String::new(),
                    website: String::new(),
                    api_kind: String::new(),
                    manual_models: String::new(),
                    created_at: 1,
                    updated_at: 1,
                })
                .expect("seed default item");
        }
        let delete = rt.vault_delete("default-1".into(), Vec::new(), true).await;
        assert!(delete.is_err());
        let save = rt
            .vault_save(VaultInput {
                id: Some("default-1".into()),
                platform: "4sapi".into(),
                label: "改名".into(),
                note: String::new(),
                api_endpoint: String::new(),
                website: String::new(),
                api_kind: String::new(),
                manual_models: String::new(),
                key: String::new(),
            })
            .await;
        assert!(save.is_err());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn find_unavailable_defaults_marks_only_missing_channel_credentials() {
        let mut defaults = HashMap::new();
        defaults.insert("v-4sapi".into(), "4sapi".into());
        defaults.insert("v-hapi".into(), "hapi".into());
        defaults.insert("v-go".into(), "opencode-go".into());
        let missing = find_unavailable_defaults(&defaults, |ch| ch == "hapi");
        assert_eq!(missing, vec!["v-4sapi".to_string(), "v-go".to_string()]);
    }
}
