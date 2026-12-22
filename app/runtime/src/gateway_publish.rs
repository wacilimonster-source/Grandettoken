//! 网关渠道上架与更新：来源预设、别名/协议校验、模型探测与版本复核。


use tokenscope_core::gateway::http::{dedupe_nonempty, fetch_configured_models, now_unix};
use tokenscope_core::gateway::{all_channel_models, lock as gw_lock, Published};
use tokenscope_core::gateway_proto::{
    error::redact_secrets,
    sources::{normalize_vertex_location, resolve_source_defaults},
    GatewaySourceKind, OpenAiWire, ThinkingMode, ThoughtRequestPolicy, VertexSafetyPolicy,
};

use crate::gateway_svc::{read_key, GatewayStatus, PublishInput, UpdateInput};

#[path = "gateway_parity_tests.rs"]
mod gateway_parity;
pub use gateway_parity::{
    parse_model_whitelist, validate_alias, validate_channel_form, validate_custom_headers,
};
use crate::AppRuntime;

impl AppRuntime {
    pub async fn gateway_publish(&self, input: PublishInput) -> Result<GatewayStatus, String> {
        self.gateway_publish_with_whitelist(input, None).await
    }

    /// 上架时一并设置模型白名单；`None` 保留已有白名单（新渠道即不限制）。
    pub async fn gateway_publish_with_whitelist(
        &self,
        input: PublishInput,
        allowed_models: Option<Vec<String>>,
    ) -> Result<GatewayStatus, String> {
        let g = self.gateway()?;
        let no_upstream_key = input.no_upstream_key.unwrap_or(false);
        let channel_id = match input.channel_id.filter(|s| !s.trim().is_empty()) {
            Some(id) => id,
            None => new_channel_id()?,
        };
        let (existing, revision) = {
            let inner = gw_lock(&g.inner);
            (
                inner
                    .settings
                    .channels
                    .iter()
                    .find(|c| c.channel_id == channel_id)
                    .cloned(),
                inner.config_revision,
            )
        };
        let alias = if input.alias.trim().eq_ignore_ascii_case("group")
            && existing
                .as_ref()
                .is_some_and(|c| c.alias.eq_ignore_ascii_case("group"))
        {
            existing
                .as_ref()
                .map(|c| c.alias.clone())
                .unwrap_or_default()
        } else {
            validate_alias(&input.alias)?
        };
        let selected_wire = input.wire.or_else(|| existing.as_ref().map(|c| c.wire));
        let (kind, template, base_url) = resolve_source_defaults(
            &input.source,
            input.template.as_deref().unwrap_or(""),
            selected_wire
                .unwrap_or_default()
                .base_url_input(input.base_url.as_deref().unwrap_or("")),
        )?;
        let wire = selected_wire.unwrap_or_else(|| OpenAiWire::default_for_channel(kind, &base_url));
        if no_upstream_key && kind != GatewaySourceKind::OpenAiCompat {
            return Err("仅 OpenAI 兼容端点支持免上游密钥模式".into());
        }
        {
            let inner = gw_lock(&g.inner);
            check_alias_unique(&inner.settings.channels, &channel_id, &alias)?;
        }
        let use_proxy = input
            .system_proxy
            .or_else(|| existing.as_ref().map(|c| c.system_proxy))
            .unwrap_or(true);
        let thinking_mode = input
            .thinking_mode
            .as_deref()
            .map(ThinkingMode::parse)
            .or_else(|| existing.as_ref().map(|c| c.thinking_mode))
            .unwrap_or_default();
        let thought_policy = input
            .thought_policy
            .as_deref()
            .map(ThoughtRequestPolicy::parse)
            .or_else(|| existing.as_ref().map(|c| c.thought_policy))
            .unwrap_or_default();
        let safety_policy = input
            .safety_policy
            .as_deref()
            .map(VertexSafetyPolicy::parse)
            .or_else(|| existing.as_ref().map(|c| c.safety_policy))
            .unwrap_or_default();
        let vertex_location = if kind == GatewaySourceKind::AgentPlatform {
            match input.vertex_location.as_deref() {
                Some(raw) => normalize_vertex_location(raw)?,
                None => existing
                    .as_ref()
                    .map(|c| c.vertex_location.clone())
                    .unwrap_or_default(),
            }
        } else {
            String::new()
        };
        let custom_headers = input
            .custom_headers
            .or_else(|| existing.as_ref().map(|c| c.custom_headers.clone()))
            .unwrap_or_default();
        let manual_models = input
            .manual_models
            .map(dedupe_nonempty)
            .or_else(|| existing.as_ref().map(|c| c.manual_models.clone()))
            .unwrap_or_default();
        let allowed_models = parse_model_whitelist(allowed_models, &alias)?;
        validate_channel_form(kind, &template, &base_url, wire, &custom_headers)?;
        let vault_updated_at = if no_upstream_key {
            None
        } else {
            Some(
                gw_lock(&g.store)
                    .vault_get(&input.vault_id)?
                    .ok_or("密钥箱条目不存在")?
                    .updated_at,
            )
        };
        let key = read_key(kind, &input.vault_id, no_upstream_key).await?;
        let save_endpoint = input.save_endpoint_to_vault.unwrap_or(false)
            && kind == GatewaySourceKind::OpenAiCompat
            && !no_upstream_key;
        let endpoint_update = if save_endpoint {
            vault_updated_at.map(|old| (base_url.clone(), now_unix().max(old.saturating_add(1))))
        } else {
            None
        };
        let updated_at = endpoint_update
            .as_ref()
            .map(|(_, at)| *at)
            .or(vault_updated_at)
            .unwrap_or_else(now_unix);
        let vault_id = input.vault_id.clone();
        let mut channel = Published {
            channel_id: channel_id.clone(),
            vault_id: if no_upstream_key {
                String::new()
            } else {
                input.vault_id
            },
            no_upstream_key,
            source: kind.as_str().to_string(),
            wire,
            template,
            base_url,
            alias,
            host: String::new(),
            models: Vec::new(),
            manual_models,
            updated_at,
            allowed_models: allowed_models
                .or_else(|| existing.as_ref().and_then(|c| c.allowed_models.clone())),
            system_proxy: use_proxy,
            custom_headers,
            thinking_mode,
            thought_policy,
            safety_policy,
            vertex_location,
            last_status: "ok".into(),
            last_error: None,
            last_checked_at: Some(now_unix()),
        };
        let client = g.clients.client_async(use_proxy).await?;
        match fetch_configured_models(&client, &channel, key.as_deref()).await {
            Ok(res) => {
                channel.models = res.fetched;
                channel.host = res.host;
                channel.last_error = res.probe_note;
            }
            Err(err) if channel.manual_models.is_empty() || wire == OpenAiWire::Responses => {
                return Err(err)
            }
            Err(err) => {
                channel.host = tokenscope_core::gateway_proto::sources::host_of_url(&channel.base_url);
                channel.last_status = "error".into();
                channel.last_error = Some(redact_secrets(&err));
            }
        }
        let all = all_channel_models(&channel);
        if wire == OpenAiWire::Responses && all.is_empty() {
            return Err("未取得 Responses 模型，请填写手动模型列表".into());
        }
        if let Some(ref mut allowed) = channel.allowed_models {
            allowed.retain(|m| all.contains(m));
        }
        {
            let mut inner = gw_lock(&g.inner);
            if inner.config_revision != revision {
                return Err("渠道配置已变化，请重新上架".into());
            }
            let mut next = inner.settings.clone();
            check_alias_unique(&next.channels, &channel_id, &channel.alias)?;
            next.channels.retain(|c| c.channel_id != channel_id);
            next.channels.push(channel);
            g.commit_publish(
                &mut inner,
                revision,
                next,
                vault_updated_at.map(|at| (vault_id.as_str(), at)),
                endpoint_update
                    .as_ref()
                    .map(|(url, at)| (url.as_str(), *at)),
            )?;
        }
        self.gateway_status()
    }

