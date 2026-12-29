//! 本地网关动作：状态、启停、上架/白名单、独立测连通、真实密钥复制、联调、诊断与台账。

use std::sync::Arc;

use iced::Task;
use tokenscope_runtime::gateway_svc::{GatewayStatus, PublishInput, UpdateInput};

use super::gateway_helpers::{
    filter_custom_patterns, form_allowed_models, format_env_snippet, format_test_chat_summary,
    parse_headers, parse_port, split_models,
};
use crate::{DesktopApp, Msg};

const BUSY_PUBLISH: &str = "上架中（正在探测上游模型）…";
const BUSY_SAVE: &str = "保存中（正在探测上游模型）…";

fn fmt_status(st: &GatewayStatus) -> String {
    format!(
        "{} · 端口 {} · {} 个渠道{}",
        if st.running { "运行中" } else { "已停止" },
        st.settings.port,
        st.settings.channels.len(),
        st.startup_error
            .as_ref()
            .map(|e| format!(" · 启动错误：{e}"))
            .unwrap_or_default()
    )
}

impl DesktopApp {
    pub fn load_gateway(&self) -> Task<Msg> {
        let rt = Arc::clone(&self.runtime);
        Task::perform(async move { rt.gateway_status() }, Msg::GatewayLoaded)
    }

    pub fn gateway_change_network(&mut self, restart: bool, save_draft: bool) -> Task<Msg> {
        if !self.gateway.busy.is_empty() {
            return Task::none();
        }
        let draft = if save_draft {
            match parse_port(&self.gateway.port) {
                Ok(port) => Some((port, self.gateway.lan, self.gateway.auth || self.gateway.lan)),
                Err(e) => {
                    self.toast(e, true);
                    return Task::none();
                }
            }
        } else {
            None
        };
        let rt = Arc::clone(&self.runtime);
        self.gateway.busy = if restart { "重启中…" } else { "启动中…" }.into();
        Task::perform(
            async move {
                let (port, lan, auth) = match draft {
                    Some(network) => network,
                    None => {
                        let saved = rt.gateway_status()?.settings;
                        (saved.port, saved.lan, saved.auth)
                    }
                };
                if restart {
                    rt.gateway_restart(port, lan, auth).await?;
                } else {
                    rt.gateway_start(port, lan, auth).await?;
                }
                rt.gateway_status()
            },
            move |res| Msg::GatewayNetworkDone(save_draft, res),
        )
    }

    pub fn gateway_stop(&mut self) -> Task<Msg> {
        let rt = Arc::clone(&self.runtime);
        self.gateway.busy = "停止中…".into();
        Task::perform(
            async move {
                rt.gateway_stop().await?;
                rt.gateway_status()
            },
            Msg::GatewayStopDone,
        )
    }

