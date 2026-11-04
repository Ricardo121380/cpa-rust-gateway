//! `OpenAI` Responses upstream JSON and SSE decoding.
//!
//! The decoder owns no transport, clock, credential, route, or client-protocol policy. Arbitrary
//! byte chunks are reassembled under fixed bounds and projected into the same Canonical semantic
//! lifecycle as one complete JSON response.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use gateway_core::{
    CanonicalEvent, CanonicalEventState, CanonicalResponse, ErrorScope, GatewayError,
    GatewayErrorCode, MessageEnd, MessageRole, MessageStart, RawExtensions, RawJson,
    ReasoningDelta, ResponseEnd, ResponseId, ResponseStart, StreamError, TextDelta,
    ToolCallArgumentsDelta, ToolCallEnd, ToolCallStart, Usage, UsageDelta,
};
use serde_json::{Map, Value};

use super::{
    native_output::{native_annotation_extensions, native_item_metadata, native_part_extensions},
    reject_duplicate_json_names,
};

const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
const MAX_FRAME_BYTES: usize = MAX_RESPONSE_BYTES;
const MAX_TOOL_ARGUMENT_BYTES: usize = MAX_RESPONSE_BYTES;
const MAX_OUTPUT_ITEMS: usize = 64;
const MAX_TOOL_CALLS: usize = 32;
const MAX_IDENTIFIER_BYTES: usize = 256;
const MAX_PROGRESS_FREE_FRAMES: usize = 4_096;
const JSON_WHITESPACE: [char; 4] = [' ', '\t', '\n', '\r'];
type PartKey = (String, String, usize);

#[derive(Default)]
struct SsePart {
    initial: Option<Value>,
    text_done: bool,
    done: Option<Value>,
}

/// Decodes one complete successful Responses JSON envelope.
///
/// # Errors
///
/// Returns a stream-scoped upstream protocol error for an oversized, malformed, ambiguous,
/// failed, unknown, or semantically unrepresentable response.
pub fn decode_upstream_response(input: &str) -> Result<Vec<CanonicalEvent>, GatewayError> {
    decode_upstream_response_with_reasoning_policy(input, false)
}

/// Compatibility entry point; the legacy suppression flag cannot discard unsupported output.
///
/// # Errors
///
/// Returns a stream-scoped upstream protocol error for an oversized, malformed, ambiguous,
/// failed, unknown, or semantically unrepresentable response.
pub fn decode_upstream_response_with_reasoning_policy(
    input: &str,
    _suppress_reasoning: bool,
) -> Result<Vec<CanonicalEvent>, GatewayError> {
    if input.len() > MAX_RESPONSE_BYTES {
        return Err(protocol_error());
    }
    reject_duplicate_json_names(input).map_err(|_| protocol_error())?;
    let value: Value = serde_json::from_str(input).map_err(|_| protocol_error())?;
    let root = object(&value)?;
    require_only_keys(root, RESPONSE_FIELDS)?;
    validate_proven_response_metadata(root)?;
    if root.get("object").and_then(Value::as_str) != Some("response")
        || root.get("error").is_some_and(|value| !value.is_null())
    {
        return Err(protocol_error());
    }
    let status = required_string(root, "status")?;
    if !matches!(status, "completed" | "incomplete") {
        return Err(protocol_error());
    }
    let response_id = ResponseId::try_new(identifier(root, "id")?).map_err(|_| protocol_error())?;
    let usage = decode_usage(root.get("usage"))?;
    let output = root
        .get("output")
        .and_then(Value::as_array)
        .ok_or_else(protocol_error)?;
    if output.is_empty() || output.len() > MAX_OUTPUT_ITEMS {
        return Err(protocol_error());
    }

    let mut events = vec![CanonicalEvent::ResponseStart(ResponseStart {
        response_id,
        extensions: RawExtensions::default(),
    })];
    if let Some(usage) = usage.as_ref().filter(|usage| usage.input_tokens.is_some()) {
        events.push(CanonicalEvent::UsageDelta(UsageDelta {
            usage: initial_usage(usage),
            is_final: false,
            extensions: RawExtensions::default(),
        }));
    }
    let mut state = CompletedState::default();
    for item in output {
        state.decode_item(item, &mut events)?;
    }
    if !state.emitted_content {
        return Err(protocol_error());
    }
    events.push(CanonicalEvent::MessageEnd(MessageEnd::default()));
    if let Some(usage) = usage {
        events.push(CanonicalEvent::UsageDelta(UsageDelta {
            usage,
            is_final: true,
            extensions: RawExtensions::default(),
        }));
    }
    events.push(CanonicalEvent::ResponseEnd(ResponseEnd {
        stop_reason: Some(stop_reason(root, status, state.has_tools())?.to_owned()),
        stop_sequence: None,
        extensions: RawExtensions::default(),
    }));
    CanonicalResponse::try_new(events)
        .map(CanonicalResponse::into_events)
        .map_err(|_| protocol_error())
}

fn wire_item_metadata(
    item: &Map<String, Value>,
    completed: bool,
) -> Result<gateway_core::OutputItemMetadata, GatewayError> {
    match required_string(item, "type")? {
        "message" => validate_proven_message_metadata(item)?,
        "function_call" => validate_proven_tool_metadata(item)?,
        _ => {}
    }
    let mut item = item.clone();
    // These paired, validated turn IDs identify an upstream wire envelope, not response content.
    item.remove("metadata");
    item.remove("internal_chat_message_metadata_passthrough");
    native_item_metadata(&Value::Object(item), completed)
}
fn part_index(value: &Value, field: &str) -> Result<usize, GatewayError> {
    match value.get(field) {
        None => Ok(0),
        Some(value) => value
            .as_u64()
            .and_then(|value| usize::try_from(value).ok())
            .filter(|value| *value < 64)
            .ok_or_else(protocol_error),
    }
}

const RESPONSE_FIELDS: &[&str] = &[
    "background",
    "completed_at",
    "created_at",
    "error",
    "frequency_penalty",
    "id",
    "incomplete_details",
    "instructions",
    "max_output_tokens",
    "max_tool_calls",
    "metadata",
    "model",
    "moderation",
    "object",
    "output",
    "parallel_tool_calls",
    "presence_penalty",
    "previous_response_id",
    "prompt_cache_key",
    "prompt_cache_retention",
    "reasoning",
    "safety_identifier",
    "service_tier",
    "status",
    "store",
    "temperature",
    "text",
    "tool_choice",
    "tool_usage",
    "tools",
    "top_logprobs",
    "top_p",
    "truncation",
    "usage",
    "user",
];

#[derive(Default)]
struct CompletedState {
    message_open: bool,
    emitted_content: bool,
    call_ids: BTreeSet<String>,
}

impl CompletedState {
    fn ensure_message(&mut self, events: &mut Vec<CanonicalEvent>) {
        if !self.message_open {
            events.push(CanonicalEvent::MessageStart(MessageStart {
                role: MessageRole("assistant".to_owned()),
                extensions: RawExtensions::default(),
            }));
            self.message_open = true;
        }
    }

    fn decode_item(
        &mut self,
        item: &Value,
        events: &mut Vec<CanonicalEvent>,
    ) -> Result<(), GatewayError> {
        let item = object(item)?;
        self.ensure_message(events);
        events.push(CanonicalEvent::OutputItemStart(wire_item_metadata(
            item, false,
        )?));
        match required_string(item, "type")? {
            "message" => self.decode_message(item, events)?,
            "reasoning" => self.decode_reasoning(item, events)?,
            "function_call" => self.decode_tool(item, events)?,
            _ => return Err(protocol_error()),
        }
        events.push(CanonicalEvent::OutputItemEnd(wire_item_metadata(
            item, true,
        )?));
        Ok(())
    }

    fn decode_message(
        &mut self,
        item: &Map<String, Value>,
        events: &mut Vec<CanonicalEvent>,
    ) -> Result<(), GatewayError> {
        require_only_keys(
            item,
            &[
                "content",
                "id",
                "internal_chat_message_metadata_passthrough",
                "metadata",
                "phase",
                "role",
                "status",
                "type",
            ],
        )?;
        let _ = identifier(item, "id")?;
        if item.get("role").and_then(Value::as_str) != Some("assistant")
            || !completed_or_absent(item.get("status"))
        {
            return Err(protocol_error());
        }
        let content = item
            .get("content")
            .and_then(Value::as_array)
            .ok_or_else(protocol_error)?;
        for (part_index, part) in content.iter().enumerate() {
            let part = object(part)?;
            require_only_keys(part, &["annotations", "logprobs", "text", "type"])?;
            if part.get("type").and_then(Value::as_str) != Some("output_text")
                || part.get("logprobs").is_some_and(|value| {
                    !value.is_null() && !value.as_array().is_some_and(Vec::is_empty)
                })
            {
                return Err(protocol_error());
            }
            if let Some(annotations) = part.get("annotations") {
                super::annotations::validate(annotations)?;
            }
            let text = required_string(part, "text")?;
            self.ensure_message(events);
            events.push(CanonicalEvent::TextDelta(TextDelta {
                text: text.to_owned(),
                extensions: native_part_extensions(identifier(item, "id")?, "content", part_index)?,
            }));
            self.emitted_content = true;
        }
        Ok(())
    }

    fn decode_reasoning(
        &mut self,
        item: &Map<String, Value>,
        events: &mut Vec<CanonicalEvent>,
    ) -> Result<(), GatewayError> {
        require_only_keys(
            item,
            &[
                "content",
                "encrypted_content",
                "id",
                "status",
                "summary",
                "type",
            ],
        )?;
        let _ = identifier(item, "id")?;
        if !completed_or_absent(item.get("status"))
            || item
                .get("encrypted_content")
                .is_some_and(|value| !value.is_null())
        {
            return Err(protocol_error());
        }
        for (field, part_type) in [("summary", "summary_text"), ("content", "reasoning_text")] {
            let Some(parts) = item.get(field) else {
                continue;
            };
            let parts = parts.as_array().ok_or_else(protocol_error)?;
            for (part_index, part) in parts.iter().enumerate() {
                let part = object(part)?;
                require_only_keys(part, &["text", "type"])?;
                if part.get("type").and_then(Value::as_str) != Some(part_type) {
                    return Err(protocol_error());
                }
                let text = required_string(part, "text")?;
                if text.is_empty() {
                    continue;
                }
                self.ensure_message(events);
                events.push(CanonicalEvent::ReasoningDelta(ReasoningDelta {
                    text: text.to_owned(),
                    extensions: native_part_extensions(identifier(item, "id")?, field, part_index)?,
                }));
                self.emitted_content = true;
            }
        }
        // Empty private reasoning is valid alongside visible text or a tool call. The
        // response-level emitted_content guard still rejects an entirely empty response.
        Ok(())
    }

