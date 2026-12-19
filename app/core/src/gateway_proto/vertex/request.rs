use super::super::{
    request::prepare_upstream_body, GatewaySourceKind, ThoughtRequestPolicy, VertexSafetyPolicy,
};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// Vertex 原生接口可配置的 5 类安全分类（不含无法关闭的上游硬底线 `PROHIBITED_CONTENT`）。
pub const VERTEX_NATIVE_SAFETY_CATEGORIES: &[&str] = &[
    "HARM_CATEGORY_HATE_SPEECH",
    "HARM_CATEGORY_DANGEROUS_CONTENT",
    "HARM_CATEGORY_HARASSMENT",
    "HARM_CATEGORY_SEXUALLY_EXPLICIT",
    "HARM_CATEGORY_CIVIC_INTEGRITY",
];

pub fn from_chat_request(
    body: &mut Value,
    base_url: &str,
    model: &str,
    thought_policy: ThoughtRequestPolicy,
    safety_policy: VertexSafetyPolicy,
) -> Result<Vec<String>, String> {
    let bare_model = model.strip_prefix("google/").unwrap_or(model);
    if body["modalities"]
        .as_array()
        .is_some_and(|values| values.iter().any(|value| value != "text"))
    {
        return Err("Vertex 原生模式仅支持文本回复".into());
    }
    let choices = candidate_count(body)?;
    // The native streaming method only supports one candidate per request.
    if body["stream"] == true && choices.is_some_and(|n| n > 1) {
        return Err("Vertex 原生流式请求的 n 须为 1".into());
    }
    let explicit_thinking = google(body)
        .and_then(|obj| field(obj, "thinking_config", "thinkingConfig"))
        .cloned();
    let explicit_safety = google(body)
        .and_then(|obj| field(obj, "safety_settings", "safetySettings"))
        .cloned();
    let original_effort = body["reasoning_effort"].as_str().map(str::to_owned);
    let mut transforms = prepare_upstream_body(
        GatewaySourceKind::AgentPlatform,
        base_url,
        model,
        thought_policy,
        body,
    )
    .transforms;
    transforms.retain(|transform| transform != "set:safety_settings(off)");
    if choices.is_some() {
        transforms.retain(|transform| transform != "strip:n");
    }

    let messages = body["messages"]
        .as_array()
        .ok_or("Vertex 原生请求需要 messages 数组")?;
    let (system, contents) = convert_messages(messages)?;
    let mut request = json!({"contents": contents});
    if !system.is_empty() {
        request["systemInstruction"] = json!({"parts": system});
    }

    let extras = google(body);
    if let Some(safety) = explicit_safety {
        request["safetySettings"] = safety;
    } else if safety_policy == VertexSafetyPolicy::Off {
        let settings: Vec<Value> = VERTEX_NATIVE_SAFETY_CATEGORIES
            .iter()
            .map(|cat| json!({"category": cat, "threshold": "OFF"}))
            .collect();
        request["safetySettings"] = Value::Array(settings);
        transforms.push("set:safety_settings(off)".into());
    }
    if let Some(extra) = extras {
        if let Some(value) = field(extra, "cached_content", "cachedContent") {
            request["cachedContent"] = value.clone();
        }
    }
    add_tools(body, extras, &mut request)?;

    let mut config = generation_config(body, choices)?;
    let prepared_thinking = extras.and_then(|obj| field(obj, "thinking_config", "thinkingConfig"));
    let effort = body["reasoning_effort"]
        .as_str()
        .or(original_effort.as_deref());
    let thinking = thinking_config(
        explicit_thinking.as_ref().or(prepared_thinking),
        prepared_thinking,
        effort,
        bare_model,
    );
    if !thinking.is_empty() {
        config.insert("thinkingConfig".into(), Value::Object(thinking));
    }
    if !config.is_empty() {
        request["generationConfig"] = Value::Object(config);
    }
    *body = request;
    transforms.push("wire:vertex_native".into());
    Ok(transforms)
}

fn field<'a>(value: &'a Value, snake: &str, camel: &str) -> Option<&'a Value> {
    value
        .get(snake)
        .filter(|value| !value.is_null())
        .or_else(|| value.get(camel).filter(|value| !value.is_null()))
}

fn google(body: &Value) -> Option<&Value> {
    body.pointer("/extra_body/google")
}

