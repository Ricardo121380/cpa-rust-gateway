//! Grok Build's fixed CLI Responses request profile and bounded response decoder.
//!
//! The request layer reimplements the locked, lossless OpenAI-compatible Responses subset inside
//! this private Provider crate, then adds only the frozen Grok CLI identity headers. The decoder
//! accepts fixed JSON/SSE fixtures without opening a socket; P6-07 owns status-to-remediation
//! classification and P6-06 owns response continuity headers/state.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    io::Read,
    sync::OnceLock,
};

use flate2::read::MultiGzDecoder;
use gateway_core::{
    CanonicalEvent, CanonicalEventState, CanonicalMessage, CanonicalRequest, CanonicalResponse,
    ErrorScope, GatewayError, GatewayErrorCode, MessageContent, MessageEnd, MessageRole,
    MessageStart, RawExtensions, RawJson, ReasoningDelta, ResponseEnd, ResponseId, ResponseStart,
    StreamError, TextDelta, ToolCallArgumentsDelta, ToolCallEnd, ToolCallStart, ToolDefinition,
    Usage, UsageDelta,
};
use gateway_upstream::{
    AdmittedEgressTarget, EndpointUrl, UpstreamHttpMethod, UpstreamHttpRequest,
};
use protocol_openai_responses::ResponseMode;
use serde_json::{Map, Value};
use zeroize::Zeroizing;

use crate::native_response_semantics as native;
use crate::{
    GrokBuildCacheIdentity, GrokBuildCredential,
    strict_json::{could_be_empty_tool_arguments, parse_strict_json},
};

#[cfg(test)]
mod codex_history_tests;

/// Frozen Grok CLI chat-proxy base URL used by OAuth Build credentials.
pub const GROK_BUILD_RESPONSES_BASE_URL: &str = "https://cli-chat-proxy.grok.com/v1";
/// Fixed Responses path appended to [`GROK_BUILD_RESPONSES_BASE_URL`].
pub const GROK_BUILD_RESPONSES_PATH: &str = "/responses";
/// Complete fixed Grok Build Responses URL.
pub const GROK_BUILD_RESPONSES_URL: &str = "https://cli-chat-proxy.grok.com/v1/responses";
/// Header that identifies the Grok CLI OAuth token profile.
pub const GROK_BUILD_TOKEN_AUTH_HEADER: &str = "x-xai-token-auth";
/// Fixed value for [`GROK_BUILD_TOKEN_AUTH_HEADER`].
pub const GROK_BUILD_TOKEN_AUTH_VALUE: &str = "xai-grok-cli";
/// Header that carries the frozen Grok CLI client version.
pub const GROK_BUILD_CLIENT_VERSION_HEADER: &str = "x-grok-client-version";
/// Frozen Grok CLI client version used for the Build profile.
/// Observed official stable pointer on 2026-10-10; provenance is in BC-PROVIDER-003.
pub const GROK_BUILD_CLIENT_VERSION: &str = "1.0.50";
/// Header that identifies the current Grok CLI shell client.
pub const GROK_BUILD_CLIENT_IDENTIFIER_HEADER: &str = "x-grok-client-identifier";
/// Fixed current Grok CLI shell client identifier.
pub const GROK_BUILD_CLIENT_IDENTIFIER: &str = "grok-shell";
/// Header that selects the non-interactive Grok CLI request mode.
pub const GROK_BUILD_CLIENT_MODE_HEADER: &str = "x-grok-client-mode";
/// Fixed non-interactive Grok CLI request mode.
pub const GROK_BUILD_CLIENT_MODE: &str = "headless";
/// Header that confirms the OAuth client request profile.
pub const GROK_BUILD_AUTHENTICATE_RESPONSE_HEADER: &str = "x-authenticateresponse";
/// Fixed confirmation value for [`GROK_BUILD_AUTHENTICATE_RESPONSE_HEADER`].
pub const GROK_BUILD_AUTHENTICATE_RESPONSE_VALUE: &str = "authenticate-response";
/// Header that carries a process-scoped Grok CLI agent association.
pub const GROK_BUILD_AGENT_ID_HEADER: &str = "x-grok-agent-id";
/// Header that carries a request-scoped Grok CLI request association.
pub const GROK_BUILD_REQUEST_ID_HEADER: &str = "x-grok-req-id";
/// Header that carries a request-scoped W3C trace association.
pub const GROK_BUILD_TRACEPARENT_HEADER: &str = "traceparent";
/// Header that makes the selected upstream Build model explicit to the CLI proxy.
pub const GROK_BUILD_MODEL_OVERRIDE_HEADER: &str = "x-grok-model-override";
/// Fixed evidence-supported Grok CLI workspace user agent for the Build profile.
pub const GROK_BUILD_USER_AGENT: &str = "grok-shell/1.0.50 (linux; x86_64)";
/// Maximum JSON body accepted for one non-streaming Build response.
pub const MAX_GROK_BUILD_NON_STREAMING_RESPONSE_BYTES: usize = 1024 * 1024;
/// Maximum retained bytes for one upstream HTTP error body.
pub const MAX_GROK_BUILD_ERROR_BODY_BYTES: usize = 64 * 1024;
/// Maximum bytes for one complete SSE record, excluding the terminating blank line.
pub const MAX_GROK_BUILD_SSE_FRAME_BYTES: usize = 64 * 1024;

const MAX_GROK_BUILD_IDENTIFIER_BYTES: usize = 512;
const MAX_GROK_BUILD_TOOL_ARGUMENT_BYTES: usize = 64 * 1024;
const OPENAI_RESPONSES_EXTENSION_PREFIX: &str = "openai.responses.";
const ROOT_RESERVED_FIELDS: &[&str] = &[
    "model",
    "stream",
    "input",
    "tools",
    "reasoning",
    "prompt_cache_key",
    "prompt_cache_retention",
];
const MESSAGE_RESERVED_FIELDS: &[&str] = &["type", "role", "content"];
const TEXT_RESERVED_FIELDS: &[&str] = &["type", "text"];
const TOOL_CALL_RESERVED_FIELDS: &[&str] = &["type", "call_id", "name", "arguments"];
const TOOL_RESULT_RESERVED_FIELDS: &[&str] = &["type", "call_id", "output"];
const TOOL_RESERVED_FIELDS: &[&str] = &["type", "name", "description", "parameters"];
const REASONING_RESERVED_FIELDS: &[&str] = &["effort"];

static GROK_BUILD_PROCESS_AGENT_ID: OnceLock<Option<String>> = OnceLock::new();

/// The fixed, production Grok Build Responses endpoint.
#[derive(Clone, Eq, PartialEq)]
pub struct GrokBuildResponsesEndpoint {
    target: EndpointUrl,
}

impl GrokBuildResponsesEndpoint {
    /// Creates the frozen Grok CLI chat-proxy Responses endpoint.
    ///
    /// # Errors
    ///
    /// Returns `EgressRejected/Egress` if a future fixed endpoint constant becomes invalid.
    pub fn try_new() -> Result<Self, GatewayError> {
        let target = EndpointUrl::compose(GROK_BUILD_RESPONSES_BASE_URL, GROK_BUILD_RESPONSES_PATH)
            .map_err(|_| egress_rejected_error())?;
        Ok(Self { target })
    }

    /// Returns the complete fixed endpoint URL.
    #[must_use]
    pub fn url(&self) -> &str {
        self.target.as_str()
    }
}

impl fmt::Debug for GrokBuildResponsesEndpoint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("GrokBuildResponsesEndpoint(<redacted>)")
    }
}

/// One request-ready Grok Build Responses submission.
///
/// The private inner request retains its OAuth bearer value in zeroizing storage. This wrapper
/// exposes only the fixed Build profile and the exact P2-09-admitted transport handoff.
#[derive(Eq, PartialEq)]
pub struct GrokBuildResponsesOutboundRequest {
    target: EndpointUrl,
    authorization: Zeroizing<String>,
    accept: &'static str,
    accept_encoding: &'static str,
    agent_id: String,
    request_id: String,
    traceparent: String,
    model_override: String,
    body: Vec<u8>,
}

impl GrokBuildResponsesOutboundRequest {
    /// Returns the complete configured endpoint URL.
    #[must_use]
    pub fn url(&self) -> &str {
        self.target.as_str()
    }

    /// Returns one fixed Build-profile or standard request header by case-insensitive name.
    ///
    /// The Authorization value is request-scoped and must not be logged or persisted by callers.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        if name.eq_ignore_ascii_case(GROK_BUILD_TOKEN_AUTH_HEADER) {
            Some(GROK_BUILD_TOKEN_AUTH_VALUE)
        } else if name.eq_ignore_ascii_case(GROK_BUILD_CLIENT_VERSION_HEADER) {
            Some(GROK_BUILD_CLIENT_VERSION)
        } else if name.eq_ignore_ascii_case(GROK_BUILD_CLIENT_IDENTIFIER_HEADER) {
            Some(GROK_BUILD_CLIENT_IDENTIFIER)
        } else if name.eq_ignore_ascii_case(GROK_BUILD_CLIENT_MODE_HEADER) {
            Some(GROK_BUILD_CLIENT_MODE)
        } else if name.eq_ignore_ascii_case(GROK_BUILD_AUTHENTICATE_RESPONSE_HEADER) {
            Some(GROK_BUILD_AUTHENTICATE_RESPONSE_VALUE)
        } else if name.eq_ignore_ascii_case(GROK_BUILD_AGENT_ID_HEADER) {
            Some(&self.agent_id)
        } else if name.eq_ignore_ascii_case(GROK_BUILD_REQUEST_ID_HEADER) {
            Some(&self.request_id)
        } else if name.eq_ignore_ascii_case(GROK_BUILD_TRACEPARENT_HEADER) {
            Some(&self.traceparent)
        } else if name.eq_ignore_ascii_case(GROK_BUILD_MODEL_OVERRIDE_HEADER) {
            Some(&self.model_override)
        } else if name.eq_ignore_ascii_case("user-agent") {
            Some(GROK_BUILD_USER_AGENT)
        } else if name.eq_ignore_ascii_case("accept") {
            Some(self.accept)
        } else if name.eq_ignore_ascii_case("accept-encoding") {
            Some(self.accept_encoding)
        } else if name.eq_ignore_ascii_case("authorization") {
            Some(self.authorization.as_str())
        } else if name.eq_ignore_ascii_case("content-type") {
            Some("application/json")
        } else {
            None
        }
    }

    /// Returns the complete deterministic header set in transport order.
    #[must_use]
    pub fn headers(&self) -> [(&'static str, &str); 14] {
        [
            ("accept", self.accept),
            ("accept-encoding", self.accept_encoding),
            ("authorization", self.authorization.as_str()),
            ("content-type", "application/json"),
            (GROK_BUILD_TOKEN_AUTH_HEADER, GROK_BUILD_TOKEN_AUTH_VALUE),
            (GROK_BUILD_CLIENT_VERSION_HEADER, GROK_BUILD_CLIENT_VERSION),
            (
                GROK_BUILD_CLIENT_IDENTIFIER_HEADER,
                GROK_BUILD_CLIENT_IDENTIFIER,
            ),
            (GROK_BUILD_CLIENT_MODE_HEADER, GROK_BUILD_CLIENT_MODE),
            (
                GROK_BUILD_AUTHENTICATE_RESPONSE_HEADER,
                GROK_BUILD_AUTHENTICATE_RESPONSE_VALUE,
            ),
            (GROK_BUILD_AGENT_ID_HEADER, &self.agent_id),
            (GROK_BUILD_REQUEST_ID_HEADER, &self.request_id),
            (GROK_BUILD_TRACEPARENT_HEADER, &self.traceparent),
            ("user-agent", GROK_BUILD_USER_AGENT),
            (GROK_BUILD_MODEL_OVERRIDE_HEADER, &self.model_override),
        ]
    }

    /// Returns the complete JSON request body without rendering it to a log representation.
    #[must_use]
    pub fn body(&self) -> &[u8] {
        &self.body
    }

    /// Consumes this request into an exact-target DNS-pinned transport request.
    ///
    /// The Build CLI reference also sets `Connection: Keep-Alive`; this gateway deliberately does
    /// not copy that hop-by-hop header because `gateway-upstream` owns connection pooling and
    /// rejects transport-controlled headers. Pooled HTTP transport supplies persistence safely.
    ///
    /// # Errors
    ///
    /// Returns `EgressRejected/Egress` if `admitted_target` is not this exact fixed endpoint, or
    /// `InternalError/Internal` if a fixed header violates the shared transport invariant.
    pub fn into_transport_request(
        self,
        admitted_target: AdmittedEgressTarget,
    ) -> Result<UpstreamHttpRequest, GatewayError> {
        if admitted_target.request_url() != self.target.as_url() {
            return Err(egress_rejected_error());
        }

        let headers = self
            .headers()
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect::<Vec<_>>();
        UpstreamHttpRequest::try_new(
            admitted_target,
            UpstreamHttpMethod::Post,
            headers,
            self.body,
        )
        .map_err(|_| internal_error())
    }
}

