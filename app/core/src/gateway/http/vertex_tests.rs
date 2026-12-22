use super::{
    tests::{FixtureCredentials, UPSTREAM_KEY},
    *,
};
use crate::store::{Store, VaultItem};
use crate::vault::transaction::CredentialStore;
use axum::extract::OriginalUri;
use std::sync::{Arc, Mutex};
use tokio::task::JoinHandle;

const OPENAI_PATH: &str =
    "/v1/projects/fixture/locations/global/endpoints/openapi/chat/completions";
const JSON_PATH: &str = "/v1/projects/fixture/locations/global/publishers/google/models/gemini-4-hydrogen:generateContent";
const SSE_PATH: &str = "/v1/projects/fixture/locations/global/publishers/google/models/gemini-4-hydrogen:streamGenerateContent";
const MODEL: &str = "agent/google/gemini-4-hydrogen";
const ACCESS_KEY: &str = "synthetic-gateway-fixture";

struct FixtureAccess;

impl CredentialStore for FixtureAccess {
    fn get(&self, id: &str) -> Result<Option<String>, String> {
        Ok((id == crate::gateway::SECRET_KEY).then(|| ACCESS_KEY.into()))
    }

    fn set(&self, _: &str, _: &str) -> Result<(), String> {
        Err("read-only fixture".into())
    }

    fn delete(&self, _: &str) -> Result<(), String> {
        Err("read-only fixture".into())
    }
}

type Requests = Arc<Mutex<Vec<(String, Value)>>>;

#[derive(Clone, Copy)]
enum Reply {
    Complete,
    Incomplete,
    Refusal,
    Waiting,
}

struct Fixture {
    g: Gateway,
    requests: Requests,
    client: reqwest::Client,
    url: String,
    tasks: [JoinHandle<()>; 2],
}