fn candidate_count(body: &Value) -> Result<Option<u64>, String> {
    match body.get("n").filter(|value| !value.is_null()) {
        Some(value) => value
            .as_u64()
            .filter(|n| (1..=8).contains(n))
            .map(Some)
            .ok_or_else(|| "Vertex 原生请求的 n 须为 1 到 8 的整数".into()),
        None => Ok(None),
    }
}

fn generation_config(body: &Value, choices: Option<u64>) -> Result<Map<String, Value>, String> {
    let mut cfg = Map::new();
    for (chat, vertex) in [
        ("max_tokens", "maxOutputTokens"),
        ("temperature", "temperature"),
        ("top_p", "topP"),
        ("top_k", "topK"),
        ("frequency_penalty", "frequencyPenalty"),
        ("presence_penalty", "presencePenalty"),
    ] {
        if let Some(value) = body.get(chat).filter(|value| !value.is_null()) {
            cfg.insert(vertex.into(), value.clone());
        }
    }
    if let Some(n) = choices.filter(|&n| n > 1) {
        cfg.insert("candidateCount".into(), json!(n));
    }
    match &body["stop"] {
        Value::Null => {}
        Value::String(s) => {
            cfg.insert("stopSequences".into(), json!([s]));
        }
        Value::Array(values) if values.iter().all(Value::is_string) => {
            cfg.insert("stopSequences".into(), json!(values));
        }
        _ => return Err("Vertex 原生请求的 stop 须为字符串或字符串数组".into()),
    }
    match body["response_format"]["type"].as_str() {
        None | Some("text") => {}
        Some("json_object") => {
            cfg.insert("responseMimeType".into(), json!("application/json"));
        }
        Some("json_schema") => {
            let schema = body
                .pointer("/response_format/json_schema/schema")
                .filter(|schema| schema.is_object())
                .ok_or("Vertex 原生请求缺少 JSON Schema")?;
            cfg.insert("responseMimeType".into(), json!("application/json"));
            cfg.insert("responseJsonSchema".into(), schema.clone());
        }
        _ => {
            return Err(
                "Vertex 原生请求的 response_format 须为 text、json_object 或 json_schema".into(),
            )
        }
    }
    Ok(cfg)
}

fn thinking_config(
    explicit: Option<&Value>,
    prepared: Option<&Value>,
    effort: Option<&str>,
    model: &str,
) -> Map<String, Value> {
    let mut cfg = Map::new();
    if let Some(source) = explicit {
        if let Some(level) =
            field(source, "thinking_level", "thinkingLevel").and_then(Value::as_str)
        {
            cfg.insert("thinkingLevel".into(), json!(level.to_ascii_uppercase()));
        }
        if let Some(value) = field(source, "thinking_budget", "thinkingBudget") {
            cfg.insert("thinkingBudget".into(), value.clone());
        }
    }
    if let Some(include) = explicit
        .and_then(|s| field(s, "include_thoughts", "includeThoughts"))
        .or_else(|| prepared.and_then(|s| field(s, "include_thoughts", "includeThoughts")))
    {
        cfg.insert("includeThoughts".into(), include.clone());
    }
    if !cfg.contains_key("thinkingLevel") && !cfg.contains_key("thinkingBudget") {
        if let Some(effort) = effort {
            set_effort(&mut cfg, model, effort);
        }
    }
    cfg
}

fn set_effort(cfg: &mut Map<String, Value>, model: &str, effort: &str) {
    if model.starts_with("gemini-2.5") {
        let budget = match effort {
            "none" if !model.contains("pro") => 0,
            "none" | "minimal" if model.contains("flash-lite") => 512,
            "none" | "minimal" => 128,
            "low" => 1024,
            "medium" => 8192,
            "high" => 24576,
            _ => return,
        };
        cfg.insert("thinkingBudget".into(), json!(budget));
    } else if model.starts_with("gemini-3")
        || model.starts_with("gemini-4")
        || model == "gemini-helium"
        || model.starts_with("gemini-helium-")
    {
        let supports_minimal = matches!(
            model,
            "gemini-3-flash-preview"
                | "gemini-3.1-flash-lite"
                | "gemini-3.5-flash-lite"
                | "gemini-3.5-flash"
                | "gemini-3.6-flash"
                | "gemini-helium"
        );
        let level = match effort {
            "none" | "minimal" if supports_minimal => "MINIMAL",
            "none" | "minimal" | "low" => "LOW",
            "medium" => "MEDIUM",
            "high" => "HIGH",
            "xhigh" if matches!(model, "gemini-4-hydrogen" | "gemini-4-neon" | "gemini-helium") => {
                "XHIGH"
            }
            _ => return,
        };
        cfg.insert("thinkingLevel".into(), json!(level));
    }
}

