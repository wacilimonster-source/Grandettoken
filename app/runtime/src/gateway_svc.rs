//! 本地模型网关运行时：托管 core::gateway::Gateway，暴露发布/启停/联调/台账。

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokenscope_core::gateway::http::{
    run_test_chat, ChatTestResult,
};
use tokenscope_core::gateway::http::GatewayDiagEntry;
use tokenscope_core::gateway::{
    all_channel_models, lock as gw_lock, Gateway, Settings,
};
use tokenscope_core::gateway_proto::{GatewaySourceKind, OpenAiWire};

use crate::AppRuntime;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishInput {
    #[serde(default)]
    pub channel_id: Option<String>,
    #[serde(default)]
    pub vault_id: String,
    #[serde(default)]
    pub no_upstream_key: Option<bool>,
    pub source: String,
    #[serde(default)]
    pub wire: Option<OpenAiWire>,
    #[serde(default)]
    pub template: Option<String>,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub save_endpoint_to_vault: Option<bool>,
    pub alias: String,
    #[serde(default)]
    pub system_proxy: Option<bool>,
    #[serde(default)]
    pub manual_models: Option<Vec<String>>,
    #[serde(default)]
    pub custom_headers: Option<BTreeMap<String, String>>,
    #[serde(default)]
    pub thinking_mode: Option<String>,
    #[serde(default)]
    pub thought_policy: Option<String>,
    #[serde(default)]
    pub safety_policy: Option<String>,
    #[serde(default)]
    pub vertex_location: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInput {
    pub channel_id: String,
    #[serde(default)]
    pub wire: Option<OpenAiWire>,
    #[serde(default)]
    pub vault_id: Option<String>,
    #[serde(default)]
    pub no_upstream_key: Option<bool>,
    #[serde(default)]
    pub template: Option<String>,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub alias: Option<String>,
    #[serde(default)]
    pub system_proxy: Option<bool>,
    #[serde(default)]
    pub manual_models: Option<Vec<String>>,
    #[serde(default, alias = "model_whitelist", alias = "modelWhitelist", deserialize_with = "double_option")]
    pub allowed_models: Option<Option<Vec<String>>>,
    #[serde(default)]
    pub custom_headers: Option<BTreeMap<String, String>>,
    #[serde(default)]
    pub thinking_mode: Option<String>,
    #[serde(default)]
    pub thought_policy: Option<String>,
    #[serde(default)]
    pub safety_policy: Option<String>,
    #[serde(default)]
    pub vertex_location: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayStatus {
    pub running: bool,
    pub revision: u64,
    pub startup_error: Option<String>,
    pub settings: Settings,
    pub lan_ips: Vec<String>,
    pub sync_pending: bool,
    pub sync_error: Option<String>,
}

impl std::fmt::Debug for GatewayStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GatewayStatus")
            .field("running", &self.running)
            .field("revision", &self.revision)
            .field("port", &self.settings.port)
            .field("channels", &self.settings.channels.len())
            .field("startup_error", &self.startup_error)
            .finish()
    }
}

impl AppRuntime {
    pub fn gateway(&self) -> Result<Arc<Gateway>, String> {
        self.gateway_slot
            .get_or_init(|| Gateway::new(Arc::clone(&self.store)).map(Arc::new))
            .clone()
    }

