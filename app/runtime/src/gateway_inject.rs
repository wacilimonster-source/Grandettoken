//! 本地网关客户端接入：单客户端与批量预览/写入/移除、保护闸与注入台账。

use std::sync::Arc;

use tokenscope_core::fetch::now_ts;
use tokenscope_core::gateway::{all_channel_models, effective_models, lock as gw_lock};
use tokenscope_core::gateway_proto::retired_model_hint;
use tokenscope_core::inject::{
    self, apply_gateway, preview_gateway, remove_gateway, Client, GatewayInjectSpec, InjectRecord,
    Opts, Preview, Report,
};

use crate::{lock_rw, AppRuntime};

const GATEWAY_CLI_CLIENTS: [Client; 3] = [Client::ClaudeCode, Client::Codex, Client::OpenCode];

impl AppRuntime {
    /// 注入前从网关真实取访问密钥，不能用 UI 里可能尚未“显示”的缓存空串。
    pub async fn gateway_inject_secret(&self) -> Result<String, String> {
        self.gateway()?.access_secret(false).await
    }

    async fn resolve_gateway_inject_spec(
        &self,
        model: &str,
        fallback_model: Option<&str>,
    ) -> Result<GatewayInjectSpec, String> {
        let g = self.gateway()?;
        let chosen = pick_model(model, fallback_model)?;
        if let Some(message) = retired_model_hint(chosen) {
            if !g.has_published_model(chosen) {
                return Err(message.into());
            }
        }
        let port = gw_lock(&g.inner).settings.port;
        let token = g.access_secret(false).await?;
        Ok(GatewayInjectSpec::new(port, &token, chosen))
    }

    /// 单客户端网关接入预览（纯读，绝不写盘）。
    pub async fn gateway_inject_preview_client(
        &self,
        client: &str,
        model: &str,
        fallback_model: Option<&str>,
    ) -> Result<Vec<Preview>, String> {
        let c = parse_client(client)?;
        let spec = self.resolve_gateway_inject_spec(model, fallback_model).await?;
        let opts = client_opts(&lock_rw(&self.config), c);
        tokio::task::spawn_blocking(move || Ok(preview_gateway(c, &spec, &opts)))
            .await
            .map_err(|e| format!("生成写入预告失败: {e}"))?
    }

    /// 单客户端网关接入写入：受全局 `acquire_injecting` 保护闸约束并写台账。
    pub async fn gateway_inject_apply_client(
        &self,
        client: &str,
        model: &str,
        fallback_model: Option<&str>,
    ) -> Result<Vec<Report>, String> {
        let c = parse_client(client)?;
        let guard = self.acquire_injecting()?;
        let spec = self.resolve_gateway_inject_spec(model, fallback_model).await?;
        let opts = client_opts(&lock_rw(&self.config), c);
        let store = Arc::clone(&self.store);
        guard.run_blocking(move || {
            let mut reports = apply_gateway(c, &spec, &opts)?;
            record_gateway_log(&store, &spec.model_id, false, &mut reports);
            Ok(reports)
        })
        .await
        .map_err(|e| format!("写入本地网关配置失败: {e}"))?
    }

    /// 单客户端断开/移除本地网关接入：受保护闸约束并写台账。
    pub async fn gateway_inject_remove_client(&self, client: &str) -> Result<Vec<Report>, String> {
        let c = parse_client(client)?;
        let guard = self.acquire_injecting()?;
        let g = self.gateway()?;
        let (port, fallback) = {
            let inner = gw_lock(&g.inner);
            let model = inner
                .settings
                .channels
                .iter()
                .find_map(|ch| {
                    effective_models(ch)
                        .into_iter()
                        .next()
                        .or_else(|| all_channel_models(ch).into_iter().next())
                        .map(|m| tokenscope_core::gateway::model_id(ch, &m))
                })
                .unwrap_or_default();
            (inner.settings.port, model)
        };
        let token = g.access_secret(false).await?;
        let prefix = lock_rw(&self.config).selection_prefix.clone();
        let store = Arc::clone(&self.store);
        guard.run_blocking(move || {
            let models = gateway_models_in_client(c, &prefix, &fallback);
            let mut out = Vec::new();
            for model_id in models {
                let spec = GatewayInjectSpec::new(port, &token, &model_id);
                let mut reports = remove_gateway(c, &spec)?;
                record_gateway_log(&store, &spec.model_id, true, &mut reports);
                out.append(&mut reports);
            }
            Ok(out)
        })
        .await
        .map_err(|e| format!("移除本地网关配置失败: {e}"))?
    }