    fn decode_tool(
        &mut self,
        item: &Map<String, Value>,
        events: &mut Vec<CanonicalEvent>,
    ) -> Result<(), GatewayError> {
        require_only_keys(
            item,
            &[
                "arguments",
                "call_id",
                "id",
                "internal_chat_message_metadata_passthrough",
                "metadata",
                "name",
                "status",
                "type",
            ],
        )?;
        let _ = identifier(item, "id")?;
        let call_id = identifier(item, "call_id")?.to_owned();
        let name = identifier(item, "name")?.to_owned();
        if self.call_ids.len() >= MAX_TOOL_CALLS
            || !self.call_ids.insert(call_id.clone())
            || !completed_or_absent(item.get("status"))
        {
            return Err(protocol_error());
        }
        let arguments = required_string(item, "arguments")?;
        if arguments.len() > MAX_TOOL_ARGUMENT_BYTES {
            return Err(protocol_error());
        }
        reject_duplicate_json_names(arguments).map_err(|_| protocol_error())?;
        let arguments =
            RawJson::from_json_string(arguments.to_owned()).map_err(|_| protocol_error())?;
        self.ensure_message(events);
        events.extend([
            CanonicalEvent::ToolCallStart(ToolCallStart {
                call_id: call_id.clone(),
                name,
                extensions: RawExtensions::default(),
            }),
            CanonicalEvent::ToolCallArgumentsDelta(ToolCallArgumentsDelta {
                call_id: call_id.clone(),
                delta: arguments.get().to_owned(),
                extensions: RawExtensions::default(),
            }),
            CanonicalEvent::ToolCallEnd(ToolCallEnd {
                call_id,
                arguments,
                extensions: RawExtensions::default(),
            }),
        ]);
        self.emitted_content = true;
        Ok(())
    }

    fn has_tools(&self) -> bool {
        !self.call_ids.is_empty()
    }
}

/// Bounded transport-free decoder for one Responses SSE body.
pub struct OpenAiResponsesSseDecoder {
    buffer: Vec<u8>,
    consumed: usize,
    scanned: usize,
    state: CanonicalEventState,
    lifecycle: SseLifecycle,
    pending: Vec<CanonicalEvent>,
    progress_free_frames: usize,
    progress_marks: u64,
}

impl Default for OpenAiResponsesSseDecoder {
    fn default() -> Self {
        Self {
            buffer: Vec::new(),
            consumed: 0,
            scanned: 0,
            state: CanonicalEventState::default(),
            lifecycle: SseLifecycle::AwaitingStart,
            pending: Vec::new(),
            progress_free_frames: 0,
            progress_marks: 0,
        }
    }
}

impl fmt::Debug for OpenAiResponsesSseDecoder {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OpenAiResponsesSseDecoder")
            .field(
                "buffered_bytes",
                &self.buffer.len().saturating_sub(self.consumed),
            )
            .field("pending_events", &self.pending.len())
            .field("progress_marks", &self.progress_marks)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

enum SseLifecycle {
    AwaitingStart,
    Streaming(Box<SseState>),
    Finished,
    Rejected,
}

struct SseState {
    response_id: String,
    message_open: bool,
    emitted_content: bool,
    output_items: BTreeSet<String>,
    output_indices: BTreeMap<String, usize>,
    ended_items: BTreeSet<String>,
    text_items: BTreeSet<String>,
    text_parts: BTreeMap<(String, usize), String>,
    parts: BTreeMap<PartKey, SsePart>,
    retained_confirmation_bytes: usize,
    annotations: BTreeMap<(String, usize), Vec<Value>>,
    completed_items: BTreeMap<String, gateway_core::OutputItemMetadata>,
    retained_text_bytes: usize,
    reasoning_items: BTreeMap<String, OpenReasoning>,
    retained_reasoning_bytes: usize,
    tools: BTreeMap<String, OpenTool>,
    call_ids: BTreeSet<String>,
    retained_argument_bytes: usize,
}

#[derive(Default)]
struct OpenReasoning {
    parts: BTreeMap<(String, usize), String>,
    ended: bool,
}

struct OpenTool {
    call_id: String,
    name: String,
    assembled: String,
    released: usize,
    ended: bool,
}

impl SseState {
    fn retain_part(&mut self, key: PartKey, part: &Value, done: bool) -> Result<(), GatewayError> {
        let state = self.parts.entry(key).or_default();
        let target = if done {
            &mut state.done
        } else {
            &mut state.initial
        };
        if target.is_none() {
            self.retained_confirmation_bytes = self
                .retained_confirmation_bytes
                .checked_add(part.to_string().len())
                .filter(|size| *size <= MAX_RESPONSE_BYTES)
                .ok_or_else(protocol_error)?;
            *target = Some(part.clone());
        }
        Ok(())
    }

    fn part_text(&self, key: &PartKey) -> Option<&str> {
        if self.text_items.contains(&key.0) {
            self.text_parts
                .get(&(key.0.clone(), key.2))
                .map(String::as_str)
        } else {
            self.reasoning_items
                .get(&key.0)?
                .parts
                .get(&(key.1.clone(), key.2))
                .map(String::as_str)
        }
    }

    fn confirm_item_parts(&self, item: &Map<String, Value>) -> Result<(), GatewayError> {
        let id = identifier(item, "id")?;
        for (key, confirmation) in self.parts.iter().filter(|(key, _)| key.0 == id) {
            let part = item
                .get(&key.1)
                .and_then(Value::as_array)
                .and_then(|parts| parts.get(key.2))
                .ok_or_else(protocol_error)?;
            if confirmation.done.as_ref().is_some_and(|done| done != part)
                || confirmation.text_done
                    && self.part_text(key) != part.get("text").and_then(Value::as_str)
            {
                return Err(protocol_error());
            }
        }
        Ok(())
    }
}

impl OpenAiResponsesSseDecoder {
    /// Creates an empty Responses decoder.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Compatibility constructor that retains strict reasoning and ciphertext validation.
    #[must_use]
    pub fn new_with_reasoning_suppressed() -> Self {
        Self::default()
    }

    /// Returns whether a unique terminal semantic frame was accepted.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        matches!(self.lifecycle, SseLifecycle::Finished)
    }

    /// Returns the monotone number of accepted generation-progress frames.
    #[must_use]
    pub const fn progress_marks(&self) -> u64 {
        self.progress_marks
    }

    /// Returns validated Usage still buffered if a later frame in the same chunk fails.
    #[must_use]
    pub fn decoded_usage(&self) -> Option<Usage> {
        self.pending.iter().fold(None, |known, event| match event {
            CanonicalEvent::UsageDelta(delta) => {
                Some(Usage::merge_snapshot(known.as_ref(), &delta.usage))
            }
            _ => known,
        })
    }

    /// Returns the validated response identity still buffered before source handoff.
    #[must_use]
    pub fn decoded_response_id(&self) -> Option<ResponseId> {
        self.pending.iter().find_map(|event| match event {
            CanonicalEvent::ResponseStart(start) => Some(start.response_id.clone()),
            _ => None,
        })
    }

    /// Appends arbitrary transport bytes and returns every newly decoded Canonical event.
    ///
    /// # Errors
    ///
    /// Returns a stream-scoped protocol error without growing past the fixed residue bound.
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<CanonicalEvent>, GatewayError> {
        if matches!(self.lifecycle, SseLifecycle::Rejected) {
            return Err(protocol_error());
        }
        if self.is_finished() && chunk.iter().any(|byte| !byte.is_ascii_whitespace()) {
            self.lifecycle = SseLifecycle::Rejected;
            return Err(protocol_error());
        }
        if let Err(error) = self.append(chunk) {
            self.lifecycle = SseLifecycle::Rejected;
            return Err(error);
        }
        while !self.is_finished() {
            let Some(frame) = self.take_frame() else {
                break;
            };
            if let Err(error) = self.consume_frame(&frame) {
                self.lifecycle = SseLifecycle::Rejected;
                return Err(error);
            }
        }
        if self.is_finished()
            && self.buffer[self.consumed..]
                .iter()
                .any(|byte| !byte.is_ascii_whitespace())
        {
            self.lifecycle = SseLifecycle::Rejected;
            return Err(protocol_error());
        }
        Ok(std::mem::take(&mut self.pending))
    }

    /// Completes the transport body without synthesizing success at EOF.
    ///
    /// # Errors
    ///
    /// Returns `StreamTruncated` unless a terminal frame was already accepted and no non-whitespace
    /// residue remains.
    pub fn finish(&mut self) -> Result<Vec<CanonicalEvent>, GatewayError> {
        let events = self.push(&[])?;
        if self.is_finished()
            && self.buffer[self.consumed..]
                .iter()
                .all(u8::is_ascii_whitespace)
        {
            Ok(events)
        } else {
            Err(truncated_error())
        }
    }

    fn append(&mut self, chunk: &[u8]) -> Result<(), GatewayError> {
        if self.consumed >= self.buffer.len().saturating_sub(self.consumed) {
            self.buffer.drain(..self.consumed);
            self.scanned = self.scanned.saturating_sub(self.consumed);
            self.consumed = 0;
        }
        let live = self.buffer.len().saturating_sub(self.consumed);
        if live.saturating_add(chunk.len()) > MAX_FRAME_BYTES {
            return Err(protocol_error());
        }
        self.buffer.extend_from_slice(chunk);
        Ok(())
    }

