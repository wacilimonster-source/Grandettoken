use super::*;
use crate::gateway_proto::{
    GatewaySourceKind, OpenAiWire, ThoughtRequestPolicy, VertexSafetyPolicy,
};
use serde_json::{json, Value};

const BASE: &str = "https://aiplatform.googleapis.com/v1/projects/example-project/locations/global/endpoints/openapi";
const MODEL: &str = "google/gemini-4-hydrogen";

fn convert(body: &mut Value) -> Result<Vec<String>, String> {
    from_chat_request(
        body,
        BASE,
        MODEL,
        ThoughtRequestPolicy::FollowClient,
        VertexSafetyPolicy::Default,
    )
}

#[test]
fn vertex_wire_derives_only_official_project_methods_and_valid_models() {
    let wire = OpenAiWire::VertexNative;
    let root = "https://aiplatform.googleapis.com/v1/projects/example-project/locations/global/publishers/google/models";
    assert_eq!(
        wire.request_url(BASE, MODEL, true).unwrap(),
        format!("{root}/gemini-4-hydrogen:streamGenerateContent?alt=sse")
    );
    assert_eq!(
        wire.request_url(BASE, "gemini-4-hydrogen", false).unwrap(),
        format!("{root}/gemini-4-hydrogen:generateContent")
    );
    for model in [
        "other/gemini-4-hydrogen",
        "google/gemini-../fetch",
        "gemini-4-hydrogen?alt=proto",
    ] {
        assert!(wire.request_url(BASE, model, true).is_err());
    }
    assert!(wire
        .validate_channel(GatewaySourceKind::OpenAiCompat, BASE)
        .is_err());
    assert!(wire
        .validate_channel(
            GatewaySourceKind::AgentPlatform,
            &BASE.replace("googleapis.com", "googleapis.com.example.com")
        )
        .is_err());
}

#[test]
fn vertex_request_preserves_explicit_thinking_and_reports_unsupported_input() {
    let mut body = json!({"stream":true,"messages":[{"role":"user","content":[
        {"type":"text","text":"describe"},{"type":"image_url","image_url":{"url":"data:image/png;base64,YQ=="}}
    ]}],"include_reasoning":true,"reasoning_effort":"high","stop":["---"],
        "extra_body":{"google":{"thinking_config":{"include_thoughts":false,"thinking_level":"low"}}}});
    let mut multiple = body.clone();
    multiple["n"] = json!(2);
    assert!(convert(&mut multiple).unwrap_err().contains("n 须为 1"));

    let mut audio = body.clone();
    audio["modalities"] = json!(["text", "audio"]);
    assert_eq!(convert(&mut audio).unwrap_err(), "Vertex 原生模式仅支持文本回复");

    let mut remote = body.clone();
    remote["messages"][0]["content"][1]["image_url"]["url"] =
        json!("https://example.com/image.png");
    assert!(convert(&mut remote)
        .unwrap_err()
        .contains("base64 data URL"));

    convert(&mut body).unwrap();
    assert_eq!(
        body["contents"][0]["parts"][1]["inlineData"],
        json!({"mimeType":"image/png","data":"YQ=="})
    );
    assert_eq!(
        body["generationConfig"]["thinkingConfig"],
        json!({"thinkingLevel":"LOW","includeThoughts":false})
    );
    assert_eq!(body["generationConfig"]["stopSequences"], json!(["---"]));
}

#[test]
fn vertex_accepts_blank_arguments_for_parameterless_tools() {
    for arguments in ["", " \n\t ", "{}", "[]", "{"] {
        let mut body = json!({"messages":[
            {"role":"user","content":"Get the current time"},
            {"role":"assistant","tool_calls":[{"id":"call_time","type":"function",
                "function":{"name":"clock","arguments":arguments}}]},
            {"role":"tool","tool_call_id":"call_time","content":"noon"}
        ]});
        let result = convert(&mut body);
        if matches!(arguments, "[]" | "{") {
            assert_eq!(result.unwrap_err(), "工具参数须为 JSON 对象");
        } else {
            result.unwrap();
            assert_eq!(body["contents"][1]["parts"][0]["functionCall"]["args"], json!({}));
        }
    }
}