impl fmt::Debug for GrokBuildResponsesOutboundRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("GrokBuildResponsesOutboundRequest")
            .field("target", &"<redacted>")
            .field(
                "header_names",
                &[
                    "accept",
                    "authorization",
                    "content-type",
                    GROK_BUILD_TOKEN_AUTH_HEADER,
                    GROK_BUILD_CLIENT_VERSION_HEADER,
                    GROK_BUILD_CLIENT_IDENTIFIER_HEADER,
                    GROK_BUILD_CLIENT_MODE_HEADER,
                    GROK_BUILD_AUTHENTICATE_RESPONSE_HEADER,
                    GROK_BUILD_AGENT_ID_HEADER,
                    GROK_BUILD_REQUEST_ID_HEADER,
                    GROK_BUILD_TRACEPARENT_HEADER,
                    "user-agent",
                    GROK_BUILD_MODEL_OVERRIDE_HEADER,
                ],
            )
            .field("body_len", &self.body.len())
            .finish_non_exhaustive()
    }
}

/// Stateless constructor for one Grok Build Responses HTTP request.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GrokBuildResponsesRequestBuilder;

impl GrokBuildResponsesRequestBuilder {
    /// Builds one OAuth-authenticated Grok Build Responses request.
    ///
    /// The selected upstream model, not the public model, is serialized. Request JSON uses the
    /// locked lossless Responses subset also specified for the generic adapter, but is held here
    /// to preserve the no-cross-Provider dependency boundary.
    ///
    /// # Errors
    ///
    /// Returns the generic safe request-construction error for an invalid selected model or an
    /// unsupported Canonical representation. Credential refresh/expiry, network I/O, egress
    /// admission, response parsing, retry and continuity remain outside this constructor.
    pub fn build(
        credential: &GrokBuildCredential,
        upstream_model: &str,
        request: &CanonicalRequest,
        mode: ResponseMode,
    ) -> Result<GrokBuildResponsesOutboundRequest, GatewayError> {
        Self::build_with_cache_identity(credential, upstream_model, request, mode, None)
    }

    /// Builds one OAuth-authenticated Build request with an explicitly derived upstream cache ID.
    ///
    /// The raw Canonical `prompt_cache_key` is never eligible for upstream serialization. When
    /// cache affinity is requested, the caller must first derive a tenant/model-scoped opaque
    /// identity through the P6 continuity boundary.
    ///
    /// # Errors
    ///
    /// Returns the generic safe request-construction error for invalid request semantics, an
    /// unavailable Credential, or a cache-key/derived-identity mismatch.
    pub fn build_with_cache_identity(
        credential: &GrokBuildCredential,
        upstream_model: &str,
        request: &CanonicalRequest,
        mode: ResponseMode,
        cache_identity: Option<&GrokBuildCacheIdentity>,
    ) -> Result<GrokBuildResponsesOutboundRequest, GatewayError> {
        Self::build_owned(
            credential,
            upstream_model,
            request,
            mode,
            cache_identity,
            None,
            false,
            false,
            false,
            false,
            false,
        )
    }

    #[allow(
        clippy::too_many_arguments,
        clippy::fn_params_excessive_bools,
        reason = "independent field qualifications cannot grant each other"
    )]
    pub(crate) fn build_owned(
        credential: &GrokBuildCredential,
        upstream_model: &str,
        request: &CanonicalRequest,
        mode: ResponseMode,
        cache_identity: Option<&GrokBuildCacheIdentity>,
        owner: Option<&crate::GrokBuildReasoningOwner>,
        namespaces_qualified: bool,
        web_search_qualified: bool,
        input_message_ids_qualified: bool,
        parallel_tools_qualified: bool,
        input_history_qualified: bool,
    ) -> Result<GrokBuildResponsesOutboundRequest, GatewayError> {
        let invalid =
            || GatewayError::new(GatewayErrorCode::ClientRequestError, ErrorScope::Request);
        if protocol_openai_responses::input_history::requires_qualification(request)
            && !input_history_qualified
        {
            return Err(invalid());
        }
        if request
            .extensions
            .get("openai.responses.parallel_tool_calls")
            .map(|raw| serde_json::from_str::<bool>(raw.get()))
            .transpose()
            .map_err(|_| invalid())?
            == Some(true)
            && !parallel_tools_qualified
        {
            return Err(invalid());
        }
        if protocol_openai_responses::input_message_ids::requires_qualification(request)
            && !input_message_ids_qualified
        {
            return Err(GatewayError::new(
                GatewayErrorCode::ClientRequestError,
                ErrorScope::Request,
            ));
        }
        for message in &request.messages {
            protocol_openai_responses::input_message_ids::validate_message(message)?;
        }
        if protocol_openai_responses::requires_tool_identity_qualification(request)
            && !namespaces_qualified
        {
            return Err(GatewayError::new(
                GatewayErrorCode::ClientRequestError,
                ErrorScope::Request,
            ));
        }
        if protocol_openai_responses::web_search::requires_qualification(request)
            && !web_search_qualified
        {
            return Err(GatewayError::new(
                GatewayErrorCode::ClientRequestError,
                ErrorScope::Request,
            ));
        }
        protocol_openai_responses::web_search::validate_history(request)?;
        if let Some(tools) = protocol_openai_responses::ResponsesToolSet::from_request(request)? {
            tools.validate_history(request)?;
        }
        if credential.access_token().is_empty()
            || !credential
                .access_token()
                .bytes()
                .all(|byte| byte.is_ascii_graphic())
        {
            return Err(credential_unavailable_error());
        }
        let endpoint = GrokBuildResponsesEndpoint::try_new()?;
        if upstream_model.is_empty() {
            return Err(provider_protocol_error());
        }
        let accept = match mode {
            ResponseMode::NonStreaming => "application/json",
            ResponseMode::Streaming => "text/event-stream",
        };
        let accept_encoding = match mode {
            ResponseMode::NonStreaming => "gzip",
            ResponseMode::Streaming => "identity",
        };
        Ok(GrokBuildResponsesOutboundRequest {
            target: endpoint.target,
            authorization: Zeroizing::new(format!("Bearer {}", credential.access_token())),
            accept,
            accept_encoding,
            agent_id: process_agent_id()?.to_owned(),
            request_id: random_uuid_v4()?,
            traceparent: random_traceparent()?,
            model_override: upstream_model.to_owned(),
            body: encode_body(upstream_model, request, mode, cache_identity, owner)?,
        })
    }
}

fn encode_body(
    upstream_model: &str,
    request: &CanonicalRequest,
    mode: ResponseMode,
    cache_identity: Option<&GrokBuildCacheIdentity>,
    owner: Option<&crate::GrokBuildReasoningOwner>,
) -> Result<Vec<u8>, GatewayError> {
    let mut root = Map::new();
    root.insert("model".to_owned(), Value::String(upstream_model.to_owned()));
    root.insert(
        "stream".to_owned(),
        Value::Bool(matches!(mode, ResponseMode::Streaming)),
    );

    let input = encode_input(&request.messages, owner)?;
    if !input.is_empty() {
        let input = plain_user_text_input(&request.messages).map_or_else(
            || Value::Array(input),
            |text| Value::String(text.to_owned()),
        );
        root.insert("input".to_owned(), input);
    }
    if !request.tools.is_empty() {
        root.insert(
            "tools".to_owned(),
            Value::Array(encode_tools(&request.tools)?),
        );
    }
    if let Some(thinking) = &request.thinking {
        root.insert("reasoning".to_owned(), encode_reasoning(thinking)?);
    }
    match (&request.prompt_cache_key, cache_identity) {
        (Some(_), Some(cache_identity)) => {
            root.insert(
                "prompt_cache_key".to_owned(),
                Value::String(cache_identity.as_str().to_owned()),
            );
        }
        (Some(_), None) | (None, Some(_)) => return Err(provider_protocol_error()),
        (None, None) => {}
    }
    if let Some(prompt_cache_retention) = &request.prompt_cache_retention {
        root.insert(
            "prompt_cache_retention".to_owned(),
            Value::String(prompt_cache_retention.clone()),
        );
    }
    insert_root_extensions(&mut root, &request.extensions)?;
    serde_json::to_vec(&Value::Object(root)).map_err(|_| internal_error())
}

fn plain_user_text_input(messages: &[CanonicalMessage]) -> Option<&str> {
    let [message] = messages else {
        return None;
    };
    if message.role.0 != "user" || !message.extensions.is_empty() {
        return None;
    }
    let [MessageContent::Text(text)] = message.content.as_slice() else {
        return None;
    };
    if !text.extensions.is_empty() {
        return None;
    }
    Some(&text.text)
}

fn process_agent_id() -> Result<&'static str, GatewayError> {
    GROK_BUILD_PROCESS_AGENT_ID
        .get_or_init(|| random_uuid_v4().ok())
        .as_deref()
        .ok_or_else(internal_error)
}

fn random_uuid_v4() -> Result<String, GatewayError> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| internal_error())?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;

    let mut value = String::with_capacity(36);
    for (index, byte) in bytes.into_iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            value.push('-');
        }
        append_hex_byte(&mut value, byte);
    }
    Ok(value)
}

fn random_traceparent() -> Result<String, GatewayError> {
    let mut bytes = [0_u8; 24];
    getrandom::fill(&mut bytes).map_err(|_| internal_error())?;

    let mut value = String::with_capacity(55);
    value.push_str("00-");
    for byte in &bytes[..16] {
        append_hex_byte(&mut value, *byte);
    }
    value.push('-');
    for byte in &bytes[16..] {
        append_hex_byte(&mut value, *byte);
    }
    value.push_str("-01");
    Ok(value)
}

fn append_hex_byte(output: &mut String, byte: u8) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    output.push(char::from(HEX[usize::from(byte >> 4)]));
    output.push(char::from(HEX[usize::from(byte & 0x0f)]));
}

fn encode_input(
    messages: &[CanonicalMessage],
    owner: Option<&crate::GrokBuildReasoningOwner>,
) -> Result<Vec<Value>, GatewayError> {
    let mut input = Vec::new();
    for message in messages {
        let role = message.role.0.as_str();
        if !matches!(role, "assistant" | "developer" | "system" | "tool" | "user")
            || message.content.is_empty()
        {
            return Err(provider_protocol_error());
        }
        let contains_tool_item = message.content.iter().any(|content| {
            matches!(
                content,
                MessageContent::Reasoning(_)
                    | MessageContent::ToolCall(_)
                    | MessageContent::ToolResult(_)
            )
        });
        if contains_tool_item && !message.extensions.is_empty() {
            return Err(provider_protocol_error());
        }

        let mut message_parts = Vec::new();
        for content in &message.content {
            match content {
                MessageContent::Text(text) => message_parts.push(encode_text_part(role, text)?),
                MessageContent::Opaque(opaque) => {
                    if let Some(item) =
                        protocol_openai_responses::web_search::history_item(content)?
                    {
                        if role != "assistant"
                            || message.content.len() != 1
                            || !message.extensions.is_empty()
                        {
                            return Err(provider_protocol_error());
                        }
                        flush_message_parts(
                            &mut input,
                            role,
                            &message.extensions,
                            &mut message_parts,
                        )?;
                        input.push(item);
                    } else {
                        message_parts.push(encode_opaque_part(opaque.raw(), &opaque.extensions)?);
                    }
                }
                MessageContent::Reasoning(history) => {
                    flush_message_parts(&mut input, role, &message.extensions, &mut message_parts)?;
                    if role != "assistant" {
                        return Err(provider_protocol_error());
                    }
                    let mut item: Value = serde_json::from_str(history.raw().get())
                        .map_err(|_| provider_protocol_error())?;
                    if item.get("encrypted_content").is_some_and(|v| !v.is_null()) {
                        owner
                            .ok_or_else(provider_protocol_error)?
                            .open_item(&mut item)?;
                        item.as_object_mut()
                            .ok_or_else(provider_protocol_error)?
                            .entry("summary")
                            .or_insert_with(|| serde_json::json!([]));
                    } else if item.get("id").is_some() {
                        item = protocol_openai_responses::encode_reasoning_history(history)?;
                    }
                    input.push(item);
                }
                MessageContent::ToolCall(call) => {
                    flush_message_parts(&mut input, role, &message.extensions, &mut message_parts)?;
                    if role != "assistant" {
                        return Err(provider_protocol_error());
                    }
                    input.push(encode_tool_call(call)?);
                }
                MessageContent::ToolResult(result) => {
                    flush_message_parts(&mut input, role, &message.extensions, &mut message_parts)?;
                    if role != "tool" || result.is_error {
                        return Err(provider_protocol_error());
                    }
                    input.push(encode_tool_result(result)?);
                }
            }
        }
        flush_message_parts(&mut input, role, &message.extensions, &mut message_parts)?;
    }
    Ok(input)
}

fn flush_message_parts(
    input: &mut Vec<Value>,
    role: &str,
    extensions: &RawExtensions,
    message_parts: &mut Vec<Value>,
) -> Result<(), GatewayError> {
    if message_parts.is_empty() {
        return Ok(());
    }
    if role == "tool" {
        return Err(provider_protocol_error());
    }
    let mut message = Map::new();
    message.insert("type".to_owned(), Value::String("message".to_owned()));
    message.insert("role".to_owned(), Value::String(role.to_owned()));
    message.insert(
        "content".to_owned(),
        Value::Array(std::mem::take(message_parts)),
    );
    insert_extensions(&mut message, extensions, MESSAGE_RESERVED_FIELDS)?;
    input.push(Value::Object(message));
    Ok(())
}

fn encode_text_part(role: &str, text: &gateway_core::TextContent) -> Result<Value, GatewayError> {
    let part_type = match role {
        "assistant" => "output_text",
        "developer" | "system" | "user" => "input_text",
        _ => return Err(provider_protocol_error()),
    };
    let mut part = Map::new();
    part.insert("type".to_owned(), Value::String(part_type.to_owned()));
    part.insert("text".to_owned(), Value::String(text.text.clone()));
    insert_extensions(&mut part, &text.extensions, TEXT_RESERVED_FIELDS)?;
    Ok(Value::Object(part))
}