    fn take_frame(&mut self) -> Option<Vec<u8>> {
        let start = self.scanned.max(self.consumed);
        let found = (start..self.buffer.len()).find_map(|position| {
            let suffix = &self.buffer[position..];
            if suffix.starts_with(b"\n\n") {
                Some((position, 2))
            } else if suffix.starts_with(b"\r\n\r\n") {
                Some((position, 4))
            } else {
                None
            }
        });
        let Some((position, delimiter)) = found else {
            self.scanned = self.buffer.len().saturating_sub(3).max(self.consumed);
            return None;
        };
        let frame = self.buffer[self.consumed..position].to_vec();
        self.consumed = position + delimiter;
        self.scanned = self.consumed;
        Some(frame)
    }

    fn consume_frame(&mut self, frame: &[u8]) -> Result<(), GatewayError> {
        let frame = std::str::from_utf8(frame).map_err(|_| protocol_error())?;
        let mut event_name = None;
        let mut data = Vec::new();
        for line in frame.lines() {
            if let Some(value) = line.strip_prefix("event:") {
                if event_name.replace(value.trim()).is_some() {
                    return Err(protocol_error());
                }
            } else if let Some(value) = line.strip_prefix("data:") {
                data.push(value.trim());
            } else if !line.is_empty() && !line.starts_with(':') {
                return Err(protocol_error());
            }
        }
        if data.is_empty() {
            return self.note_progress_free();
        }
        let data = data.join("\n");
        reject_duplicate_json_names(&data).map_err(|_| protocol_error())?;
        let mut value: Value = serde_json::from_str(&data).map_err(|_| protocol_error())?;
        // Responses-compatible services may use summary_index on ordinary output_text events.
        // Translate that one alias before the existing identity/content checks. Two index
        // names are ambiguous even when equal, and reasoning events keep their native schema.
        let output_text = matches!(
            value.get("type").and_then(Value::as_str),
            Some("response.output_text.delta" | "response.output_text.done")
        ) || (matches!(
            value.get("type").and_then(Value::as_str),
            Some("response.content_part.added" | "response.content_part.done")
        ) && value.pointer("/part/type").and_then(Value::as_str)
            == Some("output_text"));
        if output_text && let Some(index) = value.get("summary_index").cloned() {
            if value.get("content_index").is_some() {
                return Err(protocol_error());
            }
            let fields = value.as_object_mut().ok_or_else(protocol_error)?;
            fields.remove("summary_index");
            fields.insert("content_index".into(), index);
        }
        let kind = value
            .get("type")
            .and_then(Value::as_str)
            .ok_or_else(protocol_error)?;
        if event_name.is_some_and(|name| name != kind) {
            return Err(protocol_error());
        }
        if kind == "response.in_progress" {
            return self.note_progress_free();
        }
        self.progress_free_frames = 0;
        self.progress_marks = self.progress_marks.saturating_add(1);
        match kind {
            "response.created" => self.start(&value),
            "response.output_item.added" => self.output_item_added(&value),
            "response.output_text.delta" => self.text_delta(&value),
            "response.output_text.annotation.added" => self.annotation(&value),
            "response.reasoning_summary_text.delta" | "response.reasoning_text.delta" => {
                self.reasoning_delta(&value)
            }
            "response.function_call_arguments.delta" => self.tool_delta(&value),
            "response.function_call_arguments.done" => self.tool_done(&value, false),
            "response.output_item.done" => self.output_item_done(&value),
            "response.output_text.done" => self.text_done(&value),
            "response.reasoning_summary_text.done" | "response.reasoning_text.done" => {
                self.text_done(&value)
            }
            "response.content_part.added" | "response.reasoning_summary_part.added" => {
                self.part_confirmation(&value, false)
            }
            "response.content_part.done" | "response.reasoning_summary_part.done" => {
                self.part_confirmation(&value, true)
            }
            "response.completed" => self.end(&value, None),
            "response.incomplete" => {
                let reason = incomplete_reason(value.get("response"))?;
                self.end(&value, Some(reason))
            }
            "response.failed" => self.failed(),
            _ => Err(protocol_error()),
        }
    }

    fn note_progress_free(&mut self) -> Result<(), GatewayError> {
        self.progress_free_frames = self.progress_free_frames.saturating_add(1);
        if self.progress_free_frames > MAX_PROGRESS_FREE_FRAMES {
            self.emit(CanonicalEvent::StreamError(StreamError {
                error: transient_error(),
            }))?;
            self.lifecycle = SseLifecycle::Finished;
        }
        Ok(())
    }

    fn start(&mut self, value: &Value) -> Result<(), GatewayError> {
        if !matches!(self.lifecycle, SseLifecycle::AwaitingStart) {
            return Err(protocol_error());
        }
        let response = object(value.get("response").ok_or_else(protocol_error)?)?;
        let id = ResponseId::try_new(identifier(response, "id")?).map_err(|_| protocol_error())?;
        self.lifecycle = SseLifecycle::Streaming(Box::new(SseState {
            response_id: id.as_str().to_owned(),
            message_open: false,
            emitted_content: false,
            output_items: BTreeSet::new(),
            output_indices: BTreeMap::new(),
            ended_items: BTreeSet::new(),
            text_items: BTreeSet::new(),
            text_parts: BTreeMap::new(),
            parts: BTreeMap::new(),
            retained_confirmation_bytes: 0,
            annotations: BTreeMap::new(),
            completed_items: BTreeMap::new(),
            retained_text_bytes: 0,
            reasoning_items: BTreeMap::new(),
            retained_reasoning_bytes: 0,
            tools: BTreeMap::new(),
            call_ids: BTreeSet::new(),
            retained_argument_bytes: 0,
        }));
        self.emit(CanonicalEvent::ResponseStart(ResponseStart {
            response_id: id,
            extensions: RawExtensions::default(),
        }))?;
        if let Some(usage) =
            decode_usage(response.get("usage"))?.filter(|usage| usage.input_tokens.is_some())
        {
            self.emit(CanonicalEvent::UsageDelta(UsageDelta {
                usage: initial_usage(&usage),
                is_final: false,
                extensions: RawExtensions::default(),
            }))?;
        }
        Ok(())
    }

    fn output_item_added(&mut self, value: &Value) -> Result<(), GatewayError> {
        let item = object(value.get("item").ok_or_else(protocol_error)?)?;
        let kind = required_string(item, "type")?;
        let item_id = identifier(item, "id")?.to_owned();
        let state = self.streaming_mut()?;
        let index = if value.get("output_index").is_some() {
            part_index(value, "output_index")?
        } else {
            state.output_items.len()
        };
        // Canonical item starts establish the positions the native encoder can preserve.
        // Reject an incompatible explicit position instead of silently renumbering it.
        if index != state.output_items.len() {
            return Err(protocol_error());
        }
        if state.output_items.len() >= MAX_OUTPUT_ITEMS
            || !state.output_items.insert(item_id.clone())
        {
            return Err(protocol_error());
        }
        state.output_indices.insert(item_id.clone(), index);
        self.ensure_message()?;
        self.emit(CanonicalEvent::OutputItemStart(wire_item_metadata(
            item, false,
        )?))?;
        match kind {
            "message" if item.get("role").and_then(Value::as_str) == Some("assistant") => {
                self.streaming_mut()?.text_items.insert(item_id);
                self.ensure_message()
            }
            "reasoning" => {
                if item
                    .get("encrypted_content")
                    .is_some_and(|value| !value.is_null())
                {
                    return Err(protocol_error());
                }
                self.streaming_mut()?
                    .reasoning_items
                    .insert(item_id, OpenReasoning::default());
                self.ensure_message()
            }
            "function_call" => self.start_tool(item_id, item),
            _ => Err(protocol_error()),
        }
    }

    fn text_delta(&mut self, value: &Value) -> Result<(), GatewayError> {
        let item_id = required_string_value(value, "item_id")?;
        let delta = string_value(value, "delta")?;
        let state = self.streaming_mut()?;
        if !state.text_items.contains(&item_id) || state.ended_items.contains(&item_id) {
            return Err(protocol_error());
        }
        let index = part_index(value, "content_index")?;
        if state
            .parts
            .get(&(item_id.clone(), "content".into(), index))
            .is_some_and(|part| part.text_done || part.done.is_some())
        {
            return Err(protocol_error());
        }
        state.retained_text_bytes = state
            .retained_text_bytes
            .checked_add(delta.len())
            .filter(|size| *size <= MAX_RESPONSE_BYTES)
            .ok_or_else(protocol_error)?;
        state
            .text_parts
            .entry((item_id.clone(), index))
            .or_default()
            .push_str(&delta);
        if !delta.is_empty() {
            self.streaming_mut()?.emitted_content = true;
            self.emit(CanonicalEvent::TextDelta(TextDelta {
                text: delta,
                extensions: native_part_extensions(&item_id, "content", index)?,
            }))?;
        }
        Ok(())
    }

    fn text_done(&mut self, value: &Value) -> Result<(), GatewayError> {
        let kind = value
            .get("type")
            .and_then(Value::as_str)
            .ok_or_else(protocol_error)?;
        let field = if kind == "response.reasoning_summary_text.done" {
            "summary"
        } else {
            "content"
        };
        require_only_keys(
            object(value)?,
            if field == "summary" {
                &[
                    "type",
                    "item_id",
                    "output_index",
                    "summary_index",
                    "sequence_number",
                    "text",
                ]
            } else if kind == "response.output_text.done" {
                &[
                    "type",
                    "item_id",
                    "output_index",
                    "content_index",
                    "sequence_number",
                    "text",
                    "logprobs",
                ]
            } else {
                &[
                    "type",
                    "item_id",
                    "output_index",
                    "content_index",
                    "sequence_number",
                    "text",
                ]
            },
        )?;
        let key = self.part_key(value, field)?;
        let text = string_value(value, "text")?;
        if value
            .get("logprobs")
            .is_some_and(|probs| !probs.as_array().is_some_and(Vec::is_empty))
        {
            return Err(protocol_error());
        }
        let state = self.streaming_mut()?;
        if (kind == "response.output_text.done") != state.text_items.contains(&key.0)
            || state.part_text(&key) != Some(text.as_str())
        {
            return Err(protocol_error());
        }
        // Identical repeated confirmations carry no new semantics. A later delta is invalid.
        state.parts.entry(key).or_default().text_done = true;
        Ok(())
    }