#[test]
fn vertex_stream_tool_indices_and_signatures_replay_in_call_order() {
    let mut stream = VertexChatStream::new(MODEL, false);
    let packets = [
        json!({"responseId":"fixture", "candidates":[{"index":0,"content":{"parts":[
            {"functionCall":{"name":"read_label","args":{"item":"灯笼"}},"thoughtSignature":"dGhvdWdodA=="}
        ]}}]}),
        json!({"candidates":[{"index":0,"content":{"parts":[
            {"functionCall":{"name":"read_label","args":{"item":"手电"}}}
        ]},"finishReason":"STOP"}]}),
    ];
    let encoded = format!("data: {}\r\n\r\ndata: {}", packets[0], packets[1]);
    let mut frames: Vec<_> = encoded
        .as_bytes()
        .chunks(7)
        .flat_map(|bytes| stream.push_bytes(bytes))
        .collect();
    frames.extend(stream.finish());
    assert_eq!(frames.len(), 2);
    assert_eq!(frames[1]["choices"][0]["finish_reason"], "tool_calls");
    let calls: Vec<_> = frames
        .iter()
        .map(|frame| &frame["choices"][0]["delta"]["tool_calls"][0])
        .collect();
    assert_eq!(calls[0]["index"], 0);
    assert_eq!(calls[1]["index"], 1);
    assert_ne!(calls[0]["id"], calls[1]["id"]);

    let mut followup = json!({"messages":[{"role":"user","content":"Read both labels"},
        {"role":"assistant","content":null,"tool_calls":calls},
        {"role":"tool","tool_call_id":calls[1]["id"],"content":"{\"color\":\"white\"}"},
        {"role":"tool","tool_call_id":calls[0]["id"],"content":"{\"color\":\"blue\"}"}]});
    let mut wrong_id = followup.clone();
    wrong_id["messages"][2]["tool_call_id"] = json!("missing");
    assert!(convert(&mut wrong_id).unwrap_err().contains("未匹配"));

    convert(&mut followup).unwrap();
    let parts = &followup["contents"][1]["parts"];
    assert_eq!(
        parts[0],
        json!({"functionCall":{"name":"read_label","args":{"item":"灯笼"}},"thoughtSignature":"dGhvdWdodA=="})
    );
    assert_eq!(
        parts[1],
        json!({"functionCall":{"name":"read_label","args":{"item":"手电"}}})
    );
    assert_eq!(
        followup["contents"][2]["parts"],
        json!([
            {"functionResponse":{"name":"read_label","response":{"color":"blue"}}},
            {"functionResponse":{"name":"read_label","response":{"color":"white"}}}
        ])
    );
}

#[test]
fn vertex_refusal_preserves_prompt_block_and_candidate_finish_reasons() {
    // 非流式：promptFeedback.blockReason
    let prompt_blocked = to_chat_completion(
        &json!({"responseId":"r1","promptFeedback":{"blockReason":"PROHIBITED_CONTENT"}}),
        MODEL,
    )
    .unwrap();
    assert_eq!(prompt_blocked["choices"][0]["finish_reason"], "content_filter");
    assert_eq!(
        prompt_blocked["choices"][0]["message"]["refusal"],
        "上游 Gemini 拒绝了本次生成（prompt:PROHIBITED_CONTENT）"
    );

    // 非流式：候选级 finishReason（含 FINISH_REASON_ 前缀剥离）
    let cand_blocked = to_chat_completion(
        &json!({"responseId":"r2","candidates":[{"index":0,"content":{"parts":[{"text":"先想","thought":true}]},"finishReason":"FINISH_REASON_SAFETY"}]}),
        MODEL,
    )
    .unwrap();
    assert_eq!(cand_blocked["choices"][0]["finish_reason"], "content_filter");
    assert_eq!(
        cand_blocked["choices"][0]["message"]["refusal"],
        "上游 Gemini 拒绝了本次生成（SAFETY）"
    );

    // 流式：promptFeedback.blockReason
    let mut s1 = VertexChatStream::new(MODEL, false);
    let mut f1 = s1.push_bytes(
        br#"data: {"responseId":"s1","promptFeedback":{"blockReason":"SAFETY"}}

"#,
    );
    f1.extend(s1.finish());
    assert_eq!(f1[0]["choices"][0]["finish_reason"], "content_filter");
    assert_eq!(
        f1[0]["choices"][0]["delta"]["refusal"],
        "上游 Gemini 拒绝了本次生成（prompt:SAFETY）"
    );

    // 流式：候选级 finishReason（先输出思考，再触发 PROHIBITED_CONTENT）
    let mut s2 = VertexChatStream::new(MODEL, false);
    let mut f2 = s2.push_bytes(
        r#"data: {"responseId":"s2","candidates":[{"index":0,"content":{"parts":[{"text":"思考中","thought":true}]}}]}

data: {"candidates":[{"index":0,"finishReason":"PROHIBITED_CONTENT"}]}

"#
        .as_bytes(),
    );
    f2.extend(s2.finish());
    assert_eq!(f2.len(), 2);
    assert_eq!(f2[1]["choices"][0]["finish_reason"], "content_filter");
    assert_eq!(
        f2[1]["choices"][0]["delta"]["refusal"],
        "上游 Gemini 拒绝了本次生成（PROHIBITED_CONTENT）"
    );
}

