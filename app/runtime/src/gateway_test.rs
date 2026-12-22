//! 本地网关单渠道测连通与局域网 IPv4 探测。

use std::net::IpAddr;

use serde::Serialize;
use tokenscope_core::gateway::http::{fetch_channel_models, run_test_chat};
use tokenscope_core::gateway::{
    advertised_lan_ip, all_channel_models, effective_models, lock as gw_lock,
};
use tokenscope_core::gateway_proto::{error::redact_secrets, GatewaySourceKind, OpenAiWire};

use crate::gateway_svc::read_key;
use crate::AppRuntime;

/// 单渠道连通性探测结果：对齐原版 `gateway_test_channel`。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelTestResult {
    pub ok: bool,
    pub mode: String,
    pub status: Option<u16>,
    pub ms: u64,
    pub latency_ms: u64,
    pub fetched_count: Option<usize>,
    pub model: Option<String>,
    pub note: Option<String>,
    pub error: Option<String>,
}

/// 枚举本机可用于局域网共享的私有 IPv4 地址（排除环回、链路本地、CGNAT 等）。
pub(crate) fn collect_lan_ips() -> Vec<String> {
    let mut pairs: Vec<(String, String)> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|iface| match iface.ip() {
            IpAddr::V4(v) if advertised_lan_ip(v) => Some((iface.name, v.to_string())),
            _ => None,
        })
        .collect();
    pairs.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let mut ips = Vec::with_capacity(pairs.len());
    for (_, ip) in pairs {
        if !ips.contains(&ip) {
            ips.push(ip);
        }
    }
    ips
}

impl AppRuntime {
    /// 返回本机可用于局域网访问的私有 IPv4 列表。
    pub fn gateway_lan_ips(&self) -> Vec<String> {
        collect_lan_ips()
    }