    pub async fn gateway_update_channel(&self, input: UpdateInput) -> Result<GatewayStatus, String> {
        let g = self.gateway()?;
        let (mut channel, revision) = {
            let inner = gw_lock(&g.inner);
            let channel = inner
                .settings
                .channels
                .iter()
                .find(|c| c.channel_id == input.channel_id)
                .cloned()
                .ok_or("渠道不存在或已下架")?;
            (channel, inner.config_revision)
        };
        if let Some(ref alias_raw) = input.alias {
            let alias = if alias_raw.trim().eq_ignore_ascii_case("group")
                && channel.alias.eq_ignore_ascii_case("group")
            {
                channel.alias.clone()
            } else {
                validate_alias(alias_raw)?
            };
            {
                let inner = gw_lock(&g.inner);
                check_alias_unique(&inner.settings.channels, &channel.channel_id, &alias)?;
            }
            channel.alias = alias;
        }
        if let Some(no_key) = input.no_upstream_key {
            if no_key && channel.kind() != GatewaySourceKind::OpenAiCompat {
                return Err("仅 OpenAI 兼容端点支持免上游密钥模式".into());
            }
            channel.no_upstream_key = no_key;
            if no_key {
                channel.vault_id.clear();
            }
        }
        if let Some(ref vid) = input.vault_id {
            if !channel.no_upstream_key {
                let item = gw_lock(&g.store)
                    .vault_get(vid)?
                    .ok_or("所选密钥箱条目不存在")?;
                channel.vault_id = vid.clone();
                channel.updated_at = now_unix().max(item.updated_at.saturating_add(1));
            }
        }
        if let Some(wire) = input.wire {
            channel.wire = wire;
        }
        if input.template.is_some() || input.base_url.is_some() || input.wire.is_some() {
            let tpl = input.template.unwrap_or_else(|| channel.template.clone());
            let url_raw = input.base_url.unwrap_or_else(|| channel.base_url.clone());
            let (kind, next_tpl, next_url) = resolve_source_defaults(
                &channel.source,
                &tpl,
                channel.wire.base_url_input(&url_raw),
            )?;
            channel.source = kind.as_str().to_string();
            channel.template = next_tpl;
            channel.base_url = next_url;
            channel.host = tokenscope_core::gateway_proto::sources::host_of_url(&channel.base_url);
        }
        if let Some(proxy) = input.system_proxy {
            channel.system_proxy = proxy;
        }
        if let Some(models) = input.manual_models {
            channel.manual_models = dedupe_nonempty(models);
        }
        if let Some(allowed) = input.allowed_models {
            channel.allowed_models = parse_model_whitelist(allowed, &channel.alias)?;
        }
        if let Some(headers) = input.custom_headers {
            validate_custom_headers(&headers)?;
            channel.custom_headers = headers;
        }
        if let Some(mode) = input.thinking_mode.as_deref() {
            channel.thinking_mode = ThinkingMode::parse(mode);
        }
        if let Some(policy) = input.thought_policy.as_deref() {
            channel.thought_policy = ThoughtRequestPolicy::parse(policy);
        }
        if let Some(policy) = input.safety_policy.as_deref() {
            channel.safety_policy = VertexSafetyPolicy::parse(policy);
        }
        if let Some(loc) = input.vertex_location.as_deref() {
            channel.vertex_location = if channel.kind() == GatewaySourceKind::AgentPlatform {
                normalize_vertex_location(loc)?
            } else {
                String::new()
            };
        }
        validate_channel_form(
            channel.kind(),
            &channel.template,
            &channel.base_url,
            channel.wire,
            &channel.custom_headers,
        )?;
        let mut inner = gw_lock(&g.inner);
        if inner.config_revision != revision {
            return Err("渠道配置已变化，请重新上架".into());
        }
        let mut next = inner.settings.clone();
        if let Some(slot) = next
            .channels
            .iter_mut()
            .find(|c| c.channel_id == channel.channel_id)
        {
            *slot = channel;
        }
        g.commit_publish(&mut inner, revision, next, None, None)?;
        drop(inner);
        self.gateway_status()
    }
}

fn check_alias_unique(channels: &[Published], self_id: &str, alias: &str) -> Result<(), String> {
    if channels
        .iter()
        .any(|c| c.channel_id != self_id && c.alias.eq_ignore_ascii_case(alias))
    {
        return Err(format!("渠道别名 {alias} 已被其他渠道使用，请换一个别名"));
    }
    Ok(())
}

fn new_channel_id() -> Result<String, String> {
    let mut b = [0u8; 8];
    getrandom::getrandom(&mut b).map_err(|e| e.to_string())?;
    Ok(format!(
        "ch_{}",
        b.iter().map(|x| format!("{x:02x}")).collect::<String>()
    ))
}