#[test]
fn vertex_safety_policy_default_off_and_client_override() {
    // 序列化与默认值兼容
    assert_eq!(serde_json::to_string(&VertexSafetyPolicy::Default).unwrap(), "\"default\"");
    assert_eq!(serde_json::to_string(&VertexSafetyPolicy::Off).unwrap(), "\"off\"");
    assert_eq!(
        serde_json::from_str::<VertexSafetyPolicy>("\"off\"").unwrap(),
        VertexSafetyPolicy::Off
    );
    assert_eq!(VertexSafetyPolicy::parse("off"), VertexSafetyPolicy::Off);
    assert_eq!(VertexSafetyPolicy::parse("default"), VertexSafetyPolicy::Default);

    // Default：不主动下发 safetySettings
    let mut req_default = json!({"messages":[{"role":"user","content":"hi"}]});
    let t_default = from_chat_request(
        &mut req_default,
        BASE,
        MODEL,
        ThoughtRequestPolicy::FollowClient,
        VertexSafetyPolicy::Default,
    )
    .unwrap();
    assert!(req_default.get("safetySettings").is_none());
    assert!(!t_default.iter().any(|t| t == "set:safety_settings(off)"));

    // Off：下发 5 类可配置安全类别 OFF
    let mut req_off = json!({"messages":[{"role":"user","content":"hi"}]});
    let t_off = from_chat_request(
        &mut req_off,
        BASE,
        MODEL,
        ThoughtRequestPolicy::FollowClient,
        VertexSafetyPolicy::Off,
    )
    .unwrap();
    let arr = req_off["safetySettings"].as_array().unwrap();
    assert_eq!(arr.len(), 5);
    assert!(arr.iter().all(|item| item["threshold"] == "OFF"));
    assert!(t_off.iter().any(|t| t == "set:safety_settings(off)"));

    // 客户端显式传入 safetySettings 时不覆盖（即使渠道设为 Off）
    let mut req_client = json!({
        "messages":[{"role":"user","content":"hi"}],
        "extra_body":{"google":{"safetySettings":[{"category":"HARM_CATEGORY_HATE_SPEECH","threshold":"BLOCK_LOW_AND_ABOVE"}]}}
    });
    let t_client = from_chat_request(
        &mut req_client,
        BASE,
        MODEL,
        ThoughtRequestPolicy::FollowClient,
        VertexSafetyPolicy::Off,
    )
    .unwrap();
    let arr = req_client["safetySettings"].as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["threshold"], "BLOCK_LOW_AND_ABOVE");
    assert!(!t_client.iter().any(|t| t == "set:safety_settings(off)"));
}

#[test]
fn system_only_messages_promote_last_part_to_user_content() {
    let mut req = json!({
        "messages": [
            {"role": "system", "content": "You are a helpful narrator."},
            {"role": "system", "content": "[Start a new Chat]"}
        ]
    });
    from_chat_request(
        &mut req,
        BASE,
        MODEL,
        ThoughtRequestPolicy::FollowClient,
        VertexSafetyPolicy::Default,
    )
    .unwrap();
    assert_eq!(
        req["systemInstruction"]["parts"],
        json!([{"text": "You are a helpful narrator."}])
    );
    assert_eq!(
        req["contents"],
        json!([{"role": "user", "parts": [{"text": "[Start a new Chat]"}]}])
    );

    // 仅有一条 system 消息时，无 systemInstruction，contents 含该消息
    let mut single = json!({
        "messages": [{"role": "system", "content": "[Start a new Chat]"}]
    });
    from_chat_request(
        &mut single,
        BASE,
        MODEL,
        ThoughtRequestPolicy::FollowClient,
        VertexSafetyPolicy::Default,
    )
    .unwrap();
    assert!(single.get("systemInstruction").is_none());
    assert_eq!(
        single["contents"],
        json!([{"role": "user", "parts": [{"text": "[Start a new Chat]"}]}])
    );
}

