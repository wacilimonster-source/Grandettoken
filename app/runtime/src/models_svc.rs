//! 模型目录与客户端注入：价目表缓存、注入预览/应用/移除与台账。

use std::sync::Arc;

use serde_json::Value;
use tokenscope_core::inject::{self, Client, ModelSpec, Opts};
use tokenscope_core::models;
use tokenscope_core::secrets;

use crate::{lock_rw, AppRuntime};

const CACHE_PREFIX: &str = "model_catalog_v2";
const CACHE_TTL: i64 = 86_400;

impl AppRuntime {
    /// 价目表：24h 缓存；`force` 强制重取。
    ///
    /// 4SAPI 有公开价目表 + 按密钥的 `/v1/models`；Hapi / OpenCode Go 只有 id 列表。
    /// 后者不能走 `fetch_catalog`（没有 pricing_path），否则永远报“没有公开价目表”。
    pub async fn model_catalog(&self, source: String, force: bool) -> Result<Value, String> {
        let Some(def) = models::find_source(&source) else {
            return Err(format!("未知模型来源：{source}"));
        };
        let cfg = lock_rw(&self.config).clone();
        let wanted_group = cfg
            .model_group
            .as_deref()
            .map(str::trim)
            .filter(|g| !g.is_empty());
        let key = format!("{CACHE_PREFIX}:{source}");
        if !force {
            if let Some(raw) = lock_rw(&self.read_store).get_setting(&key).ok().flatten() {
                if let Ok(cached) = serde_json::from_str::<Value>(&raw) {
                    let at = cached
                        .get("fetchedAt")
                        .or_else(|| cached.get("at"))
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0);
                    let group_ok = def.pricing_path.is_none()
                        || wanted_group.is_none()
                        || cached.get("siteGroup").and_then(|v| v.as_str()) == wanted_group;
                    if group_ok
                        && cached.get("rows").is_some()
                        && tokenscope_core::fetch::now_ts() - at < CACHE_TTL
                    {
                        return Ok(cached);
                    }
                }
            }
        }
        let client = self.fetcher.http.clone();
        let now = tokenscope_core::fetch::now_ts();
        let out = if def.pricing_path.is_none() {
            // 只有 id 列表的来源：列表给什么就是什么，没有价、没有标签。
            let key = self.source_key(def.id).await?;
            let (ids, host) = models::fetch_source_ids(&client, def, key.as_deref()).await?;
            build_id_catalog_payload(def, now, host, &ids, key.is_some())
        } else {
            let hosts = models::source_hosts(def.id);
            let fetched = models::fetch_catalog(&client, &hosts).await?;
            let mut catalog = fetched.catalog;
            let key = self.source_key(def.id).await?;
            let mut usable_at = 0;
            let mut usable_host: Option<String> = None;
            let mut usable_error = None;
            if let Some(k) = key.as_deref() {
                match models::fetch_usable(&client, &hosts, k).await {
                    Ok((ids, host)) => {
                        catalog.mark_usable(&ids);
                        usable_at = tokenscope_core::fetch::now_ts();
                        usable_host = Some(host);
                    }
                    Err(e) => usable_error = Some(e),
                }
            }
            let group = wanted_group
                .map(str::to_string)
                .unwrap_or_else(|| catalog.default_group());
            let endpoint = resolve_source_endpoint(
                &cfg,
                def,
                &fetched.host,
                usable_host.as_deref(),
                usable_at,
            );
            build_priced_catalog_payload(
                def,
                &catalog,
                &group,
                &fetched.host,
                &endpoint,
                now,
                usable_at,
                key.is_some(),
                usable_error,
                fetched.raw,
            )
        };
        let raw = serde_json::to_string(&out).map_err(|e| e.to_string())?;
        let store = Arc::clone(&self.store);
        let cache_key = key;
        tokio::task::spawn_blocking(move || lock_rw(&store).set_setting(&cache_key, &raw))
            .await
            .map_err(|e| format!("保存模型缓存失败: {e}"))??;
        Ok(out)
    }

    /// 来源密钥（凭据管理器是外部 RPC，下沉到阻塞任务）。
    async fn source_key(&self, id: &str) -> Result<Option<String>, String> {
        let id = id.to_string();
        let key = tokio::task::spawn_blocking(move || secrets::channel_key(&id))
            .await
            .map_err(|e| format!("读取密钥失败: {e}"))?
            .map_err(|e| format!("凭据库读取失败: {e}"))?;
        Ok(key.filter(|k| !k.trim().is_empty()))
    }

    pub async fn reveal_source_key(&self, source: String) -> Result<String, String> {
        self.source_key(&source)
            .await?
            .ok_or_else(|| format!("{source} 尚未配置密钥"))
    }

    pub fn inject_states(&self) -> Vec<inject::ClientState> {
        // 扫进程与客户端文件时不占配置锁，避免后台检测又挡住界面取配置。
        let learned = lock_rw(&self.config).selection_prefix.clone();
        inject::state(&learned)
    }

    fn resolve_inject_clients(target: Option<&str>) -> Vec<Client> {
        Client::ALL
            .into_iter()
            .filter(|c| !matches!(c, Client::ClaudeCode | Client::Codex | Client::OpenCode))
            .filter(|c| target.is_none_or(|t| t == c.id()))
            .collect()
    }

    pub fn inject_preview(&self, spec: ModelSpec) -> Vec<inject::Preview> {
        self.inject_preview_for(spec, None)
    }

    pub fn inject_preview_for(&self, spec: ModelSpec, target: Option<&str>) -> Vec<inject::Preview> {
        let cfg = lock_rw(&self.config);
        let clients = Self::resolve_inject_clients(target);
        let mut out = Vec::new();
        for client in clients {
            let opts = Opts {
                selection_prefix: cfg.selection_prefix.get(client.id()).cloned(),
                trae_auto_select: false,
            };
            out.extend(inject::preview(client, &spec, &opts));
        }
        out
    }

    pub fn inject_apply(&self, spec: ModelSpec) -> Vec<inject::Report> {
        self.inject_apply_for(spec, None)
    }

    pub fn inject_apply_for(&self, spec: ModelSpec, target: Option<&str>) -> Vec<inject::Report> {
        let clients = Self::resolve_inject_clients(target);
        // 更新中拒绝写入；同一时刻只允许一处注入（Drop 自动复位）。
        let _guard = match self.acquire_injecting() {
            Ok(guard) => guard,
            Err(e) => return blocked_reports(&clients, &e),
        };
        let cfg = lock_rw(&self.config).clone();
        let mut out = Vec::new();
        for client in &clients {
            let opts = Opts {
                selection_prefix: cfg.selection_prefix.get(client.id()).cloned(),
                trae_auto_select: false,
            };
            match inject::apply(*client, &spec, &opts) {
                Ok(mut reports) => out.append(&mut reports),
                Err(e) => out.push(inject::Report {
                    client: client.id().into(),
                    label: client.label().into(),
                    error: Some(e),
                    ..Default::default()
                }),
            }
        }
        let store = lock_rw(&self.store);
        record_inject_log(&store, &spec.id, &mut out);
        out
    }

    pub fn inject_remove(&self, spec: ModelSpec) -> Vec<inject::Report> {
        self.inject_remove_for(spec, None)
    }

    pub fn inject_remove_for(&self, spec: ModelSpec, target: Option<&str>) -> Vec<inject::Report> {
        let clients = Self::resolve_inject_clients(target);
        let _guard = match self.acquire_injecting() {
            Ok(guard) => guard,
            Err(e) => return blocked_reports(&clients, &e),
        };
        let mut out = Vec::new();
        for client in &clients {
            match inject::remove(*client, &spec) {
                Ok(mut reports) => out.append(&mut reports),
                Err(e) => out.push(inject::Report {
                    client: client.id().into(),
                    label: client.label().into(),
                    error: Some(e),
                    ..Default::default()
                }),
            }
        }
        let store = lock_rw(&self.store);
        record_inject_log(&store, &spec.id, &mut out);
        out
    }

    pub fn inject_log(&self) -> Vec<inject::InjectRecord> {
        inject::load_log(&lock_rw(&self.read_store))
    }

    /// 客户端回滚与接入写入共用互斥闸，避免备份和恢复交错。
    pub async fn inject_rollback(&self, backup_path: String) -> Result<String, String> {
        let guard = self.acquire_injecting()?;
        guard.run_blocking(move || {
            inject::restore_client_backup(std::path::Path::new(backup_path.trim()))
        })
        .await
        .map_err(|e| format!("回滚任务失败: {e}"))?
    }

    pub fn model_spec(
        &self,
        source: String,
        model: String,
        base_url: String,
        vault_id: String,
    ) -> Result<ModelSpec, String> {
        let key = if vault_id.trim().is_empty() {
            tokenscope_core::secrets::channel_key(&source)?.unwrap_or_default()
        } else {
            tokenscope_core::secrets::vault_get(vault_id.trim())?
                .ok_or_else(|| "密钥箱条目不存在".to_string())?
        };
        if key.trim().is_empty() {
            return Err("该来源未配置默认密钥，请先在渠道管理填写或在下方选一把密钥箱密钥".into());
        }
        Ok(ModelSpec::new(&source, &model, &base_url, &key, None, false)
            .with_api_protocol(models::api_protocol(&source, &model)))
    }
}