    fn part_key(&mut self, value: &Value, field: &str) -> Result<PartKey, GatewayError> {
        let id = identifier(object(value)?, "item_id")?.to_owned();
        let index_field = if field == "summary" {
            "summary_index"
        } else {
            "content_index"
        };
        let _ = required(object(value)?, index_field)?;
        let index = part_index(value, index_field)?;
        let _ = required(object(value)?, "output_index")?;
        let output_index = part_index(value, "output_index")?;
        let _ = value
            .get("sequence_number")
            .and_then(Value::as_u64)
            .ok_or_else(protocol_error)?;
        let state = self.streaming_mut()?;
        if state.ended_items.contains(&id)
            || state.output_indices.get(&id) != Some(&output_index)
            || !(field == "content" && state.text_items.contains(&id)
                || state.reasoning_items.contains_key(&id))
        {
            return Err(protocol_error());
        }
        Ok((id, field.into(), index))
    }

    fn part_confirmation(&mut self, value: &Value, done: bool) -> Result<(), GatewayError> {
        let summary = value
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|kind| kind.starts_with("response.reasoning_summary_part."));
        let field = if summary { "summary" } else { "content" };
        require_only_keys(
            object(value)?,
            if summary && done {
                &[
                    "type",
                    "item_id",
                    "output_index",
                    "summary_index",
                    "sequence_number",
                    "part",
                    "status",
                ]
            } else if summary {
                &[
                    "type",
                    "item_id",
                    "output_index",
                    "summary_index",
                    "sequence_number",
                    "part",
                ]
            } else {
                &[
                    "type",
                    "item_id",
                    "output_index",
                    "content_index",
                    "sequence_number",
                    "part",
                ]
            },
        )?;
        // Interrupted summary status has no successful Canonical completion representation.
        if value.get("status").is_some() {
            return Err(protocol_error());
        }
        let key = self.part_key(value, field)?;
        let part = value.get("part").ok_or_else(protocol_error)?;
        let state = self.streaming_mut()?;
        let text_item = state.text_items.contains(&key.0);
        let kind = if text_item {
            "output_text"
        } else if summary {
            "summary_text"
        } else {
            "reasoning_text"
        };
        let text = confirmation_part_text(part, kind)?;
        if done {
            if state.part_text(&key) != Some(text)
                || state
                    .parts
                    .get(&key)
                    .and_then(|part| part.done.as_ref())
                    .is_some_and(|previous| previous != part)
                || state
                    .annotations
                    .get(&(key.0.clone(), key.2))
                    .is_some_and(|observed| {
                        part.get("annotations")
                            .and_then(Value::as_array)
                            .is_none_or(|annotations| !annotations.starts_with(observed))
                    })
            {
                return Err(protocol_error());
            }
            state.retain_part(key, part, true)?;
            return Ok(());
        }
        if let Some(previous) = state.parts.get(&key).and_then(|part| part.initial.as_ref()) {
            return if previous == part {
                Ok(())
            } else {
                Err(protocol_error())
            };
        }
        if state.part_text(&key).is_some() || state.parts.contains_key(&key) {
            return Err(protocol_error());
        }
        state.retain_part(key, part, false)?;
        self.initial_part(value, part, text_item, summary, text)
    }

    fn initial_part(
        &mut self,
        value: &Value,
        part: &Value,
        text_item: bool,
        summary: bool,
        text: &str,
    ) -> Result<(), GatewayError> {
        // Feed initial text through the existing bounded accumulation and semantic projection.
        let mut delta = value.clone();
        delta["delta"] = Value::String(text.to_owned());
        if text_item {
            self.text_delta(&delta)?;
            if let Some(annotations) = part.get("annotations").and_then(Value::as_array) {
                for (index, annotation) in annotations.iter().enumerate() {
                    delta["annotation_index"] = serde_json::json!(index);
                    delta["annotation"] = annotation.clone();
                    self.annotation(&delta)?;
                }
            }
        } else {
            delta["type"] = Value::String(
                if summary {
                    "response.reasoning_summary_text.delta"
                } else {
                    "response.reasoning_text.delta"
                }
                .into(),
            );
            self.reasoning_delta(&delta)?;
        }
        Ok(())
    }

    fn annotation(&mut self, value: &Value) -> Result<(), GatewayError> {
        let id = required_string_value(value, "item_id")?;
        let state = self.streaming_mut()?;
        if !state.text_items.contains(&id) || state.ended_items.contains(&id) {
            return Err(protocol_error());
        }
        let annotation = value.get("annotation").ok_or_else(protocol_error)?;
        let index = part_index(value, "content_index")?;
        if state
            .parts
            .get(&(id.clone(), "content".into(), index))
            .is_some_and(|part| part.done.is_some())
        {
            return Err(protocol_error());
        }
        let annotation_index = part_index(value, "annotation_index")?;
        let extensions = native_annotation_extensions(&id, index, annotation_index, annotation)?;
        let annotations = state.annotations.entry((id, index)).or_default();
        if annotation_index != annotations.len() {
            return Err(protocol_error());
        }
        annotations.push(annotation.clone());
        self.emit(CanonicalEvent::TextDelta(TextDelta {
            text: String::new(),
            extensions,
        }))
    }

    fn finish_text(&mut self, item: &Map<String, Value>) -> Result<(), GatewayError> {
        let id = identifier(item, "id")?;
        let parts = item
            .get("content")
            .and_then(Value::as_array)
            .ok_or_else(protocol_error)?;
        let state = self.streaming_mut()?;
        state.confirm_item_parts(item)?;
        if state
            .text_parts
            .keys()
            .chain(state.annotations.keys())
            .any(|(item, index)| item == id && *index >= parts.len())
        {
            return Err(protocol_error());
        }
        let mut events = Vec::new();
        for (index, part) in parts.iter().enumerate() {
            let key = (id.to_owned(), index);
            let text = part
                .get("text")
                .and_then(Value::as_str)
                .ok_or_else(protocol_error)?;
            let emitted = state.text_parts.get(&key).map_or("", String::as_str);
            let suffix = text.strip_prefix(emitted).ok_or_else(protocol_error)?;
            state.retained_text_bytes = state
                .retained_text_bytes
                .checked_add(suffix.len())
                .filter(|size| *size <= MAX_RESPONSE_BYTES)
                .ok_or_else(protocol_error)?;
            if !suffix.is_empty() {
                events.push(CanonicalEvent::TextDelta(TextDelta {
                    text: suffix.to_owned(),
                    extensions: native_part_extensions(id, "content", index)?,
                }));
            }
            state.text_parts.insert(key.clone(), text.to_owned());
            let annotations = part
                .get("annotations")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let emitted = state.annotations.entry(key).or_default();
            if !annotations.starts_with(emitted) {
                return Err(protocol_error());
            }
            for (annotation_index, annotation) in annotations.iter().enumerate().skip(emitted.len())
            {
                events.push(CanonicalEvent::TextDelta(TextDelta {
                    text: String::new(),
                    extensions: native_annotation_extensions(
                        id,
                        index,
                        annotation_index,
                        annotation,
                    )?,
                }));
            }
            *emitted = annotations;
        }
        for event in events {
            self.streaming_mut()?.emitted_content = true;
            self.emit(event)?;
        }
        Ok(())
    }

    fn reasoning_delta(&mut self, value: &Value) -> Result<(), GatewayError> {
        let item_id = required_string_value(value, "item_id")?;
        let delta = string_value(value, "delta")?;
        let state = self.streaming_mut()?;
        let reasoning = state
            .reasoning_items
            .get_mut(&item_id)
            .filter(|item| !item.ended)
            .ok_or_else(protocol_error)?;
        state.retained_reasoning_bytes = state
            .retained_reasoning_bytes
            .checked_add(delta.len())
            .filter(|size| *size <= MAX_RESPONSE_BYTES)
            .ok_or_else(protocol_error)?;
        let field = if value.get("type").and_then(Value::as_str)
            == Some("response.reasoning_summary_text.delta")
        {
            "summary"
        } else {
            "content"
        };
        let index = part_index(
            value,
            if field == "summary" {
                "summary_index"
            } else {
                "content_index"
            },
        )?;
        if state
            .parts
            .get(&(item_id.clone(), field.into(), index))
            .is_some_and(|part| part.text_done || part.done.is_some())
        {
            return Err(protocol_error());
        }
        reasoning
            .parts
            .entry((field.to_owned(), index))
            .or_default()
            .push_str(&delta);
        if !delta.is_empty() {
            state.emitted_content = true;
            self.emit(CanonicalEvent::ReasoningDelta(ReasoningDelta {
                text: delta,
                extensions: native_part_extensions(&item_id, field, index)?,
            }))?;
        }
        Ok(())
    }

    fn finish_reasoning(&mut self, item: &Map<String, Value>) -> Result<(), GatewayError> {
        require_only_keys(
            item,
            &[
                "type",
                "id",
                "status",
                "summary",
                "content",
                "encrypted_content",
            ],
        )?;
        let id = identifier(item, "id")?;
        if !completed_or_absent(item.get("status")) {
            return Err(protocol_error());
        }
        if item
            .get("encrypted_content")
            .is_some_and(|value| !value.is_null())
        {
            return Err(protocol_error());
        }
        let state = self.streaming_mut()?;
        state.confirm_item_parts(item)?;
        let reasoning = state
            .reasoning_items
            .get_mut(id)
            .ok_or_else(protocol_error)?;
        let previous = reasoning.parts.clone();
        let already_ended = reasoning.ended;
        reasoning.ended = true;
        let mut seen = BTreeSet::new();
        let mut deltas = Vec::new();
        let mut completed_parts = BTreeMap::new();
        for (field, kind) in [("summary", "summary_text"), ("content", "reasoning_text")] {
            if let Some(parts) = item.get(field) {
                for (index, part) in parts
                    .as_array()
                    .ok_or_else(protocol_error)?
                    .iter()
                    .enumerate()
                {
                    let part = object(part)?;
                    require_only_keys(part, &["type", "text"])?;
                    if part.get("type").and_then(Value::as_str) != Some(kind) {
                        return Err(protocol_error());
                    }
                    let key = (field.to_owned(), index);
                    seen.insert(key.clone());
                    let emitted = previous.get(&key).map_or("", String::as_str);
                    let suffix = required_string(part, "text")?
                        .strip_prefix(emitted)
                        .ok_or_else(protocol_error)?;
                    completed_parts.insert(key, required_string(part, "text")?.to_owned());
                    if already_ended && !suffix.is_empty() {
                        return Err(protocol_error());
                    }
                    if !suffix.is_empty() {
                        deltas.push(CanonicalEvent::ReasoningDelta(ReasoningDelta {
                            text: suffix.to_owned(),
                            extensions: native_part_extensions(id, field, index)?,
                        }));
                    }
                }
            }
        }
        if previous.keys().any(|key| !seen.contains(key)) {
            return Err(protocol_error());
        }
        self.streaming_mut()?
            .reasoning_items
            .get_mut(id)
            .ok_or_else(protocol_error)?
            .parts = completed_parts;
        for delta in deltas {
            self.streaming_mut()?.emitted_content = true;
            self.emit(delta)?;
        }
        Ok(())
    }

    fn start_tool(
        &mut self,
        item_id: String,
        item: &Map<String, Value>,
    ) -> Result<(), GatewayError> {
        let call_id = identifier(item, "call_id")?.to_owned();
        let name = identifier(item, "name")?.to_owned();
        let state = self.streaming_mut()?;
        if state.tools.len() >= MAX_TOOL_CALLS || !state.call_ids.insert(call_id.clone()) {
            return Err(protocol_error());
        }
        state.tools.insert(
            item_id,
            OpenTool {
                call_id: call_id.clone(),
                name: name.clone(),
                assembled: String::new(),
                released: 0,
                ended: false,
            },
        );
        self.ensure_message()?;
        self.emit(CanonicalEvent::ToolCallStart(ToolCallStart {
            call_id,
            name,
            extensions: RawExtensions::default(),
        }))
    }

    fn tool_delta(&mut self, value: &Value) -> Result<(), GatewayError> {
        let item_id = required_string_value(value, "item_id")?;
        let delta = value
            .get("delta")
            .and_then(Value::as_str)
            .ok_or_else(protocol_error)?;
        let state = self.streaming_mut()?;
        let retained = state
            .retained_argument_bytes
            .checked_add(delta.len())
            .ok_or_else(protocol_error)?;
        if retained > MAX_TOOL_ARGUMENT_BYTES {
            return Err(protocol_error());
        }
        let call = state
            .tools
            .get_mut(&item_id)
            .filter(|call| !call.ended)
            .ok_or_else(protocol_error)?;
        call.assembled.push_str(delta);
        let released = call.release_delta();
        let call_id = call.call_id.clone();
        state.retained_argument_bytes = retained;
        if let Some(delta) = released {
            self.emit(CanonicalEvent::ToolCallArgumentsDelta(
                ToolCallArgumentsDelta {
                    call_id,
                    delta,
                    extensions: RawExtensions::default(),
                },
            ))?;
        }
        Ok(())
    }

    fn tool_done(&mut self, value: &Value, authoritative: bool) -> Result<(), GatewayError> {
        let item_id = required_string_value(value, "item_id")?;
        let reported = value.get("arguments").and_then(Value::as_str);
        self.finish_tool(&item_id, reported, authoritative)
    }

    fn output_item_done(&mut self, value: &Value) -> Result<(), GatewayError> {
        let item = object(value.get("item").ok_or_else(protocol_error)?)?;
        let item_id = identifier(item, "id")?;
        if !self.streaming_mut()?.output_items.contains(item_id) {
            return Err(protocol_error());
        }
        if value.get("output_index").is_some() {
            let index = part_index(value, "output_index")?;
            if self.streaming_mut()?.output_indices.get(item_id) != Some(&index) {
                return Err(protocol_error());
            }
        }
        match required_string(item, "type")? {
            "function_call" => {
                let tool = self
                    .streaming_mut()?
                    .tools
                    .get(item_id)
                    .ok_or_else(protocol_error)?;
                if item.get("call_id").and_then(Value::as_str) != Some(tool.call_id.as_str())
                    || item.get("name").and_then(Value::as_str) != Some(tool.name.as_str())
                {
                    return Err(protocol_error());
                }
                self.finish_tool(item_id, item.get("arguments").and_then(Value::as_str), true)?;
            }
            "message"
                if self.streaming_mut()?.text_items.contains(item_id)
                    && completed_or_absent(item.get("status")) =>
            {
                self.finish_text(item)?;
            }
            "reasoning" => self.finish_reasoning(item)?,
            _ => return Err(protocol_error()),
        }
        if !self.streaming_mut()?.ended_items.insert(item_id.to_owned()) {
            return Err(protocol_error());
        }
        let metadata = wire_item_metadata(item, true)?;
        self.streaming_mut()?
            .completed_items
            .insert(item_id.to_owned(), metadata.clone());
        self.emit(CanonicalEvent::OutputItemEnd(metadata))
    }

    fn finish_tool(
        &mut self,
        item_id: &str,
        reported: Option<&str>,
        authoritative: bool,
    ) -> Result<(), GatewayError> {
        let state = self.streaming_mut()?;
        let call = state.tools.get_mut(item_id).ok_or_else(protocol_error)?;
        if call.ended {
            if reported.is_some_and(|arguments| {
                call.arguments()
                    .ok()
                    .is_none_or(|current| current.get() != arguments.trim())
            }) {
                return Err(protocol_error());
            }
            return Ok(());
        }
        if call.value_bounds().0 == call.value_bounds().1 {
            if let Some(reported) = reported.filter(|value| !value.trim().is_empty()) {
                let retained = state
                    .retained_argument_bytes
                    .checked_add(reported.len())
                    .ok_or_else(protocol_error)?;
                if retained > MAX_TOOL_ARGUMENT_BYTES {
                    return Err(protocol_error());
                }
                call.assembled.push_str(reported);
                state.retained_argument_bytes = retained;
            } else if !authoritative {
                return Ok(());
            }
        } else if let Some(reported) = reported {
            let (start, end) = call.value_bounds();
            if &call.assembled[start..end] != reported.trim() {
                return Err(protocol_error());
            }
        }
        let delta = call.release_delta();
        let arguments = call.arguments()?;
        let call_id = call.call_id.clone();
        call.ended = true;
        state.emitted_content = true;
        if let Some(delta) = delta {
            self.emit(CanonicalEvent::ToolCallArgumentsDelta(
                ToolCallArgumentsDelta {
                    call_id: call_id.clone(),
                    delta,
                    extensions: RawExtensions::default(),
                },
            ))?;
        }
        self.emit(CanonicalEvent::ToolCallEnd(ToolCallEnd {
            call_id,
            arguments,
            extensions: RawExtensions::default(),
        }))
    }

    fn end(&mut self, value: &Value, reported_reason: Option<&str>) -> Result<(), GatewayError> {
        let response = object(value.get("response").ok_or_else(protocol_error)?)?;
        // Some providers repeat or supply final private reasoning only in the completion
        // snapshot. Validate it as well as output_item.done; never silently discard it.
        if let Some(output) = response.get("output") {
            let mut ids = BTreeSet::new();
            for (index, item) in output
                .as_array()
                .ok_or_else(protocol_error)?
                .iter()
                .enumerate()
            {
                let item = object(item)?;
                let id = identifier(item, "id")?;
                if !ids.insert(id.to_owned())
                    || self.streaming_mut()?.output_indices.get(id) != Some(&index)
                    || self.streaming_mut()?.completed_items.get(id)
                        != Some(&wire_item_metadata(item, true)?)
                {
                    return Err(protocol_error());
                }
            }
            if ids != self.streaming_mut()?.ended_items {
                return Err(protocol_error());
            }
        }
        let state = self.streaming_mut()?;
        let expected_status = if reported_reason.is_some() {
            "incomplete"
        } else {
            "completed"
        };
        if identifier(response, "id")? != state.response_id
            || response.get("status").and_then(Value::as_str) != Some(expected_status)
            || !state.emitted_content
            || state.tools.values().any(|tool| !tool.ended)
            || state.output_items != state.ended_items
        {
            return Err(protocol_error());
        }
        let message_open = state.message_open;
        let has_tools = !state.call_ids.is_empty();
        if message_open {
            self.emit(CanonicalEvent::MessageEnd(MessageEnd::default()))?;
        }
        if let Some(usage) = decode_usage(response.get("usage"))? {
            self.emit(CanonicalEvent::UsageDelta(UsageDelta {
                usage,
                is_final: true,
                extensions: RawExtensions::default(),
            }))?;
        }
        self.emit(CanonicalEvent::ResponseEnd(ResponseEnd {
            stop_reason: Some(
                reported_reason
                    .unwrap_or(if has_tools { "tool_use" } else { "end_turn" })
                    .to_owned(),
            ),
            stop_sequence: None,
            extensions: RawExtensions::default(),
        }))?;
        self.lifecycle = SseLifecycle::Finished;
        Ok(())
    }

    fn failed(&mut self) -> Result<(), GatewayError> {
        if matches!(self.lifecycle, SseLifecycle::AwaitingStart) {
            return Err(protocol_error());
        }
        self.emit(CanonicalEvent::StreamError(StreamError {
            error: transient_error(),
        }))?;
        self.lifecycle = SseLifecycle::Finished;
        Ok(())
    }

    fn ensure_message(&mut self) -> Result<(), GatewayError> {
        if self.streaming_mut()?.message_open {
            return Ok(());
        }
        self.emit(CanonicalEvent::MessageStart(MessageStart {
            role: MessageRole("assistant".to_owned()),
            extensions: RawExtensions::default(),
        }))?;
        self.streaming_mut()?.message_open = true;
        Ok(())
    }

    fn streaming_mut(&mut self) -> Result<&mut SseState, GatewayError> {
        match &mut self.lifecycle {
            SseLifecycle::Streaming(state) => Ok(state),
            SseLifecycle::AwaitingStart | SseLifecycle::Finished | SseLifecycle::Rejected => {
                Err(protocol_error())
            }
        }
    }

    fn emit(&mut self, event: CanonicalEvent) -> Result<(), GatewayError> {
        self.state.apply(&event).map_err(|_| protocol_error())?;
        self.pending.push(event);
        Ok(())
    }
}