    /// 把已上架模型接入 Claude Code / Codex / OpenCode：只写本地网关地址与访问密钥。
    pub fn gateway_inject_preview(
        &self,
        port: u16,
        api_key: String,
        model: String,
    ) -> Vec<Preview> {
        let cfg = lock_rw(&self.config);
        let spec = GatewayInjectSpec::new(port, &api_key, &model);
        let mut out = Vec::new();
        for client in GATEWAY_CLI_CLIENTS {
            out.extend(preview_gateway(client, &spec, &client_opts(&cfg, client)));
        }
        out
    }

    pub fn gateway_inject_apply(&self, port: u16, api_key: String, model: String) -> Vec<Report> {
        let _guard = match self.acquire_injecting() {
            Ok(guard) => guard,
            Err(e) => return blocked_cli_reports(&e),
        };
        let cfg = lock_rw(&self.config).clone();
        let spec = GatewayInjectSpec::new(port, &api_key, &model);
        let mut out = Vec::new();
        for client in GATEWAY_CLI_CLIENTS {
            match apply_gateway(client, &spec, &client_opts(&cfg, client)) {
                Ok(mut reports) => out.append(&mut reports),
                Err(e) => out.push(err_report(client, e)),
            }
        }
        record_gateway_log(&self.store, &spec.model_id, false, &mut out);
        out
    }

    pub fn gateway_inject_remove(&self, port: u16, api_key: String, model: String) -> Vec<Report> {
        let _guard = match self.acquire_injecting() {
            Ok(guard) => guard,
            Err(e) => return blocked_cli_reports(&e),
        };
        let spec = GatewayInjectSpec::new(port, &api_key, &model);
        let mut out = Vec::new();
        for client in GATEWAY_CLI_CLIENTS {
            match remove_gateway(client, &spec) {
                Ok(mut reports) => out.append(&mut reports),
                Err(e) => out.push(err_report(client, e)),
            }
        }
        record_gateway_log(&self.store, &spec.model_id, true, &mut out);
        out
    }

    pub async fn gateway_inject_preview_live(
        &self,
        port: u16,
        model: String,
    ) -> Result<Vec<Preview>, String> {
        let key = self.gateway_inject_secret().await?;
        Ok(self.gateway_inject_preview(port, key, model))
    }

    pub async fn gateway_inject_apply_live(
        &self,
        port: u16,
        model: String,
    ) -> Result<Vec<Report>, String> {
        let key = self.gateway_inject_secret().await?;
        Ok(self.gateway_inject_apply(port, key, model))
    }

    pub async fn gateway_inject_remove_live(
        &self,
        port: u16,
        model: String,
    ) -> Result<Vec<Report>, String> {
        let key = self.gateway_inject_secret().await?;
        Ok(self.gateway_inject_remove(port, key, model))
    }

    /// 外部改写漂移：注入后用户又手动改过的条目。
    pub fn gateway_drift(&self) -> Vec<String> {
        inject::drift_all()
            .into_iter()
            .map(|(client, label, msg)| format!("{label}（{client}）：{msg}"))
            .collect()
    }
}

fn parse_client(client: &str) -> Result<Client, String> {
    Client::parse(client).ok_or_else(|| format!("未知客户端: {client}"))
}

fn pick_model<'a>(model: &'a str, fallback: Option<&'a str>) -> Result<&'a str, String> {
    let primary = model.trim();
    if !primary.is_empty() {
        return Ok(primary);
    }
    if let Some(fb) = fallback.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(fb);
    }
    Err("请选择要接入的网关模型".into())
}

fn client_opts(cfg: &tokenscope_core::config::Config, client: Client) -> Opts {
    Opts {
        selection_prefix: cfg.selection_prefix.get(client.id()).cloned(),
        trae_auto_select: cfg.trae_auto_select,
    }
}