fn blocked_reports(clients: &[Client], message: &str) -> Vec<inject::Report> {
    clients
        .iter()
        .map(|c| inject::Report {
            client: c.id().into(),
            label: c.label().into(),
            error: Some(message.to_string()),
            ..Default::default()
        })
        .collect()
}

/// 逐条写入台账：真实的客户端与备份路径，回滚按钮才找得到目录。
fn record_inject_log(
    store: &tokenscope_core::store::Store,
    model: &str,
    reports: &mut [inject::Report],
) {
    for r in reports.iter_mut() {
        // 没写成、或本来就没动盘：没有可回滚的东西，别塞空备份路径。
        if r.error.is_some() || r.backup_path.is_empty() {
            continue;
        }
        let rec = inject::InjectRecord {
            backup_ok: true,
            stamp: r.stamp.clone(),
            at: tokenscope_core::fetch::now_ts(),
            client: r.client.clone(),
            label: r.label.clone(),
            model: model.to_string(),
            backup: r.backup.clone(),
            backup_path: r.backup_path.clone(),
            added: r.added,
            updated: r.updated,
            removed: r.removed,
            selected: r.selected,
        };
        if let Err(e) = inject::push_log(store, rec) {
            r.notes.push(format!(
                "台账没写进去:{e} —— 这次写入以后可能无法从界面回滚,备份目录仍在 {}",
                r.backup
            ));
        }
    }
}