impl Drop for Fixture {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

async fn upstream(
    State((requests, reply)): State<(Requests, Reply)>,
    OriginalUri(uri): OriginalUri,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    assert_eq!(headers["x-goog-api-key"], UPSTREAM_KEY);
    assert!(!headers.contains_key(header::AUTHORIZATION));
    lock(&requests).push((uri.to_string(), body));
    match uri.path() {
        OPENAI_PATH => Json(json!({"choices":[{"index":0,"message":{"role":"assistant","content":"兼容"},"finish_reason":"stop"}]})).into_response(),
        JSON_PATH => Json(json!({"responseId":"native-json","candidates":[{"index":0,
            "content":{"parts":[{"text":"原生 JSON"}]},"finishReason":"STOP"}]})).into_response(),
        SSE_PATH => {
            assert_eq!(uri.query(), Some("alt=sse"));
            let first = match reply {
                Reply::Refusal => json!({"responseId":"vertex-fixture","promptFeedback":{"blockReason":"SAFETY"}}),
                _ => json!({"responseId":"vertex-fixture","candidates":[{"index":0,"content":{"parts":[{"text":"先想","thought":true}]}}]}),
            };
            let first = format!("data: {first}\n\n");
            let ct = [(header::CONTENT_TYPE, "text/event-stream")];
            match reply {
                Reply::Incomplete | Reply::Refusal => (ct, first).into_response(),
                Reply::Waiting => {
                    let first = futures::stream::once(async { Ok::<_, std::io::Error>(Bytes::from(first)) });
                    (ct, Body::from_stream(first.chain(futures::stream::pending()))).into_response()
                }
                Reply::Complete => {
                    let last = json!({"candidates":[{"index":0,"content":{"parts":[{"text":"末帧正文"}]},"finishReason":"STOP"}]});
                    let usage = json!({"usageMetadata":{"promptTokenCount":56000,"cachedContentTokenCount":54000,
                        "candidatesTokenCount":2,"thoughtsTokenCount":3,"totalTokenCount":56005}});
                    (ct, format!("{first}data: {last}\n\ndata: {usage}\n\n")).into_response()
                }
            }
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

impl Fixture {
    async fn new(reply: Reply) -> Self {
        let requests = Requests::default();
        let upstream_router = Router::new()
            .route(OPENAI_PATH, post(upstream))
            .route(JSON_PATH, post(upstream))
            .route(SSE_PATH, post(upstream))
            .with_state((requests.clone(), reply));
        let upstream_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!(
            "http://{}/v1/projects/fixture/locations/global/endpoints/openapi",
            upstream_listener.local_addr().unwrap()
        );
        let upstream_task = tokio::spawn(async move {
            axum::serve(upstream_listener, upstream_router)
                .await
                .unwrap();
        });
        let store = Arc::new(Mutex::new(Store::open_memory().unwrap()));
        lock(&store)
            .vault_upsert(&VaultItem {
                id: "vertex-vault".into(),
                platform: "gemini".into(),
                label: "fixture".into(),
                hint: "***".into(),
                note: String::new(),
                api_endpoint: base.clone(),
                website: String::new(),
                created_at: 1,
                updated_at: 1,
                ..Default::default()
            })
            .unwrap();
        let settings = json!({"auth":false,"lan":false,"channels":[{"channelId":"vertex","vaultId":"vertex-vault",
            "alias":"agent","source":"agent_platform","baseUrl":base,"systemProxy":false,"models":["google/gemini-4-hydrogen"]}]});
        lock(&store)
            .set_setting(crate::gateway::CONFIG_KEY, &settings.to_string())
            .unwrap();
        let g =
            Gateway::with_credentials(store, Arc::new(FixtureCredentials), Arc::new(FixtureAccess))
                .unwrap();
        assert_eq!(
            lock(&g.inner).settings.channels[0].wire,
            OpenAiWire::VertexNative
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = build_router(g.clone());
        let task = tokio::spawn(async move {
            axum::serve(
                listener,
                router.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await
            .unwrap();
        });
        Self {
            g,
            requests,
            client: reqwest::Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(8))
                .build()
                .unwrap(),
            url: format!("http://{addr}/v1/chat/completions"),
            tasks: [upstream_task, task],
        }
    }

    fn switch(&self, wire: OpenAiWire) {
        let mut inner = lock(&self.g.inner);
        let mut next = inner.settings.clone();
        next.channels[0].wire = wire;
        self.g.commit_settings(&mut inner, next).unwrap();
        drop(inner);
        let reloaded = Gateway::with_credentials(
            self.g.store.clone(),
            Arc::new(FixtureCredentials),
            Arc::new(FixtureAccess),
        )
        .unwrap();
        assert_eq!(lock(&reloaded.inner).settings.channels[0].wire, wire);
    }

    async fn request(&self, body: &Value) -> reqwest::Response {
        let response = self.client.post(&self.url).json(body).send().await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        response
    }
}

fn chat(stream: bool, input: &str) -> Value {
    json!({"model":MODEL,"stream":stream,"include_reasoning":true,"reasoning_effort":"medium",
        "messages":[{"role":"system","content":"固定设定"},{"role":"user","content":input},
                    {"role":"assistant","content":"前一轮"},{"role":"system","content":"最新世界书"},
                    {"role":"user","content":"继续"}],"max_completion_tokens":256})
}

#[tokio::test]
async fn vertex_switch_uses_both_upstreams_and_preserves_long_context_and_stream_usage() {
    let fixture = Fixture::new(Reply::Complete).await;
    let context = "A synthetic forest journal kept for a long roleplay turn. ".repeat(5200);
    let body = chat(false, &context);
    let native: Value = fixture.request(&body).await.json().await.unwrap();
    assert_eq!(native["choices"][0]["message"]["content"], "原生 JSON");
    assert_eq!(native["model"], MODEL);
    let mut stream_body = chat(true, &context);
    stream_body["stream_options"] = json!({"include_usage":true});
    let stream = fixture.request(&stream_body).await.text().await.unwrap();
    assert!(stream.contains("\"reasoning_content\":\"先想\""));
    assert!(stream.contains("\"content\":\"末帧正文\""));
    assert!(stream.contains("\"finish_reason\":\"stop\"") && stream.ends_with("data: [DONE]\n\n"));
    assert!(
        stream.contains("\"cached_tokens\":54000") && stream.contains("\"completion_tokens\":5")
    );

    let no_usage = fixture
        .request(&chat(true, "fresh"))
        .await
        .text()
        .await
        .unwrap();
    assert!(!no_usage.contains("\"usage\""));
    fixture.g.flush_ledger().await.unwrap();
    {
        let inner = lock(&fixture.g.inner);
        let latest = inner.diagnostics.back().unwrap();
        assert!(latest.transforms.iter().any(|t| t == "wire:vertex_native"));
        assert_eq!(latest.cached_prompt_tokens, Some(54000));
        assert_eq!(latest.reasoning_tokens, Some(3));
    }

    fixture.switch(OpenAiWire::ChatCompletions);
    let compat: Value = fixture.request(&body).await.json().await.unwrap();
    assert_eq!(compat["choices"][0]["message"]["content"], "兼容");
    fixture.switch(OpenAiWire::VertexNative);
    let native_again: Value = fixture.request(&body).await.json().await.unwrap();
    assert_eq!(
        native_again["choices"][0]["message"]["content"],
        "原生 JSON"
    );
    let calls = lock(&fixture.requests);
    assert_eq!(calls.len(), 5);
    assert_eq!(calls[0].0, JSON_PATH);
    assert_eq!(calls[1].0, format!("{SSE_PATH}?alt=sse"));
    assert!(calls[0].1["contents"][0]["parts"][0]["text"].as_str() == Some(context.as_str()));
    assert_eq!(
        calls[0].1["contents"][2]["parts"],
        json!([{"text":"最新世界书"},{"text":"继续"}])
    );
    assert_eq!(
        calls[0].1["systemInstruction"]["parts"][0]["text"],
        "固定设定"
    );
    assert_eq!(
        calls[1].1["generationConfig"]["thinkingConfig"],
        json!({"thinkingLevel":"MEDIUM","includeThoughts":true})
    );
    assert_eq!(calls[1].1["generationConfig"]["maxOutputTokens"], 256);
    assert!(calls[1].1.get("messages").is_none() && calls[1].1.get("stream_options").is_none());
    assert_eq!(calls[3].0, OPENAI_PATH);
    assert_eq!(calls[3].1["model"], "google/gemini-4-hydrogen");
    assert_eq!(calls[4].0, JSON_PATH);
}

#[tokio::test]
async fn vertex_catalog_is_shared_by_pockettavern_and_agent_clients() {
    let fixture = Fixture::new(Reply::Complete).await;
    {
        let mut inner = lock(&fixture.g.inner);
        inner.settings.auth = true;
        let channel = &mut inner.settings.channels[0];
        channel.models.extend([
            "google/gemini-4-carbon".into(),
            "google/gemini-4-neon".into(),
        ]);
        channel.allowed_models = Some(vec![
            "google/gemini-4-hydrogen".into(),
            "google/gemini-4-carbon".into(),
        ]);
    }
    let base = fixture.url.strip_suffix("/v1/chat/completions").unwrap();
    let models_url = format!("{base}/v1/models");
    let openai = || fixture.client.get(&models_url).bearer_auth(ACCESS_KEY);
    let pocket = || {
        fixture
            .client
            .get(format!("{base}/models"))
            .header("x-goog-api-key", ACCESS_KEY)
    };
    let anthropic = |url| {
        fixture
            .client
            .get(url)
            .header("x-api-key", ACCESS_KEY)
            .header("anthropic-version", "2023-06-01")
    };

    for wire in [OpenAiWire::VertexNative, OpenAiWire::ChatCompletions] {
        fixture.switch(wire);
        let first_page = format!("{models_url}?limit=1");
        let (sdk, app, claude) = tokio::join!(
            openai().send(),
            pocket().send(),
            anthropic(first_page).send()
        );
        let sdk = sdk
            .unwrap()
            .error_for_status()
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        let app = app
            .unwrap()
            .error_for_status()
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        let claude = claude
            .unwrap()
            .error_for_status()
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(sdk, app);
        assert_eq!(sdk["data"][0]["id"], MODEL);
        assert_eq!(sdk["data"][0]["object"], "model");
        assert!(sdk["data"][0]["created"].is_number());
        assert_eq!(sdk["data"].as_array().unwrap().len(), 2);
        assert_eq!(claude["data"][0]["id"], MODEL);
        assert_eq!(claude["data"][0]["type"], "model");
        assert!(chrono::DateTime::parse_from_rfc3339(
            claude["data"][0]["created_at"].as_str().unwrap()
        )
        .is_ok());
        assert_eq!(claude["last_id"], MODEL);
        assert_eq!(claude["has_more"], true);

        let next = anthropic(format!("{models_url}?after_id={MODEL}&limit=1"))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(next["data"][0]["id"], "agent/google/gemini-4-carbon");
        assert_eq!(next["has_more"], false);
        let details = anthropic(format!("{models_url}/{MODEL}"))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(details, claude["data"][0]);
        assert_eq!(
            pocket()
                .header(header::ORIGIN, "https://fixture.invalid")
                .send()
                .await
                .unwrap()
                .status(),
            401
        );
        assert_eq!(
            fixture
                .client
                .get(&models_url)
                .header("x-goog-api-key", UPSTREAM_KEY)
                .send()
                .await
                .unwrap()
                .status(),
            401
        );
    }
    assert!(lock(&fixture.requests).is_empty());
    let answer = fixture
        .client
        .post(&fixture.url)
        .header("x-goog-api-key", ACCESS_KEY)
        .json(&chat(false, "Reply to PocketTavern"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    assert_eq!(
        answer.json::<Value>().await.unwrap()["choices"][0]["message"]["content"],
        "兼容"
    );
}

#[tokio::test]
async fn vertex_stream_distinguishes_refusal_incomplete_and_cancel() {
    for (reply, expected_status) in [
        (Reply::Refusal, 200),
        (Reply::Incomplete, 502),
        (Reply::Waiting, 499),
    ] {
        let fixture = Fixture::new(reply).await;
        let mut response = fixture.request(&chat(true, "scene")).await;
        if matches!(reply, Reply::Waiting) {
            assert!(response.chunk().await.unwrap().is_some());
            drop(response);
        } else {
            let text = response.text().await.unwrap();
            let marker = if matches!(reply, Reply::Refusal) {
                "content_filter"
            } else {
                "incomplete_stream"
            };
            assert!(text.contains(marker), "{text}");
        }
        let status = tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                if let Some(status) = lock(&fixture.g.inner)
                    .diagnostics
                    .back()
                    .map(|entry| entry.status)
                {
                    break status;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(status, expected_status);
        fixture.g.flush_ledger().await.unwrap();
        let usage = lock(&fixture.g.store).gateway_usage_summary(0, 10).unwrap();
        assert_eq!(usage.recent[0].status, expected_status);
        if matches!(reply, Reply::Refusal) {
            let note = lock(&fixture.g.inner)
                .diagnostics
                .back()
                .and_then(|e| e.diag_note.clone());
            assert_eq!(
                note.as_deref(),
                Some("上游 Gemini 拒绝了本次生成（prompt:SAFETY）")
            );
        }
    }
}

#[tokio::test]
async fn pockettavern_ua_is_attributed_in_stream_and_non_stream_ledger() {
    let fixture = Fixture::new(Reply::Complete).await;
    let ua = "PocketTavern/1.15.65 (SillyTavern mobile client)";

    // 非流式
    let resp = fixture
        .client
        .post(&fixture.url)
        .header(header::USER_AGENT, ua)
        .json(&chat(false, "hello"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let _ = resp.text().await.unwrap();

    // 流式
    let resp = fixture
        .client
        .post(&fixture.url)
        .header(header::USER_AGENT, ua)
        .json(&chat(true, "hello stream"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let _ = resp.text().await.unwrap();

    // 等待流式诊断落盘
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if lock(&fixture.g.inner).diagnostics.len() >= 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    fixture.g.flush_ledger().await.unwrap();
    let usage = lock(&fixture.g.store).gateway_usage_summary(0, 10).unwrap();
    assert_eq!(usage.recent.len(), 2);
    assert!(usage
        .recent
        .iter()
        .all(|r| r.agent.as_deref() == Some("pockettavern")));
}

#[tokio::test]
async fn stream_chunk_timeout_allows_active_long_stream_and_stops_silent_or_runaway() {
    // 1. 活跃长流：每 40ms 到达一片，总耗时 ~200ms > chunk_idle(90ms)，不应被误杀
    let timeouts = StreamTimeouts {
        chunk_idle: Duration::from_millis(90),
        max_total: Duration::from_millis(800),
    };
    let mut active = Box::pin(futures::stream::unfold(0u8, |n| async move {
        if n >= 5 {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
        Some((Ok::<Bytes, std::io::Error>(Bytes::from_static(b"x")), n + 1))
    }));
    let started = Instant::now();
    let mut count = 0usize;
    loop {
        match next_stream_chunk(&mut active, started, timeouts).await {
            NextChunk::Item(_) => count += 1,
            NextChunk::Eof => break,
            NextChunk::IdleTimeout => panic!("active stream should not hit idle timeout"),
            NextChunk::TotalTimeout => panic!("active stream should not hit total timeout"),
            NextChunk::TransportError(e) => panic!("unexpected error: {e}"),
        }
    }
    assert_eq!(count, 5);

    // 2. 静默流：无新字节超过 chunk_idle(60ms) 时按时中断
    let mut silent = Box::pin(futures::stream::pending::<Result<Bytes, std::io::Error>>());
    let started = Instant::now();
    let res = next_stream_chunk(
        &mut silent,
        started,
        StreamTimeouts {
            chunk_idle: Duration::from_millis(60),
            max_total: Duration::from_secs(5),
        },
    )
    .await;
    assert!(matches!(res, NextChunk::IdleTimeout));

    // 3. 失控活跃流：持续发字节但超过 max_total(100ms) 时兜底终止
    let mut runaway = Box::pin(futures::stream::unfold((), |_| async {
        tokio::time::sleep(Duration::from_millis(30)).await;
        Some((Ok::<Bytes, std::io::Error>(Bytes::from_static(b"y")), ()))
    }));
    let started = Instant::now();
    let mut hit_total = false;
    for _ in 0..10 {
        if matches!(
            next_stream_chunk(
                &mut runaway,
                started,
                StreamTimeouts {
                    chunk_idle: Duration::from_millis(80),
                    max_total: Duration::from_millis(100),
                },
            )
            .await,
            NextChunk::TotalTimeout
        ) {
            hit_total = true;
            break;
        }
    }
    assert!(hit_total, "runaway stream should hit max_total cap");
}

#[tokio::test]
async fn vertex_regional_endpoint_uses_region_and_falls_back_to_global_on_404_with_cache() {
    let calls: Requests = Requests::default();
    let calls_ref = calls.clone();
    let router = Router::new()
        .route(
            "/v1/projects/fixture/locations/{loc}/publishers/google/models/{model_method}",
            post(
                move |axum::extract::Path((loc, model_method)): axum::extract::Path<(String, String)>,
                      Json(body): Json<Value>| {
                    let calls = calls_ref.clone();
                    async move {
                        lock(&calls).push((format!("{loc}/{model_method}"), body));
                        if loc == "us-central1" && model_method.starts_with("gemini-4-argon:") {
                            return Json(json!({
                                "responseId": "reg-ok",
                                "candidates": [{"index": 0, "content": {"parts": [{"text": "regional-ok"}]}, "finishReason": "STOP"}],
                                "usageMetadata": {"promptTokenCount": 3000, "cachedContentTokenCount": 2500, "candidatesTokenCount": 2}
                            }))
                            .into_response();
                        }
                        if loc == "global" && model_method.starts_with("gemini-4-neon:") {
                            return Json(json!({
                                "responseId": "global-ok",
                                "candidates": [{"index": 0, "content": {"parts": [{"text": "global-fallback-ok"}]}, "finishReason": "STOP"}],
                                "usageMetadata": {"promptTokenCount": 3000, "cachedContentTokenCount": 0, "candidatesTokenCount": 2}
                            }))
                            .into_response();
                        }
                        (
                            StatusCode::NOT_FOUND,
                            Json(json!({"error":{"code":404,"message":"Publisher Model not found in region"}})),
                        )
                            .into_response()
                    }
                },
            ),
        );
    let up_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!(
        "http://{}/v1/projects/fixture/locations/global/endpoints/openapi",
        up_listener.local_addr().unwrap()
    );
    let up_task = tokio::spawn(async move { axum::serve(up_listener, router).await.unwrap() });

    let store = Arc::new(Mutex::new(Store::open_memory().unwrap()));
    lock(&store)
        .vault_upsert(&VaultItem {
            id: "v".into(),
            platform: "gemini".into(),
            label: "fixture".into(),
            hint: "***".into(),
            api_endpoint: base.clone(),
            created_at: 1,
            updated_at: 1,
            ..Default::default()
        })
        .unwrap();
    let settings = json!({
        "auth": false,
        "lan": false,
        "channels": [{
            "channelId": "vertex-reg",
            "vaultId": "v",
            "alias": "agent",
            "source": "agent_platform",
            "baseUrl": base,
            "vertexLocation": "us-central1",
            "systemProxy": false,
            "models": ["google/gemini-4-argon", "google/gemini-4-neon", "google/gemini-4-missing"]
        }]
    });
    lock(&store)
        .set_setting(crate::gateway::CONFIG_KEY, &settings.to_string())
        .unwrap();
    let g = Gateway::with_credentials(store, Arc::new(FixtureCredentials), Arc::new(FixtureAccess))
        .unwrap();
    let gw_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let gw_url = format!(
        "http://{}/v1/chat/completions",
        gw_listener.local_addr().unwrap()
    );
    let gw_task = tokio::spawn(async move {
        axum::serve(
            gw_listener,
            build_router(g).into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(8))
        .build()
        .unwrap();

    // 1. 区域可用模型（argon）直连 us-central1，不触发回落
    let r1: Value = client
        .post(&gw_url)
        .json(&json!({"model":"agent/google/gemini-4-argon","messages":[{"role":"user","content":"hi"}]}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(r1["choices"][0]["message"]["content"], "regional-ok");

    // 2. 仅 global 开放的模型（neon）首轮遇 us-central1 404，无感回落 global
    let r2: Value = client
        .post(&gw_url)
        .json(&json!({"model":"agent/google/gemini-4-neon","messages":[{"role":"user","content":"hi"}]}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(r2["choices"][0]["message"]["content"], "global-fallback-ok");

    // 3. neon 第二轮命中短期回落缓存，直接走 global，不再多打一次 us-central1 404
    let r3: Value = client
        .post(&gw_url)
        .json(&json!({"model":"agent/google/gemini-4-neon","messages":[{"role":"user","content":"next"}]}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(r3["choices"][0]["message"]["content"], "global-fallback-ok");

    // 4. 区域与 global 均 404 的不存在模型：正常返回 404，不死循环
    let r4 = client
        .post(&gw_url)
        .json(&json!({"model":"agent/google/gemini-4-missing","messages":[{"role":"user","content":"hi"}]}))
        .send()
        .await
        .unwrap();
    assert_eq!(r4.status(), StatusCode::NOT_FOUND);

    let paths: Vec<String> = lock(&calls).iter().map(|(p, _)| p.clone()).collect();
    assert_eq!(
        paths,
        vec![
            "us-central1/gemini-4-argon:generateContent",
            "us-central1/gemini-4-neon:generateContent",
            "global/gemini-4-neon:generateContent",
            "global/gemini-4-neon:generateContent",
            "us-central1/gemini-4-missing:generateContent",
            "global/gemini-4-missing:generateContent",
        ]
    );

    // 5. 模型探测：区域 404 的模型会补查 global，确保两个模型都出现在清单并给出清晰说明
    let ch = Published {
        channel_id: "probe".into(),
        vault_id: "v".into(),
        no_upstream_key: false,
        source: "agent_platform".into(),
        wire: OpenAiWire::VertexNative,
        template: String::new(),
        base_url: base,
        alias: "agent".into(),
        host: "127.0.0.1".into(),
        models: vec![],
        manual_models: vec![],
        updated_at: 1,
        allowed_models: None,
        system_proxy: false,
        custom_headers: BTreeMap::new(),
        thinking_mode: Default::default(),
        thought_policy: Default::default(),
        safety_policy: Default::default(),
        vertex_location: "us-central1".into(),
        last_status: "unknown".into(),
        last_error: None,
        last_checked_at: None,
    };
    let fetched = fetch_configured_models(&client, &ch, Some(UPSTREAM_KEY))
        .await
        .expect("regional probe");
    assert!(fetched.fetched.contains(&"google/gemini-4-argon".to_string()));
    assert!(fetched.fetched.contains(&"google/gemini-4-neon".to_string()));
    let note = fetched.probe_note.as_deref().unwrap_or("");
    assert!(note.contains("us-central1") && note.contains("回落 global"), "note={note}");

    up_task.abort();
    gw_task.abort();
}

#[tokio::test]
async fn vertex_prefix_stability_and_cache_attribution_end_to_end() {
    // 4 轮对话依次模拟：首轮 -> 纯追加且高命中 -> 纯追加但副本漂移未命中 -> 中段变动被破坏
    let turn = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let turn_ref = turn.clone();
    let router = Router::new().route(
        JSON_PATH,
        post(move || {
            let turn = turn_ref.clone();
            async move {
                let n = turn.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let cached = match n {
                    0 => 0u64,
                    1 => 56000u64,
                    2 => 0u64, // 模拟 Vertex global 副本漂移导致未命中
                    _ => 664u64,
                };
                Json(json!({
                    "responseId": format!("t-{n}"),
                    "candidates": [{"index": 0, "content": {"parts": [{"text": "ok"}]}, "finishReason": "STOP"}],
                    "usageMetadata": {
                        "promptTokenCount": 60000,
                        "cachedContentTokenCount": cached,
                        "candidatesTokenCount": 4
                    }
                }))
            }
        }),
    );
    let up_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!(
        "http://{}/v1/projects/fixture/locations/global/endpoints/openapi",
        up_listener.local_addr().unwrap()
    );
    let up_task = tokio::spawn(async move { axum::serve(up_listener, router).await.unwrap() });

    let store = Arc::new(Mutex::new(Store::open_memory().unwrap()));
    lock(&store)
        .vault_upsert(&VaultItem {
            id: "v".into(),
            platform: "gemini".into(),
            label: "fixture".into(),
            hint: "***".into(),
            api_endpoint: base.clone(),
            created_at: 1,
            updated_at: 1,
            ..Default::default()
        })
        .unwrap();
    let settings = json!({
        "auth": false, "lan": false,
        "channels": [{"channelId":"vertex","vaultId":"v","alias":"agent","source":"agent_platform",
            "baseUrl":base,"systemProxy":false,"models":["google/gemini-4-hydrogen"]}]
    });
    lock(&store)
        .set_setting(crate::gateway::CONFIG_KEY, &settings.to_string())
        .unwrap();
    let g = Gateway::with_credentials(store, Arc::new(FixtureCredentials), Arc::new(FixtureAccess))
        .unwrap();
    let gw_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let gw_url = format!(
        "http://{}/v1/chat/completions",
        gw_listener.local_addr().unwrap()
    );
    let gw_task = tokio::spawn({
        let g = g.clone();
        async move {
            axum::serve(
                gw_listener,
                build_router(g).into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await
            .unwrap();
        }
    });
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(8))
        .build()
        .unwrap();

    let secret_story = "PRIVATE_STORY_SENTINEL_DO_NOT_LOG";
    let long_ctx = format!("{secret_story} ").repeat(60);

    // Turn 1 (首轮)
    let _ = client
        .post(&gw_url)
        .json(&json!({
            "model": MODEL,
            "messages": [
                {"role":"system","content":"固定角色卡"},
                {"role":"user","content":long_ctx},
                {"role":"assistant","content":"首轮回复"},
                {"role":"user","content":"继续1"}
            ]
        }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();

    // Turn 2 (纯追加 + 高命中)
    let _ = client
        .post(&gw_url)
        .json(&json!({
            "model": MODEL,
            "messages": [
                {"role":"system","content":"固定角色卡"},
                {"role":"user","content":long_ctx},
                {"role":"assistant","content":"首轮回复"},
                {"role":"user","content":"继续1"},
                {"role":"assistant","content":"二轮回复"},
                {"role":"user","content":"继续2"}
            ]
        }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();

    // Turn 3 (纯追加 + 上游副本漂移 0 命中)
    let _ = client
        .post(&gw_url)
        .json(&json!({
            "model": MODEL,
            "messages": [
                {"role":"system","content":"固定角色卡"},
                {"role":"user","content":long_ctx},
                {"role":"assistant","content":"首轮回复"},
                {"role":"user","content":"继续1"},
                {"role":"assistant","content":"二轮回复"},
                {"role":"user","content":"继续2"},
                {"role":"assistant","content":"三轮回复"},
                {"role":"user","content":"继续3"}
            ]
        }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();

    // Turn 4 (客户端改写 contents[1] -> 精准归因 contents[1])
    let _ = client
        .post(&gw_url)
        .json(&json!({
            "model": MODEL,
            "messages": [
                {"role":"system","content":"固定角色卡"},
                {"role":"user","content":long_ctx},
                {"role":"assistant","content":"被客户端篡改的首轮回复"},
                {"role":"user","content":"继续1"},
                {"role":"assistant","content":"二轮回复"},
                {"role":"user","content":"继续2"},
                {"role":"assistant","content":"三轮回复"},
                {"role":"user","content":"继续3"}
            ]
        }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();

    let diags: Vec<GatewayDiagEntry> = lock(&g.inner).diagnostics.iter().cloned().collect();
    assert_eq!(diags.len(), 4);
    assert_eq!(diags[0].prefix_stable_pct, None);
    assert_eq!(diags[0].prefix_first_diff, None);

    assert!(diags[1].prefix_stable_pct.unwrap() >= 80.0);
    assert_eq!(diags[1].prefix_first_diff, None);
    assert!(diags[1].cache_attribution.as_deref().unwrap_or("").contains("命中"));

    assert!(diags[2].prefix_stable_pct.unwrap() >= 80.0);
    assert_eq!(diags[2].prefix_first_diff, None);
    assert!(diags[2].cache_attribution.as_deref().unwrap_or("").contains("副本漂移"));

    assert_eq!(diags[3].prefix_first_diff.as_deref(), Some("contents[1]"));
    assert!(diags[3].cache_attribution.as_deref().unwrap_or("").contains("contents[1]"));

    // 严禁保存或泄露任何消息原文
    let serialized = serde_json::to_string(&diags).unwrap();
    assert!(!serialized.contains(secret_story));

    up_task.abort();
    gw_task.abort();
}