fn encode_opaque_part(raw: &RawJson, extensions: &RawExtensions) -> Result<Value, GatewayError> {
    let mut part = raw_value(raw)?;
    let Value::Object(ref mut part_object) = part else {
        return Err(provider_protocol_error());
    };
    insert_extensions(part_object, extensions, &[])?;
    Ok(part)
}

fn namespace_extensions(item: &Map<String, Value>) -> Result<RawExtensions, GatewayError> {
    let mut extensions = RawExtensions::default();
    if let Some(namespace) = item.get("namespace") {
        extensions
            .try_insert(
                "namespace",
                RawJson::from_json_string(namespace.to_string())
                    .map_err(|_| stream_protocol_error())?,
            )
            .map_err(|_| stream_protocol_error())?;
    }
    Ok(extensions)
}

fn encode_tool_call(call: &gateway_core::ToolCall) -> Result<Value, GatewayError> {
    if call.id.is_empty() || call.name.is_empty() {
        return Err(provider_protocol_error());
    }
    let mut item = Map::new();
    item.insert("type".to_owned(), Value::String("function_call".to_owned()));
    item.insert("call_id".to_owned(), Value::String(call.id.clone()));
    item.insert("name".to_owned(), Value::String(call.name.clone()));
    item.insert(
        "arguments".to_owned(),
        Value::String(call.arguments.get().to_owned()),
    );
    insert_extensions(&mut item, &call.extensions, TOOL_CALL_RESERVED_FIELDS)?;
    Ok(Value::Object(item))
}

fn encode_tool_result(result: &gateway_core::ToolResult) -> Result<Value, GatewayError> {
    if result.call_id.is_empty() {
        return Err(provider_protocol_error());
    }
    let mut item = Map::new();
    item.insert(
        "type".to_owned(),
        Value::String("function_call_output".to_owned()),
    );
    item.insert("call_id".to_owned(), Value::String(result.call_id.clone()));
    item.insert(
        "output".to_owned(),
        encode_tool_result_output(&result.output)?,
    );
    insert_extensions(&mut item, &result.extensions, TOOL_RESULT_RESERVED_FIELDS)?;
    Ok(Value::Object(item))
}

fn encode_tool_result_output(raw: &RawJson) -> Result<Value, GatewayError> {
    let output = raw_value(raw)?;
    match &output {
        Value::String(_) => Ok(output),
        Value::Array(parts) if parts.iter().all(is_supported_tool_result_content) => Ok(output),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::Object(_) | Value::Array(_) => {
            Err(provider_protocol_error())
        }
    }
}

fn is_supported_tool_result_content(part: &Value) -> bool {
    let Some(part) = part.as_object() else {
        return false;
    };
    match part.get("type").and_then(Value::as_str) {
        Some("input_text") => part.get("text").is_some_and(Value::is_string),
        Some("input_image") => {
            has_string_field(part, "image_url") || has_string_field(part, "file_id")
        }
        Some("input_file") => {
            has_string_field(part, "file_data")
                || has_string_field(part, "file_id")
                || has_string_field(part, "file_url")
        }
        _ => false,
    }
}

fn has_string_field(object: &Map<String, Value>, name: &str) -> bool {
    object.get(name).is_some_and(Value::is_string)
}

fn encode_tools(tools: &[ToolDefinition]) -> Result<Vec<Value>, GatewayError> {
    tools.iter().map(encode_tool).collect()
}

fn encode_tool(tool: &ToolDefinition) -> Result<Value, GatewayError> {
    if tool.name.is_empty() {
        return Err(provider_protocol_error());
    }
    let parameters = raw_value(&tool.input_schema)?;
    if !parameters.is_object() {
        return Err(provider_protocol_error());
    }
    let mut encoded = Map::new();
    encoded.insert("type".to_owned(), Value::String("function".to_owned()));
    encoded.insert("name".to_owned(), Value::String(tool.name.clone()));
    if let Some(description) = &tool.description {
        encoded.insert("description".to_owned(), Value::String(description.clone()));
    }
    encoded.insert("parameters".to_owned(), parameters);
    insert_extensions(&mut encoded, &tool.extensions, TOOL_RESERVED_FIELDS)?;
    Ok(Value::Object(encoded))
}

fn encode_reasoning(thinking: &gateway_core::Thinking) -> Result<Value, GatewayError> {
    let mut reasoning = Map::new();
    reasoning.insert(
        "effort".to_owned(),
        Value::String(thinking.effort.as_str().to_owned()),
    );
    insert_extensions(
        &mut reasoning,
        &thinking.extensions,
        REASONING_RESERVED_FIELDS,
    )?;
    Ok(Value::Object(reasoning))
}

fn insert_root_extensions(
    root: &mut Map<String, Value>,
    extensions: &RawExtensions,
) -> Result<(), GatewayError> {
    for (name, raw) in extensions.iter() {
        let Some(name) = name.strip_prefix(OPENAI_RESPONSES_EXTENSION_PREFIX) else {
            return Err(provider_protocol_error());
        };
        if name == "client_metadata" {
            // Only a qualified, durably confirmed local ingress may consume C4. An
            // unconsumed extension must never become Build body or tracking material.
            return Err(provider_protocol_error());
        }
        if name == "tools" && !root.contains_key(name) {
            let tools = protocol_openai_responses::ResponsesToolSet::decode(raw)
                .map_err(|_| provider_protocol_error())?;
            root.insert(name.to_owned(), tools.wire().clone());
        } else if name == "reasoning" && !root.contains_key(name) {
            let value = protocol_openai_responses::decode_summary_only_reasoning(raw)
                .map_err(|_| provider_protocol_error())?;
            root.insert(name.to_owned(), value);
        } else {
            insert_extension(root, name, raw, ROOT_RESERVED_FIELDS)?;
        }
    }
    Ok(())
}

fn insert_extensions(
    object: &mut Map<String, Value>,
    extensions: &RawExtensions,
    reserved: &[&str],
) -> Result<(), GatewayError> {
    for (name, raw) in extensions.iter() {
        insert_extension(object, name, raw, reserved)?;
    }
    Ok(())
}

fn insert_extension(
    object: &mut Map<String, Value>,
    name: &str,
    raw: &RawJson,
    reserved: &[&str],
) -> Result<(), GatewayError> {
    if name.is_empty() || reserved.contains(&name) || object.contains_key(name) {
        return Err(provider_protocol_error());
    }
    object.insert(name.to_owned(), raw_value(raw)?);
    Ok(())
}

fn raw_value(raw: &RawJson) -> Result<Value, GatewayError> {
    serde_json::from_str(raw.get()).map_err(|_| provider_protocol_error())
}

/// A bounded signal extracted from an HTTP error body without retaining its text.
///
/// This is syntax-only evidence. P6-07 decides whether a signal changes Credential, Account,
/// Quota Window, Provider, or retry state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GrokBuildResponsesErrorSignal {
    /// The body contained no recognized error label.
    None,
    /// The body signalled that the free-usage allowance is exhausted.
    FreeUsageExhausted,
    /// The OAuth token endpoint-style error signal was `invalid_grant`.
    InvalidGrant,
    /// The body signalled an invalid or expired access token.
    InvalidToken,
    /// The body had a bounded label, but it is not one of this task's stable signals.
    Unrecognized,
}

/// A redacted parsed Grok Build HTTP failure envelope.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct GrokBuildResponsesHttpError {
    status: u16,
    signal: GrokBuildResponsesErrorSignal,
    body_kind: &'static str,
    diagnostic_fields: [Option<&'static str>; 3],
}

impl GrokBuildResponsesHttpError {
    /// Parses a non-success HTTP response body without retaining raw body text.
    ///
    /// Invalid or non-JSON bodies remain usable as a status-only envelope. A body larger than the
    /// explicit bound is rejected rather than being buffered or inspected.
    ///
    /// # Errors
    ///
    /// Returns `UpstreamProtocolError/Provider` for an invalid status range or an oversized body.
    pub fn parse(status: u16, body: &[u8]) -> Result<Self, GatewayError> {
        if !(100..=599).contains(&status) || (200..=299).contains(&status) {
            return Err(provider_protocol_error());
        }
        if body.len() > MAX_GROK_BUILD_ERROR_BODY_BYTES {
            return Err(provider_protocol_error());
        }

        let (signal, body_kind, diagnostic_fields) =
            match parse_strict_json(body, MAX_GROK_BUILD_ERROR_BODY_BYTES) {
                Ok(Value::Object(object)) => {
                    let error = object
                        .get("error")
                        .and_then(Value::as_object)
                        .unwrap_or(&object);
                    let fields = ["code", "type", "param"].map(|name| {
                        error
                            .get(name)
                            .and_then(Value::as_str)
                            .and_then(safe_error_label)
                    });
                    (error_signal(&object), "object", fields)
                }
                Ok(Value::String(_)) => (GrokBuildResponsesErrorSignal::None, "string", [None; 3]),
                Ok(_) => (GrokBuildResponsesErrorSignal::None, "other_json", [None; 3]),
                Err(()) => (GrokBuildResponsesErrorSignal::None, "non_json", [None; 3]),
            };
        Ok(Self {
            status,
            signal,
            body_kind,
            diagnostic_fields,
        })
    }

    /// Returns the raw HTTP status without assigning a remediation action.
    #[must_use]
    pub const fn status(self) -> u16 {
        self.status
    }

    /// Returns the bounded, redacted body signal.
    #[must_use]
    pub const fn signal(self) -> GrokBuildResponsesErrorSignal {
        self.signal
    }

    /// Returns a closed body-format label, never a response fragment.
    #[must_use]
    pub const fn body_kind(self) -> &'static str {
        self.body_kind
    }

    /// Returns allowlisted code, type and parameter labels in that order.
    /// Unknown labels are omitted, even when short or syntactically valid.
    #[must_use]
    pub const fn diagnostic_fields(self) -> [Option<&'static str>; 3] {
        self.diagnostic_fields
    }
}

fn safe_error_label(value: &str) -> Option<&'static str> {
    match value {
        "invalid_request_error" => Some("invalid_request_error"),
        "invalid_argument" => Some("invalid_argument"),
        "validation_error" => Some("validation_error"),
        "invalid_grant" => Some("invalid_grant"),
        "invalid_token" => Some("invalid_token"),
        "rate_limit_exceeded" => Some("rate_limit_exceeded"),
        "input" => Some("input"),
        "reasoning" => Some("reasoning"),
        "summary" => Some("summary"),
        "tools" => Some("tools"),
        "model" => Some("model"),
        _ => None,
    }
}

impl fmt::Debug for GrokBuildResponsesHttpError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("GrokBuildResponsesHttpError")
            .field("status", &self.status)
            .field("signal", &self.signal)
            .field("body_kind", &self.body_kind)
            .field("diagnostic_fields", &self.diagnostic_fields)
            .field("body", &"<redacted>")
            .finish()
    }
}

/// Decodes a terminal non-streaming Build Responses JSON body into a Canonical response.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GrokBuildResponsesDecoder;

impl GrokBuildResponsesDecoder {
    /// Decodes one bounded completed or explicitly incomplete response without an HTTP client.
    ///
    /// The response must be completed or explicitly incomplete, contain only representable
    /// output items, and pass Canonical lifecycle validation. Error HTTP bodies are parsed through
    /// [`GrokBuildResponsesHttpError`] instead.
    ///
    /// # Errors
    ///
    /// Returns a safe provider/stream protocol error for malformed or unrepresentable input.
    pub fn decode_non_streaming(input: &[u8]) -> Result<CanonicalResponse, GatewayError> {
        Self::decode_owned_events(input, None, None, false, false, false)
            .and_then(CanonicalResponse::try_new)
    }

    fn decode_owned_events(
        input: &[u8],
        owner: Option<crate::GrokBuildReasoningOwner>,
        expected_model: Option<String>,
        namespaces_qualified: bool,
        search_enabled: bool,
        parallel_tools_qualified: bool,
    ) -> Result<Vec<CanonicalEvent>, GatewayError> {
        let value = parse_strict_json(input, MAX_GROK_BUILD_NON_STREAMING_RESPONSE_BYTES)
            .map_err(|()| provider_protocol_error())?;
        let response = value.as_object().ok_or_else(provider_protocol_error)?;
        let output = required_array(response, "output", provider_protocol_error())?;

        let mut state = GrokBuildResponsesDecodeState {
            reasoning_owner: owner,
            expected_model,
            namespaces_qualified,
            search_enabled,
            parallel_tools_qualified,
            raw_usage: received_usage_slice(input, false)?,
            ..Default::default()
        };
        let mut events = Vec::new();
        state.handle_response_created(response, &mut events)?;
        if response.get("status").and_then(Value::as_str) == Some("failed") {
            // Keep a failed snapshot's validated Usage on its actual Attempt. Do not emit
            // partial output as completed items, and never construct a successful response.
            state.handle_response_failed(response, &mut events)?;
            return Ok(events);
        }
        for item in output {
            let item = item.as_object().ok_or_else(stream_protocol_error)?;
            let mut initial = item.clone();
            if item.get("type").and_then(Value::as_str) == Some("web_search_call") {
                protocol_openai_responses::web_search::validate_item(
                    &Value::Object(item.clone()),
                    true,
                )?;
                initial.insert("status".into(), Value::String("in_progress".into()));
            }
            state.handle_output_item_added(&initial, &mut events)?;
            state.handle_output_item_done(item, &mut events)?;
        }
        state.handle_response_terminal(response, &mut events)?;
        Ok(events)
    }