impl OpenTool {
    fn value_bounds(&self) -> (usize, usize) {
        let start = self
            .assembled
            .len()
            .saturating_sub(self.assembled.trim_start_matches(JSON_WHITESPACE).len());
        let end = self.assembled.trim_end_matches(JSON_WHITESPACE).len();
        (start, end)
    }

    fn release_delta(&mut self) -> Option<String> {
        let (start, end) = self.value_bounds();
        let from = self.released.max(start);
        if end <= from {
            return None;
        }
        let delta = self.assembled[from..end].to_owned();
        self.released = end;
        Some(delta)
    }

    fn arguments(&self) -> Result<RawJson, GatewayError> {
        let (start, end) = self.value_bounds();
        let value = if start == end {
            "{}"
        } else {
            &self.assembled[start..end]
        };
        reject_duplicate_json_names(value).map_err(|_| protocol_error())?;
        RawJson::from_json_string(value.to_owned()).map_err(|_| protocol_error())
    }
}

fn decode_usage(value: Option<&Value>) -> Result<Option<Usage>, GatewayError> {
    let Some(value) = value else { return Ok(None) };
    if value.is_null() {
        return Ok(None);
    }
    let value = object(value)?;
    require_only_keys(
        value,
        &[
            "input_tokens",
            "input_tokens_details",
            "output_tokens",
            "output_tokens_details",
            "total_tokens",
        ],
    )?;
    let input = optional_u64(value, "input_tokens")?;
    let output = optional_u64(value, "output_tokens")?;
    if let Some(total) = optional_u64(value, "total_tokens")?
        && input
            .zip(output)
            .and_then(|(input, output)| input.checked_add(output))
            != Some(total)
    {
        return Err(protocol_error());
    }
    let cached_tokens = decode_input_token_details(value)?;
    let reasoning_tokens = nested_optional_u64(value, "output_tokens_details", "reasoning_tokens")?;
    Ok(Some(Usage {
        provenance: gateway_core::UsageProvenance::Measured,
        input_accounting: gateway_core::InputTokenAccounting::Inclusive,
        input_tokens: input,
        output_tokens: output,
        cached_tokens,
        reasoning_tokens,
        ..Usage::default()
    }))
}

