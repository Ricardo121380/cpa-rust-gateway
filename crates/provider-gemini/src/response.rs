use crate::protocol_error;
use gateway_core::{
    CanonicalEvent, GatewayError, InputTokenAccounting, MessageEnd, MessageRole, MessageStart,
    RawExtensions, RawJson, ReasoningDelta, ResponseEnd, ResponseId, ResponseStart, TextDelta,
    ToolCallArgumentsDelta, ToolCallEnd, ToolCallStart, Usage, UsageDelta, UsageProvenance,
};
use serde_json::Value;

const MAX_FRAME: usize = 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Wire {
    Gemini,
    Antigravity,
}

/// Bounded native JSON/SSE decoder. EOF flushes the terminal only after trailing usage is read.
/// Dropping the owner drops its HTTP response; this codec performs no I/O or retries.
pub struct GeminiDecoder {
    wire: Wire,
    buffer: Vec<u8>,
    data: String,
    response_id: ResponseId,
    upstream_id: Option<String>,
    call_prefix: String,
    started: bool,
    semantic_output: bool,
    finished: bool,
    stop: Option<String>,
    calls: usize,
    usage: Option<Usage>,
    native_usage: serde_json::Map<String, Value>,
    signed_calls: Vec<(String, Value)>,
}

impl GeminiDecoder {
    /// Supplies a gateway-owned fallback ID for upstreams that omit responseId.
    #[must_use]
    pub fn new(fallback: ResponseId) -> Self {
        Self {
            wire: Wire::Gemini,
            buffer: Vec::new(),
            data: String::new(),
            call_prefix: fallback.as_str().to_owned(),
            response_id: fallback,
            upstream_id: None,
            started: false,
            semantic_output: false,
            finished: false,
            stop: None,
            calls: 0,
            usage: None,
            native_usage: serde_json::Map::new(),
            signed_calls: Vec::new(),
        }
    }
    /// Selects the Cloud Code wrapper and its documented clean-EOF tool terminal.
    #[must_use]
    pub fn antigravity(fallback: ResponseId) -> Self {
        Self {
            wire: Wire::Antigravity,
            ..Self::new(fallback)
        }
    }
    /// Returns the last measured cumulative counters without reading upstream.
    #[must_use]
    pub fn decoded_usage(&self) -> Option<Usage> {
        self.usage.clone()
    }
    /// Returns the stable canonical response identity.
    #[must_use]
    pub fn response_id(&self) -> ResponseId {
        self.response_id.clone()
    }
    /// Returns whether clean EOF and a native terminal have both been observed.
    #[must_use]
    pub const fn is_finished(&self) -> bool {
        self.finished
    }
    /// Transfers complete signed function parts to the runtime's scoped, bounded replay cache.
    pub fn take_signed_calls(&mut self) -> Vec<(String, Value)> {
        std::mem::take(&mut self.signed_calls)
    }

    /// Decodes one native JSON response or SSE event.
    ///
    /// # Errors
    /// Rejects malformed content, multiple candidates, invalid usage and data after a terminal.
    pub fn decode(&mut self, bytes: &[u8]) -> Result<Vec<CanonicalEvent>, GatewayError> {
        if self.finished || bytes.len() > MAX_FRAME {
            return Err(protocol_error());
        }
        let body: Value = serde_json::from_slice(bytes).map_err(|_| protocol_error())?;
        if body.get("error").is_some() {
            return Err(protocol_error());
        }
        let body = if self.wire == Wire::Antigravity {
            body.get("response").unwrap_or(&body)
        } else {
            &body
        };
        let object = body.as_object().ok_or_else(protocol_error)?;
        if object.contains_key("error") {
            return Err(protocol_error());
        }
        if let Some(usage) = object.get("usageMetadata") {
            self.merge_usage(usage)?;
        }
        if let Some(id) = object.get("responseId") {
            let id = id.as_str().ok_or_else(protocol_error)?;
            if self.upstream_id.as_deref().is_some_and(|old| old != id) {
                return Err(protocol_error());
            }
            if !self.started {
                self.response_id = ResponseId::try_new(id).map_err(|_| protocol_error())?;
            }
            self.upstream_id = Some(id.to_owned());
        }
        if body["promptFeedback"]["blockReason"]
            .as_str()
            .is_some_and(|s| !s.is_empty() && s != "BLOCK_REASON_UNSPECIFIED")
        {
            return Err(protocol_error());
        }
        let candidates = match object.get("candidates") {
            Some(v) => v.as_array().ok_or_else(protocol_error)?.as_slice(),
            None => &[],
        };
        if candidates.len() > 1 {
            return Err(protocol_error());
        }
        let mut events = Vec::new();
        for candidate in candidates {
            if candidate
                .get("index")
                .is_some_and(|v| v.as_u64() != Some(0))
            {
                return Err(protocol_error());
            }
            if let Some(parts) = candidate.get("content").and_then(|v| v.get("parts")) {
                for part in parts.as_array().ok_or_else(protocol_error)? {
                    if (self.wire == Wire::Antigravity) && empty_tail_part(part) {
                        continue;
                    }
                    if self.stop.is_some() {
                        return Err(protocol_error());
                    }
                    self.start(&mut events);
                    self.part(part, &mut events)?;
                }
            }
            if let Some(reason) = candidate.get("finishReason") {
                let reason = reason.as_str().ok_or_else(protocol_error)?;
                let stop = match reason {
                    "STOP" => {
                        if self.calls > 0 {
                            "tool_calls"
                        } else {
                            "stop"
                        }
                    }
                    "MAX_TOKENS" => "length",
                    "SAFETY" | "RECITATION" | "BLOCKLIST" | "PROHIBITED_CONTENT" | "SPII"
                    | "IMAGE_SAFETY" => "content_filter",
                    _ => return Err(protocol_error()),
                };
                if self.stop.as_deref().is_some_and(|old| old != stop) {
                    return Err(protocol_error());
                }
                self.stop = Some(stop.to_owned());
                self.start(&mut events);
            }
        }
        Ok(events)
    }