    pub fn gateway_running(&self) -> bool {
        self.gateway_running.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn set_gateway_running(&self, running: bool) {
        self.gateway_running
            .store(running, std::sync::atomic::Ordering::Relaxed);
        self.publish_service_status();
    }

    fn publish_service_status(&self) {
        let gw = self.gateway().ok();
        let (port, err) = gw
            .as_ref()
            .map(|g| {
                let inner = gw_lock(&g.inner);
                (inner.settings.port, inner.startup_error.clone())
            })
            .unwrap_or((0, Some("本地网关未初始化".into())));
        let running = self.gateway_running();
        self.modify_snapshot(|snap| {
            snap.services.gateway_running = running;
            snap.services.gateway_port = port;
            snap.services.gateway_startup_error = err;
        });
    }

    pub fn gateway_status(&self) -> Result<GatewayStatus, String> {
        let g = self.gateway()?;
        let inner = gw_lock(&g.inner);
        Ok(GatewayStatus {
            running: self.gateway_running(),
            revision: inner.config_revision,
            startup_error: inner.startup_error.clone(),
            settings: inner.settings.clone(),
            lan_ips: crate::gateway_test::collect_lan_ips(),
            sync_pending: inner.sync_state.pending,
            sync_error: inner.sync_state.error.clone(),
        })
    }

    /// 启动阶段按持久化开关拉起上次保存的网关配置；关闭或配置损坏时跳过。
    pub fn spawn_gateway_autostart(self: &Arc<Self>) {
        if self.config_broken.load(std::sync::atomic::Ordering::Relaxed)
            || !self.get_config().gateway_autostart
        {
            return;
        }
        self.spawn_gateway_start_saved();
    }

    /// 无条件按已保存的网关配置异步拉起服务（供自启与更新失败恢复共用）。
    pub fn spawn_gateway_start_saved(self: &Arc<Self>) {
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let rt = Arc::clone(self);
        handle.spawn(async move {
            let Ok(g) = rt.gateway() else { return };
            let (port, lan, auth) = {
                let inner = gw_lock(&g.inner);
                (inner.settings.port, inner.settings.lan, inner.settings.auth)
            };
            if let Err(e) = g.start(port, lan, auth).await {
                gw_lock(&g.inner).startup_error = Some(e);
                rt.publish_service_status();
            } else {
                rt.set_gateway_running(true);
            }
        });
    }

    pub async fn gateway_start(&self, port: u16, lan: bool, auth: bool) -> Result<(), String> {
        let g = self.gateway()?;
        g.start(port, lan, auth).await?;
        self.set_gateway_running(true);
        Ok(())
    }

    pub async fn gateway_stop(&self) -> Result<(), String> {
        let g = self.gateway()?;
        let res = g.stop().await;
        // 监听任务已停止，无论账本落盘尾刷是否报错都要清掉运行态标记（R3-P3-07）。
        self.set_gateway_running(false);
        res
    }

    pub async fn gateway_restart(&self, port: u16, lan: bool, auth: bool) -> Result<(), String> {
        let g = self.gateway()?;
        g.restart(port, lan, auth).await?;
        self.set_gateway_running(true);
        Ok(())
    }

    pub async fn gateway_secret(&self, rotate: bool) -> Result<String, String> {
        self.gateway()?.access_secret(rotate).await
    }

    /// 修改端口/局域网/鉴权：写 Settings 并提交，运行中需要重启才生效。
    pub fn gateway_configure(&self, port: u16, lan: bool, auth: bool) -> Result<(), String> {
        let g = self.gateway()?;
        let mut inner = gw_lock(&g.inner);
        let mut next = inner.settings.clone();
        next.port = port;
        next.lan = lan;
        next.auth = auth;
        g.commit_settings(&mut inner, next)?;
        drop(inner);
        self.publish_service_status();
        Ok(())
    }

    pub async fn gateway_refresh_channel(&self, id: String) -> Result<bool, String> {
        self.gateway()?.refresh_channel(&id).await
    }

    pub fn gateway_unpublish(&self, id: String) -> Result<GatewayStatus, String> {
        let g = self.gateway()?;
        let mut inner = gw_lock(&g.inner);
        let revision = inner.config_revision;
        let mut next = inner.settings.clone();
        next.channels.retain(|c| c.channel_id != id);
        g.commit_publish(&mut inner, revision, next, None, None)?;
        drop(inner);
        self.gateway_status()
    }

    pub fn gateway_save_masking(&self, masking: tokenscope_core::gateway_proto::masking::MaskingSettings) -> Result<(), String> {
        let g = self.gateway()?;
        let mut inner = gw_lock(&g.inner);
        let mut next = inner.settings.clone();
        next.masking = masking;
        g.commit_settings(&mut inner, next)
    }

    pub fn gateway_diagnostics(&self) -> Result<Vec<GatewayDiagEntry>, String> {
        let g = self.gateway()?;
        let inner = gw_lock(&g.inner);
        Ok(inner.diagnostics.iter().cloned().collect())
    }

    pub fn gateway_clear_diagnostics(&self) -> Result<(), String> {
        let g = self.gateway()?;
        let mut inner = gw_lock(&g.inner);
        inner.diagnostics.clear();
        Ok(())
    }

    pub async fn gateway_test_chat(
        &self,
        channel_id: String,
        model: String,
        prompt: String,
        stream: bool,
        include_reasoning: bool,
        reasoning_effort: Option<String>,
    ) -> Result<ChatTestResult, String> {
        let g = self.gateway()?;
        let channel = gw_lock(&g.inner)
            .settings
            .channels
            .iter()
            .find(|c| c.channel_id == channel_id)
            .cloned()
            .ok_or("渠道不存在")?;
        let stripped = model
            .strip_prefix(&format!("{}/", channel.alias))
            .unwrap_or(&model)
            .to_string();
        if stripped.trim().is_empty() {
            return Err("请选择测试模型".into());
        }
        let prompt = if prompt.trim().is_empty() {
            "请用一句中文打个招呼。".to_string()
        } else {
            prompt
        };
        let gw = Arc::clone(&g);
        let handle = tokio::spawn(async move {
            run_test_chat(
                &gw,
                channel,
                stripped,
                prompt,
                stream,
                include_reasoning,
                reasoning_effort,
            )
            .await
        });
        let test_id = {
            let mut inner = gw_lock(&g.inner);
            if let Some((_, prev)) = inner.test_chat_abort.take() {
                prev.abort();
            }
            let id = inner.next_test_id;
            inner.next_test_id += 1;
            inner.test_chat_abort = Some((id, handle.abort_handle()));
            id
        };
        let joined = handle.await;
        {
            let mut inner = gw_lock(&g.inner);
            if inner
                .test_chat_abort
                .as_ref()
                .is_some_and(|(id, _)| *id == test_id)
            {
                inner.test_chat_abort = None;
            }
        }
        match joined {
            Ok(res) => Ok(res),
            Err(e) if e.is_cancelled() => Err("已取消本次联调测试".into()),
            Err(e) => Err(format!("联调测试任务异常结束：{e}")),
        }
    }

    pub fn gateway_cancel_test_chat(&self) -> bool {
        let Ok(g) = self.gateway() else {
            return false;
        };
        let prev = gw_lock(&g.inner).test_chat_abort.take();
        if let Some((_, abort)) = prev {
            abort.abort();
            true
        } else {
            false
        }
    }

    pub async fn gateway_usage(&self, days: i64) -> Result<serde_json::Value, String> {
        let summary = self.gateway_usage_summary(days).await?;
        serde_json::to_value(summary).map_err(|e| e.to_string())
    }

    pub async fn gateway_usage_summary(
        &self,
        days: i64,
    ) -> Result<tokenscope_core::store::gateway::GatewayUsageSummary, String> {
        let since = tokenscope_core::fetch::now_ts() - days.clamp(1, 90) * 86_400;
        let mut summary = Self::with_store(self.read_store.clone(), move |s| {
            s.gateway_usage_summary(since, 50).map_err(|e| e.to_string())
        })
        .await?;
        summary.dropped_records = self.gateway().ok().map(|g| g.dropped_usage_records()).unwrap_or(0);
        Ok(summary)
    }

    pub async fn gateway_toggle_channel_proxy(
        &self,
        id: String,
        on: bool,
    ) -> Result<GatewayStatus, String> {
        self.gateway_update_channel(UpdateInput {
            channel_id: id,
            wire: None,
            vault_id: None,
            no_upstream_key: None,
            template: None,
            base_url: None,
            alias: None,
            system_proxy: Some(on),
            manual_models: None,
            allowed_models: None,
            custom_headers: None,
            thinking_mode: None,
            thought_policy: None,
            safety_policy: None,
            vertex_location: None,
        })
        .await?;
        self.gateway_status()
    }

    pub async fn gateway_clear_usage(&self) -> Result<(), String> {
        let g = self.gateway().ok();
        if let Some(g) = g {
            g.clear_ledger().await?;
        }
        Self::with_store(self.store.clone(), |s| {
            s.gateway_usage_clear().map_err(|e| e.to_string())
        })
        .await
    }

    pub async fn gateway_channel_models(&self, id: String) -> Result<Vec<String>, String> {
        let g = self.gateway()?;
        let channel = gw_lock(&g.inner)
            .settings
            .channels
            .iter()
            .find(|c| c.channel_id == id)
            .cloned()
            .ok_or("渠道不存在")?;
        Ok(all_channel_models(&channel))
    }

    pub async fn gateway_shutdown(&self) {
        if let Ok(g) = self.gateway() {
            let _ = g.shutdown().await;
            self.set_gateway_running(false);
        }
    }
}

pub(crate) async fn read_key(kind: GatewaySourceKind, vault_id: &str, no_upstream_key: bool) -> Result<Option<String>, String> {
    if no_upstream_key {
        return Ok(None);
    }
    if kind == GatewaySourceKind::AgentPlatform && vault_id.trim().is_empty() {
        return Ok(None);
    }
    let vid = vault_id.trim().to_string();
    if vid.is_empty() {
        return Err("请选择关联的密钥箱条目".into());
    }
    let k = tokio::task::spawn_blocking(move || tokenscope_core::secrets::vault_get(&vid))
        .await
        .map_err(|e| e.to_string())??
        .ok_or_else(|| "所选密钥箱条目缺少有效密钥".to_string())?;
    if k.trim().is_empty() {
        return Err("所选密钥箱条目的密钥为空".into());
    }
    Ok(Some(k))
}

fn double_option<'de, D: serde::Deserializer<'de>, T: serde::Deserialize<'de>>(de: D) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(de).map(Some)
}
