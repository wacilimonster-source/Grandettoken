use super::*;
use crate::gateway_proto::{GatewaySourceKind, OpenAiWire, ThoughtRequestPolicy};
use serde_json::{json, Value};

const BASE: &str = "https://aiplatform.googleapis.com/v1/projects/example-project/locations/global/endpoints/openapi";
const MODEL: &str = "google/gemini-4-hydrogen";

fn convert(body: &mut Value) -> Result<Vec<String>, String> {
    from_chat_request(body, BASE, MODEL, ThoughtRequestPolicy::FollowClient)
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