    /// Decodes one bounded non-streaming response after accepting only identity or gzip coding.
    ///
    /// The caller supplies the upstream `Content-Encoding` value without rendering it. A missing
    /// coding is treated as identity. Gzip is decompressed into an independently bounded 1 MiB
    /// buffer before strict JSON parsing; stacked, unknown, malformed, or oversized codings fail
    /// closed as a Provider protocol error.
    ///
    /// # Errors
    ///
    /// Returns a safe provider protocol error for unsupported coding, malformed gzip, an
    /// over-limit compressed/decompressed body, or an unrepresentable Responses object.
    pub fn decode_non_streaming_with_content_encoding(
        content_encoding: Option<&str>,
        input: &[u8],
    ) -> Result<CanonicalResponse, GatewayError> {
        Self::decode_owned_with_encoding(content_encoding, input, None, None, false, false, false)
    }

    pub(crate) fn decode_owned_with_encoding(
        content_encoding: Option<&str>,
        input: &[u8],
        owner: Option<crate::GrokBuildReasoningOwner>,
        expected_model: Option<String>,
        namespaces_qualified: bool,
        search_enabled: bool,
        parallel_tools_qualified: bool,
    ) -> Result<CanonicalResponse, GatewayError> {
        Self::decode_events_with_encoding(
            content_encoding,
            input,
            owner,
            expected_model,
            namespaces_qualified,
            search_enabled,
            parallel_tools_qualified,
        )
        .and_then(CanonicalResponse::try_new)
    }

    /// Unlike the success-only decoder, the execution source may retain a validated failure
    /// sequence so the existing observer can confirm received Usage before failing delivery.
    pub(crate) fn decode_events_with_encoding(
        content_encoding: Option<&str>,
        input: &[u8],
        owner: Option<crate::GrokBuildReasoningOwner>,
        expected_model: Option<String>,
        namespaces_qualified: bool,
        search_enabled: bool,
        parallel_tools_qualified: bool,
    ) -> Result<Vec<CanonicalEvent>, GatewayError> {
        let decoded = decode_non_streaming_content_encoding(content_encoding, input)?;
        Self::decode_owned_events(
            &decoded,
            owner,
            expected_model,
            namespaces_qualified,
            search_enabled,
            parallel_tools_qualified,
        )
    }
}

fn decode_non_streaming_content_encoding(
    content_encoding: Option<&str>,
    input: &[u8],
) -> Result<Vec<u8>, GatewayError> {
    if input.len() > MAX_GROK_BUILD_NON_STREAMING_RESPONSE_BYTES {
        return Err(provider_protocol_error());
    }
    match content_encoding.map(str::trim) {
        None => Ok(input.to_vec()),
        Some(value) if value.eq_ignore_ascii_case("identity") => Ok(input.to_vec()),
        Some(value) if value.eq_ignore_ascii_case("gzip") => {
            let decoder = MultiGzDecoder::new(input);
            let limit = u64::try_from(MAX_GROK_BUILD_NON_STREAMING_RESPONSE_BYTES)
                .map_err(|_| internal_error())?
                .checked_add(1)
                .ok_or_else(internal_error)?;
            let mut output = Vec::new();
            decoder
                .take(limit)
                .read_to_end(&mut output)
                .map_err(|_| provider_protocol_error())?;
            if output.len() > MAX_GROK_BUILD_NON_STREAMING_RESPONSE_BYTES {
                return Err(provider_protocol_error());
            }
            Ok(output)
        }
        Some(_) => Err(provider_protocol_error()),
    }
}

/// Incremental parser for a Grok Build Responses SSE byte stream.
///
/// Arbitrary byte chunking is accepted. Each SSE record is bounded independently, decoded only
/// after its blank-line terminator, and checked against Canonical event lifecycle invariants.
#[derive(Clone, Default)]
pub struct GrokBuildResponsesStreamDecoder {
    pending: Vec<u8>,
    state: GrokBuildResponsesDecodeState,
}

impl GrokBuildResponsesStreamDecoder {
    pub(crate) fn with_namespace_qualification(mut self, qualified: bool) -> Self {
        self.state.namespaces_qualified = qualified;
        self
    }

    pub(crate) fn with_search_declaration(mut self, enabled: bool) -> Self {
        self.state.search_enabled = enabled;
        self
    }
    pub(crate) fn with_parallel_qualification(mut self, qualified: bool) -> Self {
        self.state.parallel_tools_qualified = qualified;
        self
    }

    pub(crate) fn with_expected_model(mut self, model: String) -> Self {
        self.state.expected_model = Some(model);
        self
    }
    /// Creates an empty SSE decoder.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn with_reasoning_owner(
        mut self,
        owner: Option<crate::GrokBuildReasoningOwner>,
    ) -> Self {
        self.state.reasoning_owner = owner;
        self
    }

    /// Accepts one arbitrary raw SSE byte chunk and returns newly decoded Canonical events.
    ///
    /// State is committed only after the complete chunk is valid, so a malformed chunk cannot
    /// advance the stream after partially decoded semantic events. A validated failure commits
    /// immediately and stops decoding: a coalesced tail cannot erase already received Usage.
    ///
    /// # Errors
    ///
    /// Returns `UpstreamProtocolError/Stream` for invalid framing, duplicate JSON fields,
    /// unsupported event/item semantics, or an oversized record.
    pub fn push_bytes(&mut self, chunk: &[u8]) -> Result<Vec<CanonicalEvent>, GatewayError> {
        let mut pending = self.pending.clone();
        let mut state = self.state.clone();
        let mut events = Vec::new();

        for byte in chunk {
            pending.push(*byte);
            if let Some(delimiter_length) = sse_delimiter_length(&pending) {
                let record_length = pending
                    .len()
                    .checked_sub(delimiter_length)
                    .ok_or_else(stream_protocol_error)?;
                if record_length > MAX_GROK_BUILD_SSE_FRAME_BYTES {
                    return Err(stream_protocol_error());
                }
                let mut record = std::mem::take(&mut pending);
                record.truncate(record_length);
                state.handle_sse_record(&record, &mut events)?;
                if matches!(events.last(), Some(CanonicalEvent::StreamError(_))) {
                    break;
                }
            } else if pending.len() > MAX_GROK_BUILD_SSE_FRAME_BYTES + 4 {
                return Err(stream_protocol_error());
            }
        }

        self.pending = pending;
        self.state = state;
        Ok(events)
    }

    /// Verifies that the byte source ended on an SSE-record boundary after a terminal event.
    ///
    /// # Errors
    ///
    /// Returns `StreamTruncated/Stream` for a partial SSE record or a response that never reached
    /// `response.completed`/`response.incomplete`/`response.failed`.
    pub fn finish(&self) -> Result<(), GatewayError> {
        if !self.pending.is_empty() {
            return Err(stream_truncated_error());
        }
        self.state.canonical.finish()
    }
}

impl fmt::Debug for GrokBuildResponsesStreamDecoder {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("GrokBuildResponsesStreamDecoder")
            .field("pending_byte_count", &self.pending.len())
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent namespace, search and parallel permissions coexist with message lifecycle state"
)]
struct GrokBuildResponsesDecodeState {
    parallel_tools_qualified: bool,
    search_enabled: bool,
    search_actions: BTreeMap<String, Value>,
    search_phases: BTreeMap<String, (u8, u64)>,
    namespaces_qualified: bool,
    pending_tool_completion: Vec<CanonicalEvent>,
    expected_model: Option<String>,
    native_model: Option<String>,
    reasoning_owner: Option<crate::GrokBuildReasoningOwner>,
    raw_usage: Option<(RawJson, gateway_core::NativeUsageSource)>,
    canonical: CanonicalEventState,
    response_id: Option<String>,
    message_open: bool,
    item_kinds: BTreeMap<String, OutputItemKind>,
    done_item_ids: BTreeSet<String>,
    function_call_ids: BTreeMap<String, String>,
    function_call_names: BTreeMap<String, String>,
    function_call_namespaces: BTreeMap<String, Option<Value>>,
    function_arguments: BTreeMap<String, String>,
    emitted_function_arguments: BTreeSet<String>,
    completed_function_calls: BTreeSet<String>,
    parts_by_item: BTreeMap<(String, String, usize), String>,
    finished_parts: BTreeSet<(String, String, usize)>,
    part_snapshots: BTreeMap<(String, String, usize), Value>,
    annotations: native::AnnotationState,
    completed_items: BTreeMap<String, Value>,
    item_order: Vec<String>,
    item_phases: BTreeMap<String, Value>,
    active_content_parts: BTreeSet<(String, String, usize)>,
}

impl fmt::Debug for GrokBuildResponsesDecodeState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("GrokBuildResponsesDecodeState")
            .field("search_enabled", &self.search_enabled)
            .field("parallel_tools_qualified", &self.parallel_tools_qualified)
            .field("search_action_count", &self.search_actions.len())
            .field("search_phase_count", &self.search_phases.len())
            .field("local_controlled_namespaces", &self.namespaces_qualified)
            .field(
                "pending_tool_completion_count",
                &self.pending_tool_completion.len(),
            )
            .field(
                "function_namespace_count",
                &self.function_call_namespaces.len(),
            )
            .field("expected_model", &self.expected_model.is_some())
            .field("native_model", &self.native_model.is_some())
            .field("native_usage_present", &self.raw_usage.is_some())
            .field("reasoning_owner", &self.reasoning_owner.is_some())
            .field("canonical", &self.canonical)
            .field("response_started", &self.response_id.is_some())
            .field("message_open", &self.message_open)
            .field("output_item_count", &self.item_kinds.len())
            .field("completed_item_count", &self.done_item_ids.len())
            .field("function_call_count", &self.function_call_ids.len())
            .field("function_call_name_count", &self.function_call_names.len())
            .field("function_arguments_count", &self.function_arguments.len())
            .field(
                "emitted_function_arguments_count",
                &self.emitted_function_arguments.len(),
            )
            .field(
                "completed_function_call_count",
                &self.completed_function_calls.len(),
            )
            .field("part_count", &self.parts_by_item.len())
            .field("finished_part_count", &self.finished_parts.len())
            .field("part_snapshot_count", &self.part_snapshots.len())
            .field("annotation_part_count", &self.annotations.part_count())
            .field("phase_count", &self.item_phases.len())
            .field("completed_snapshot_count", &self.completed_items.len())
            .field("ordered_item_count", &self.item_order.len())
            .field(
                "active_content_part_count",
                &self.active_content_parts.len(),
            )
            .finish()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum OutputItemKind {
    Message,
    Reasoning,
    FunctionCall,
    WebSearch,
}

impl GrokBuildResponsesDecodeState {
    fn item_metadata(
        &self,
        item: &Map<String, Value>,
        completed: bool,
    ) -> Result<gateway_core::OutputItemMetadata, GatewayError> {
        if item.get("type").and_then(Value::as_str) == Some("web_search_call") {
            if !self.search_enabled {
                return Err(stream_protocol_error());
            }
            let value = Value::Object(item.clone());
            return protocol_openai_responses::native_item_metadata(&value, completed);
        }
        if item.contains_key("namespace") && !self.namespaces_qualified {
            return Err(stream_protocol_error());
        }
        if item.get("status").is_some_and(|value| {
            !matches!(
                value.as_str(),
                Some("in_progress" | "completed" | "incomplete")
            )
        }) {
            return Err(stream_protocol_error());
        }
        let mut value = Value::Object(item.clone());
        if value.get("encrypted_content").is_some_and(|v| !v.is_null()) {
            self.reasoning_owner
                .as_ref()
                .ok_or_else(stream_protocol_error)?
                .seal_item(&mut value)
                .map_err(|_| stream_protocol_error())?;
        }
        protocol_openai_responses::native_item_metadata(&value, completed)
    }

    fn handle_sse_record(
        &mut self,
        record: &[u8],
        events: &mut Vec<CanonicalEvent>,
    ) -> Result<(), GatewayError> {
        if record.is_empty() {
            return Ok(());
        }
        let record = std::str::from_utf8(record).map_err(|_| stream_protocol_error())?;
        let mut event_name = None;
        let mut data_lines = Vec::new();

        for raw_line in record.split('\n') {
            let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
            if line.starts_with(':') {
                continue;
            }
            let (field, value) = match line.split_once(':') {
                Some((field, value)) => (field, value.strip_prefix(' ').unwrap_or(value)),
                None => (line, ""),
            };
            match field {
                "event" => {
                    if event_name.replace(value.to_owned()).is_some() || value.is_empty() {
                        return Err(stream_protocol_error());
                    }
                }
                "data" => data_lines.push(value),
                _ => return Err(stream_protocol_error()),
            }
        }

        if event_name.is_none() && data_lines.is_empty() {
            return Ok(());
        }
        let event_name = event_name.ok_or_else(stream_protocol_error)?;
        if data_lines.is_empty() {
            return Err(stream_protocol_error());
        }
        let data = data_lines.join("\n");
        if data == "[DONE]" {
            return if self.canonical.is_terminal() {
                Ok(())
            } else {
                Err(stream_protocol_error())
            };
        }
        let value = parse_strict_json(data.as_bytes(), MAX_GROK_BUILD_SSE_FRAME_BYTES)
            .map_err(|()| stream_protocol_error())?;
        let object = value.as_object().ok_or_else(stream_protocol_error)?;
        if required_string(object, "type", stream_protocol_error())? != event_name {
            return Err(stream_protocol_error());
        }
        native::validate_event(object, &self.item_order, self.canonical.is_terminal())?;

        if matches!(
            event_name.as_str(),
            "response.completed" | "response.incomplete" | "response.failed"
        ) {
            self.raw_usage = received_usage_slice(data.as_bytes(), true)?;
        }

        self.handle_sse_event(&event_name, object, events)
    }