#[test]
fn gemini_helium_maps_all_five_thinking_levels_in_vertex_native() {
    for (effort, expected) in [
        ("minimal", "MINIMAL"),
        ("low", "LOW"),
        ("medium", "MEDIUM"),
        ("high", "HIGH"),
        ("xhigh", "XHIGH"),
    ] {
        let mut req = json!({
            "messages": [{"role": "user", "content": "hi"}],
            "reasoning_effort": effort
        });
        from_chat_request(
            &mut req,
            BASE,
            "google/gemini-helium",
            ThoughtRequestPolicy::FollowClient,
            VertexSafetyPolicy::Default,
        )
        .unwrap();
        assert_eq!(
            req.pointer("/generationConfig/thinkingConfig/thinkingLevel"),
            Some(&json!(expected)),
            "reasoning_effort={effort}"
        );
    }
}

#[test]
fn vertex_stream_preserves_cached_tokens_across_content_filter_zero_and_early_eof() {
    // 1. 前序帧含 cachedContentTokenCount，后续 SAFETY 拦截帧不含该字段：不能丢失
    let mut s1 = VertexChatStream::new(MODEL, true);
    let _ = s1.push_bytes(
        concat!(
            "data: {\"responseId\":\"u1\",\"candidates\":[{\"index\":0,\"content\":{\"parts\":[{\"text\":\"先想\",\"thought\":true}]}}],\"usageMetadata\":{\"promptTokenCount\":60000,\"cachedContentTokenCount\":54000,\"thoughtsTokenCount\":20}}\n\n",
            "data: {\"candidates\":[{\"index\":0,\"finishReason\":\"SAFETY\"}],\"usageMetadata\":{\"promptTokenCount\":60000,\"candidatesTokenCount\":5,\"totalTokenCount\":60025}}\n\n"
        )
        .as_bytes(),
    );
    let tail1 = s1.finish();
    let usage1 = s1.usage().expect("usage1");
    assert_eq!(usage1.pointer("/prompt_tokens_details/cached_tokens"), Some(&json!(54000)));
    assert_eq!(usage1["prompt_tokens"], json!(60000));
    assert_eq!(usage1.pointer("/completion_tokens_details/reasoning_tokens"), Some(&json!(20)));
    assert_eq!(
        tail1.last().unwrap().pointer("/usage/prompt_tokens_details/cached_tokens"),
        Some(&json!(54000))
    );

    // 2. 后续 content_filter 帧显式发送 cachedContentTokenCount=0：不能覆盖已收到的 54000
    let mut s2 = VertexChatStream::new(MODEL, true);
    let _ = s2.push_bytes(
        concat!(
            "data: {\"responseId\":\"u2\",\"candidates\":[{\"index\":0,\"content\":{\"parts\":[{\"text\":\"部分\"}]}}],\"usageMetadata\":{\"promptTokenCount\":60000,\"cachedContentTokenCount\":54000}}\n\n",
            "data: {\"candidates\":[{\"index\":0,\"finishReason\":\"SAFETY\"}],\"usageMetadata\":{\"promptTokenCount\":60000,\"cachedContentTokenCount\":0,\"candidatesTokenCount\":3}}\n\n"
        )
        .as_bytes(),
    );
    let _ = s2.finish();
    let usage2 = s2.usage().expect("usage2");
    assert_eq!(usage2.pointer("/prompt_tokens_details/cached_tokens"), Some(&json!(54000)));

    // 3. 提前断流（无 finishReason 直接 EOF）与中途上游 error 帧：均保留已收到的 cachedContentTokenCount
    let mut s3 = VertexChatStream::new(MODEL, false);
    let _ = s3.push_bytes(
        b"data: {\"responseId\":\"u3\",\"candidates\":[{\"index\":0,\"content\":{\"parts\":[{\"text\":\"half\"}]}}],\"usageMetadata\":{\"promptTokenCount\":40000,\"cachedContentTokenCount\":36000}}\n\n",
    );
    let _ = s3.finish();
    assert_eq!(
        s3.usage().unwrap().pointer("/prompt_tokens_details/cached_tokens"),
        Some(&json!(36000))
    );

    let mut s4 = VertexChatStream::new(MODEL, false);
    let _ = s4.push_bytes(
        concat!(
            "data: {\"responseId\":\"u4\",\"candidates\":[{\"index\":0,\"content\":{\"parts\":[{\"text\":\"ok\"}]}}],\"usageMetadata\":{\"promptTokenCount\":40000,\"cachedContentTokenCount\":35000}}\n\n",
            "data: {\"error\":{\"code\":500,\"message\":\"internal\"},\"usageMetadata\":{\"promptTokenCount\":40000,\"cachedContentTokenCount\":0}}\n\n"
        )
        .as_bytes(),
    );
    let _ = s4.finish();
    assert_eq!(
        s4.usage().unwrap().pointer("/prompt_tokens_details/cached_tokens"),
        Some(&json!(35000))
    );
}
