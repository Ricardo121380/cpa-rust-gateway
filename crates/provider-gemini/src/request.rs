use crate::{invalid, protocol_error};
use gateway_core::{CanonicalRequest, GatewayError, InputTokenCount, MessageContent};
use gateway_upstream::EndpointUrl;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use url::Url;

/// Validated configured models prefix. Model/action are appended as a single owned segment.
#[derive(Clone, Debug)]
pub struct GeminiEndpoint(EndpointUrl);

impl GeminiEndpoint {
    /// Builds a native models prefix, preserving any configured relay base path.
    ///
    /// # Errors
    /// Rejects ambiguous, credential-bearing or non-HTTP(S) configuration.
    pub fn try_new(base: &str, path: &str) -> Result<Self, GatewayError> {
        EndpointUrl::compose(base, path)
            .map(Self)
            .map_err(|_| invalid())
    }
    /// Builds one of the three supported native operation URLs; keys never enter URLs.
    ///
    /// # Errors
    /// Rejects malformed model IDs and unknown actions.
    pub fn target(&self, model: &str, action: &str) -> Result<Url, GatewayError> {
        let model = model.strip_prefix("models/").unwrap_or(model);
        if !valid_model(model)
            || !matches!(
                action,
                "generateContent" | "streamGenerateContent" | "countTokens"
            )
        {
            return Err(invalid());
        }
        let mut url = self.0.as_url().clone();
        url.set_path(&format!(
            "{}/{}:{}",
            url.path().trim_end_matches('/'),
            model,
            action
        ));
        if action == "streamGenerateContent" {
            url.set_query(Some("alt=sse"));
        }
        Ok(url)
    }
}

/// Encodes normalized canonical text/tool input, retaining native signed function parts.
///
/// # Errors
/// Rejects unsupported content, malformed history and unrepresentable controls.
pub fn build_request(
    request: &CanonicalRequest,
    signed: &BTreeMap<String, Value>,
    model: &str,
) -> Result<Value, GatewayError> {
    let mut body = content_request(request, signed, false)?;
    generation(request, model, &mut body)?;
    Ok(body)
}

/// Encodes the native `CountTokensRequest` envelope, including system and tool input.
///
/// # Errors
/// Rejects malformed history or model identifiers.
pub fn build_count_request(request: &CanonicalRequest, model: &str) -> Result<Value, GatewayError> {
    let model = model.strip_prefix("models/").unwrap_or(model);
    if !valid_model(model) {
        return Err(invalid());
    }
    let mut body = content_request(request, &BTreeMap::new(), true)?;
    body["model"] = json!(format!("models/{model}"));
    Ok(json!({"generateContentRequest":body}))
}