    fn merge_usage(&mut self, usage: &Value) -> Result<(), GatewayError> {
        let mut merged = self.native_usage.clone();
        for key in [
            "promptTokenCount",
            "toolUsePromptTokenCount",
            "candidatesTokenCount",
            "thoughtsTokenCount",
            "cachedContentTokenCount",
            "totalTokenCount",
        ] {
            if let Some(value) = usage.as_object().ok_or_else(protocol_error)?.get(key) {
                merged.insert(key.into(), value.clone());
            }
        }
        // A total is a checksum for the frame in which it is reported, not a stale
        // checksum for a later partial counter update.
        if !usage
            .as_object()
            .ok_or_else(protocol_error)?
            .contains_key("totalTokenCount")
        {
            merged.remove("totalTokenCount");
        }
        let decoded = decode_usage(&Value::Object(merged.clone()))?;
        self.native_usage = merged;
        self.usage = Some(decoded);
        Ok(())
    }

    fn start(&mut self, events: &mut Vec<CanonicalEvent>) {
        if !self.started {
            events.push(CanonicalEvent::ResponseStart(ResponseStart {
                response_id: self.response_id.clone(),
                extensions: RawExtensions::default(),
            }));
            events.push(CanonicalEvent::MessageStart(MessageStart {
                role: MessageRole("assistant".into()),
                extensions: RawExtensions::default(),
            }));
            self.started = true;
        }
    }

    fn part(&mut self, part: &Value, events: &mut Vec<CanonicalEvent>) -> Result<(), GatewayError> {
        let object = part.as_object().ok_or_else(protocol_error)?;
        if object.keys().any(|k| {
            !matches!(
                k.as_str(),
                "text" | "thought" | "thoughtSignature" | "functionCall"
            )
        }) {
            return Err(protocol_error());
        }
        if let Some(text) = object.get("text") {
            let text = text.as_str().ok_or_else(protocol_error)?;
            if object.contains_key("functionCall") {
                return Err(protocol_error());
            }
            if part.get("thought").is_some_and(|v| v.as_bool().is_none()) {
                return Err(protocol_error());
            }
            self.semantic_output |= !text.is_empty();
            events.push(if part["thought"] == true {
                CanonicalEvent::ReasoningDelta(ReasoningDelta {
                    text: text.into(),
                    extensions: RawExtensions::default(),
                })
            } else {
                CanonicalEvent::TextDelta(TextDelta {
                    text: text.into(),
                    extensions: RawExtensions::default(),
                })
            });
        } else if let Some(call) = object.get("functionCall") {
            let name = call["name"].as_str().ok_or_else(protocol_error)?;
            let empty = serde_json::json!({});
            let args = call.get("args").unwrap_or(&empty);
            if !args.is_object() {
                return Err(protocol_error());
            }
            if name.is_empty() || name.len() > 64 || self.calls >= 32 {
                return Err(protocol_error());
            }
            self.calls += 1;
            self.semantic_output = true;
            let id = format!("gcall-{}-{}", self.call_prefix, self.calls);
            if id.len() > 512 {
                return Err(protocol_error());
            }
            let arguments =
                RawJson::from_json_string(args.to_string()).map_err(|_| protocol_error())?;
            events.push(CanonicalEvent::ToolCallStart(ToolCallStart {
                call_id: id.clone(),
                name: name.into(),
                extensions: RawExtensions::default(),
            }));
            events.push(CanonicalEvent::ToolCallArgumentsDelta(
                ToolCallArgumentsDelta {
                    call_id: id.clone(),
                    delta: args.to_string(),
                    extensions: RawExtensions::default(),
                },
            ));
            events.push(CanonicalEvent::ToolCallEnd(ToolCallEnd {
                call_id: id.clone(),
                arguments,
                extensions: RawExtensions::default(),
            }));
            // Retain id as well as signature even when Google omits the latter.
            if part.to_string().len() > 64 * 1024 {
                return Err(protocol_error());
            }
            self.signed_calls.push((id, part.clone()));
        } else if !object.contains_key("thoughtSignature") {
            return Err(protocol_error());
        }
        Ok(())
    }