    fn handle_sse_event(
        &mut self,
        event_name: &str,
        object: &Map<String, Value>,
        events: &mut Vec<CanonicalEvent>,
    ) -> Result<(), GatewayError> {
        let result = (|| match event_name {
            "keepalive" => Ok(()),
            "response.created" => {
                let response = required_object(object, "response", stream_protocol_error())?;
                self.handle_response_created(response, events)?;
                validate_snapshot_status(response, "in_progress")
            }
            "response.in_progress" => self.handle_response_in_progress(required_object(
                object,
                "response",
                stream_protocol_error(),
            )?),
            "response.output_item.added" => self.handle_output_item_added(
                required_object(object, "item", stream_protocol_error())?,
                events,
            ),
            "response.output_item.done" => self.handle_output_item_done(
                required_object(object, "item", stream_protocol_error())?,
                events,
            ),
            "response.web_search_call.in_progress"
            | "response.web_search_call.searching"
            | "response.web_search_call.completed" => self.handle_search_phase(object, events),
            "response.content_part.added" => self.handle_text_content_part_added(object, events),
            "response.content_part.done" => self.handle_text_content_part_done(object, events),
            "response.output_text.delta" => self.handle_text_delta(object, events),
            "response.output_text.done" => self.handle_text_done(object, events),
            "response.output_text.annotation.added" => self.handle_annotation(object, events),
            "response.reasoning.delta"
            | "response.reasoning_text.delta"
            | "response.reasoning_summary_text.delta" => {
                self.handle_reasoning_delta(object, events)
            }
            "response.reasoning_summary_text.done"
            | "response.reasoning_text.done"
            | "response.reasoning.done" => self.handle_reasoning_terminal_text(object, events),
            "response.reasoning_summary_part.added" | "response.reasoning_summary_part.done" => {
                self.handle_reasoning_summary_part(object, events)
            }
            "response.function_call_arguments.delta" => {
                self.handle_function_arguments_delta(object, events)
            }
            "response.function_call_arguments.done" => {
                self.handle_function_arguments_done(object, events)
            }
            "response.completed" | "response.incomplete" => {
                let response = required_object(object, "response", stream_protocol_error())?;
                if response.get("status").and_then(Value::as_str)
                    != event_name.strip_prefix("response.")
                {
                    return Err(stream_protocol_error());
                }
                self.handle_response_terminal(response, events)
            }
            "response.failed" => self.handle_response_failed(
                required_object(object, "response", stream_protocol_error())?,
                events,
            ),
            _ => Err(stream_protocol_error()),
        })();
        if result.is_err() {
            // Closed labels only: never render upstream text, item IDs, or unknown field names.
            let event = match event_name {
                "response.output_item.added" => "output_item_added",
                "response.output_item.done" => "output_item_done",
                "response.completed" => "completed",
                "response.incomplete" => "incomplete",
                "response.function_call_arguments.done" => "function_arguments_done",
                "response.function_call_arguments.delta" => "function_arguments_delta",
                _ => "other",
            };
            let item = object.get("item");
            let item_status = match item.and_then(|v| v.get("status")).and_then(Value::as_str) {
                Some("completed") => "completed",
                Some("incomplete") => "incomplete",
                Some("in_progress") => "in_progress",
                _ => "absent_or_other",
            };
            tracing::warn!(event, item_status, "Grok Build SSE semantic rejection");
        }
        result
    }

    fn handle_search_phase(
        &mut self,
        object: &Map<String, Value>,
        events: &mut Vec<CanonicalEvent>,
    ) -> Result<(), GatewayError> {
        let value = Value::Object(object.clone());
        let rank = protocol_openai_responses::web_search::validate_phase(&value)?;
        let id = required_identifier(object, "item_id", stream_protocol_error())?;
        let sequence = object["sequence_number"]
            .as_u64()
            .ok_or_else(stream_protocol_error)?;
        let previous = self.search_phases.get(id).copied();
        if self.item_kinds.get(id) != Some(&OutputItemKind::WebSearch)
            || self.done_item_ids.contains(id)
            || !protocol_openai_responses::web_search::valid_phase_transition(
                previous.map(|v| v.0),
                rank,
            )
            || previous.is_some_and(|v| sequence <= v.1)
        {
            return Err(stream_protocol_error());
        }
        self.search_phases.insert(id.to_owned(), (rank, sequence));
        self.emit(
            events,
            CanonicalEvent::TextDelta(TextDelta {
                text: String::new(),
                extensions: protocol_openai_responses::web_search::phase_extensions(&value)?,
            }),
        )
    }

    fn handle_response_created(
        &mut self,
        response: &Map<String, Value>,
        events: &mut Vec<CanonicalEvent>,
    ) -> Result<(), GatewayError> {
        if self.response_id.is_some() {
            return Err(stream_protocol_error());
        }
        let response_id = required_identifier(response, "id", stream_protocol_error())?;
        let canonical_id =
            ResponseId::try_new(response_id.to_owned()).map_err(|_| stream_protocol_error())?;
        self.validate_model(response)?;
        validate_response_root(response)?;
        self.native_model = response
            .get("model")
            .and_then(Value::as_str)
            .map(str::to_owned);
        self.emit(
            events,
            CanonicalEvent::ResponseStart(ResponseStart {
                response_id: canonical_id,
                extensions: RawExtensions::default(),
            }),
        )?;
        self.response_id = Some(response_id.to_owned());
        Ok(())
    }

    fn handle_response_in_progress(
        &self,
        response: &Map<String, Value>,
    ) -> Result<(), GatewayError> {
        self.require_matching_response(response)?;
        validate_snapshot_status(response, "in_progress")
    }

    fn handle_output_item_added(
        &mut self,
        item: &Map<String, Value>,
        events: &mut Vec<CanonicalEvent>,
    ) -> Result<(), GatewayError> {
        self.require_response_started()?;
        let item_id = required_identifier(item, "id", stream_protocol_error())?;
        if self.item_kinds.contains_key(item_id) || self.item_kinds.len() >= 256 {
            return Err(stream_protocol_error());
        }

        let kind = match required_string(item, "type", stream_protocol_error())? {
            "message" => OutputItemKind::Message,
            "reasoning" => OutputItemKind::Reasoning,
            "function_call" => OutputItemKind::FunctionCall,
            "web_search_call" if self.search_enabled => OutputItemKind::WebSearch,
            _ => return Err(stream_protocol_error()),
        };
        self.ensure_message(events)?;
        self.emit(
            events,
            CanonicalEvent::OutputItemStart(self.item_metadata(item, false)?),
        )?;

        if kind == OutputItemKind::FunctionCall {
            let call_id = required_identifier(item, "call_id", stream_protocol_error())?;
            let name = required_identifier(item, "name", stream_protocol_error())?;
            if self
                .function_call_ids
                .values()
                .any(|existing| existing == call_id)
            {
                return Err(stream_protocol_error());
            }
            self.emit(
                events,
                CanonicalEvent::ToolCallStart(ToolCallStart {
                    call_id: call_id.to_owned(),
                    name: name.to_owned(),
                    extensions: namespace_extensions(item)?,
                }),
            )?;
            self.function_call_ids
                .insert(item_id.to_owned(), call_id.to_owned());
            self.function_call_names
                .insert(item_id.to_owned(), name.to_owned());
            self.function_call_namespaces
                .insert(item_id.to_owned(), item.get("namespace").cloned());
        }
        if let Some(phase) = item.get("phase") {
            self.item_phases.insert(item_id.to_owned(), phase.clone());
        }
        self.item_order.push(item_id.to_owned());
        self.item_kinds.insert(item_id.to_owned(), kind);
        if kind == OutputItemKind::WebSearch
            && let Some(action) = item.get("action")
        {
            self.search_actions
                .insert(item_id.to_owned(), action.clone());
        }
        for field in ["content", "summary"] {
            for (index, part) in item
                .get(field)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .enumerate()
            {
                let part = part.as_object().ok_or_else(stream_protocol_error)?;
                self.append_part(
                    item_id,
                    field,
                    index,
                    required_string(part, "text", stream_protocol_error())?,
                    events,
                )?;
                for event in native::record_part_annotations(
                    item_id,
                    index,
                    part,
                    false,
                    &mut self.annotations,
                )? {
                    self.emit(events, event)?;
                }
            }
        }
        if kind == OutputItemKind::FunctionCall
            && item
                .get("arguments")
                .and_then(Value::as_str)
                .is_some_and(|arguments| !arguments.is_empty())
        {
            self.handle_function_arguments_delta(
                serde_json::json!({"item_id":item_id,"delta":item["arguments"]})
                    .as_object()
                    .ok_or_else(stream_protocol_error)?,
                events,
            )?;
        }
        Ok(())
    }

    fn handle_output_item_done(
        &mut self,
        item: &Map<String, Value>,
        events: &mut Vec<CanonicalEvent>,
    ) -> Result<(), GatewayError> {
        let mut stage = "identity";
        let result = self.complete_output_item(item, events, &mut stage);
        if result.is_err() {
            let item_type = match item.get("type").and_then(Value::as_str) {
                Some("reasoning") => "reasoning",
                Some("message") => "message",
                Some("function_call") => "function_call",
                _ => "other",
            };
            // Fixed stage/type labels and a presence bit, never ciphertext, IDs, or text.
            let encrypted_content_present =
                item.get("encrypted_content").is_some_and(|v| !v.is_null());
            let metadata_rejection = if stage == "metadata" {
                protocol_openai_responses::native_item_metadata_rejection(
                    &Value::Object(item.clone()),
                    true,
                )
                .unwrap_or("ownership_or_extension")
            } else {
                "not_metadata"
            };
            tracing::warn!(
                stage,
                metadata_rejection,
                item_type,
                encrypted_content_present,
                "Grok Build item completion rejected"
            );
        }
        result
    }

    #[allow(clippy::too_many_lines)] // One closed item completion barrier checks identity, parts and done.
    fn complete_output_item(
        &mut self,
        item: &Map<String, Value>,
        events: &mut Vec<CanonicalEvent>,
        stage: &mut &'static str,
    ) -> Result<(), GatewayError> {
        *stage = "identity";
        let item_id = required_identifier(item, "id", stream_protocol_error())?;
        let Some(kind) = self.item_kinds.get(item_id).copied() else {
            return Err(stream_protocol_error());
        };
        *stage = "already_done";
        if self.done_item_ids.contains(item_id) {
            return Err(stream_protocol_error());
        }
        *stage = "open_content_part";
        if self
            .active_content_parts
            .iter()
            .any(|(id, _, _)| id == item_id)
            || self
                .item_phases
                .get(item_id)
                .is_some_and(|phase| item.get("phase") != Some(phase))
        {
            return Err(stream_protocol_error());
        }
        let expected_kind = match kind {
            OutputItemKind::Message => "message",
            OutputItemKind::Reasoning => "reasoning",
            OutputItemKind::FunctionCall => "function_call",
            OutputItemKind::WebSearch => "web_search_call",
        };
        *stage = "item_type";
        if required_string(item, "type", stream_protocol_error())? != expected_kind {
            return Err(stream_protocol_error());
        }
        *stage = "item_status";
        let status = required_string(item, "status", stream_protocol_error())?;
        if status != "completed"
            && !(status == "incomplete"
                && matches!(kind, OutputItemKind::Message | OutputItemKind::Reasoning))
        {
            return Err(stream_protocol_error());
        }

        match kind {
            OutputItemKind::WebSearch => {
                protocol_openai_responses::web_search::validate_item(
                    &Value::Object(item.clone()),
                    true,
                )?;
                if self
                    .search_actions
                    .get(item_id)
                    .is_some_and(|action| item.get("action") != Some(action))
                    || self
                        .search_phases
                        .get(item_id)
                        .is_some_and(|phase| phase.0 != 3)
                {
                    return Err(stream_protocol_error());
                }
            }
            OutputItemKind::Message | OutputItemKind::Reasoning => {
                for field in ["content", "summary"] {
                    if let Some(parts) = item.get(field) {
                        *stage = "parts_shape";
                        for (index, part) in parts
                            .as_array()
                            .ok_or_else(stream_protocol_error)?
                            .iter()
                            .enumerate()
                        {
                            let part = part.as_object().ok_or_else(stream_protocol_error)?;
                            *stage = "part_text";
                            let text = required_string(part, "text", stream_protocol_error())?;
                            *stage = "part_end";
                            self.finish_part(item_id, field, index, text, events)?;
                        }
                    }
                }
            }
            OutputItemKind::FunctionCall => {
                *stage = "call_identity";
                let call_id = required_identifier(item, "call_id", stream_protocol_error())?;
                if self.function_call_ids.get(item_id).map(String::as_str) != Some(call_id) {
                    return Err(stream_protocol_error());
                }
                *stage = "call_name";
                let name = required_identifier(item, "name", stream_protocol_error())?;
                if self.function_call_names.get(item_id).map(String::as_str) != Some(name) {
                    return Err(stream_protocol_error());
                }
                if self.function_call_namespaces.get(item_id)
                    != Some(&item.get("namespace").cloned())
                {
                    return Err(stream_protocol_error());
                }
                *stage = "arguments";
                let arguments = required_string(item, "arguments", stream_protocol_error())?;
                self.finish_function_call(call_id, arguments, events)?;
            }
        }
        let mut completed = item.clone();
        *stage = "parts_snapshot";
        self.reconcile_completed_parts(item_id, kind, &mut completed)?;
        native::confirm_part_snapshots(&completed, &self.part_snapshots)?;
        native::confirm_annotations(&completed, &self.annotations)?;
        *stage = "normalized_arguments";
        if kind == OutputItemKind::FunctionCall {
            let call_id = required_identifier(item, "call_id", stream_protocol_error())?;
            completed.insert(
                "arguments".into(),
                Value::String(
                    self.function_arguments
                        .get(call_id)
                        .ok_or_else(stream_protocol_error)?
                        .clone(),
                ),
            );
        }
        self.record_completed_item(item_id, completed, events, stage)
    }

