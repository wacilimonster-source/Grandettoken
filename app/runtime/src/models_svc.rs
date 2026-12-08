//! 密钥箱统一模型目录服务：按具体密钥探测可用模型、24 小时缓存与接入三件套拼装。
//!
//! 严格遵守「只列当前密钥可用模型」口径：无有效密文或 `/v1/models` 失败时直接报错，
//! 绝不把 4SAPI 公开价目表模型当成可用模型列出。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use tokenscope_core::gateway::http::fetch_channel_models;
use tokenscope_core::gateway_proto::sources::host_of_url;
use tokenscope_core::gateway_proto::GatewaySourceKind;
use tokenscope_core::models::{self, ApiProtocol, ModelCache};
use tokenscope_core::secrets;
use tokenscope_core::store::VaultItem;
use tokenscope_core::vault;
use tokenscope_core::vault_models::{
    detect_adapter, effective_base_url, format_triple, resolve_model_endpoint, VaultModelAdapter,
    VaultModelCatalog, VaultModelRow,
};

use crate::{lock_rw, AppRuntime};

const CACHE_PREFIX: &str = "vault_models_v1:";
const CACHE_TTL: i64 = 86_400;

impl AppRuntime {
    /// 读取所有已缓存的密钥箱模型目录（仅返回库里仍存在的密钥条目，零网络请求）。
    pub async fn load_cached_vault_models(&self) -> HashMap<String, VaultModelCatalog> {
        let store = Arc::clone(&self.read_store);
        tokio::task::spawn_blocking(move || {
            let s = lock_rw(&store);
            let items = s.vault_list().unwrap_or_default();
            let mut out = HashMap::new();
            for item in items {
                let key = format!("{CACHE_PREFIX}{}", item.id);
                if let Ok(Some(raw)) = s.get_setting(&key) {
                    if let Ok(cat) = serde_json::from_str::<VaultModelCatalog>(&raw) {
                        out.insert(item.id, cat);
                    }
                }
            }
            out
        })
        .await
        .unwrap_or_default()
    }

    /// 按具体密钥箱条目拉取或读取 24h 缓存的可用模型目录。
    pub async fn vault_models(
        &self,
        vault_id: String,
        force: bool,
    ) -> Result<VaultModelCatalog, String> {
        let vid = vault_id.trim().to_string();
        if vid.is_empty() {
            return Err("密钥条目 ID 不能为空".into());
        }
        let item = {
            let store = Arc::clone(&self.read_store);
            let id = vid.clone();
            tokio::task::spawn_blocking(move || lock_rw(&store).vault_get(&id))
                .await
                .map_err(|e| format!("读取密钥信息失败: {e}"))??
                .ok_or_else(|| "密钥箱条目不存在".to_string())?
        };
        let key = self.read_vault_secret(&vid).await?;
        let key_fp = tokenscope_core::fetch::key_fp(&key);
        let adapter = detect_adapter(&item);
        let manual_ids = vault::parse_manual_models(&item.manual_models);
        let base_opt = effective_base_url(&item);
        if base_opt.is_none() && manual_ids.is_empty() {
            return Err("请先编辑此密钥并填写 API 端点（或手动补充常用模型）".into());
        }

        let cache_key = format!("{CACHE_PREFIX}{vid}");
        let now = tokenscope_core::fetch::now_ts();
        if !force {
            if let Some(cached) = self.read_cached_catalog(&cache_key).await {
                let fresh = now - cached.fetched_at < CACHE_TTL;
                let same_adapter = cached.adapter == adapter;
                let same_base = base_opt.as_deref().unwrap_or("") == cached.base_url
                    || adapter == VaultModelAdapter::FourSapi;
                let same_key = !cached.key_fp.is_empty() && cached.key_fp == key_fp;
                if fresh && same_adapter && same_base && same_key && manual_matches(&cached, &manual_ids) {
                    return Ok(cached);
                }
            }
        }

        let mut catalog = match base_opt {
            None => build_manual_only_catalog(&vid, adapter, now, &manual_ids),
            Some(base_url) => {
                self.fetch_live_catalog(&item, &key, adapter, &base_url, &manual_ids, now)
                    .await?
            }
        };
        catalog.key_fp = key_fp;

        let raw = serde_json::to_string(&catalog).map_err(|e| e.to_string())?;
        let store = Arc::clone(&self.store);
        tokio::task::spawn_blocking(move || lock_rw(&store).set_setting(&cache_key, &raw))
            .await
            .map_err(|e| format!("保存模型缓存失败: {e}"))??;
        Ok(catalog)
    }