fn decode_input_token_details(value: &Map<String, Value>) -> Result<Option<u64>, GatewayError> {
    let Some(details) = value.get("input_tokens_details") else {
        return Ok(None);
    };
    if details.is_null() {
        return Ok(None);
    }
    let details = object(details)?;
    require_only_keys(details, &["cached_tokens", "cache_write_tokens"])?;
    if details
        .get("cache_write_tokens")
        .is_some_and(|value| value.as_u64() != Some(0))
    {
        return Err(protocol_error());
    }
    optional_u64(details, "cached_tokens")
}

fn validate_proven_response_metadata(root: &Map<String, Value>) -> Result<(), GatewayError> {
    if let Some(completed_at) = root.get("completed_at") {
        let completed_at = completed_at.as_u64().ok_or_else(protocol_error)?;
        let created_at = root
            .get("created_at")
            .and_then(Value::as_u64)
            .ok_or_else(protocol_error)?;
        if completed_at < created_at {
            return Err(protocol_error());
        }
    }
    for field in ["frequency_penalty", "presence_penalty"] {
        if root
            .get(field)
            .is_some_and(|value| value.as_f64() != Some(0.0))
        {
            return Err(protocol_error());
        }
    }
    if root.get("moderation").is_some_and(|value| !value.is_null()) {
        return Err(protocol_error());
    }
    if root
        .get("prompt_cache_retention")
        .is_some_and(|value| !matches!(value.as_str(), Some("in-memory" | "24h")))
    {
        return Err(protocol_error());
    }
    if let Some(tool_usage) = root.get("tool_usage") {
        validate_zero_tool_usage(object(tool_usage)?)?;
    }
    Ok(())
}

fn validate_zero_tool_usage(tool_usage: &Map<String, Value>) -> Result<(), GatewayError> {
    require_only_keys(tool_usage, &["image_gen", "web_search"])?;
    if tool_usage.len() != 2 {
        return Err(protocol_error());
    }
    let web_search = object(required(tool_usage, "web_search")?)?;
    require_only_keys(web_search, &["num_requests"])?;
    if web_search.len() != 1 || optional_u64(web_search, "num_requests")? != Some(0) {
        return Err(protocol_error());
    }
    let image_gen = object(required(tool_usage, "image_gen")?)?;
    require_only_keys(
        image_gen,
        &[
            "input_tokens",
            "input_tokens_details",
            "output_tokens",
            "output_tokens_details",
            "total_tokens",
        ],
    )?;
    if image_gen.len() != 5
        || ["input_tokens", "output_tokens", "total_tokens"]
            .iter()
            .any(|field| optional_u64(image_gen, field).ok() != Some(Some(0)))
    {
        return Err(protocol_error());
    }
    for field in ["input_tokens_details", "output_tokens_details"] {
        let details = object(required(image_gen, field)?)?;
        require_only_keys(details, &["image_tokens", "text_tokens"])?;
        if details.len() != 2
            || ["image_tokens", "text_tokens"]
                .iter()
                .any(|name| optional_u64(details, name).ok() != Some(Some(0)))
        {
            return Err(protocol_error());
        }
    }
    Ok(())
}

fn validate_proven_message_metadata(item: &Map<String, Value>) -> Result<(), GatewayError> {
    let metadata_present = item.contains_key("metadata")
        || item.contains_key("internal_chat_message_metadata_passthrough");
    if !metadata_present {
        return Ok(());
    }
    if item.get("phase").and_then(Value::as_str) != Some("final_answer") {
        return Err(protocol_error());
    }
    validate_proven_turn_metadata(item)
}

fn validate_proven_tool_metadata(item: &Map<String, Value>) -> Result<(), GatewayError> {
    if !item.contains_key("metadata")
        && !item.contains_key("internal_chat_message_metadata_passthrough")
    {
        return Ok(());
    }
    validate_proven_turn_metadata(item)
}

fn validate_proven_turn_metadata(item: &Map<String, Value>) -> Result<(), GatewayError> {
    let public = object(required(item, "metadata")?)?;
    let internal = object(required(
        item,
        "internal_chat_message_metadata_passthrough",
    )?)?;
    require_only_keys(public, &["turn_id"])?;
    require_only_keys(internal, &["turn_id"])?;
    let public_turn = identifier(public, "turn_id")?;
    let internal_turn = identifier(internal, "turn_id")?;
    if public.len() != 1 || internal.len() != 1 || public_turn != internal_turn {
        return Err(protocol_error());
    }
    Ok(())
}

fn initial_usage(usage: &Usage) -> Usage {
    Usage {
        provenance: usage.provenance,
        input_accounting: usage.input_accounting,
        input_tokens: usage.input_tokens,
        cached_tokens: usage.cached_tokens,
        ..Usage::default()
    }
}

fn nested_optional_u64(
    value: &Map<String, Value>,
    parent: &str,
    child: &str,
) -> Result<Option<u64>, GatewayError> {
    let Some(details) = value.get(parent) else {
        return Ok(None);
    };
    if details.is_null() {
        return Ok(None);
    }
    let details = object(details)?;
    require_only_keys(details, &[child])?;
    optional_u64(details, child)
}

fn optional_u64(value: &Map<String, Value>, field: &str) -> Result<Option<u64>, GatewayError> {
    value
        .get(field)
        .map(|value| value.as_u64().ok_or_else(protocol_error))
        .transpose()
}

fn stop_reason(
    root: &Map<String, Value>,
    status: &str,
    has_tools: bool,
) -> Result<&'static str, GatewayError> {
    match status {
        "completed" => Ok(if has_tools { "tool_use" } else { "end_turn" }),
        "incomplete" => incomplete_reason(Some(&Value::Object(root.clone()))),
        _ => Err(protocol_error()),
    }
}

fn incomplete_reason(response: Option<&Value>) -> Result<&'static str, GatewayError> {
    match response
        .and_then(|value| value.get("incomplete_details"))
        .and_then(|value| value.get("reason"))
        .and_then(Value::as_str)
    {
        Some("max_output_tokens") => Ok("max_tokens"),
        Some("content_filter") => Ok("refusal"),
        _ => Err(protocol_error()),
    }
}

fn completed_or_absent(status: Option<&Value>) -> bool {
    status.is_none_or(|status| status.as_str() == Some("completed"))
}

fn identifier<'a>(value: &'a Map<String, Value>, field: &str) -> Result<&'a str, GatewayError> {
    let value = required_string(value, field)?;
    if value.len() > MAX_IDENTIFIER_BYTES {
        Err(protocol_error())
    } else {
        Ok(value)
    }
}

fn required_string<'a>(
    value: &'a Map<String, Value>,
    field: &str,
) -> Result<&'a str, GatewayError> {
    value
        .get(field)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(protocol_error)
}

fn required_string_value(value: &Value, field: &str) -> Result<String, GatewayError> {
    value
        .get(field)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(protocol_error)
}

fn string_value(value: &Value, field: &str) -> Result<String, GatewayError> {
    value
        .get(field)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(protocol_error)
}

fn object(value: &Value) -> Result<&Map<String, Value>, GatewayError> {
    value.as_object().ok_or_else(protocol_error)
}

fn required<'a>(value: &'a Map<String, Value>, field: &str) -> Result<&'a Value, GatewayError> {
    value.get(field).ok_or_else(protocol_error)
}

fn require_only_keys(value: &Map<String, Value>, allowed: &[&str]) -> Result<(), GatewayError> {
    if value.keys().all(|name| allowed.contains(&name.as_str())) {
        Ok(())
    } else {
        Err(protocol_error())
    }
}

fn confirmation_part_text<'a>(part: &'a Value, kind: &str) -> Result<&'a str, GatewayError> {
    require_only_keys(
        object(part)?,
        if kind == "output_text" {
            &["type", "text", "annotations", "logprobs"]
        } else {
            &["type", "text"]
        },
    )?;
    if part.get("type").and_then(Value::as_str) != Some(kind)
        || part
            .get("logprobs")
            .is_some_and(|probs| !probs.is_null() && !probs.as_array().is_some_and(Vec::is_empty))
    {
        return Err(protocol_error());
    }
    let text = part
        .get("text")
        .and_then(Value::as_str)
        .filter(|text| !text.contains('\0'))
        .ok_or_else(protocol_error)?;
    if let Some(annotations) = part.get("annotations") {
        super::annotations::validate(annotations)?;
    }
    Ok(text)
}