    fn record_completed_item(
        &mut self,
        item_id: &str,
        completed: Map<String, Value>,
        events: &mut Vec<CanonicalEvent>,
        stage: &mut &'static str,
    ) -> Result<(), GatewayError> {
        *stage = "metadata";
        let metadata = self.item_metadata(&completed, true)?;
        for (index, part) in completed
            .get("content")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            for event in native::record_part_annotations(
                item_id,
                index,
                part.as_object().ok_or_else(stream_protocol_error)?,
                true,
                &mut self.annotations,
            )? {
                self.emit(events, event)?;
            }
        }
        native::retain_item_annotations(&completed, &mut self.annotations)?;
        *stage = "canonical_item_end";
        let end = CanonicalEvent::OutputItemEnd(metadata);
        if completed.get("type").and_then(Value::as_str) == Some("web_search_call")
            || (self.namespaces_qualified || self.search_enabled || self.parallel_tools_qualified)
                && completed.get("type").and_then(Value::as_str) == Some("function_call")
        {
            self.pending_tool_completion.push(end);
        } else {
            self.emit(events, end)?;
        }
        self.completed_items
            .insert(item_id.to_owned(), Value::Object(completed));
        self.done_item_ids.insert(item_id.to_owned());
        Ok(())
    }

    fn reconcile_completed_parts(
        &self,
        item_id: &str,
        kind: OutputItemKind,
        completed: &mut Map<String, Value>,
    ) -> Result<(), GatewayError> {
        // Some native streams omit parts in the final snapshot; retain observed parts rather
        // than discarding them. Explicit arrays must agree with every emitted part.
        for field in ["content", "summary"] {
            let observed = self
                .parts_by_item
                .iter()
                .filter(|((id, f, _), _)| id == item_id && f == field)
                .collect::<Vec<_>>();
            if !observed.is_empty() && !completed.contains_key(field) {
                let kind = if field == "summary" {
                    "summary_text"
                } else if kind == OutputItemKind::Reasoning {
                    "reasoning_text"
                } else {
                    "output_text"
                };
                completed.insert(
                    field.into(),
                    Value::Array(
                        observed
                            .iter()
                            .map(|(_, text)| serde_json::json!({"type":kind,"text":text}))
                            .collect(),
                    ),
                );
            }
            for ((_, _, index), text) in observed {
                if completed
                    .get(field)
                    .and_then(Value::as_array)
                    .and_then(|parts| parts.get(*index))
                    .and_then(|part| part.get("text"))
                    .and_then(Value::as_str)
                    != Some(text.as_str())
                {
                    return Err(stream_protocol_error());
                }
            }
        }
        Ok(())
    }

    fn handle_text_delta(
        &mut self,
        event: &Map<String, Value>,
        events: &mut Vec<CanonicalEvent>,
    ) -> Result<(), GatewayError> {
        let item_id = required_identifier(event, "item_id", stream_protocol_error())?;
        if self.item_kinds.get(item_id) != Some(&OutputItemKind::Message) {
            return Err(stream_protocol_error());
        }
        let delta = required_string(event, "delta", stream_protocol_error())?;
        self.append_part(
            item_id,
            "content",
            part_index(event, "content_index")?,
            delta,
            events,
        )
    }

    fn handle_annotation(
        &mut self,
        event: &Map<String, Value>,
        events: &mut Vec<CanonicalEvent>,
    ) -> Result<(), GatewayError> {
        let id = required_identifier(event, "item_id", stream_protocol_error())?;
        if self.item_kinds.get(id) != Some(&OutputItemKind::Message)
            || self.done_item_ids.contains(id)
            || self.part_snapshots.contains_key(&(
                id.to_owned(),
                "content".into(),
                part_index(event, "content_index")?,
            ))
        {
            return Err(stream_protocol_error());
        }
        let annotation = native::record_annotation(event, &mut self.annotations)?;
        self.emit(events, annotation)
    }

    fn handle_text_content_part_added(
        &mut self,
        event: &Map<String, Value>,
        events: &mut Vec<CanonicalEvent>,
    ) -> Result<(), GatewayError> {
        let item_id = required_identifier(event, "item_id", stream_protocol_error())?;
        let expected_kind = match self.item_kinds.get(item_id) {
            Some(OutputItemKind::Message) => "output_text",
            Some(OutputItemKind::Reasoning) => "reasoning_text",
            _ => return Err(stream_protocol_error()),
        };
        if self.done_item_ids.contains(item_id) {
            return Err(stream_protocol_error());
        }
        let index = part_index(event, "content_index")?;
        if self
            .finished_parts
            .contains(&(item_id.to_owned(), "content".into(), index))
        {
            return Err(stream_protocol_error());
        }
        let part = required_object(event, "part", stream_protocol_error())?;
        native::validate_part(part)?;
        if required_string(part, "type", stream_protocol_error())? != expected_kind
            || !required_string(part, "text", stream_protocol_error())?.is_empty()
            || !self
                .active_content_parts
                .insert((item_id.to_owned(), "content".into(), index))
        {
            return Err(stream_protocol_error());
        }
        for event in
            native::record_part_annotations(item_id, index, part, false, &mut self.annotations)?
        {
            self.emit(events, event)?;
        }
        Ok(())
    }

    fn handle_text_content_part_done(
        &mut self,
        event: &Map<String, Value>,
        events: &mut Vec<CanonicalEvent>,
    ) -> Result<(), GatewayError> {
        let item_id = required_identifier(event, "item_id", stream_protocol_error())?;
        let expected_kind = match self.item_kinds.get(item_id) {
            Some(OutputItemKind::Message) => "output_text",
            Some(OutputItemKind::Reasoning) => "reasoning_text",
            _ => return Err(stream_protocol_error()),
        };
        let index = part_index(event, "content_index")?;
        if !self
            .active_content_parts
            .remove(&(item_id.to_owned(), "content".into(), index))
        {
            return Err(stream_protocol_error());
        }
        let part = required_object(event, "part", stream_protocol_error())?;
        native::validate_part(part)?;
        if required_string(part, "type", stream_protocol_error())? != expected_kind {
            return Err(stream_protocol_error());
        }
        let text = required_string(part, "text", stream_protocol_error())?.to_owned();
        self.finish_part(item_id, "content", index, &text, events)?;
        for event in
            native::record_part_annotations(item_id, index, part, true, &mut self.annotations)?
        {
            self.emit(events, event)?;
        }
        native::retain_part_annotations(part, &mut self.annotations)?;
        self.part_snapshots.insert(
            (item_id.to_owned(), "content".to_owned(), index),
            Value::Object(part.clone()),
        );
        Ok(())
    }

    fn handle_text_done(
        &mut self,
        event: &Map<String, Value>,
        events: &mut Vec<CanonicalEvent>,
    ) -> Result<(), GatewayError> {
        let item_id = required_identifier(event, "item_id", stream_protocol_error())?;
        if self.item_kinds.get(item_id) != Some(&OutputItemKind::Message) {
            return Err(stream_protocol_error());
        }
        let text = required_string(event, "text", stream_protocol_error())?.to_owned();
        self.finish_part(
            item_id,
            "content",
            part_index(event, "content_index")?,
            &text,
            events,
        )
    }

    fn handle_reasoning_delta(
        &mut self,
        event: &Map<String, Value>,
        events: &mut Vec<CanonicalEvent>,
    ) -> Result<(), GatewayError> {
        let id = required_identifier(event, "item_id", stream_protocol_error())?;
        if self.item_kinds.get(id) != Some(&OutputItemKind::Reasoning)
            || self.done_item_ids.contains(id)
        {
            return Err(stream_protocol_error());
        }
        let field = if event["type"]
            .as_str()
            .is_some_and(|v| v.contains("summary"))
        {
            "summary"
        } else {
            "content"
        };
        let index = part_index(
            event,
            if field == "summary" {
                "summary_index"
            } else {
                "content_index"
            },
        )?;
        self.append_part(
            id,
            field,
            index,
            required_string(event, "delta", stream_protocol_error())?,
            events,
        )
    }

    fn handle_reasoning_summary_part(
        &mut self,
        event: &Map<String, Value>,
        events: &mut Vec<CanonicalEvent>,
    ) -> Result<(), GatewayError> {
        let id = required_identifier(event, "item_id", stream_protocol_error())?;
        if self.item_kinds.get(id) != Some(&OutputItemKind::Reasoning)
            || self.done_item_ids.contains(id)
        {
            return Err(stream_protocol_error());
        }
        let part = required_object(event, "part", stream_protocol_error())?;
        let index = part_index(event, "summary_index")?;
        if event["type"] == "response.reasoning_summary_part.added"
            && self
                .finished_parts
                .contains(&(id.to_owned(), "summary".into(), index))
        {
            return Err(stream_protocol_error());
        }
        if part.is_empty() {
            return Ok(());
        }
        native::validate_part(part)?;
        if required_string(part, "type", stream_protocol_error())? != "summary_text" {
            return Err(stream_protocol_error());
        }
        let text = required_string(part, "text", stream_protocol_error())?;
        if event["type"] == "response.reasoning_summary_part.done" {
            if !self
                .active_content_parts
                .remove(&(id.to_owned(), "summary".into(), index))
            {
                return Err(stream_protocol_error());
            }
            self.finish_part(id, "summary", index, text, events)?;
            self.part_snapshots.insert(
                (id.to_owned(), "summary".to_owned(), index),
                Value::Object(part.clone()),
            );
        } else if !text.is_empty()
            || !self
                .active_content_parts
                .insert((id.to_owned(), "summary".into(), index))
        {
            return Err(stream_protocol_error());
        }
        Ok(())
    }

    fn handle_reasoning_terminal_text(
        &mut self,
        event: &Map<String, Value>,
        events: &mut Vec<CanonicalEvent>,
    ) -> Result<(), GatewayError> {
        let id = required_identifier(event, "item_id", stream_protocol_error())?;
        if self.item_kinds.get(id) != Some(&OutputItemKind::Reasoning)
            || self.done_item_ids.contains(id)
        {
            return Err(stream_protocol_error());
        }
        let summary = event["type"]
            .as_str()
            .is_some_and(|v| v.contains("summary"))
            || (event["type"] == "response.reasoning.done"
                && self
                    .parts_by_item
                    .contains_key(&(id.into(), "summary".into(), 0))
                && !self
                    .parts_by_item
                    .contains_key(&(id.into(), "content".into(), 0)));
        let field = if summary { "summary" } else { "content" };
        self.finish_part(
            id,
            field,
            part_index(
                event,
                if summary {
                    "summary_index"
                } else {
                    "content_index"
                },
            )?,
            required_string(event, "text", stream_protocol_error())?,
            events,
        )
    }

    fn handle_function_arguments_delta(
        &mut self,
        event: &Map<String, Value>,
        events: &mut Vec<CanonicalEvent>,
    ) -> Result<(), GatewayError> {
        let call_id = self.function_call_id(event)?.to_owned();
        if self.completed_function_calls.contains(&call_id) {
            return Err(stream_protocol_error());
        }
        let delta = required_string(event, "delta", stream_protocol_error())?;
        if delta.is_empty() {
            return Ok(());
        }
        let next_length = self
            .function_arguments
            .get(&call_id)
            .map_or(0, String::len)
            .checked_add(delta.len())
            .ok_or_else(stream_protocol_error)?;
        if next_length > MAX_GROK_BUILD_TOOL_ARGUMENT_BYTES {
            return Err(stream_protocol_error());
        }
        let arguments = self.function_arguments.entry(call_id.clone()).or_default();
        arguments.push_str(delta);
        // Native blank/empty objects normalize to "{}". Hold only that ambiguous
        // prefix so every public codec observes the same bytes as ToolCallEnd.
        let delta = if self.emitted_function_arguments.contains(&call_id) {
            delta.to_owned()
        } else if could_be_empty_tool_arguments(arguments) {
            return Ok(());
        } else {
            arguments.clone()
        };
        self.emit(
            events,
            CanonicalEvent::ToolCallArgumentsDelta(ToolCallArgumentsDelta {
                call_id: call_id.clone(),
                delta,
                extensions: RawExtensions::default(),
            }),
        )?;
        self.emitted_function_arguments.insert(call_id);
        Ok(())
    }

    fn handle_function_arguments_done(
        &mut self,
        event: &Map<String, Value>,
        events: &mut Vec<CanonicalEvent>,
    ) -> Result<(), GatewayError> {
        let item_id = required_identifier(event, "item_id", stream_protocol_error())?;
        let call_id = self.function_call_id(event)?.to_owned();
        if self.done_item_ids.contains(item_id) {
            return Err(stream_protocol_error());
        }
        let arguments = required_string(event, "arguments", stream_protocol_error())?;
        self.finish_function_call(&call_id, arguments, events)
    }

    fn function_call_id(&self, event: &Map<String, Value>) -> Result<&str, GatewayError> {
        let item_id = required_identifier(event, "item_id", stream_protocol_error())?;
        let call_id = self
            .function_call_ids
            .get(item_id)
            .ok_or_else(stream_protocol_error)?;
        if event.contains_key("call_id")
            && required_identifier(event, "call_id", stream_protocol_error())? != call_id
        {
            return Err(stream_protocol_error());
        }
        if event.get("name").is_some_and(|value| {
            value.as_str() != self.function_call_names.get(item_id).map(String::as_str)
        }) {
            return Err(stream_protocol_error());
        }
        Ok(call_id)
    }

    #[allow(clippy::too_many_lines)] // Terminal metadata must agree with every emitted native item.
    fn handle_response_terminal(
        &mut self,
        response: &Map<String, Value>,
        events: &mut Vec<CanonicalEvent>,
    ) -> Result<(), GatewayError> {
        self.require_matching_response(response)?;
        let status = required_string(response, "status", stream_protocol_error())?;
        let incomplete_reason = match status {
            "completed" => None,
            "incomplete" => Some(
                match required_object(response, "incomplete_details", stream_protocol_error())?
                    .get("reason")
                    .and_then(Value::as_str)
                {
                    Some("max_output_tokens") => "max_tokens",
                    Some("content_filter") => "refusal",
                    _ => return Err(stream_protocol_error()),
                },
            ),
            _ => return Err(stream_protocol_error()),
        };
        if status == "completed"
            && self
                .completed_items
                .values()
                .any(|v| v.get("status").and_then(Value::as_str) == Some("incomplete"))
        {
            return Err(stream_protocol_error());
        }
        let output = required_array(response, "output", stream_protocol_error())?;
        let mut completed_output_item_ids = BTreeSet::new();
        for (index, item) in output.iter().enumerate() {
            let item = item.as_object().ok_or_else(stream_protocol_error)?;
            let item_id = required_identifier(item, "id", stream_protocol_error())?;
            if self.item_order.get(index).map(String::as_str) != Some(item_id) {
                return Err(stream_protocol_error());
            }
            if item.get("encrypted_content").is_some_and(|v| !v.is_null())
                && self.reasoning_owner.is_none()
            {
                return Err(stream_protocol_error());
            }
            let known = self
                .completed_items
                .get(item_id)
                .and_then(Value::as_object)
                .ok_or_else(stream_protocol_error)?;
            if known.get("type").and_then(Value::as_str) == Some("web_search_call") && known != item
            {
                return Err(stream_protocol_error());
            }
            if known.get("type").and_then(Value::as_str) == Some("function_call") {
                for key in ["type", "call_id", "name", "namespace"] {
                    if item.get(key) != known.get(key) {
                        return Err(stream_protocol_error());
                    }
                }
                required_string(item, "arguments", stream_protocol_error())?;
            }
            for (key, value) in item {
                if key == "encrypted_content" {
                    if !value.is_null() && known.get(key) != Some(value) {
                        return Err(stream_protocol_error());
                    }
                    continue;
                }
                if key == "arguments" {
                    if normalize_tool_arguments(value.as_str().ok_or_else(stream_protocol_error)?)?
                        != known
                            .get(key)
                            .and_then(Value::as_str)
                            .ok_or_else(stream_protocol_error)?
                    {
                        return Err(stream_protocol_error());
                    }
                } else if known.get(key) != Some(value) {
                    return Err(stream_protocol_error());
                }
            }
            if !completed_output_item_ids.insert(item_id.to_owned())
                || !self.done_item_ids.contains(item_id)
            {
                return Err(stream_protocol_error());
            }
        }
        if completed_output_item_ids != self.done_item_ids || output.len() != self.item_order.len()
        {
            return Err(stream_protocol_error());
        }
        if self.parallel_tools_qualified
            && status != "completed"
            && !self.pending_tool_completion.is_empty()
        {
            return Err(stream_protocol_error());
        }
        let usage = parse_usage(response, self.raw_usage.as_ref(), &stream_protocol_error())?;
        // Controlled native tool calls become executable only after their terminal snapshot and
        // Usage have also passed validation. Earlier item.done cannot authorize execution.
        if let Some(usage) = usage {
            self.emit(
                events,
                CanonicalEvent::UsageDelta(UsageDelta {
                    usage,
                    is_final: true,
                    extensions: RawExtensions::default(),
                }),
            )?;
        }
        // Usage projection/confirmation precedes any executable native tool completion. An
        // unadmitted Usage extension therefore fails without exposing a completed tool call.
        for event in std::mem::take(&mut self.pending_tool_completion) {
            self.emit(events, event)?;
        }
        if self.message_open {
            self.emit(
                events,
                CanonicalEvent::MessageEnd(MessageEnd {
                    extensions: RawExtensions::default(),
                }),
            )?;
            self.message_open = false;
        }
        let stop_reason = if let Some(reason) = incomplete_reason {
            reason
        } else if self.completed_function_calls.is_empty() {
            "end_turn"
        } else {
            "tool_use"
        };
        self.emit(
            events,
            CanonicalEvent::ResponseEnd(ResponseEnd {
                stop_reason: Some(stop_reason.to_owned()),
                ..ResponseEnd::default()
            }),
        )
    }

    fn handle_response_failed(
        &mut self,
        response: &Map<String, Value>,
        events: &mut Vec<CanonicalEvent>,
    ) -> Result<(), GatewayError> {
        self.require_matching_response(response)?;
        validate_snapshot_status(response, "failed")?;
        if let Some(usage) =
            parse_usage(response, self.raw_usage.as_ref(), &stream_protocol_error())?
        {
            self.emit(
                events,
                CanonicalEvent::UsageDelta(UsageDelta {
                    usage,
                    is_final: true,
                    extensions: RawExtensions::default(),
                }),
            )?;
        }
        self.emit(
            events,
            CanonicalEvent::StreamError(StreamError {
                error: GatewayError::new(GatewayErrorCode::ProviderPermanent, ErrorScope::Provider),
            }),
        )
    }

    fn ensure_message(&mut self, events: &mut Vec<CanonicalEvent>) -> Result<(), GatewayError> {
        if self.message_open {
            return Ok(());
        }
        self.emit(
            events,
            CanonicalEvent::MessageStart(MessageStart {
                role: MessageRole("assistant".to_owned()),
                extensions: RawExtensions::default(),
            }),
        )?;
        self.message_open = true;
        Ok(())
    }

    fn append_part(
        &mut self,
        id: &str,
        field: &str,
        index: usize,
        delta: &str,
        events: &mut Vec<CanonicalEvent>,
    ) -> Result<(), GatewayError> {
        if self.done_item_ids.contains(id)
            || index >= 64
            || self
                .finished_parts
                .contains(&(id.to_owned(), field.to_owned(), index))
        {
            return Err(stream_protocol_error());
        }
        if delta.is_empty() {
            return Ok(());
        }
        let key = (id.to_owned(), field.to_owned(), index);
        let retained: usize = self.parts_by_item.values().map(String::len).sum();
        if retained.saturating_add(delta.len()) > MAX_GROK_BUILD_NON_STREAMING_RESPONSE_BYTES {
            return Err(stream_protocol_error());
        }
        let ext = protocol_openai_responses::native_part_extensions(id, field, index)?;
        let event = match self.item_kinds.get(id) {
            Some(OutputItemKind::Message) if field == "content" => {
                CanonicalEvent::TextDelta(TextDelta {
                    text: delta.to_owned(),
                    extensions: ext,
                })
            }
            Some(OutputItemKind::Reasoning) => CanonicalEvent::ReasoningDelta(ReasoningDelta {
                text: delta.to_owned(),
                extensions: ext,
            }),
            _ => return Err(stream_protocol_error()),
        };
        self.emit(events, event)?;
        self.parts_by_item.entry(key).or_default().push_str(delta);
        Ok(())
    }

    fn finish_part(
        &mut self,
        id: &str,
        field: &str,
        index: usize,
        text: &str,
        events: &mut Vec<CanonicalEvent>,
    ) -> Result<(), GatewayError> {
        if self.done_item_ids.contains(id) {
            return Err(stream_protocol_error());
        }
        let key = (id.to_owned(), field.to_owned(), index);
        let emitted = self.parts_by_item.get(&key).map_or("", String::as_str);
        if self.finished_parts.contains(&key) {
            return if emitted == text {
                Ok(())
            } else {
                Err(stream_protocol_error())
            };
        }
        let suffix = text
            .strip_prefix(emitted)
            .ok_or_else(stream_protocol_error)?
            .to_owned();
        self.append_part(id, field, index, &suffix, events)?;
        self.finished_parts.insert(key);
        Ok(())
    }

    fn finish_function_call(
        &mut self,
        call_id: &str,
        arguments: &str,
        events: &mut Vec<CanonicalEvent>,
    ) -> Result<(), GatewayError> {
        let arguments = normalize_tool_arguments(arguments)?;
        let emitted = self
            .function_arguments
            .get(call_id)
            .map(String::as_str)
            .map(normalize_tool_arguments)
            .transpose()?;
        if emitted
            .as_ref()
            .is_some_and(|emitted| emitted != &arguments)
        {
            return Err(stream_protocol_error());
        }
        if self.completed_function_calls.contains(call_id) {
            return if emitted.as_deref() == Some(arguments.as_str()) {
                Ok(())
            } else {
                Err(stream_protocol_error())
            };
        }

        let raw_arguments =
            RawJson::from_json_string(arguments.clone()).map_err(|_| stream_protocol_error())?;
        if !self.emitted_function_arguments.contains(call_id) {
            self.emit(
                events,
                CanonicalEvent::ToolCallArgumentsDelta(ToolCallArgumentsDelta {
                    call_id: call_id.to_owned(),
                    delta: arguments.clone(),
                    extensions: RawExtensions::default(),
                }),
            )?;
            self.emitted_function_arguments.insert(call_id.to_owned());
        }
        let end = CanonicalEvent::ToolCallEnd(ToolCallEnd {
            call_id: call_id.to_owned(),
            arguments: raw_arguments,
            extensions: RawExtensions::default(),
        });
        if self.namespaces_qualified || self.search_enabled || self.parallel_tools_qualified {
            self.pending_tool_completion.push(end);
        } else {
            self.emit(events, end)?;
        }
        self.function_arguments
            .insert(call_id.to_owned(), arguments);
        self.completed_function_calls.insert(call_id.to_owned());
        Ok(())
    }

    fn require_response_started(&self) -> Result<(), GatewayError> {
        if self.response_id.is_some() {
            Ok(())
        } else {
            Err(stream_protocol_error())
        }
    }

    fn require_matching_response(&self, response: &Map<String, Value>) -> Result<(), GatewayError> {
        self.validate_model(response)?;
        validate_response_root(response)?;
        let response_id = required_identifier(response, "id", stream_protocol_error())?;
        if self.response_id.as_deref() == Some(response_id) {
            Ok(())
        } else {
            Err(stream_protocol_error())
        }
    }

    fn validate_model(&self, response: &Map<String, Value>) -> Result<(), GatewayError> {
        use gateway_core::ModelIdentityRejection as Rejection;
        let Some(expected) = self.expected_model.as_deref() else {
            return Ok(());
        };
        let value = response
            .get("model")
            .ok_or_else(|| GatewayError::model_identity(Rejection::MissingNativeModel))?;
        let model = value
            .as_str()
            .filter(|model| crate::model_identity::valid_model(model))
            .ok_or_else(|| GatewayError::model_identity(Rejection::InvalidNativeModel))?;
        if self
            .native_model
            .as_deref()
            .is_some_and(|previous| previous != model)
        {
            return Err(GatewayError::model_identity(
                Rejection::ResponseModelConflict,
            ));
        }
        if model != expected {
            return Err(GatewayError::model_identity(Rejection::NativeModelMismatch));
        }
        Ok(())
    }

    fn emit(
        &mut self,
        events: &mut Vec<CanonicalEvent>,
        event: CanonicalEvent,
    ) -> Result<(), GatewayError> {
        self.canonical.apply(&event)?;
        events.push(event);
        Ok(())
    }
}