    /// 后端现读密文并拼装接入三件套，密钥不常驻前端。
    pub async fn vault_copy_triple(
        &self,
        vault_id: String,
        model: String,
        proto: ApiProtocol,
        base_url: String,
        endpoint: String,
    ) -> Result<String, String> {
        let key = self.read_vault_secret(&vault_id).await?;
        Ok(format_triple(proto, &base_url, &endpoint, &model, &key))
    }

    async fn read_vault_secret(&self, vault_id: &str) -> Result<String, String> {
        let id = vault_id.to_string();
        let key = tokio::task::spawn_blocking(move || secrets::vault_get(&id))
            .await
            .map_err(|e| format!("读取密钥失败: {e}"))??
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty())
            .ok_or_else(|| "未配置密钥，无法获取可用模型".to_string())?;
        Ok(key)
    }

    async fn read_cached_catalog(&self, cache_key: &str) -> Option<VaultModelCatalog> {
        let store = Arc::clone(&self.read_store);
        let key = cache_key.to_string();
        tokio::task::spawn_blocking(move || {
            lock_rw(&store)
                .get_setting(&key)
                .ok()
                .flatten()
                .and_then(|s| serde_json::from_str::<VaultModelCatalog>(&s).ok())
        })
        .await
        .ok()
        .flatten()
    }

    async fn fetch_live_catalog(
        &self,
        item: &VaultItem,
        key: &str,
        adapter: VaultModelAdapter,
        base_url: &str,
        manual_ids: &[String],
        now: i64,
    ) -> Result<VaultModelCatalog, String> {
        let client = self.fetcher.http.clone();
        match adapter {
            VaultModelAdapter::FourSapi => {
                self.fetch_4sapi_catalog(&client, item, key, base_url, manual_ids, now)
                    .await
            }
            VaultModelAdapter::OpenCodeGo => {
                let def = models::find_source("opencode-go").ok_or("OpenCode Go 定义缺失")?;
                let (ids, host) = models::fetch_source_ids(&client, def, Some(key)).await?;
                Ok(build_id_catalog(
                    &item.id,
                    adapter,
                    now,
                    host,
                    base_url.to_string(),
                    &ids,
                    manual_ids,
                    None,
                ))
            }
            VaultModelAdapter::GeminiAiStudio => {
                let res = fetch_channel_models(
                    &client,
                    GatewaySourceKind::GeminiAiStudio,
                    base_url,
                    Some(key),
                    &BTreeMap::new(),
                )
                .await?;
                Ok(build_id_catalog(
                    &item.id,
                    adapter,
                    now,
                    res.host,
                    base_url.to_string(),
                    &res.fetched,
                    manual_ids,
                    res.probe_note,
                ))
            }
            VaultModelAdapter::AgentPlatform => {
                let res = fetch_channel_models(
                    &client,
                    GatewaySourceKind::AgentPlatform,
                    base_url,
                    Some(key),
                    &BTreeMap::new(),
                )
                .await?;
                Ok(build_id_catalog(
                    &item.id,
                    adapter,
                    now,
                    res.host,
                    base_url.to_string(),
                    &res.fetched,
                    manual_ids,
                    res.probe_note,
                ))
            }
            VaultModelAdapter::OpenAiCompat => {
                match fetch_channel_models(
                    &client,
                    GatewaySourceKind::OpenAiCompat,
                    base_url,
                    Some(key),
                    &BTreeMap::new(),
                )
                .await
                {
                    Ok(res) => Ok(build_id_catalog(
                        &item.id,
                        adapter,
                        now,
                        res.host,
                        base_url.to_string(),
                        &res.fetched,
                        manual_ids,
                        res.probe_note,
                    )),
                    Err(e) if !manual_ids.is_empty() => Ok(build_id_catalog(
                        &item.id,
                        adapter,
                        now,
                        host_of_url(base_url),
                        base_url.to_string(),
                        &[],
                        manual_ids,
                        Some(format!("自动拉取失败（{e}），仅显示手动模型")),
                    )),
                    Err(e) => Err(e),
                }
            }
        }
    }

    async fn fetch_4sapi_catalog(
        &self,
        client: &reqwest::Client,
        item: &VaultItem,
        key: &str,
        base_url: &str,
        manual_ids: &[String],
        now: i64,
    ) -> Result<VaultModelCatalog, String> {
        let mut hosts = Vec::new();
        let custom_host = host_of_url(base_url);
        if !custom_host.is_empty() {
            hosts.push(custom_host);
        }
        for h in models::source_hosts("4sapi") {
            if !hosts.iter().any(|x| x.eq_ignore_ascii_case(&h)) {
                hosts.push(h);
            }
        }
        // 严格要求：必须拿当前密钥拉取 /v1/models 成功，绝不把公开价目表当可用模型展示。
        let (usable_ids, usable_host) = models::fetch_usable(client, &hosts, key).await?;
        let effective_base = format!("https://{usable_host}/v1");

        // 尝试刷新公开价目表并同步回写 ModelCache，供网关台账估算 4SAPI 费用。
        let pricing_cat = match models::fetch_catalog(client, &hosts).await {
            Ok(fetched) => {
                let raw_str = serde_json::to_string(&fetched.raw).unwrap_or_default();
                let store = Arc::clone(&self.store);
                let cache_obj = ModelCache {
                    version: fetched.catalog.version.clone(),
                    fetched_at: now,
                    pricing: raw_str,
                    usable: usable_ids.clone(),
                    usable_at: now,
                    host: fetched.host.clone(),
                    usable_host: usable_host.clone(),
                    sources: HashMap::new(),
                };
                let _ = tokio::task::spawn_blocking(move || {
                    let s = lock_rw(&store);
                    let _ = cache_obj.save(&s);
                })
                .await;
                Some(fetched.catalog)
            }
            Err(_) => {
                let store = Arc::clone(&self.read_store);
                tokio::task::spawn_blocking(move || {
                    ModelCache::load(&lock_rw(&store)).and_then(|c| c.catalog().ok())
                })
                .await
                .ok()
                .flatten()
            }
        };

        let wanted_group = lock_rw(&self.config)
            .model_group
            .as_deref()
            .map(str::trim)
            .filter(|g| !g.is_empty())
            .map(str::to_string);

        Ok(build_4sapi_catalog(
            &item.id,
            now,
            usable_host,
            effective_base,
            &usable_ids,
            pricing_cat.as_ref(),
            wanted_group.as_deref(),
            manual_ids,
        ))
    }
}