fn gateway_models_in_client(
    client: Client,
    prefix: &std::collections::HashMap<String, String>,
    fallback: &str,
) -> Vec<String> {
    let mut models: Vec<String> = inject::state(prefix)
        .into_iter()
        .find(|s| s.client == client.id())
        .map(|s| {
            s.models
                .into_iter()
                .filter(|m| m.source == "gateway" && !m.id.trim().is_empty())
                .map(|m| m.id)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    models.sort();
    models.dedup();
    if models.is_empty() {
        models.push(fallback.to_string());
    }
    models
}

fn err_report(client: Client, message: String) -> Report {
    Report {
        client: client.id().into(),
        label: client.label().into(),
        error: Some(message),
        ..Default::default()
    }
}

fn blocked_cli_reports(message: &str) -> Vec<Report> {
    GATEWAY_CLI_CLIENTS
        .iter()
        .map(|c| err_report(*c, message.to_string()))
        .collect()
}

fn record_gateway_log(
    store: &Arc<std::sync::Mutex<tokenscope_core::store::Store>>,
    model: &str,
    is_remove: bool,
    reports: &mut [Report],
) {
    let s = lock_rw(store);
    for r in reports.iter_mut() {
        if r.error.is_some() || r.backup_path.is_empty() {
            continue;
        }
        let rec = InjectRecord {
            backup_ok: true,
            stamp: r.stamp.clone(),
            at: now_ts(),
            client: r.client.clone(),
            label: r.label.clone(),
            model: model.to_string(),
            backup: r.backup.clone(),
            backup_path: r.backup_path.clone(),
            added: if is_remove { 0 } else { r.added },
            updated: if is_remove { 0 } else { r.updated },
            removed: r.removed,
            selected: if is_remove { false } else { r.selected },
        };
        if let Err(e) = inject::push_log(&s, rec) {
            r.notes.push(format!(
                "台账没写进去:{e} —— 这次{}以后可能无法从界面回滚,备份目录仍在 {}",
                if is_remove { "取消写入" } else { "写入" },
                r.backup
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn open_test_rt(name: &str) -> (Arc<AppRuntime>, std::path::PathBuf) {
        let path = std::env::temp_dir().join(format!(
            "gt-rt-gw-inj-{name}-{}.db",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        (AppRuntime::open(&path).expect("open runtime"), path)
    }

    #[test]
    fn pick_model_uses_primary_then_fallback() {
        assert_eq!(pick_model("a/m1", Some("b/m2")).unwrap(), "a/m1");
        assert_eq!(pick_model("  ", Some(" b/m2 ")).unwrap(), "b/m2");
        assert!(pick_model("", None).is_err());
        assert!(pick_model(" ", Some("  ")).is_err());
    }

    #[tokio::test]
    async fn client_methods_reject_unknown_client() {
        let (rt, path) = open_test_rt("guard");
        assert!(rt
            .gateway_inject_preview_client("not-a-client", "ch/m1", None)
            .await
            .is_err());
        assert!(rt
            .gateway_inject_apply_client("not-a-client", "ch/m1", None)
            .await
            .is_err());
        assert!(rt
            .gateway_inject_remove_client("not-a-client")
            .await
            .is_err());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn record_gateway_log_persists_apply_and_remove_entries() {
        let (rt, path) = open_test_rt("log");
        let mut reports = vec![
            Report {
                client: "codex".into(),
                label: "Codex".into(),
                stamp: "20261204-120000".into(),
                backup: "bk1".into(),
                backup_path: "C:/fake/bk1".into(),
                added: 1,
                updated: 0,
                removed: 0,
                selected: true,
                ..Default::default()
            },
            Report {
                client: "codex".into(),
                label: "Codex".into(),
                stamp: "20261204-120001".into(),
                backup: "bk2".into(),
                backup_path: "C:/fake/bk2".into(),
                error: Some("failed".into()),
                ..Default::default()
            },
        ];
        record_gateway_log(&rt.store, "ch/gpt-5", false, &mut reports);
        let log = rt.inject_log();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].client, "codex");
        assert_eq!(log[0].model, "ch/gpt-5");
        assert_eq!(log[0].added, 1);
        let _ = std::fs::remove_file(&path);
    }
}