// Only fields consumed by this decoder are admitted. In particular, a familiar-looking
// metadata/control/timestamp field has no separation authority merely because it is JSON.
fn validate_response_root(response: &Map<String, Value>) -> Result<(), GatewayError> {
    if response.keys().any(|key| {
        !matches!(
            key.as_str(),
            "id" | "model"
                | "object"
                | "status"
                | "output"
                | "usage"
                | "incomplete_details"
                | "error"
        )
    }) || response.get("object").is_some_and(|v| v != "response")
        || response.get("output").is_some_and(|v| !v.is_array())
        || response.get("status").is_some_and(|v| {
            !matches!(
                v.as_str(),
                Some("in_progress" | "completed" | "incomplete" | "failed")
            )
        })
        || response.get("error").is_some_and(|v| {
            !v.is_null()
                && (response.get("status").and_then(Value::as_str) != Some("failed")
                    || !v.is_object())
        })
        || response.get("incomplete_details").is_some_and(|v| {
            !v.is_null()
                && (response.get("status").and_then(Value::as_str) != Some("incomplete")
                    || v.as_object().is_none_or(|details| {
                        details.len() != 1
                            || !matches!(
                                details.get("reason").and_then(Value::as_str),
                                Some("max_output_tokens" | "content_filter")
                            )
                    }))
        })
    {
        return Err(stream_protocol_error());
    }
    Ok(())
}