fn convert_messages(messages: &[Value]) -> Result<(Vec<Value>, Vec<Value>), String> {
    let mut system = Vec::new();
    let mut contents = Vec::new();
    let mut calls = Vec::new();
    let mut results = BTreeMap::new();
    for message in messages {
        if message["role"] == "tool" {
            let id = message["tool_call_id"]
                .as_str()
                .ok_or("工具消息缺少 tool_call_id")?;
            if !calls.iter().any(|(call_id, _)| *call_id == id) || results.contains_key(id) {
                return Err("工具结果未匹配到当前 Vertex 对话中的调用".into());
            }
            results.insert(id, tool_result(&message["content"])?);
            continue;
        }
        flush_tool_results(&mut contents, &mut calls, &mut results)?;
        let role = message["role"]
            .as_str()
            .ok_or("Vertex 原生请求的消息缺少 role")?;
        if matches!(role, "system" | "developer") && contents.is_empty() {
            system.extend(text_parts(&message["content"], false)?);
            continue;
        }
        let native_role = match role {
            "user" | "system" | "developer" => "user",
            "assistant" => "model",
            _ => return Err("Vertex 原生请求包含不支持的消息角色".into()),
        };
        let mut parts = text_parts(&message["content"], role == "user")?;
        if let Some(name) = message["name"].as_str().filter(|name| !name.is_empty()) {
            if let Some(first) = parts.first_mut().filter(|part| part["text"].is_string()) {
                first["text"] = json!(format!(
                    "{name}: {}",
                    first["text"].as_str().unwrap_or_default()
                ));
            }
        }
        if role == "assistant" {
            if let Some(last) = parts.last_mut() {
                append_signature(last, message);
            }
            if let Some(entries) = message["tool_calls"].as_array() {
                for call in entries {
                    let id = call["id"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .ok_or("工具调用缺少 id")?;
                    let name = call
                        .pointer("/function/name")
                        .and_then(Value::as_str)
                        .ok_or("工具调用缺少名称")?;
                    if calls.iter().any(|(key, _)| *key == id) {
                        return Err("Vertex 原生请求包含重复的工具调用 id".into());
                    }
                    let args = call
                        .pointer("/function/arguments")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("{}");
                    let args: Value =
                        serde_json::from_str(args).map_err(|_| "工具参数须为 JSON 对象")?;
                    if !args.is_object() {
                        return Err("工具参数须为 JSON 对象".into());
                    }
                    let mut part = json!({"functionCall":{"name":name,"args":args}});
                    append_signature(&mut part, call);
                    parts.push(part);
                    calls.push((id, name));
                }
            }
        }
        append_content(&mut contents, native_role, parts);
    }
    flush_tool_results(&mut contents, &mut calls, &mut results)?;
    if contents.is_empty() {
        // SillyTavern 开场/空对话请求可能全部为 system 消息（例如 `[Start a new Chat]`）；
        // Vertex 原生接口要求 `contents` 非空，将最后一段系统提示提升为 user 轮次避免 400。
        if let Some(last) = system.pop() {
            append_content(&mut contents, "user", vec![last]);
        } else {
            return Err("Vertex 原生请求至少需要一条对话消息".into());
        }
    }
    Ok((system, contents))
}

fn append_signature(part: &mut Value, owner: &Value) {
    if let Some(sig) = owner
        .pointer("/extra_content/google/thought_signature")
        .and_then(Value::as_str)
    {
        part["thoughtSignature"] = json!(sig);
    }
}

fn append_content(contents: &mut Vec<Value>, role: &str, parts: Vec<Value>) {
    if parts.is_empty() {
        return;
    }
    if let Some(previous) = contents
        .last_mut()
        .filter(|c| c["role"] == role)
        .and_then(|c| c["parts"].as_array_mut())
    {
        previous.extend(parts);
    } else {
        contents.push(json!({"role": role, "parts": parts}));
    }
}

fn flush_tool_results<'a>(
    contents: &mut Vec<Value>,
    calls: &mut Vec<(&'a str, &'a str)>,
    results: &mut BTreeMap<&'a str, Value>,
) -> Result<(), String> {
    if calls.len() != results.len() {
        return Err("Vertex 原生请求需为同轮所有工具调用提供结果".into());
    }
    // Vertex v1 matches parallel results by position, while Chat Completions identifies them by id.
    let parts = calls
        .drain(..)
        .filter_map(|(id, name)| {
            results
                .remove(id)
                .map(|response| json!({"functionResponse":{"name":name,"response":response}}))
        })
        .collect();
    append_content(contents, "user", parts);
    Ok(())
}