fn resolve_source_endpoint(
    cfg: &tokenscope_core::config::Config,
    def: &models::SourceDef,
    host: &str,
    usable_host: Option<&str>,
    usable_at: i64,
) -> String {
    if def.id != "4sapi" {
        return def.base_url.to_string();
    }
    if let Some(u) = cfg.model_base_url.as_deref() {
        let t = u.trim().trim_end_matches('/');
        if !t.is_empty() {
            return t.to_string();
        }
    }
    if usable_at > 0 {
        if let Some(h) = usable_host.filter(|h| !h.trim().is_empty()) {
            return format!("https://{h}/v1");
        }
    }
    if !host.trim().is_empty() {
        return format!("https://{host}/v1");
    }
    def.base_url.to_string()
}

fn build_id_catalog_payload(
    def: &models::SourceDef,
    now: i64,
    host: String,
    ids: &[String],
    has_key: bool,
) -> Value {
    let rows_vec = models::rows_from_source_ids(def.id, ids, ids, true);
    let total = rows_vec.len();
    let usable_count = rows_vec.iter().filter(|r| r.usable == Some(true)).count();
    let row_views = models::row_views_of(rows_vec, &[], "");
    let catalog = serde_json::json!({
        "version": "",
        "autoGroups": [],
        "groups": [],
        "rows": row_views,
    });
    serde_json::json!({
        "at": now,
        "fetchedAt": now,
        "host": host,
        "endpoint": def.base_url,
        "baseUrl": def.base_url,
        "source": def.id,
        "sourceName": def.name,
        "hasPrice": false,
        "listPublic": def.list_public,
        "version": "",
        "group": "",
        "siteGroup": "",
        "groups": [],
        "usableAt": now,
        "hasKey": has_key,
        "usableError": Value::Null,
        "total": total,
        "chatCount": total,
        "usableCount": usable_count,
        "rows": row_views,
        "catalog": catalog,
        "raw": Value::Null,
    })
}

#[allow(clippy::too_many_arguments)]
fn build_priced_catalog_payload(
    def: &models::SourceDef,
    catalog: &models::Catalog,
    group: &str,
    host: &str,
    endpoint: &str,
    now: i64,
    usable_at: i64,
    has_key: bool,
    usable_error: Option<String>,
    raw: Value,
) -> Value {
    let row_views = models::row_views(catalog, group);
    let total = catalog.rows.len();
    let chat_count = catalog.chat_count();
    let usable_count = catalog
        .rows
        .iter()
        .filter(|r| r.usable == Some(true))
        .count();
    let catalog_view = serde_json::json!({
        "version": catalog.version,
        "autoGroups": catalog.auto_groups,
        "groups": catalog.groups,
        "rows": row_views,
    });
    serde_json::json!({
        "at": now,
        "fetchedAt": now,
        "host": host,
        "endpoint": endpoint,
        "baseUrl": endpoint,
        "source": def.id,
        "sourceName": def.name,
        "hasPrice": true,
        "listPublic": def.list_public,
        "version": catalog.version,
        "group": group,
        "siteGroup": group,
        "groups": catalog.groups,
        "usableAt": usable_at,
        "hasKey": has_key,
        "usableError": usable_error,
        "total": total,
        "chatCount": chat_count,
        "usableCount": usable_count,
        "rows": row_views,
        "catalog": catalog_view,
        "raw": raw,
    })
}

#[cfg(test)]
#[path = "models_svc_tests.rs"]
mod tests;