fn manual_matches(cached: &VaultModelCatalog, manual_ids: &[String]) -> bool {
    let cached_manual: HashSet<&str> = cached
        .rows
        .iter()
        .filter(|r| r.manual)
        .map(|r| r.id.as_str())
        .collect();
    let expected: HashSet<&str> = manual_ids.iter().map(String::as_str).collect();
    // 若某个手动模型也在自动探测结果里，它不标 manual，因此只要求每个手动模型都在 rows 中。
    let all_present: HashSet<&str> = cached.rows.iter().map(|r| r.id.as_str()).collect();
    expected.iter().all(|m| all_present.contains(m))
        && cached_manual.iter().all(|m| expected.contains(m))
}

fn build_manual_only_catalog(
    vault_id: &str,
    adapter: VaultModelAdapter,
    now: i64,
    manual_ids: &[String],
) -> VaultModelCatalog {
    build_id_catalog(
        vault_id,
        adapter,
        now,
        String::new(),
        String::new(),
        &[],
        manual_ids,
        Some("未填写 API 端点，仅显示手动补充模型".into()),
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_4sapi_catalog(
    vault_id: &str,
    now: i64,
    host: String,
    base_url: String,
    usable_ids: &[String],
    pricing: Option<&models::Catalog>,
    wanted_group: Option<&str>,
    manual_ids: &[String],
) -> VaultModelCatalog {
    let group = pricing.map(|c| {
        wanted_group
            .map(str::to_string)
            .unwrap_or_else(|| c.default_group())
    });
    let mut rows = Vec::new();
    let mut seen = HashSet::new();
    for id in usable_ids {
        if !seen.insert(id.clone()) {
            continue;
        }
        let (proto, row_base, ep) =
            resolve_model_endpoint(VaultModelAdapter::FourSapi, &base_url, id);
        let mut row = VaultModelRow {
            id: id.clone(),
            api_protocol: proto,
            base_url: row_base,
            endpoint: ep,
            ..Default::default()
        };
        if let (Some(cat), Some(grp)) = (pricing, group.as_deref()) {
            if let Some(meta) = cat.find(id) {
                row.vendor = meta.vendor.clone();
                row.context = meta.context.clone();
                row.multimodal = Some(meta.multimodal);
                row.tags = meta.tags.clone();
                row.description = meta.description.clone();
                let p = models::price_of(meta, &cat.groups, grp);
                row.apply_price(&p);
            }
        }
        rows.push(row);
    }
    append_manual_rows(&mut rows, &mut seen, VaultModelAdapter::FourSapi, &base_url, manual_ids);
    let has_price = pricing.is_some();
    if has_price {
        rows.sort_by(|a, b| {
            b.price_rank()
                .partial_cmp(&a.price_rank())
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.id.cmp(&b.id))
        });
    } else {
        rows.sort_by(|a, b| a.id.cmp(&b.id));
    }
    VaultModelCatalog {
        vault_id: vault_id.to_string(),
        adapter: VaultModelAdapter::FourSapi,
        fetched_at: now,
        host,
        base_url,
        has_price,
        key_fp: String::new(),
        note: None,
        rows,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_id_catalog(
    vault_id: &str,
    adapter: VaultModelAdapter,
    now: i64,
    host: String,
    base_url: String,
    fetched_ids: &[String],
    manual_ids: &[String],
    note: Option<String>,
) -> VaultModelCatalog {
    let mut rows = Vec::new();
    let mut seen = HashSet::new();
    for id in fetched_ids {
        if !seen.insert(id.clone()) {
            continue;
        }
        let (proto, row_base, ep) = resolve_model_endpoint(adapter, &base_url, id);
        rows.push(VaultModelRow {
            id: id.clone(),
            api_protocol: proto,
            base_url: row_base,
            endpoint: ep,
            ..Default::default()
        });
    }
    append_manual_rows(&mut rows, &mut seen, adapter, &base_url, manual_ids);
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    VaultModelCatalog {
        vault_id: vault_id.to_string(),
        adapter,
        fetched_at: now,
        host,
        base_url,
        has_price: false,
        key_fp: String::new(),
        note,
        rows,
    }
}

fn append_manual_rows(
    rows: &mut Vec<VaultModelRow>,
    seen: &mut HashSet<String>,
    adapter: VaultModelAdapter,
    base_url: &str,
    manual_ids: &[String],
) {
    for id in manual_ids {
        if !seen.insert(id.clone()) {
            continue;
        }
        let (proto, row_base, ep) = resolve_model_endpoint(adapter, base_url, id);
        rows.push(VaultModelRow {
            id: id.clone(),
            api_protocol: proto,
            base_url: row_base,
            endpoint: ep,
            manual: true,
            ..Default::default()
        });
    }
}

#[cfg(test)]
#[path = "models_svc_tests.rs"]
mod tests;