fn content_request(
    request: &CanonicalRequest,
    signed: &BTreeMap<String, Value>,
    count: bool,
) -> Result<Value, GatewayError> {
    request.validate_tool_history()?;
    let mut system = Vec::new();
    let mut contents = Vec::new();
    let mut calls = BTreeMap::new();
    let mut results = Vec::new();
    for message in &request.messages {
        if message.role.0 != "tool" {
            flush_results(&mut results, &mut contents)?;
        }
        let instruction = matches!(message.role.0.as_str(), "system" | "developer");
        let leading = instruction && contents.is_empty();
        let role = match message.role.0.as_str() {
            "assistant" => "model",
            "user" | "tool" | "system" | "developer" => "user",
            _ => return Err(invalid()),
        };
        for content in &message.content {
            let part = match content {
                MessageContent::Text(text) => {
                    let text = if instruction && !leading && !text.text.trim().is_empty() {
                        format!("<system-reminder>\n{}\n</system-reminder>", text.text)
                    } else {
                        text.text.clone()
                    };
                    json!({"text":text})
                }
                MessageContent::ToolCall(call) => {
                    calls.insert(call.id.clone(), (call.name.clone(), calls.len()));
                    let args: Value =
                        serde_json::from_str(call.arguments.get()).map_err(|_| invalid())?;
                    if let Some(part) = signed.get(&call.id) {
                        let retained = part["functionCall"]
                            .get("args")
                            .cloned()
                            .unwrap_or_else(|| json!({}));
                        if part["functionCall"]["name"] != call.name || retained != args {
                            return Err(invalid());
                        }
                        part.clone()
                    } else {
                        json!({"functionCall":{"name":call.name,"args":args},"thoughtSignature":"skip_thought_signature_validator"})
                    }
                }
                MessageContent::ToolResult(result) => {
                    let (name, index) = calls.get(&result.call_id).ok_or_else(invalid)?;
                    let output: Value =
                        serde_json::from_str(result.output.get()).map_err(|_| invalid())?;
                    let response = if result.is_error {
                        json!({"error":output})
                    } else {
                        json!({"result":output})
                    };
                    let mut part = json!({"functionResponse":{"name":name,"response":response}});
                    if let Some(id) = signed
                        .get(&result.call_id)
                        .and_then(|p| p["functionCall"].get("id"))
                    {
                        part["functionResponse"]["id"] = id.clone();
                    }
                    results.push((*index, part));
                    continue;
                }
                _ => return Err(invalid()),
            };
            if leading {
                system.push(part);
            } else {
                append_part(&mut contents, role, part)?;
            }
        }
    }
    flush_results(&mut results, &mut contents)?;
    if contents.is_empty() {
        return Err(invalid());
    }
    if contents[0]["role"] == "model" {
        contents.insert(0, json!({"role":"user","parts":[{"text":""}]}));
    }
    if !count && contents.last().is_some_and(|v| v["role"] == "model") {
        append_part(&mut contents, "user", json!({"text":""}))?;
    }
    let mut body = json!({"contents":contents});
    if !system.is_empty() {
        body["systemInstruction"] = json!({"parts":system});
    }
    add_tools(request, &mut body)?;
    Ok(body)
}
fn add_tools(request: &CanonicalRequest, body: &mut Value) -> Result<(), GatewayError> {
    if !request.tools.is_empty() {
        let declarations: Result<Vec<_>, GatewayError> = request
            .tools
            .iter()
            .map(|tool| {
                let schema: Value =
                    serde_json::from_str(tool.input_schema.get()).map_err(|_| invalid())?;
                let mut value = json!({"name":tool.name,"parametersJsonSchema":schema});
                if let Some(description) = &tool.description {
                    value["description"] = json!(description);
                }
                Ok(value)
            })
            .collect();
        body["tools"] = json!([{"functionDeclarations":declarations?}]);
    }
    Ok(())
}
fn append_part(contents: &mut Vec<Value>, role: &str, part: Value) -> Result<(), GatewayError> {
    if let Some(last) = contents.last_mut().filter(|v| v["role"] == role) {
        last["parts"].as_array_mut().ok_or_else(invalid)?.push(part);
    } else {
        contents.push(json!({"role":role,"parts":[part]}));
    }
    Ok(())
}
fn flush_results(
    results: &mut Vec<(usize, Value)>,
    contents: &mut Vec<Value>,
) -> Result<(), GatewayError> {
    results.sort_by_key(|(index, _)| *index);
    for (_, part) in results.drain(..) {
        append_part(contents, "user", part)?;
    }
    Ok(())
}
pub(super) fn valid_model(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= 256
        && !matches!(model, "." | "..")
        && model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn generation(
    request: &CanonicalRequest,
    model: &str,
    body: &mut Value,
) -> Result<(), GatewayError> {
    let mut config = serde_json::Map::new();
    for (key, raw) in request.extensions.iter() {
        let value: Value = serde_json::from_str(raw.get()).map_err(|_| invalid())?;
        match key {
            "gemini.max_tokens" | "gemini.max_completion_tokens" => {
                config.insert("maxOutputTokens".into(), value);
            }
            "gemini.temperature" => {
                config.insert("temperature".into(), value);
            }
            "gemini.top_p" => {
                config.insert("topP".into(), value);
            }
            "gemini.stop" => {
                config.insert(
                    "stopSequences".into(),
                    if value.is_string() {
                        json!([value])
                    } else {
                        value
                    },
                );
            }
            "gemini.parallel_tool_calls" => {}
            "gemini.tool_choice" => {
                let (mode, name) = match value.as_str() {
                    Some("auto") => ("AUTO", None),
                    Some("none") => ("NONE", None),
                    Some("required") => ("ANY", None),
                    _ if value["type"] == "function" => ("ANY", value["function"]["name"].as_str()),
                    _ => return Err(invalid()),
                };
                let mut choice = json!({"mode":mode});
                if let Some(name) = name {
                    choice["allowedFunctionNames"] = json!([name]);
                }
                body["toolConfig"] = json!({"functionCallingConfig":choice});
            }
            _ => return Err(invalid()),
        }
    }
    if let Some(thinking) = &request.thinking {
        let budget = match thinking.effort.as_str() {
            "none" => 0,
            "auto" => -1,
            "minimal" => 512,
            "low" => 1024,
            "medium" => 8192,
            "high" => 24576,
            "xhigh" | "max" => 32768,
            _ => return Err(invalid()),
        };
        let thinking_config = if model.trim_start_matches("models/").starts_with("gemini-3") {
            match thinking.effort.as_str() {
                "auto" => json!({"includeThoughts":true}),
                "none" | "minimal" if model.contains("flash") => {
                    json!({"thinkingLevel":"minimal","includeThoughts":true})
                }
                "none" => return Err(invalid()),
                "minimal" | "low" => json!({"thinkingLevel":"low","includeThoughts":true}),
                _ => json!({"thinkingLevel":"high","includeThoughts":true}),
            }
        } else {
            json!({"thinkingBudget":budget,"includeThoughts":true})
        };
        config.insert("thinkingConfig".into(), thinking_config);
    }
    if !config.is_empty() {
        body["generationConfig"] = Value::Object(config);
    }
    Ok(())
}

/// Decodes a native count with explicit provider provenance; missing/negative values fail.
///
/// # Errors
/// Rejects malformed or absent counters.
pub fn decode_count(bytes: &[u8]) -> Result<InputTokenCount, GatewayError> {
    let body: gateway_core::RawExtensions =
        serde_json::from_slice(bytes).map_err(|_| protocol_error())?;
    let count = body.get("totalTokens").ok_or_else(protocol_error)?;
    serde_json::from_str::<u64>(count.get())
        .map(InputTokenCount::ProviderReported)
        .map_err(|_| protocol_error())
}

/// Reads one native `ListModels` page, retaining only `generateContent` models and its cursor.
///
/// # Errors
/// Rejects malformed names, methods, duplicate entries and unbounded cursors.
pub fn parse_catalog(bytes: &[u8]) -> Result<(Vec<String>, Option<String>), GatewayError> {
    let body: Value = serde_json::from_slice(bytes).map_err(|_| protocol_error())?;
    let models = body["models"].as_array().ok_or_else(protocol_error)?;
    let mut names = std::collections::BTreeSet::new();
    for model in models {
        let methods = model["supportedGenerationMethods"]
            .as_array()
            .ok_or_else(protocol_error)?;
        if !methods.iter().any(|m| m == "generateContent") {
            continue;
        }
        let name = model["name"]
            .as_str()
            .and_then(|n| n.strip_prefix("models/"))
            .ok_or_else(protocol_error)?;
        if !valid_model(name) || !names.insert(name.to_owned()) {
            return Err(protocol_error());
        }
    }
    let cursor = match body.get("nextPageToken") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s.is_empty() => None,
        Some(Value::String(s)) if s.len() <= 4096 => Some(s.clone()),
        _ => return Err(protocol_error()),
    };
    Ok((names.into_iter().collect(), cursor))
}