    pub fn gateway_secret(&mut self, rotate: bool) -> Task<Msg> {
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move { rt.gateway_secret(rotate).await },
            move |result| Msg::GatewaySecretDone { rotate, result },
        )
    }

    pub fn gateway_copy_secret(&self) -> Task<Msg> {
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move {
                let key = rt.gateway_secret(false).await?;
                let mut cb = arboard::Clipboard::new()
                    .map_err(|e| format!("打开剪贴板失败：{e}"))?;
                cb.set_text(key)
                    .map_err(|e| format!("写剪贴板失败：{e}"))?;
                Ok::<_, String>("网关密钥已复制".to_string())
            },
            |res| match res {
                Ok(m) => Msg::ShowToast { message: m, is_error: false },
                Err(e) => Msg::ShowToast { message: e, is_error: true },
            },
        )
    }

    pub fn gateway_copy_env(&self, is_claude: bool) -> Task<Msg> {
        let sample = self.gateway.example_model();
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move {
                let port = rt.gateway_status()?.settings.port.to_string();
                let key = rt.gateway_secret(false).await?;
                let snippet = format_env_snippet(&port, &key, &sample, is_claude);
                let mut cb = arboard::Clipboard::new()
                    .map_err(|e| format!("打开剪贴板失败：{e}"))?;
                cb.set_text(snippet)
                    .map_err(|e| format!("写剪贴板失败：{e}"))?;
                Ok::<_, String>("环境变量已复制".to_string())
            },
            |res| match res {
                Ok(m) => Msg::ShowToast { message: m, is_error: false },
                Err(e) => Msg::ShowToast { message: e, is_error: true },
            },
        )
    }

    pub fn gateway_publish(&mut self) -> Task<Msg> {
        if !self.gateway.busy.is_empty() {
            return Task::none();
        }
        let headers = match parse_headers(&self.gateway.headers) {
            Ok(h) => h,
            Err(e) => {
                self.toast(e, true);
                return Task::none();
            }
        };
        let g = &self.gateway;
        let manual = split_models(&g.manual_models);
        let whitelist = form_allowed_models(g);
        if let Some(id) = g.editing.clone() {
            // 仅修改非端点元数据（如别名/思考/安全/手动模型/白名单）时跳过阻塞式上游探测。
            let needs_probe = g
                .status
                .as_ref()
                .and_then(|s| s.settings.channels.iter().find(|c| c.channel_id == id))
                .is_none_or(|prev| {
                    prev.base_url.trim() != g.base_url.trim()
                        || prev.vault_id != g.vault_id
                        || prev.no_upstream_key != g.no_key
                        || prev.system_proxy != g.system_proxy
                        || prev.vertex_location.trim() != g.vertex_location.trim()
                        || prev.custom_headers != headers
                        || g.wire_of().is_some_and(|w| w != prev.wire)
                });
            let update = UpdateInput {
                channel_id: id.clone(),
                wire: g.wire_of(),
                vault_id: Some(g.vault_id.clone()),
                no_upstream_key: Some(g.no_key),
                template: (!g.template.trim().is_empty()).then(|| g.template.trim().to_string()),
                base_url: (!g.base_url.trim().is_empty()).then(|| g.base_url.trim().to_string()),
                alias: Some(g.alias.clone()),
                system_proxy: Some(g.system_proxy),
                manual_models: Some(manual),
                allowed_models: Some(whitelist),
                custom_headers: Some(headers),
                thinking_mode: (!g.thinking.trim().is_empty()).then(|| g.thinking.trim().to_string()),
                thought_policy: (!g.thought.trim().is_empty()).then(|| g.thought.trim().to_string()),
                safety_policy: (!g.safety.trim().is_empty()).then(|| g.safety.trim().to_string()),
                vertex_location: Some(g.vertex_location.trim().to_string()),
            };
            self.gateway.busy = if needs_probe {
                BUSY_SAVE.into()
            } else {
                "保存中…".into()
            };
            let rt = Arc::clone(&self.runtime);
            return Task::perform(
                async move {
                    rt.gateway_update_channel(update).await?;
                    if needs_probe {
                        let _ = rt.gateway_refresh_channel(id).await;
                    }
                    rt.gateway_status()
                },
                Msg::GatewayOpDone,
            );
        }
        let input = PublishInput {
            channel_id: g.editing.clone(),
            vault_id: if g.no_key { String::new() } else { g.vault_id.clone() },
            no_upstream_key: Some(g.no_key),
            source: g.source.clone(),
            wire: g.wire_of(),
            template: (!g.template.trim().is_empty()).then(|| g.template.trim().to_string()),
            base_url: (!g.base_url.trim().is_empty()).then(|| g.base_url.trim().to_string()),
            save_endpoint_to_vault: Some(!g.no_key && g.save_endpoint),
            alias: g.alias.clone(),
            system_proxy: Some(g.system_proxy),
            manual_models: (!manual.is_empty()).then_some(manual),
            custom_headers: (!headers.is_empty()).then_some(headers),
            thinking_mode: (!g.thinking.trim().is_empty()).then(|| g.thinking.trim().to_string()),
            thought_policy: (!g.thought.trim().is_empty()).then(|| g.thought.trim().to_string()),
            safety_policy: (!g.safety.trim().is_empty()).then(|| g.safety.trim().to_string()),
            vertex_location: (!g.vertex_location.trim().is_empty())
                .then(|| g.vertex_location.trim().to_string()),
        };
        self.gateway.busy = BUSY_PUBLISH.into();
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move { rt.gateway_publish_with_whitelist(input, whitelist).await },
            Msg::GatewayOpDone,
        )
    }

    pub fn gateway_edit(&mut self, id: String) {
        if self.gateway.editing.as_deref() == Some(id.as_str()) {
            self.gateway_cancel_edit();
            return;
        }
        let Some(status) = &self.gateway.status else { return };
        let Some(ch) = status.settings.channels.iter().find(|c| c.channel_id == id) else {
            return;
        };
        self.gateway.publish_form_open = false;
        self.gateway.editing = Some(id);
        self.gateway.alias = ch.alias.clone();
        self.gateway.base_url = ch.base_url.clone();
        self.gateway.vault_id = ch.vault_id.clone();
        self.gateway.no_key = ch.no_upstream_key;
        self.gateway.system_proxy = ch.system_proxy;
        self.gateway.thinking = match ch.thinking_mode {
            tokenscope_core::gateway_proto::ThinkingMode::Auto => "auto",
            tokenscope_core::gateway_proto::ThinkingMode::FieldsOnly => "fields_only",
            tokenscope_core::gateway_proto::ThinkingMode::Passthrough => "passthrough",
        }
        .into();
        self.gateway.thought = match ch.thought_policy {
            tokenscope_core::gateway_proto::ThoughtRequestPolicy::FollowClient => "follow_client",
            tokenscope_core::gateway_proto::ThoughtRequestPolicy::ForceInclude => "force_include",
        }
        .into();
        self.gateway.safety = match ch.safety_policy {
            tokenscope_core::gateway_proto::VertexSafetyPolicy::Default => "default",
            tokenscope_core::gateway_proto::VertexSafetyPolicy::Off => "off",
        }
        .into();
        self.gateway.vertex_location = ch.vertex_location.clone();
        self.gateway.template = ch.template.clone();
        self.gateway.manual_models = ch.manual_models.join(", ");
        self.gateway.model_whitelist = ch.allowed_models.as_ref().map(|models| models.join(", "));
        self.gateway.source = ch.source.clone();
        self.gateway.wire = match ch.wire {
            tokenscope_core::gateway_proto::OpenAiWire::ChatCompletions => "chat_completions",
            tokenscope_core::gateway_proto::OpenAiWire::Responses => "responses",
            tokenscope_core::gateway_proto::OpenAiWire::VertexNative => "vertex_native",
        }
        .into();
        self.gateway.headers = ch
            .custom_headers
            .iter()
            .map(|(k, v)| format!("{k}: {v}"))
            .collect::<Vec<_>>()
            .join("\n");
    }

    pub fn gateway_cancel_edit(&mut self) {
        let g = &mut self.gateway;
        g.publish_form_open = false;
        g.publish_adv_open = false;
        g.editing = None;
        g.source = "openai_compat".into();
        g.vault_id.clear();
        g.vault_search.clear();
        g.alias.clear();
        g.base_url.clear();
        g.wire.clear();
        g.manual_models.clear();
        g.model_whitelist = None;
        g.template.clear();
        g.headers.clear();
        g.no_key = false;
        g.system_proxy = true;
        g.thinking = "auto".into();
        g.thought = "follow_client".into();
        g.safety = "default".into();
        g.vertex_location.clear();
        g.save_endpoint = false;
    }

    pub fn gateway_form_op(&self) -> bool {
        let busy = self.gateway.busy.as_str();
        busy.starts_with("上架") || busy.starts_with("保存")
    }

    pub fn gateway_unpublish(&mut self, id: String) -> Task<Msg> {
        self.gateway.unpublish_confirm = None;
        let rt = Arc::clone(&self.runtime);
        self.gateway.busy = "下架中…".into();
        Task::perform(
            async move { rt.gateway_unpublish(id) },
            Msg::GatewayOpDone,
        )
    }

    pub fn gateway_refresh(&mut self, id: String) -> Task<Msg> {
        let rt = Arc::clone(&self.runtime);
        self.gateway.busy = "正在刷新渠道模型…".into();
        Task::perform(
            async move {
                rt.gateway_refresh_channel(id).await?;
                rt.gateway_status()
            },
            Msg::GatewayOpDone,
        )
    }

    /// 独立单渠道「测连通」：结果落盘到对应渠道卡，绝不污染联调页。
    pub fn gateway_probe_channel(&mut self, id: String) -> Task<Msg> {
        let rt = Arc::clone(&self.runtime);
        self.gateway.busy = "正在探测上游连通性…".into();
        let cid = id.clone();
        Task::perform(
            async move { (cid.clone(), rt.gateway_test_channel(&cid).await) },
            |(cid, res)| Msg::GatewayProbeDone(cid, res),
        )
    }

    /// 渠道页右键单个模型「测连通」：用最小非流式请求探测该模型，结果直接回显在渠道卡。
    pub fn gateway_probe_model(&mut self, channel: String, model: String) -> Task<Msg> {
        self.gateway.model_menu = None;
        self.gateway.busy = format!("正在测试 {model} 连通性…");
        let rt = Arc::clone(&self.runtime);
        let cid = channel.clone();
        let mdl = model.clone();
        Task::perform(
            async move {
                let res = rt
                    .gateway_test_chat(channel, model, String::new(), false, false, None)
                    .await
                    .map(|r| format_test_chat_summary(&r));
                (cid, mdl, res)
            },
            |(cid, mdl, res)| Msg::GatewayProbeModelDone(cid, mdl, res),
        )
    }

    pub fn gateway_toggle_channel_proxy(&mut self, id: String, on: bool) -> Task<Msg> {
        let rt = Arc::clone(&self.runtime);
        self.gateway.busy = "更新代理设置…".into();
        Task::perform(
            async move { rt.gateway_toggle_channel_proxy(id, on).await },
            Msg::GatewayOpDone,
        )
    }

    pub fn gateway_channel_whitelist_save(
        &mut self,
        id: String,
        allowed: Option<Vec<String>>,
    ) -> Task<Msg> {
        let rt = Arc::clone(&self.runtime);
        self.gateway.busy = "更新可见模型白名单…".into();
        let update = UpdateInput {
            channel_id: id,
            wire: None,
            vault_id: None,
            no_upstream_key: None,
            template: None,
            base_url: None,
            alias: None,
            system_proxy: None,
            manual_models: None,
            allowed_models: Some(allowed),
            custom_headers: None,
            thinking_mode: None,
            thought_policy: None,
            safety_policy: None,
            vertex_location: None,
        };
        Task::perform(
            async move {
                rt.gateway_update_channel(update).await?;
                rt.gateway_status()
            },
            Msg::GatewayOpDone,
        )
    }

    pub fn gateway_test_chat(&mut self) -> Task<Msg> {
        let channel = self.gateway.test_channel.clone();
        let model = self.gateway.test_model.clone();
        let prompt = self.gateway.test_prompt.clone();
        let stream = self.gateway.stream;
        let reasoning = self.gateway.include_reasoning;
        let effort = (!self.gateway.reasoning_effort.trim().is_empty())
            .then(|| self.gateway.reasoning_effort.trim().to_string());
        let rt = Arc::clone(&self.runtime);
        self.gateway.busy = "联调中…".into();
        self.gateway.test_result.clear();
        self.gateway.test_thinking.clear();
        self.gateway.test_content.clear();
        Task::perform(
            async move {
                match rt
                    .gateway_test_chat(channel, model, prompt, stream, reasoning, effort)
                    .await
                {
                    Ok(res) => Ok((format_test_chat_summary(&res), res.thinking, res.content)),
                    Err(e) => Err(e),
                }
            },
            Msg::GatewayTestDone,
        )
    }

    pub fn gateway_cancel_test(&self) -> bool {
        self.runtime.gateway_cancel_test_chat()
    }

    pub fn load_gateway_diag(&self) -> Task<Msg> {
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move {
                rt.gateway_diagnostics()
                    .unwrap_or_default()
                    .into_iter()
                    .rev()
                    .take(50)
                    .collect()
            },
            Msg::GatewayDiagLoaded,
        )
    }

    pub fn load_gateway_usage(&self) -> Task<Msg> {
        let days = self.gateway.usage_days;
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move { rt.gateway_usage_summary(days).await },
            Msg::GatewayUsageLoaded,
        )
    }

    pub fn clear_gateway_usage(&mut self) -> Task<Msg> {
        self.gateway.clear_usage_confirm = false;
        let days = self.gateway.usage_days;
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move {
                rt.gateway_clear_usage().await?;
                rt.gateway_usage_summary(days).await
            },
            Msg::GatewayClearUsageDone,
        )
    }

    pub fn gateway_save_custom_patterns(&mut self) -> Task<Msg> {
        let Some(mut mask) = self
            .gateway
            .status
            .as_ref()
            .map(|s| s.settings.masking.clone())
        else {
            return Task::none();
        };
        mask.custom_patterns = filter_custom_patterns(&self.gateway.custom_patterns);
        match self.runtime.gateway_save_masking(mask) {
            Ok(()) => {
                self.gateway.dirty_masking = false;
                self.toast("自定义脱敏规则已保存", false);
                self.load_gateway()
            }
            Err(e) => {
                self.toast(format!("保存脱敏规则失败：{e}"), true);
                Task::none()
            }
        }
    }

    pub fn gateway_apply_status(&mut self, st: GatewayStatus) {
        self.gateway.note = fmt_status(&st);
        self.gateway.apply_status(st);
    }
}