    /// Consumes arbitrary SSE byte boundaries, including CRLF and multi-line data.
    ///
    /// # Errors
    /// Rejects oversized or malformed frames and invalid UTF-8.
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<CanonicalEvent>, GatewayError> {
        let mut events = Vec::new();
        for byte in chunk {
            if self.buffer.len() + self.data.len() >= MAX_FRAME {
                return Err(protocol_error());
            }
            if *byte != b'\n' {
                self.buffer.push(*byte);
                continue;
            }
            let line = std::mem::take(&mut self.buffer);
            let line = std::str::from_utf8(&line)
                .map_err(|_| protocol_error())?
                .trim_end_matches('\r');
            if line.is_empty() {
                if !self.data.is_empty() {
                    let data = std::mem::take(&mut self.data);
                    if data.trim() != "[DONE]" {
                        events.extend(self.decode(data.as_bytes())?);
                    }
                }
            } else if let Some(data) = line.strip_prefix("data:") {
                if !self.data.is_empty() {
                    self.data.push('\n');
                }
                self.data.push_str(data.strip_prefix(' ').unwrap_or(data));
            } else if (self.wire == Wire::Antigravity) && line.trim_start().starts_with('{') {
                // Native gateways can append a bare JSON error after SSE. Never certify that as clean EOF.
                return Err(protocol_error());
            }
        }
        Ok(events)
    }

    /// Flushes trailing SSE and requires a native finish reason before emitting success.
    ///
    /// # Errors
    /// Clean EOF without a native terminal is a truncation error.
    pub fn finish(&mut self) -> Result<Vec<CanonicalEvent>, GatewayError> {
        if self.finished {
            return Ok(Vec::new());
        }
        let mut events = self.push(b"\n\n")?;
        let stop = self
            .stop
            .take()
            .or_else(|| {
                ((self.wire == Wire::Antigravity)
                    && self.semantic_output
                    && self
                        .usage
                        .as_ref()
                        .is_some_and(|u| u.input_tokens.is_some() && u.output_tokens.is_some()))
                .then(|| {
                    if self.calls > 0 {
                        "tool_calls".to_owned()
                    } else {
                        "stop".to_owned()
                    }
                })
            })
            .ok_or_else(protocol_error)?;
        if let Some(usage) = &self.usage {
            events.push(CanonicalEvent::UsageDelta(UsageDelta {
                usage: usage.clone(),
                is_final: true,
                extensions: RawExtensions::default(),
            }));
        }
        events.push(CanonicalEvent::MessageEnd(MessageEnd {
            extensions: RawExtensions::default(),
        }));
        events.push(CanonicalEvent::ResponseEnd(ResponseEnd {
            stop_reason: Some(stop),
            stop_sequence: None,
            extensions: RawExtensions::default(),
        }));
        self.finished = true;
        Ok(events)
    }
}

// Native split-usage tails may repeat an empty text/signature part after STOP.
// Validate all fields and reject any new semantic payload after the terminal.
fn empty_tail_part(part: &Value) -> bool {
    part.as_object().is_some_and(|p| {
        !p.is_empty()
            && p.iter().all(|(key, value)| match key.as_str() {
                "text" => value.as_str() == Some(""),
                "thought" => value.is_boolean(),
                "thoughtSignature" => value.is_string(),
                _ => false,
            })
    })
}

fn decode_usage(value: &Value) -> Result<Usage, GatewayError> {
    let fields = value.as_object().ok_or_else(protocol_error)?;
    let count = |key: &str| -> Result<Option<u64>, GatewayError> {
        fields
            .get(key)
            .map(|v| v.as_u64().ok_or_else(protocol_error))
            .transpose()
    };
    let prompt = count("promptTokenCount")?;
    let tools = count("toolUsePromptTokenCount")?;
    let output = count("candidatesTokenCount")?;
    let reasoning = count("thoughtsTokenCount")?;
    let cached = count("cachedContentTokenCount")?;
    let input = match (prompt, tools) {
        (Some(p), Some(t)) => Some(p.checked_add(t).ok_or_else(protocol_error)?),
        (p, None) => p,
        (None, Some(_)) => None,
    };
    let completion = match (output, reasoning) {
        (Some(o), Some(r)) => Some(o.checked_add(r).ok_or_else(protocol_error)?),
        (o, None) => o,
        (None, Some(_)) => None,
    };
    if cached.zip(input).is_some_and(|(c, i)| c > i) {
        return Err(protocol_error());
    }
    if let (Some(i), Some(o), Some(total)) = (input, completion, count("totalTokenCount")?)
        && i.checked_add(o).ok_or_else(protocol_error)? != total
    {
        return Err(protocol_error());
    }
    Ok(Usage {
        provenance: UsageProvenance::Measured,
        input_accounting: InputTokenAccounting::Inclusive,
        input_tokens: input,
        output_tokens: completion,
        reasoning_tokens: reasoning,
        cache_read_tokens: cached,
        cached_tokens: cached,
        cache_creation_tokens: None,
        extensions: RawExtensions::default(),
    })
}