const fn protocol_error() -> GatewayError {
    GatewayError::new(GatewayErrorCode::UpstreamProtocolError, ErrorScope::Stream)
}

const fn truncated_error() -> GatewayError {
    GatewayError::new(GatewayErrorCode::StreamTruncated, ErrorScope::Stream)
}

const fn transient_error() -> GatewayError {
    GatewayError::new(GatewayErrorCode::ProviderTransient, ErrorScope::Provider)
}

#[cfg(test)]
mod tests {
    use gateway_core::{CanonicalEvent, Usage};
    use proptest::prelude::*;

    use super::{
        MAX_FRAME_BYTES, OpenAiResponsesSseDecoder, decode_upstream_response,
        decode_upstream_response_with_reasoning_policy,
    };

    const JSON: &str =
        include_str!("../../../tests/fixtures/openai-responses/upstream-completed-response.json");
    const SSE: &str =
        include_str!("../../../tests/fixtures/openai-responses/upstream-completed-stream.sse");

    #[test]
    fn validated_initial_usage_survives_a_later_invalid_frame()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut decoder = OpenAiResponsesSseDecoder::new();
        let created = SSE.split("\n\n").next().ok_or("created frame")?;
        let wire = format!("{created}\n\nevent: response.in_progress\ndata: malformed\n\n");
        assert!(decoder.push(wire.as_bytes()).is_err());
        let usage = decoder.decoded_usage().ok_or("validated Usage lost")?;
        assert_eq!(usage.input_tokens, Some(10));
        assert_eq!(usage.cached_tokens, Some(2));
        assert_eq!(usage.output_tokens, None);
        assert_eq!(usage.provenance, gateway_core::UsageProvenance::Measured);
        Ok(())
    }

    #[derive(Debug, Eq, PartialEq)]
    struct Digest {
        text: String,
        reasoning: String,
        tools: Vec<(String, String, String)>,
        usage: Option<Usage>,
        stop_reason: Option<String>,
    }

    fn digest(events: &[CanonicalEvent]) -> Digest {
        let mut text = String::new();
        let mut reasoning = String::new();
        let mut names = std::collections::BTreeMap::new();
        let mut tools = Vec::new();
        let mut usage = None;
        let mut stop_reason = None;
        for event in events {
            match event {
                CanonicalEvent::TextDelta(delta) => text.push_str(&delta.text),
                CanonicalEvent::ReasoningDelta(delta) => reasoning.push_str(&delta.text),
                CanonicalEvent::ToolCallStart(start) => {
                    names.insert(start.call_id.clone(), start.name.clone());
                }
                CanonicalEvent::ToolCallEnd(end) => tools.push((
                    end.call_id.clone(),
                    names.get(&end.call_id).cloned().unwrap_or_default(),
                    end.arguments.get().to_owned(),
                )),
                CanonicalEvent::UsageDelta(delta) if delta.is_final => {
                    usage = Some(delta.usage.clone());
                }
                CanonicalEvent::ResponseEnd(end) => {
                    stop_reason.clone_from(&end.stop_reason);
                }
                _ => {}
            }
        }
        Digest {
            text,
            reasoning,
            tools,
            usage,
            stop_reason,
        }
    }

    fn decode_sse(chunks: &[usize]) -> Result<Vec<CanonicalEvent>, gateway_core::GatewayError> {
        let bytes = SSE.as_bytes();
        let mut offset = 0;
        let mut events = Vec::new();
        let mut decoder = OpenAiResponsesSseDecoder::new();
        for size in chunks {
            if offset >= bytes.len() {
                break;
            }
            let end = offset.saturating_add(*size).min(bytes.len());
            events.extend(decoder.push(&bytes[offset..end])?);
            offset = end;
        }
        if offset < bytes.len() {
            events.extend(decoder.push(&bytes[offset..])?);
        }
        events.extend(decoder.push(b"\n")?);
        events.extend(decoder.finish()?);
        Ok(events)
    }

    fn reasoning_stream(
        delta: Option<&str>,
        done: &serde_json::Value,
        completed: &serde_json::Value,
    ) -> Vec<u8> {
        let mut frames = vec![
            serde_json::json!({"type":"response.created","response":{"id":"resp-fixture"}}),
            serde_json::json!({"type":"response.output_item.added","item":{"type":"reasoning","id":"rs-fixture","summary":[]}}),
        ];
        if let Some(delta) = delta {
            frames.push(serde_json::json!({"type":"response.reasoning_summary_text.delta","item_id":"rs-fixture","delta":delta}));
        }
        frames.push(serde_json::json!({"type":"response.output_item.done","item":done}));
        frames.push(serde_json::json!({"type":"response.completed","response":completed}));
        let mut wire = Vec::new();
        for frame in frames {
            wire.extend_from_slice(b"data: ");
            wire.extend_from_slice(frame.to_string().as_bytes());
            wire.extend_from_slice(b"\n\n");
        }
        wire
    }

    #[test]
    fn reasoning_done_supplies_missing_suffix_without_duplicate_deltas()
    -> Result<(), Box<dyn std::error::Error>> {
        for delta in [None, Some("syn"), Some("synthetic reasoning")] {
            let item = serde_json::json!({"type":"reasoning","id":"rs-fixture","status":"completed","summary":[{"type":"summary_text","text":"synthetic reasoning"}]});
            let completed = serde_json::json!({"id":"resp-fixture","status":"completed","output":[item.clone()]});
            let stream = reasoning_stream(delta, &item, &completed);
            let mut decoder = OpenAiResponsesSseDecoder::new();
            let mut events = Vec::new();
            for chunk in stream.chunks(7) {
                events.extend(decoder.push(chunk)?);
            }
            events.extend(decoder.finish()?);
            assert_eq!(digest(&events).reasoning, "synthetic reasoning");
            assert_eq!(digest(&events).stop_reason.as_deref(), Some("end_turn"));
        }
        Ok(())
    }

    #[test]
    fn late_encrypted_or_conflicting_reasoning_is_never_silently_lost() {
        let item = serde_json::json!({"type":"reasoning","id":"rs-fixture","status":"completed","summary":[{"type":"summary_text","text":"synthetic reasoning"}]});
        for late in [false, true] {
            let mut encrypted = item.clone();
            encrypted["encrypted_content"] = serde_json::json!("unowned-ciphertext");
            let completed = serde_json::json!({"id":"resp-fixture","status":"completed","output":[if late {encrypted.clone()} else {item.clone()}]});
            let stream = reasoning_stream(
                Some("synthetic reasoning"),
                &if late { item.clone() } else { encrypted },
                &completed,
            );
            assert!(OpenAiResponsesSseDecoder::new().push(&stream).is_err());
        }
        let stream = reasoning_stream(
            Some("incompatible prefix"),
            &item,
            &serde_json::json!({"id":"resp-fixture","status":"completed"}),
        );
        assert!(OpenAiResponsesSseDecoder::new().push(&stream).is_err());
    }

    #[test]
    fn empty_reasoning_alongside_text_is_valid_but_empty_response_is_not()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut response: serde_json::Value = serde_json::from_str(JSON)?;
        let empty = serde_json::json!({"id":"rs-empty","type":"reasoning","status":"completed","summary":[]});
        response["output"]
            .as_array_mut()
            .ok_or("output")?
            .insert(0, empty.clone());
        assert!(decode_upstream_response(&response.to_string()).is_ok());
        response["output"] = serde_json::json!([empty]);
        assert!(decode_upstream_response(&response.to_string()).is_err());
        Ok(())
    }

    #[test]
    fn buffered_and_streamed_responses_have_the_same_final_semantic_projection()
    -> Result<(), Box<dyn std::error::Error>> {
        let buffered = decode_upstream_response(JSON)?;
        let streamed = decode_sse(&[1])?;
        assert_eq!(digest(&buffered), digest(&streamed));
        Ok(())
    }

    #[test]
    fn legacy_suppression_cannot_discard_unowned_encrypted_reasoning()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut response: serde_json::Value = serde_json::from_str(JSON)?;
        let output = response
            .get_mut("output")
            .and_then(serde_json::Value::as_array_mut)
            .ok_or_else(|| std::io::Error::other("fixture output missing"))?;
        output.insert(
            0,
            serde_json::json!({
                "type": "reasoning",
                "id": "reasoning-private",
                "status": "completed",
                "summary": [],
                "content": [],
                "encrypted_content": "opaque"
            }),
        );
        assert!(decode_upstream_response(&response.to_string()).is_err());
        assert!(
            decode_upstream_response_with_reasoning_policy(&response.to_string(), true).is_err()
        );
        Ok(())
    }

    #[test]
    fn streamed_legacy_suppression_cannot_discard_unowned_encrypted_reasoning() {
        let sse = concat!(
            "event: response.created\n",
            "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp-codex\",\"usage\":null}}\n\n",
            "event: response.output_item.added\n",
            "data: {\"type\":\"response.output_item.added\",\"item\":{\"type\":\"reasoning\",\"id\":\"reason-codex\",\"encrypted_content\":\"opaque\",\"summary\":[],\"content\":[]}}\n\n",
            "event: response.output_item.done\n",
            "data: {\"type\":\"response.output_item.done\",\"item\":{\"type\":\"reasoning\",\"id\":\"reason-codex\",\"summary\":[],\"content\":[],\"encrypted_content\":\"opaque\"}}\n\n",
            "event: response.output_item.added\n",
            "data: {\"type\":\"response.output_item.added\",\"item\":{\"type\":\"message\",\"id\":\"msg-codex\",\"role\":\"assistant\",\"status\":\"in_progress\"}}\n\n",
            "event: response.output_text.delta\n",
            "data: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg-codex\",\"delta\":\"ok\"}\n\n",
            "event: response.output_item.done\n",
            "data: {\"type\":\"response.output_item.done\",\"item\":{\"type\":\"message\",\"id\":\"msg-codex\",\"role\":\"assistant\",\"status\":\"completed\"}}\n\n",
            "event: response.completed\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp-codex\",\"status\":\"completed\",\"usage\":null}}\n\n",
        );
        let mut decoder = OpenAiResponsesSseDecoder::new_with_reasoning_suppressed();
        assert!(decoder.push(sse.as_bytes()).is_err());
    }

    #[test]
    fn buffered_response_accepts_only_proven_zero_and_redundant_metadata()
    -> Result<(), Box<dyn std::error::Error>> {
        let base = serde_json::json!({
            "id": "response-id",
            "object": "response",
            "status": "completed",
            "created_at": 10,
            "completed_at": 11,
            "error": null,
            "frequency_penalty": 0.0,
            "presence_penalty": 0.0,
            "moderation": null,
            "prompt_cache_retention": "in-memory",
            "tool_usage": {
                "image_gen": {
                    "input_tokens": 0,
                    "input_tokens_details": {"image_tokens": 0, "text_tokens": 0},
                    "output_tokens": 0,
                    "output_tokens_details": {"image_tokens": 0, "text_tokens": 0},
                    "total_tokens": 0
                },
                "web_search": {"num_requests": 0}
            },
            "output": [{
                "id": "message-id",
                "type": "message",
                "role": "assistant",
                "status": "completed",
                "phase": "final_answer",
                "metadata": {"turn_id": "turn-id"},
                "internal_chat_message_metadata_passthrough": {"turn_id": "turn-id"},
                "content": [{
                    "type": "output_text",
                    "text": "ok",
                    "annotations": [],
                    "logprobs": []
                }]
            }],
            "usage": {
                "input_tokens": 1,
                "input_tokens_details": {"cached_tokens": 0, "cache_write_tokens": 0},
                "output_tokens": 1,
                "output_tokens_details": {"reasoning_tokens": 0},
                "total_tokens": 2
            }
        });
        assert!(decode_upstream_response(&base.to_string()).is_ok());

        for (pointer, replacement) in [
            ("/frequency_penalty", serde_json::json!(0.5)),
            ("/presence_penalty", serde_json::json!(-0.5)),
            ("/moderation", serde_json::json!({})),
            ("/prompt_cache_retention", serde_json::json!("unknown")),
            ("/tool_usage/web_search/num_requests", serde_json::json!(1)),
            ("/tool_usage/image_gen/input_tokens", serde_json::json!(1)),
            ("/output/0/phase", serde_json::json!("analysis")),
            (
                "/output/0/internal_chat_message_metadata_passthrough/turn_id",
                serde_json::json!("different"),
            ),
            (
                "/usage/input_tokens_details/cache_write_tokens",
                serde_json::json!(1),
            ),
        ] {
            let mut changed = base.clone();
            *changed
                .pointer_mut(pointer)
                .ok_or_else(|| std::io::Error::other("test pointer missing"))? = replacement;
            assert!(decode_upstream_response(&changed.to_string()).is_err());
        }

        let mut reversed_time = base;
        *reversed_time
            .pointer_mut("/completed_at")
            .ok_or_else(|| std::io::Error::other("test pointer missing"))? = serde_json::json!(9);
        assert!(decode_upstream_response(&reversed_time.to_string()).is_err());
        Ok(())
    }

    #[test]
    fn buffered_tool_accepts_only_equal_bounded_turn_metadata()
    -> Result<(), Box<dyn std::error::Error>> {
        let base = serde_json::json!({
            "id": "response-tool-metadata",
            "object": "response",
            "status": "completed",
            "output": [{
                "id": "function-item",
                "type": "function_call",
                "status": "completed",
                "call_id": "call-id",
                "name": "emit_probe",
                "arguments": "{}",
                "metadata": {"turn_id": "turn-id"},
                "internal_chat_message_metadata_passthrough": {"turn_id": "turn-id"}
            }]
        });
        assert!(decode_upstream_response(&base.to_string()).is_ok());

        let mut unequal = base.clone();
        *unequal
            .pointer_mut("/output/0/internal_chat_message_metadata_passthrough/turn_id")
            .ok_or_else(|| std::io::Error::other("test pointer missing"))? =
            serde_json::json!("different");
        assert!(decode_upstream_response(&unequal.to_string()).is_err());

        let mut partial = base.clone();
        partial
            .pointer_mut("/output/0")
            .and_then(|value| value.as_object_mut())
            .ok_or_else(|| std::io::Error::other("test object missing"))?
            .remove("internal_chat_message_metadata_passthrough");
        assert!(decode_upstream_response(&partial.to_string()).is_err());

        let mut extra = base;
        extra
            .pointer_mut("/output/0/metadata")
            .and_then(|value| value.as_object_mut())
            .ok_or_else(|| std::io::Error::other("test metadata missing"))?
            .insert("extra".to_owned(), serde_json::json!(null));
        assert!(decode_upstream_response(&extra.to_string()).is_err());
        Ok(())
    }

    #[test]
    fn terminal_decoder_rejects_late_semantic_bytes_and_redacts_debug()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut decoder = OpenAiResponsesSseDecoder::new();
        let _ = decoder.push(SSE.as_bytes())?;
        let _ = decoder.push(b"\n")?;
        assert!(decoder.is_finished());
        assert!(decoder.push(b"\n\t").is_ok());
        assert!(decoder.push(b"data: {}\n\n").is_err());

        let diagnostic = format!("{decoder:?}");
        for private_value in ["resp_fixture", "fixture answer", "inspect first"] {
            assert!(!diagnostic.contains(private_value));
        }
        Ok(())
    }

    #[test]
    fn missing_terminal_unknown_events_and_oversized_residue_fail_closed()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut missing = OpenAiResponsesSseDecoder::new();
        let prefix = SSE
            .split("event: response.completed")
            .next()
            .ok_or_else(|| std::io::Error::other("fixture lacks terminal marker"))?;
        let _ = missing.push(prefix.as_bytes())?;
        assert!(missing.finish().is_err());

        let mut unknown = OpenAiResponsesSseDecoder::new();
        assert!(
            unknown
                .push(b"data: {\"type\":\"response.future\"}\n\n")
                .is_err()
        );

        let mismatched_terminal = SSE.replace(
            "\"id\":\"resp_fixture\",\"status\":\"completed\"",
            "\"id\":\"different_response\",\"status\":\"completed\"",
        );
        let mut mismatched = OpenAiResponsesSseDecoder::new();
        let _ = mismatched.push(mismatched_terminal.as_bytes())?;
        assert!(mismatched.push(b"\n").is_err());

        let mut oversized = OpenAiResponsesSseDecoder::new();
        let _ = oversized.push(&vec![b'x'; MAX_FRAME_BYTES])?;
        assert!(oversized.push(b"y").is_err());
        Ok(())
    }

    #[test]
    fn commandcode_summary_index_stream_matches_json() -> Result<(), Box<dyn std::error::Error>> {
        // Authorized real Responses wire; ids, timestamp and reasoning text are sanitized.
        let wire = include_str!(
            "../../../tests/fixtures/openai-responses/commandcode-summary-index-stream.sse"
        );
        let mut decoder = OpenAiResponsesSseDecoder::new();
        let mut events = Vec::new();
        let mut terminal = None;
        for (index, frame) in wire
            .split("\n\n")
            .filter(|frame| !frame.is_empty())
            .enumerate()
        {
            let value: serde_json::Value =
                serde_json::from_str(frame.strip_prefix("data: ").ok_or("missing fixture data")?)?;
            if value["type"] == "response.completed" {
                terminal = Some(value["response"].to_string());
            }
            events.extend(
                decoder
                    .push(format!("{frame}\n\n").as_bytes())
                    .map_err(|error| format!("frame {index} ({}): {error}", value["type"]))?,
            );
        }
        events.extend(decoder.finish()?);
        let buffered = decode_upstream_response(&terminal.ok_or("missing terminal fixture")?)?;
        assert_eq!(digest(&events), digest(&buffered));
        assert_eq!(digest(&events).text, "CPAR_SSE_SUMMARY");
        for chunk_size in [1, 7, 31] {
            let mut decoder = OpenAiResponsesSseDecoder::new();
            let mut chunked = Vec::new();
            for chunk in wire.as_bytes().chunks(chunk_size) {
                chunked.extend(decoder.push(chunk)?);
            }
            chunked.extend(decoder.finish()?);
            assert_eq!(digest(&chunked), digest(&buffered));
        }
        Ok(())
    }

    #[test]
    fn output_part_index_alias_preserves_identity_and_confirmation_checks()
    -> Result<(), Box<dyn std::error::Error>> {
        let wire = include_str!(
            "../../../tests/fixtures/openai-responses/commandcode-summary-index-stream.sse"
        );
        for (field, invalid) in [
            ("content_index", serde_json::json!(0)),
            ("summary_index", serde_json::json!(-1)),
            ("summary_index", serde_json::json!(1)),
            ("item_id", serde_json::json!("unrelated-message")),
            ("output_index", serde_json::json!(9)),
            ("sequence_number", serde_json::json!(null)),
            (
                "part",
                serde_json::json!({"type":"reasoning_text","text":""}),
            ),
            (
                "part",
                serde_json::json!({"type":"output_text","text":"conflicting"}),
            ),
        ] {
            let mut decoder = OpenAiResponsesSseDecoder::new();
            let mut rejected = false;
            for frame in wire.split("\n\n").filter(|frame| !frame.is_empty()) {
                let mut value: serde_json::Value = serde_json::from_str(
                    frame.strip_prefix("data: ").ok_or("missing fixture data")?,
                )?;
                if value["type"] == "response.content_part.done" {
                    value[field] = invalid.clone();
                }
                if decoder
                    .push(format!("data: {value}\n\n").as_bytes())
                    .is_err()
                {
                    rejected = true;
                    break;
                }
            }
            assert!(rejected, "accepted invalid {field}={invalid}");
        }
        Ok(())
    }

    proptest! {
        #[test]
        fn arbitrary_transport_chunk_sizes_keep_the_final_projection(
            chunks in prop::collection::vec(1_usize..128, 0..128)
        ) {
            let buffered = decode_upstream_response(JSON)
                .map_err(|error| TestCaseError::fail(error.to_string()))?;
            let streamed = decode_sse(&chunks)
                .map_err(|error| TestCaseError::fail(error.to_string()))?;
            prop_assert_eq!(digest(&buffered), digest(&streamed));
        }
    }
}