fn tool_result(value: &Value) -> Result<Value, String> {
    if value.is_object() {
        return Ok(value.clone());
    }
    let text = text_parts(value, false)?
        .iter()
        .filter_map(|part| part["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    Ok(match serde_json::from_str::<Value>(&text) {
        Ok(value) if value.is_object() => value,
        Ok(value) => json!({"output": value}),
        Err(_) => json!({"output": text}),
    })
}

fn text_parts(content: &Value, images: bool) -> Result<Vec<Value>, String> {
    match content {
        Value::Null => Ok(Vec::new()),
        Value::String(text) => Ok(vec![json!({"text": text})]),
        Value::Array(parts) => parts
            .iter()
            .map(|part| match part["type"].as_str() {
                Some("text") => part["text"]
                    .as_str()
                    .map(|text| json!({"text": text}))
                    .ok_or_else(|| "消息文本格式无效".into()),
                Some("image_url") if images => image_part(part),
                _ => Err("Vertex 原生模式支持文本与用户消息中的内嵌图片".into()),
            })
            .collect(),
        _ => Err("Vertex 原生请求的消息 content 格式无效".into()),
    }
}

fn image_part(part: &Value) -> Result<Value, String> {
    let url = part
        .pointer("/image_url/url")
        .and_then(Value::as_str)
        .ok_or("图片缺少 URL")?;
    let (mime, data) = url
        .strip_prefix("data:")
        .and_then(|value| value.split_once(";base64,"))
        .filter(|(mime, data)| mime.starts_with("image/") && !data.is_empty())
        .ok_or("Vertex 原生模式的图片须为 base64 data URL")?;
    Ok(json!({"inlineData":{"mimeType":mime,"data":data}}))
}

fn add_tools(body: &Value, extras: Option<&Value>, request: &mut Value) -> Result<(), String> {
    if !body["functions"].is_null() || !body["function_call"].is_null() {
        return Err("Vertex 原生模式请使用 tools 和 tool_choice 传入函数".into());
    }
    let mut native = extras
        .and_then(|extra| extra["tools"].as_array())
        .cloned()
        .unwrap_or_default();
    if let Some(tools) = body["tools"].as_array() {
        let declarations = tools
            .iter()
            .map(|tool| {
                let function = &tool["function"];
                let name = function["name"].as_str().ok_or("Vertex 工具缺少函数名称")?;
                if tool["type"] != "function" {
                    return Err("Vertex 原生模式只转换 Chat Completions 函数工具");
                }
                let mut declaration = json!({"name": name});
                if let Some(description) = function.get("description") {
                    declaration["description"] = description.clone();
                }
                if let Some(parameters) = function.get("parameters") {
                    declaration["parametersJsonSchema"] = parameters.clone();
                }
                Ok(declaration)
            })
            .collect::<Result<Vec<_>, &str>>()?;
        if !declarations.is_empty() {
            native.push(json!({"functionDeclarations":declarations}));
        }
    }
    if native.is_empty() {
        return if body["tool_choice"].is_null()
            || matches!(body["tool_choice"].as_str(), Some("auto" | "none"))
        {
            Ok(())
        } else {
            Err("Vertex 原生请求的 tool_choice 需要相应的工具".into())
        };
    }
    request["tools"] = json!(native);
    let mode = match &body["tool_choice"] {
        Value::Null => return Ok(()),
        Value::String(choice) => match choice.as_str() {
            "none" => json!({"mode":"NONE"}),
            "auto" => json!({"mode":"AUTO"}),
            "required" => json!({"mode":"ANY"}),
            _ => return Err("Vertex 原生请求包含不支持的 tool_choice".into()),
        },
        choice if choice["type"] == "function" => {
            let name = choice
                .pointer("/function/name")
                .and_then(Value::as_str)
                .ok_or("工具选择缺少函数名称")?;
            json!({"mode":"ANY","allowedFunctionNames":[name]})
        }
        _ => return Err("Vertex 原生请求包含不支持的 tool_choice".into()),
    };
    request["toolConfig"] = json!({"functionCallingConfig":mode});
    Ok(())
}