fn validate_snapshot_status(
    response: &Map<String, Value>,
    expected: &str,
) -> Result<(), GatewayError> {
    if response
        .get("status")
        .is_some_and(|v| v.as_str() != Some(expected))
        || expected == "in_progress"
            && (response
                .get("output")
                .and_then(Value::as_array)
                .is_some_and(|v| !v.is_empty())
                || response.get("usage").is_some_and(|v| !v.is_null()))
    {
        return Err(stream_protocol_error());
    }
    Ok(())
}

fn normalize_tool_arguments(arguments: &str) -> Result<String, GatewayError> {
    if arguments.len() > MAX_GROK_BUILD_TOOL_ARGUMENT_BYTES {
        return Err(stream_protocol_error());
    }
    if arguments.trim().is_empty() {
        return Ok("{}".to_owned());
    }
    let value = parse_strict_json(arguments.as_bytes(), MAX_GROK_BUILD_TOOL_ARGUMENT_BYTES)
        .map_err(|()| stream_protocol_error())?;
    match value {
        Value::Object(object) if object.is_empty() => Ok("{}".to_owned()),
        Value::Object(_) => Ok(arguments.to_owned()),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            Err(stream_protocol_error())
        }
    }
}

fn part_index(event: &Map<String, Value>, name: &str) -> Result<usize, GatewayError> {
    match event.get(name) {
        None => Ok(0),
        Some(value) => value
            .as_u64()
            .filter(|index| *index < 64)
            .and_then(|index| usize::try_from(index).ok())
            .ok_or_else(stream_protocol_error),
    }
}

fn received_usage_slice(
    input: &[u8],
    streaming: bool,
) -> Result<Option<(RawJson, gateway_core::NativeUsageSource)>, GatewayError> {
    // Strict duplicate/shape validation has already run. RawValue is used only to locate the
    // original received span; unknown numeric values never make a Value/to_string round trip.
    let mut root: BTreeMap<String, Box<serde_json::value::RawValue>> =
        serde_json::from_slice(input).map_err(|_| provider_protocol_error())?;
    if streaming {
        let Some(response) = root.remove("response") else {
            return Ok(None);
        };
        root = serde_json::from_str(response.get()).map_err(|_| stream_protocol_error())?;
    }
    Ok(root
        .remove("usage")
        .filter(|raw| raw.get() != "null")
        .map(|raw| {
            (
                RawJson::from(raw),
                if streaming {
                    gateway_core::NativeUsageSource::BuildSseTerminal
                } else {
                    gateway_core::NativeUsageSource::BuildJson
                },
            )
        }))
}

fn parse_usage(
    response: &Map<String, Value>,
    raw: Option<&(RawJson, gateway_core::NativeUsageSource)>,
    error: &GatewayError,
) -> Result<Option<Usage>, GatewayError> {
    let Some(value) = response.get("usage") else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let object = value.as_object().ok_or_else(|| error.clone())?;
    let input_tokens = optional_u64(object, "input_tokens", error)?;
    let output_tokens = optional_u64(object, "output_tokens", error)?;
    let total_tokens = optional_u64(object, "total_tokens", error)?;
    if let (Some(input), Some(output), Some(total)) = (input_tokens, output_tokens, total_tokens)
        && input.checked_add(output) != Some(total)
    {
        return Err(error.clone());
    }
    let reasoning_tokens = object
        .get("output_tokens_details")
        .filter(|value| !value.is_null())
        .map(|value| {
            let details = value.as_object().ok_or_else(|| error.clone())?;
            optional_u64(details, "reasoning_tokens", error)
        })
        .transpose()?
        .flatten();
    let cached_tokens = object
        .get("input_tokens_details")
        .filter(|value| !value.is_null())
        .map(|value| {
            let details = value.as_object().ok_or_else(|| error.clone())?;
            optional_u64(details, "cached_tokens", error)
        })
        .transpose()?
        .flatten();
    // The four typed counters do not exhaust native Usage. Retain the complete object when
    // anything else has no proven representation, including a total that cannot be derived.
    // The shared projector then rejects it; decoded_usage still exposes the known counters
    // on that failed Request's successful Attempt. Native price fields never become a bill.
    let unrepresented = object.keys().any(|key| {
        !matches!(
            key.as_str(),
            "input_tokens"
                | "output_tokens"
                | "total_tokens"
                | "input_tokens_details"
                | "output_tokens_details"
        )
    }) || [
        ("input_tokens_details", "cached_tokens"),
        ("output_tokens_details", "reasoning_tokens"),
    ]
    .iter()
    .any(|(field, known)| {
        object
            .get(*field)
            .and_then(Value::as_object)
            .is_some_and(|details| details.keys().any(|key| key != known))
    }) || total_tokens.is_some()
        && (input_tokens.is_none() || output_tokens.is_none());
    let mut extensions = RawExtensions::default();
    if unrepresented {
        let (raw, source) = raw.ok_or_else(|| error.clone())?;
        extensions
            .try_insert("grok.build.usage", raw.clone())
            .map_err(|_| error.clone())?;
        extensions
            .try_insert(
                "grok.build.usage_source",
                RawJson::from_json_string(
                    serde_json::to_string(source).map_err(|_| error.clone())?,
                )
                .map_err(|_| error.clone())?,
            )
            .map_err(|_| error.clone())?;
    }
    if input_tokens.is_none()
        && output_tokens.is_none()
        && reasoning_tokens.is_none()
        && cached_tokens.is_none()
        && extensions.is_empty()
    {
        return Ok(None);
    }
    Ok(Some(Usage {
        provenance: gateway_core::UsageProvenance::Measured,
        input_accounting: gateway_core::InputTokenAccounting::Inclusive,
        input_tokens,
        output_tokens,
        reasoning_tokens,
        cached_tokens,
        extensions,
        ..Usage::default()
    }))
}

fn optional_u64(
    object: &Map<String, Value>,
    field: &str,
    error: &GatewayError,
) -> Result<Option<u64>, GatewayError> {
    match object.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(value)) => value.as_u64().map(Some).ok_or_else(|| error.clone()),
        Some(Value::Bool(_) | Value::String(_) | Value::Array(_) | Value::Object(_)) => {
            Err(error.clone())
        }
    }
}

fn required_object<'a>(
    object: &'a Map<String, Value>,
    field: &str,
    error: GatewayError,
) -> Result<&'a Map<String, Value>, GatewayError> {
    object.get(field).and_then(Value::as_object).ok_or(error)
}

fn required_array<'a>(
    object: &'a Map<String, Value>,
    field: &str,
    error: GatewayError,
) -> Result<&'a Vec<Value>, GatewayError> {
    object.get(field).and_then(Value::as_array).ok_or(error)
}

fn required_string<'a>(
    object: &'a Map<String, Value>,
    field: &str,
    error: GatewayError,
) -> Result<&'a str, GatewayError> {
    object.get(field).and_then(Value::as_str).ok_or(error)
}

fn required_identifier<'a>(
    object: &'a Map<String, Value>,
    field: &str,
    error: GatewayError,
) -> Result<&'a str, GatewayError> {
    let value = required_string(object, field, error.clone())?;
    if value.is_empty() || value.len() > MAX_GROK_BUILD_IDENTIFIER_BYTES {
        return Err(error);
    }
    Ok(value)
}

fn error_signal(object: &Map<String, Value>) -> GrokBuildResponsesErrorSignal {
    let mut labels = Vec::new();
    for field in ["code", "type"] {
        if let Some(value) = object.get(field).and_then(Value::as_str) {
            labels.push(value);
        }
    }
    match object.get("error") {
        Some(Value::String(value)) => labels.push(value),
        Some(Value::Object(error)) => {
            for field in ["code", "type"] {
                if let Some(value) = error.get(field).and_then(Value::as_str) {
                    labels.push(value);
                }
            }
        }
        None | Some(Value::Null | Value::Bool(_) | Value::Number(_) | Value::Array(_)) => {}
    }

    if labels.is_empty() {
        return GrokBuildResponsesErrorSignal::None;
    }
    for label in labels {
        let label = label.to_ascii_lowercase();
        if label.contains("free-usage-exhausted") || label.contains("included free usage") {
            return GrokBuildResponsesErrorSignal::FreeUsageExhausted;
        }
        if label == "invalid_grant" {
            return GrokBuildResponsesErrorSignal::InvalidGrant;
        }
        if label.contains("invalid_token") || label.contains("expired_token") {
            return GrokBuildResponsesErrorSignal::InvalidToken;
        }
    }
    GrokBuildResponsesErrorSignal::Unrecognized
}

fn sse_delimiter_length(buffer: &[u8]) -> Option<usize> {
    if buffer.ends_with(b"\r\n\r\n") {
        Some(4)
    } else if buffer.ends_with(b"\n\n") {
        Some(2)
    } else {
        None
    }
}

const fn egress_rejected_error() -> GatewayError {
    GatewayError::new(GatewayErrorCode::EgressRejected, ErrorScope::Egress)
}

const fn credential_unavailable_error() -> GatewayError {
    GatewayError::new(
        GatewayErrorCode::CredentialUnavailable,
        ErrorScope::Credential,
    )
}

const fn provider_protocol_error() -> GatewayError {
    GatewayError::new(
        GatewayErrorCode::UpstreamProtocolError,
        ErrorScope::Provider,
    )
}

const fn stream_protocol_error() -> GatewayError {
    GatewayError::new(GatewayErrorCode::UpstreamProtocolError, ErrorScope::Stream)
}

const fn stream_truncated_error() -> GatewayError {
    GatewayError::new(GatewayErrorCode::StreamTruncated, ErrorScope::Stream)
}

const fn internal_error() -> GatewayError {
    GatewayError::new(GatewayErrorCode::InternalError, ErrorScope::Internal)
}

#[cfg(test)]
mod input_message_id_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn build_input_message_ids_require_independent_qualification_and_exact_shape()
    -> Result<(), Box<dyn std::error::Error>> {
        let credential = GrokBuildCredential::import_json(br#"{"access_token":"synthetic-access","refresh_token":"synthetic-refresh","expires_in":3600,"token_type":"Bearer"}"#, 0)?;
        for role in ["developer", "user", "system"] {
            let body = json!({"model":"grok-4.5","input":[{"role":role,"id":"C6-Original","content":"text"}]});
            let decoded = protocol_openai_responses::decode_request(&body.to_string())?;
            for (namespaces, search, ids) in [
                (false, false, false),
                (true, true, false),
                (false, false, true),
            ] {
                let result = GrokBuildResponsesRequestBuilder::build_owned(
                    &credential,
                    "grok-4.5",
                    &decoded.request,
                    ResponseMode::NonStreaming,
                    None,
                    None,
                    namespaces,
                    search,
                    ids,
                    false,
                    false,
                );
                if ids {
                    let wire: Value = serde_json::from_slice(result?.body())?;
                    assert_eq!(wire["input"][0]["id"], "C6-Original");
                    assert_eq!(wire["input"][0]["role"], role);
                } else {
                    assert_eq!(
                        result.err().ok_or("must reject")?.code(),
                        GatewayErrorCode::ClientRequestError
                    );
                }
            }
            for (field, value) in [
                ("id", Value::Null),
                ("id", json!("")),
                ("status", json!("completed")),
                ("phase", json!("commentary")),
            ] {
                let mut invalid = body.clone();
                invalid["input"][0][field] = value;
                let decoded = protocol_openai_responses::decode_request(&invalid.to_string())?;
                assert!(
                    GrokBuildResponsesRequestBuilder::build_owned(
                        &credential,
                        "grok-4.5",
                        &decoded.request,
                        ResponseMode::NonStreaming,
                        None,
                        None,
                        false,
                        false,
                        true,
                        false,
                        false
                    )
                    .is_err()
                );
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod completion_diagnostics_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn completion_diagnostics_identify_the_rejecting_boundary_without_admitting_bad_items()
    -> Result<(), GatewayError> {
        for (item, expected) in [
            (
                json!({"id":"missing","type":"reasoning","status":"completed"}),
                "identity",
            ),
            (
                json!({"id":"item","type":"message","status":"completed"}),
                "item_type",
            ),
            (
                json!({"id":"item","type":"reasoning","status":"in_progress"}),
                "item_status",
            ),
            (
                json!({"id":"item","type":"reasoning","status":"completed","summary":[{"type":"summary_text","text":5}]}),
                "part_text",
            ),
            (
                json!({"id":"item","type":"reasoning","status":"completed","encrypted_content":"private-synthetic-cipher"}),
                "metadata",
            ),
            (
                json!({"id":"item","type":"reasoning","status":"completed","private-synthetic-field":true}),
                "metadata",
            ),
        ] {
            let mut decoder = GrokBuildResponsesDecodeState::default();
            let mut events = Vec::new();
            decoder.handle_response_created(
                json!({"id":"response"})
                    .as_object()
                    .ok_or_else(stream_protocol_error)?,
                &mut events,
            )?;
            decoder.handle_output_item_added(
                json!({"id":"item","type":"reasoning"})
                    .as_object()
                    .ok_or_else(stream_protocol_error)?,
                &mut events,
            )?;
            let mut stage = "unobserved";
            let error = decoder
                .complete_output_item(
                    item.as_object().ok_or_else(stream_protocol_error)?,
                    &mut events,
                    &mut stage,
                )
                .err()
                .ok_or_else(stream_protocol_error)?;
            assert_eq!(error.code(), GatewayErrorCode::UpstreamProtocolError);
            assert_eq!(stage, expected);
            assert!(!decoder.done_item_ids.contains("item"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod parallel_tests;