    /// 测单渠道连通：Responses 与 AgentPlatform 走真实对话探测，其余拉模型列表。
    pub async fn gateway_test_channel(
        &self,
        channel_id: &str,
    ) -> Result<ChannelTestResult, String> {
        let g = self.gateway()?;
        let channel = gw_lock(&g.inner)
            .settings
            .channels
            .iter()
            .find(|c| c.channel_id == channel_id)
            .cloned()
            .ok_or_else(|| "渠道不存在".to_string())?;
        let eff = effective_models(&channel);
        let test_model = eff
            .first()
            .cloned()
            .or_else(|| all_channel_models(&channel).into_iter().next())
            .ok_or_else(|| "当前渠道没有任何可用模型，请先刷新或填写手动模型".to_string())?;

        let started = std::time::Instant::now();
        if channel.kind() == GatewaySourceKind::AgentPlatform
            || channel.wire == OpenAiWire::Responses
        {
            let effort = match channel.wire {
                OpenAiWire::VertexNative => Some("low".into()),
                _ if channel.kind() == GatewaySourceKind::AgentPlatform => Some("none".into()),
                _ => None,
            };
            let res = run_test_chat(
                &g,
                channel,
                test_model,
                "Reply with OK only.".into(),
                false,
                false,
                effort,
            )
            .await;
            return Ok(ChannelTestResult {
                ok: res.ok,
                mode: "chat_ping".into(),
                status: (res.status > 0).then_some(res.status),
                ms: res.latency_ms,
                latency_ms: res.latency_ms,
                fetched_count: None,
                model: Some(res.requested_model),
                note: None,
                error: res.error,
            });
        }

        let key = read_key(channel.kind(), &channel.vault_id, channel.no_upstream_key).await?;
        let client = g.clients.client_async(channel.system_proxy).await?;
        let res = fetch_channel_models(
            &client,
            channel.kind(),
            &channel.base_url,
            key.as_deref(),
            &channel.custom_headers,
        )
        .await;
        let ms = started.elapsed().as_millis() as u64;
        match res {
            Ok(ok_res) => Ok(ChannelTestResult {
                ok: true,
                mode: "models_probe".into(),
                status: Some(200),
                ms,
                latency_ms: ms,
                fetched_count: Some(ok_res.fetched.len()),
                model: Some(test_model),
                note: ok_res.probe_note,
                error: None,
            }),
            Err(e) => Ok(ChannelTestResult {
                ok: false,
                mode: "models_probe".into(),
                status: None,
                ms,
                latency_ms: ms,
                fetched_count: None,
                model: Some(test_model),
                note: None,
                error: Some(redact_secrets(&e)),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::net::Ipv4Addr;

    use axum::{routing::{get, post}, Json, Router};
    use serde_json::json;
    use tokenscope_core::gateway::Published;

    use super::*;

    fn test_rt(name: &str) -> (std::sync::Arc<AppRuntime>, std::path::PathBuf) {
        let path = std::env::temp_dir().join(format!(
            "gt-rt-gw-test-{name}-{}.db",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        (AppRuntime::open(&path).expect("open runtime"), path)
    }

    fn seed_channel(rt: &AppRuntime, ch: Published) {
        let g = rt.gateway().expect("gateway");
        let mut inner = gw_lock(&g.inner);
        let mut next = inner.settings.clone();
        next.channels.push(ch);
        g.commit_settings(&mut inner, next).expect("commit");
    }

    #[test]
    fn lan_ips_only_contain_advertised_ipv4() {
        let (rt, path) = test_rt("lan");
        let ips = rt.gateway_lan_ips();
        for ip in &ips {
            let parsed: Ipv4Addr = ip.parse().expect("valid ipv4");
            assert!(advertised_lan_ip(parsed), "unexpected non-lan ip {ip}");
        }
        let status = rt.gateway_status().expect("status");
        assert_eq!(status.lan_ips, ips);
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn gateway_test_channel_probes_models_and_responses_endpoints() {
        let app = Router::new()
            .route(
                "/v1/models",
                get(|| async {
                    Json(json!({
                        "data": [{"id": "gpt-4o"}, {"id": "gpt-4o-mini"}]
                    }))
                }),
            )
            .route(
                "/v1/responses",
                post(|| async {
                    Json(json!({
                        "id": "resp_1",
                        "status": "completed",
                        "output": [{
                            "type": "message",
                            "role": "assistant",
                            "content": [{"type": "output_text", "text": "OK"}]
                        }]
                    }))
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback");
        let addr = listener.local_addr().expect("addr");
        let srv = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let (rt, path) = test_rt("probe");
        assert!(rt.gateway_test_channel("missing").await.is_err());

        let base = format!("http://{addr}/v1");
        seed_channel(
            &rt,
            Published {
                channel_id: "ch_chat".into(),
                vault_id: String::new(),
                no_upstream_key: true,
                source: "openai_compat".into(),
                wire: OpenAiWire::ChatCompletions,
                template: "custom".into(),
                base_url: base.clone(),
                alias: "chat".into(),
                host: "127.0.0.1".into(),
                models: vec!["gpt-4o".into()],
                manual_models: Vec::new(),
                updated_at: 1,
                allowed_models: None,
                system_proxy: false,
                custom_headers: BTreeMap::new(),
                thinking_mode: Default::default(),
                thought_policy: Default::default(),
                safety_policy: Default::default(),
                vertex_location: String::new(),
                last_status: "ok".into(),
                last_error: None,
                last_checked_at: None,
            },
        );
        let chat_res = rt.gateway_test_channel("ch_chat").await.expect("models probe");
        assert!(chat_res.ok, "err={:?}", chat_res.error);
        assert_eq!(chat_res.mode, "models_probe");
        assert_eq!(chat_res.fetched_count, Some(2));
        assert_eq!(chat_res.status, Some(200));

        seed_channel(
            &rt,
            Published {
                channel_id: "ch_resp".into(),
                vault_id: String::new(),
                no_upstream_key: true,
                source: "openai_compat".into(),
                wire: OpenAiWire::Responses,
                template: "custom".into(),
                base_url: base,
                alias: "resp".into(),
                host: "127.0.0.1".into(),
                models: Vec::new(),
                manual_models: vec!["gpt-5".into()],
                updated_at: 1,
                allowed_models: None,
                system_proxy: false,
                custom_headers: BTreeMap::new(),
                thinking_mode: Default::default(),
                thought_policy: Default::default(),
                safety_policy: Default::default(),
                vertex_location: String::new(),
                last_status: "ok".into(),
                last_error: None,
                last_checked_at: None,
            },
        );
        let resp_res = rt.gateway_test_channel("ch_resp").await.expect("responses probe");
        assert!(resp_res.ok, "err={:?}", resp_res.error);
        assert_eq!(resp_res.mode, "chat_ping");
        assert_eq!(resp_res.status, Some(200));
        assert_eq!(resp_res.model.as_deref(), Some("resp/gpt-5"));

        srv.abort();
        let _ = std::fs::remove_file(&path);
    }
}
