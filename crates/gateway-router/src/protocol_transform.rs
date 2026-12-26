//! Protocol admission and request projection for native, compatible and lossless routes.
//!
//! `CanonicalBridge` follows CPA request mappings (ADR-0125); `LosslessBridge` retains explicit
//! exactness. Transport, credentials and upstream execution remain outside this module.

mod gemini;

use std::fmt;

use gateway_catalog::{CapabilitySet, SemanticCapability};
use gateway_core::{
    CanonicalRequest, MessageContent, MessageRole, RawExtensions, RawJson, Thinking, ThinkingEffort,
};
use gateway_protocol::ApiFormat;
use serde_json::Value;

use crate::{SnapshotTransformMode, ToolExecutionConstraints, tool_controls};

mod compatibility;
mod model_thinking;
mod named_controls;
pub use named_controls::{
    model_name_native_payload, validate_model_name_control, validate_model_name_thinking,
};

/// Client or Endpoint wire format considered by the P5 transformation boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProtocolFormat {
    /// `OpenAI`'s Chat Completions representation.
    OpenAiChatCompletions,
    /// `OpenAI`'s Responses API representation.
    OpenAiResponses,
    /// Anthropic's Messages API representation.
    AnthropicMessages,
    /// Google Gemini native upstream (no public ingress in this release).
    GeminiGenerateContent,
}

impl ProtocolFormat {
    /// Returns the exact control-plane `api_format` value for this protocol boundary.
    #[must_use]
    pub const fn api_format(self) -> &'static str {
        self.as_api_format().as_str()
    }

    /// Returns the shared [`ApiFormat`] vocabulary value for this protocol boundary.
    ///
    /// The spelling table lives once, in `gateway-protocol`, so a Config Version admitted by the
    /// management-time compiler and a Candidate filtered by this transform boundary can never
    /// disagree about which stored string means which protocol.
    #[must_use]
    pub const fn as_api_format(self) -> ApiFormat {
        match self {
            Self::OpenAiChatCompletions => ApiFormat::OpenAiChatCompletions,
            Self::OpenAiResponses => ApiFormat::OpenAiResponses,
            Self::AnthropicMessages => ApiFormat::AnthropicMessages,
            Self::GeminiGenerateContent => ApiFormat::GeminiGenerateContent,
        }
    }

    /// Parses an Endpoint's exact declared API format when it belongs to the P5 boundary.
    ///
    /// Other formats intentionally remain unknown here. They can be retained in the shared
    /// Snapshot for their owning future Provider without becoming eligible for either P5 client
    /// protocol by string similarity or model-name inference. The exhaustive match is deliberate:
    /// a new [`ApiFormat`] variant must be given an explicit P5 decision, never a default one.
    #[must_use]
    pub fn from_api_format(api_format: &str) -> Option<Self> {
        match ApiFormat::parse(api_format) {
            Some(ApiFormat::OpenAiChatCompletions) => Some(Self::OpenAiChatCompletions),
            Some(ApiFormat::OpenAiResponses) => Some(Self::OpenAiResponses),
            Some(ApiFormat::AnthropicMessages) => Some(Self::AnthropicMessages),
            Some(ApiFormat::GeminiGenerateContent) => Some(Self::GeminiGenerateContent),
            None => None,
        }
    }
}

/// Whether the Router still holds an exact native payload for a pass-through candidate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativePayloadAvailability {
    /// The original complete native payload is available and will be forwarded unchanged.
    Exact,
    /// Only Canonical data remains, so native pass-through would require a reconstruction.
    Unavailable,
}

/// Whether a concrete adapter owns the reference service-tier field mapping.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ServiceTierMapping {
    /// The generic adapter owns the documented protocol mapping.
    Mapped,
    /// The adapter has no qualifying tier mapping.
    Unmapped,
}

/// Fixed, request-local facts used to admit one protocol transformation candidate.
///
/// The caller supplies capability requirements that are not represented directly by the current
/// Canonical request shape, such as an explicit streaming response or parallel-Tool request.
/// This keeps raw extension data opaque: an unknown extension is admission evidence for an exact
/// pass-through only, never an instruction to infer a bridge mapping.
#[derive(Clone, Copy)]
pub struct ProtocolTransformInput<'a> {
    /// Whether this concrete adapter owns the documented target tier mapping.
    pub target_service_tier: ServiceTierMapping,
    /// Selected upstream identity, never a public alias or an account capability claim.
    pub target_model: Option<&'a str>,
    /// Protocol spoken by the client-facing request.
    pub source: ProtocolFormat,
    /// Protocol spoken by the selected Endpoint.
    pub target: ProtocolFormat,
    /// Route-configured conversion mode.
    pub mode: SnapshotTransformMode,
    /// Whether an exact native request body remains available.
    pub native_payload: NativePayloadAvailability,
    /// Request semantics that would otherwise be transformed.
    pub request: &'a CanonicalRequest,
    /// Whether the client requested an SSE response.
    pub streaming: bool,
    /// Whether the request requires JSON Schema support beyond the ordinary Tool schemas.
    pub requires_json_schema: bool,
    /// Whether the request explicitly requires multiple parallel Tool calls.
    pub requires_parallel_tools: bool,
    /// Compiler-approved semantic capability profile of the selected Endpoint.
    pub target_capabilities: &'a CapabilitySet,
}

impl fmt::Debug for ProtocolTransformInput<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProtocolTransformInput")
            .field("source", &self.source)
            .field("target_model", &self.target_model.map(|_| "<redacted>"))
            .field("target_service_tier", &self.target_service_tier)
            .field("target", &self.target)
            .field("mode", &self.mode)
            .field("native_payload", &self.native_payload)
            .field("request", &"<redacted>")
            .field("streaming", &self.streaming)
            .field("requires_json_schema", &self.requires_json_schema)
            .field("requires_parallel_tools", &self.requires_parallel_tools)
            .field("target_capabilities", &self.target_capabilities)
            .finish()
    }
}

/// Stable outcome of [`analyze_protocol_transform`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProtocolTransformAdmission {
    /// The candidate can preserve the request semantics for its configured conversion mode.
    Approved,
    /// The candidate must be excluded without exposing client request data.
    Rejected(ProtocolTransformRejection),
}

impl ProtocolTransformAdmission {
    /// Returns whether this candidate is safe to retain for later scheduling.
    #[must_use]
    pub const fn is_approved(self) -> bool {
        matches!(self, Self::Approved)
    }
}

/// Stable, secret-free reason why a protocol conversion candidate is ineligible.
///
/// These variants intentionally carry no model names, URLs, request text, Tool names, IDs, or raw
/// extension values. They are safe for Route Explain and management-time diagnostics.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProtocolTransformRejection {
    /// The source/target pair is absent from the reviewed three-protocol registry.
    PairUnregistered,
    /// A native pass-through was requested between different protocols.
    PassthroughProtocolMismatch,
    /// A native pass-through would need to reconstruct a body from Canonical data.
    PassthroughNativePayloadUnavailable,
    /// Canonical conversion is not a cross-protocol bridge.
    CanonicalProtocolMismatch,
    /// A lossless bridge is unnecessary and unsupported for identical protocols.
    LosslessBridgeProtocolMatch,
    /// A request-level opaque extension would be dropped by Canonical conversion.
    UnknownRequestExtensions,
    /// Messages overall effort has no equivalent in the current cross-protocol conversion.
    MessagesEffortUnsupported,
    /// A message-level opaque extension would be dropped by Canonical conversion.
    UnknownMessageExtensions,
    /// A text content-level opaque extension would be dropped by Canonical conversion.
    UnknownContentExtensions,
    /// A Tool-definition opaque extension would be dropped by Canonical conversion.
    UnknownToolDefinitionExtensions,
    /// Opaque content has no proven target-protocol representation.
    OpaqueContent,
    /// Thinking requires the explicit P5-06 mapping contract.
    ThinkingUnsupported,
    /// Prompt-cache controls require the explicit P5-06 mapping contract.
    CacheControlUnsupported,
    /// A required output-token limit is absent from the typed source request.
    OutputLimitMissing,
    /// An output-token limit is not a positive integer.
    OutputLimitInvalid,
    /// More than one output-token limit would compete for the target field.
    OutputLimitCollision,
    /// A historical Tool shape cannot be represented by the target protocol.
    ToolHistoryUnsupported,
    /// A Canonical role cannot be represented by the target protocol slice.
    IncompatibleRole,
    /// The Endpoint cannot provide the requested streaming response.
    StreamingUnsupported,
    /// The Endpoint is not approved for public Responses WebSocket ingress.
    ResponsesWebSocketUnsupported,
    /// The Endpoint has not declared CPAR owned stored-response semantics.
    StoredResponsesUnsupported,
    /// The Endpoint cannot provide declared Tool calls.
    ToolsUnsupported,
    /// The Endpoint cannot provide the required JSON Schema semantics.
    JsonSchemaUnsupported,
    /// The Endpoint cannot provide the requested parallel Tool semantics.
    ParallelToolsUnsupported,
    /// The Endpoint cannot provide explicit Thinking or Reasoning semantics.
    ReasoningUnsupported,
    /// The client protocol cannot safely carry Reasoning this Endpoint may return.
    ResponseReasoningUnsupported,
}

impl fmt::Display for ProtocolTransformRejection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{self:?}")
    }
}

impl std::error::Error for ProtocolTransformRejection {}

const REGISTERED_PROTOCOL_PAIRS: [(ProtocolFormat, ProtocolFormat); 15] = [
    (
        ProtocolFormat::GeminiGenerateContent,
        ProtocolFormat::OpenAiChatCompletions,
    ),
    (
        ProtocolFormat::GeminiGenerateContent,
        ProtocolFormat::OpenAiResponses,
    ),
    (
        ProtocolFormat::GeminiGenerateContent,
        ProtocolFormat::AnthropicMessages,
    ),
    (
        ProtocolFormat::OpenAiChatCompletions,
        ProtocolFormat::GeminiGenerateContent,
    ),
    (
        ProtocolFormat::OpenAiResponses,
        ProtocolFormat::GeminiGenerateContent,
    ),
    (
        ProtocolFormat::AnthropicMessages,
        ProtocolFormat::GeminiGenerateContent,
    ),
    (
        ProtocolFormat::OpenAiChatCompletions,
        ProtocolFormat::OpenAiChatCompletions,
    ),
    (
        ProtocolFormat::OpenAiChatCompletions,
        ProtocolFormat::OpenAiResponses,
    ),
    (
        ProtocolFormat::OpenAiChatCompletions,
        ProtocolFormat::AnthropicMessages,
    ),
    (
        ProtocolFormat::OpenAiResponses,
        ProtocolFormat::OpenAiChatCompletions,
    ),
    (
        ProtocolFormat::OpenAiResponses,
        ProtocolFormat::OpenAiResponses,
    ),
    (
        ProtocolFormat::OpenAiResponses,
        ProtocolFormat::AnthropicMessages,
    ),
    (
        ProtocolFormat::AnthropicMessages,
        ProtocolFormat::OpenAiChatCompletions,
    ),
    (
        ProtocolFormat::AnthropicMessages,
        ProtocolFormat::OpenAiResponses,
    ),
    (
        ProtocolFormat::AnthropicMessages,
        ProtocolFormat::AnthropicMessages,
    ),
];

/// Returns whether one source/target pair is explicitly present in the reviewed registry.
#[must_use]
pub fn protocol_pair_is_registered(source: ProtocolFormat, target: ProtocolFormat) -> bool {
    REGISTERED_PROTOCOL_PAIRS.contains(&(source, target))
}

/// Returns whether a pair, configured transform mode, and response capability can be published.
///
/// This is intentionally request-free so protected Route Explain can report topology admission
/// without receiving prompts, Tools, native bodies, or extensions. Request-local projection still
/// runs later before any Credential lease.
#[must_use]
pub fn protocol_pair_is_publishable(
    source: ProtocolFormat,
    target: ProtocolFormat,
    mode: SnapshotTransformMode,
    _target_capabilities: &CapabilitySet,
) -> bool {
    protocol_pair_is_registered(source, target)
        && match mode {
            SnapshotTransformMode::Passthrough | SnapshotTransformMode::Canonical => {
                source == target
            }
            SnapshotTransformMode::LosslessBridge => source != target,
            SnapshotTransformMode::CanonicalBridge => true,
        }
}

/// Projects one request only after pair registration and response-side capability admission.
///
/// Tool parallelism and request semantics must be provable before a lease or upstream Attempt.
/// Visible reasoning remains separate in Chat's `reasoning_content`; unrepresentable signed or
/// structured output is rejected by response projection without changing endpoint capabilities.
///
/// # Errors
///
/// Returns a stable value-free rejection for an unregistered pair, an unsafe response capability,
/// or any request-side rejection from [`project_protocol_request`].
pub fn project_registered_protocol_request(
    input: ProtocolTransformInput<'_>,
) -> Result<ProjectedProtocolRequest, ProtocolTransformRejection> {
    if !protocol_pair_is_registered(input.source, input.target) {
        return Err(ProtocolTransformRejection::PairUnregistered);
    }
    project_protocol_request(input)
}

/// Request material prepared for the selected protocol transformation mode.
///
/// Native payload bytes remain owned by the caller. A Canonical projection contains only fields
/// whose target representation is proven by this boundary; diagnostics never print its values.
#[derive(Clone, Eq, PartialEq)]
pub enum ProjectedProtocolRequest {
    /// Forward the caller-owned exact native body after replacing only separately controlled
    /// transport fields such as the selected model.
    NativeExact,
    /// Encode this target-shaped Canonical request with the target protocol's typed builder.
    Canonical(CanonicalRequest),
}

impl fmt::Debug for ProjectedProtocolRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NativeExact => formatter.write_str("ProjectedProtocolRequest::NativeExact"),
            Self::Canonical(_) => {
                formatter.write_str("ProjectedProtocolRequest::Canonical(<redacted>)")
            }
        }
    }
}

/// Analyzes whether one Route candidate can preserve this request's semantics.
///
/// `Passthrough` is intentionally narrow: it accepts only an exact native body to the same
/// protocol. Native fields retain their JSON values; builders may reserialize the body.
/// `CanonicalBridge` uses CPA compatibility mappings; `LosslessBridge` requires exact equivalents.
#[must_use]
pub fn analyze_protocol_transform(input: ProtocolTransformInput<'_>) -> ProtocolTransformAdmission {
    match project_protocol_request(input) {
        Ok(_) => ProtocolTransformAdmission::Approved,
        Err(rejection) => ProtocolTransformAdmission::Rejected(rejection),
    }
}

/// Produces the typed request material consumed by the target protocol builder.
///
/// Cross-protocol conversion constructs target fields explicitly. `CanonicalBridge` permits the
/// documented CPA approximations and hint omissions; foreign fields never reach target encoders.
///
/// # Errors
///
/// Returns a stable, secret-free rejection when the configured topology, target capabilities, or
/// request shape cannot preserve the requested semantics.
pub fn project_protocol_request(
    input: ProtocolTransformInput<'_>,
) -> Result<ProjectedProtocolRequest, ProtocolTransformRejection> {
    if input.target == ProtocolFormat::GeminiGenerateContent {
        return gemini::project(input);
    }
    let named_request = named_controls::prepared_request(input)?;
    let input = match named_request.as_ref() {
        Some(request) => ProtocolTransformInput { request, ..input },
        None => input,
    };
    input
        .request
        .validate_tool_history()
        .map_err(|_| ProtocolTransformRejection::ToolHistoryUnsupported)?;
    let mode_rejection = match input.mode {
        SnapshotTransformMode::Passthrough if input.source != input.target => {
            Some(ProtocolTransformRejection::PassthroughProtocolMismatch)
        }
        SnapshotTransformMode::Passthrough
            if input.native_payload != NativePayloadAvailability::Exact =>
        {
            Some(ProtocolTransformRejection::PassthroughNativePayloadUnavailable)
        }
        SnapshotTransformMode::Canonical if input.source != input.target => {
            Some(ProtocolTransformRejection::CanonicalProtocolMismatch)
        }
        SnapshotTransformMode::LosslessBridge if input.source == input.target => {
            Some(ProtocolTransformRejection::LosslessBridgeProtocolMatch)
        }
        _ => None,
    };
    if let Some(rejection) = mode_rejection {
        return Err(rejection);
    }

    if input.source != input.target
        && input
            .request
            .extensions
            .get(crate::MESSAGES_CONTEXT_MANAGEMENT)
            .is_some()
    {
        if input.source != ProtocolFormat::AnthropicMessages
            || input.target != ProtocolFormat::OpenAiResponses
            || input.mode != SnapshotTransformMode::CanonicalBridge
        {
            return Err(ProtocolTransformRejection::UnknownRequestExtensions);
        }
        crate::messages_keep_all(input.request)?;
    }

    ToolExecutionConstraints::from_request(input.request, input.source)?;
    if input.mode == SnapshotTransformMode::Passthrough {
        // The native builder retains the complete decoded body. Unknown native fields
        // belong to the upstream protocol; they do not require a canonical equivalent.
        validate_target_root_extensions(input.request, input.source)?;
        validate_target_thinking(input.request.thinking.as_ref(), input.source)?;
        model_thinking::validate_native(input.request, input.source, input.target_model)?;
        validate_native_known_content(input.request, input.source)?;
        capability_rejection(input, input.request)?;
        return Ok(ProjectedProtocolRequest::NativeExact);
    }

    if input.source != ProtocolFormat::AnthropicMessages {
        validate_target_thinking(input.request.thinking.as_ref(), input.source)?;
    }
    let mut projected = if input.source == input.target {
        input.request.clone()
    } else if input.mode == SnapshotTransformMode::CanonicalBridge {
        compatibility::project(
            input.request,
            input.source,
            input.target,
            input.target_model,
            input.target_service_tier == ServiceTierMapping::Mapped,
        )?
    } else {
        match project_cross_protocol(input.request, input.source, input.target) {
            Ok(projected) => projected,
            Err(ProtocolTransformRejection::MessagesEffortUnsupported) => {
                // Diagnose effort only after the remaining body and capability checks pass.
                // No modified request is returned, approved, leased or sent on this path.
                validate_target_body(input.request, input.target)?;
                capability_rejection(input, input.request)?;
                return Err(ProtocolTransformRejection::MessagesEffortUnsupported);
            }
            Err(reason) => return Err(reason),
        }
    };
    if (input.mode == SnapshotTransformMode::CanonicalBridge && input.source != input.target)
        || input.request.model_thinking.is_some()
    {
        model_thinking::normalize(
            input.request,
            &mut projected,
            input.source,
            input.target,
            input.target_model,
        )?;
    }
    canonical_rejection(&projected, input.target)?;
    capability_rejection(input, &projected)?;

    Ok(ProjectedProtocolRequest::Canonical(projected))
}

const CHAT_OUTPUT_LIMIT: &str = "openai.chat.max_completion_tokens";
const CHAT_LEGACY_OUTPUT_LIMIT: &str = "openai.chat.max_tokens";
const RESPONSES_OUTPUT_LIMIT: &str = "openai.responses.max_output_tokens";
const MESSAGES_OUTPUT_LIMIT: &str = "anthropic.messages.max_tokens";
const CHAT_TOOL_CHOICE: &str = "openai.chat.tool_choice";
const RESPONSES_TOOL_CHOICE: &str = "openai.responses.tool_choice";
const MESSAGES_TOOL_CHOICE: &str = "anthropic.messages.tool_choice";
const ANTHROPIC_THINKING_BUDGET: &str = "anthropic.thinking.budget_tokens";

fn project_cross_protocol(
    request: &CanonicalRequest,
    source: ProtocolFormat,
    target: ProtocolFormat,
) -> Result<CanonicalRequest, ProtocolTransformRejection> {
    reject_nested_extensions_and_opaque(request)?;
    if request.prompt_cache_key.is_some() || request.prompt_cache_retention.is_some() {
        return Err(ProtocolTransformRejection::CacheControlUnsupported);
    }

    let mut projected = request.clone();
    projected.thinking = project_thinking(request.thinking.as_ref(), source, target)?;
    projected.extensions = project_root_extensions(request, source, target)?;
    if target == ProtocolFormat::AnthropicMessages {
        project_messages_roles(&mut projected)?;
    }
    Ok(projected)
}

fn reject_nested_extensions_and_opaque(
    request: &CanonicalRequest,
) -> Result<(), ProtocolTransformRejection> {
    for message in &request.messages {
        if !message.extensions.is_empty() {
            return Err(ProtocolTransformRejection::UnknownMessageExtensions);
        }
        for content in &message.content {
            match content {
                MessageContent::Text(text) if !text.extensions.is_empty() => {
                    return Err(ProtocolTransformRejection::UnknownContentExtensions);
                }
                MessageContent::ToolCall(call) if !call.extensions.is_empty() => {
                    return Err(ProtocolTransformRejection::UnknownContentExtensions);
                }
                MessageContent::ToolResult(result) if !result.extensions.is_empty() => {
                    return Err(ProtocolTransformRejection::UnknownContentExtensions);
                }
                MessageContent::Reasoning(_) | MessageContent::Opaque(_) => {
                    return Err(ProtocolTransformRejection::OpaqueContent);
                }
                MessageContent::Text(_)
                | MessageContent::ToolCall(_)
                | MessageContent::ToolResult(_) => {}
            }
        }
    }
    if request.tools.iter().any(|tool| !tool.extensions.is_empty()) {
        return Err(ProtocolTransformRejection::UnknownToolDefinitionExtensions);
    }
    Ok(())
}

fn project_root_extensions(
    request: &CanonicalRequest,
    source: ProtocolFormat,
    target: ProtocolFormat,
) -> Result<RawExtensions, ProtocolTransformRejection> {
    let source_tool_choice = tool_choice_name(source);
    let mut output_limit = None;
    let mut unsupported_messages_effort = false;
    let controls = ToolExecutionConstraints::from_request(request, source)?;
    for (name, raw) in request.extensions.iter() {
        if is_output_limit_for(name, source) {
            if output_limit.replace(raw.clone()).is_some() {
                return Err(ProtocolTransformRejection::OutputLimitCollision);
            }
        } else if source == ProtocolFormat::AnthropicMessages
            && target == ProtocolFormat::OpenAiResponses
            && name == crate::MESSAGES_CONTEXT_MANAGEMENT
        {
            // The complete closed policy/history predicate was checked before projection.
        } else if source == ProtocolFormat::AnthropicMessages
            && target == ProtocolFormat::OpenAiResponses
            && name == "anthropic.messages.output_config"
            && serde_json::from_str::<RawExtensions>(raw.get()).is_ok_and(|fields| {
                fields.iter().count() == 1
                    && fields
                        .get("effort")
                        .is_some_and(|effort| serde_json::from_str::<String>(effort.get()).is_ok())
            })
        {
            // Keep inspecting every root member; unknown members must retain their rejection.
            unsupported_messages_effort = true;
        } else if name == source_tool_choice
            || source != ProtocolFormat::AnthropicMessages
                && name == tool_controls::parallel_name(source)
        {
            // Validated controls are mapped below as one exact selection/parallel constraint.
        } else {
            if matches!(
                name,
                CHAT_OUTPUT_LIMIT
                    | CHAT_LEGACY_OUTPUT_LIMIT
                    | RESPONSES_OUTPUT_LIMIT
                    | MESSAGES_OUTPUT_LIMIT
            ) {
                return Err(ProtocolTransformRejection::OutputLimitCollision);
            }
            return Err(ProtocolTransformRejection::UnknownRequestExtensions);
        }
    }

    if unsupported_messages_effort {
        if let Some(raw) = &output_limit {
            validate_output_limit(raw)?;
        }
        return Err(ProtocolTransformRejection::MessagesEffortUnsupported);
    }

    let mut projected = RawExtensions::default();
    match output_limit {
        Some(raw) => {
            validate_output_limit(&raw)?;
            projected
                .try_insert(output_limit_name(target), raw)
                .map_err(|_| ProtocolTransformRejection::OutputLimitCollision)?;
        }
        None if target == ProtocolFormat::AnthropicMessages => {
            return Err(ProtocolTransformRejection::OutputLimitMissing);
        }
        None => {}
    }
    if let Some(choice) = controls.mapped_choice(target) {
        let mapped = RawJson::from_json_string(choice.to_string())
            .map_err(|_| ProtocolTransformRejection::UnknownRequestExtensions)?;
        projected
            .try_insert(tool_choice_name(target), mapped)
            .map_err(|_| ProtocolTransformRejection::UnknownRequestExtensions)?;
    }
    if target != ProtocolFormat::AnthropicMessages
        && let Some(parallel) = controls.parallel
    {
        projected
            .try_insert(
                tool_controls::parallel_name(target),
                RawJson::from_json_string(parallel.to_string())
                    .map_err(|_| ProtocolTransformRejection::UnknownRequestExtensions)?,
            )
            .map_err(|_| ProtocolTransformRejection::UnknownRequestExtensions)?;
    }
    Ok(projected)
}

const fn output_limit_name(protocol: ProtocolFormat) -> &'static str {
    match protocol {
        ProtocolFormat::OpenAiChatCompletions => CHAT_OUTPUT_LIMIT,
        ProtocolFormat::OpenAiResponses => RESPONSES_OUTPUT_LIMIT,
        ProtocolFormat::AnthropicMessages => MESSAGES_OUTPUT_LIMIT,
        ProtocolFormat::GeminiGenerateContent => "gemini.max_completion_tokens",
    }
}

fn is_output_limit_for(name: &str, protocol: ProtocolFormat) -> bool {
    name == output_limit_name(protocol)
        || protocol == ProtocolFormat::OpenAiChatCompletions && name == CHAT_LEGACY_OUTPUT_LIMIT
}

fn validate_output_limit(raw: &RawJson) -> Result<(), ProtocolTransformRejection> {
    match serde_json::from_str::<Value>(raw.get()) {
        Ok(Value::Number(value)) if value.as_u64().is_some_and(|value| value > 0) => Ok(()),
        _ => Err(ProtocolTransformRejection::OutputLimitInvalid),
    }
}

fn project_messages_roles(
    request: &mut CanonicalRequest,
) -> Result<(), ProtocolTransformRejection> {
    for (position, message) in request.messages.iter_mut().enumerate() {
        if message.role.0 == "developer" {
            if position != 0 {
                return Err(ProtocolTransformRejection::IncompatibleRole);
            }
            message.role = MessageRole("system".to_owned());
        }
    }
    Ok(())
}

fn project_thinking(
    thinking: Option<&Thinking>,
    source: ProtocolFormat,
    target: ProtocolFormat,
) -> Result<Option<Thinking>, ProtocolTransformRejection> {
    let Some(thinking) = thinking else {
        return Ok(None);
    };
    if !thinking.extensions.is_empty() {
        return Err(ProtocolTransformRejection::ThinkingUnsupported);
    }
    let effort = match (source, target, thinking.effort.as_str()) {
        (ProtocolFormat::OpenAiChatCompletions, ProtocolFormat::OpenAiResponses, effort)
        | (ProtocolFormat::OpenAiResponses, ProtocolFormat::OpenAiChatCompletions, effort) => {
            effort
        }
        (_, ProtocolFormat::AnthropicMessages, "none") => "disabled",
        (ProtocolFormat::AnthropicMessages, _, "disabled") => "none",
        // A numeric budget and a qualitative effort have no lossless conversion. In particular,
        // adaptive/auto are not a promise of equal provider work and are never bucketed here.
        _ => return Err(ProtocolTransformRejection::ThinkingUnsupported),
    };
    Ok(Some(Thinking {
        effort: ThinkingEffort::try_new(effort)
            .map_err(|_| ProtocolTransformRejection::ThinkingUnsupported)?,
        extensions: RawExtensions::default(),
    }))
}

fn canonical_rejection(
    request: &CanonicalRequest,
    target: ProtocolFormat,
) -> Result<(), ProtocolTransformRejection> {
    validate_target_root_extensions(request, target)?;
    validate_target_body(request, target)
}

// Native forwarding can carry unknown content, but known history still has the
// same role, identity and signature requirements as canonical encoding.
fn validate_native_known_content(
    request: &CanonicalRequest,
    target: ProtocolFormat,
) -> Result<(), ProtocolTransformRejection> {
    for message in &request.messages {
        for content in &message.content {
            if let MessageContent::Opaque(opaque) = content {
                let value: Value = serde_json::from_str(opaque.raw().get())
                    .map_err(|_| ProtocolTransformRejection::OpaqueContent)?;
                if target == ProtocolFormat::AnthropicMessages
                    && matches!(
                        value.get("type").and_then(Value::as_str),
                        Some("thinking" | "redacted_thinking")
                    )
                    && (message.role.0 != "assistant"
                        || !valid_anthropic_thinking_history(opaque.raw()))
                {
                    return Err(ProtocolTransformRejection::OpaqueContent);
                }
            } else if matches!(content, MessageContent::Reasoning(_)) {
                validate_target_content(content, &message.role.0, target)?;
            }
        }
    }
    Ok(())
}

fn validate_target_body(
    request: &CanonicalRequest,
    target: ProtocolFormat,
) -> Result<(), ProtocolTransformRejection> {
    // Responses cache controls are typed, losslessly retained fields when the target is still
    // Responses. Cross-protocol projection rejects them earlier in `project_cross_protocol`, and
    // Chat/Messages targets continue to fail closed here.
    if target == ProtocolFormat::OpenAiChatCompletions
        && (request.prompt_cache_key.is_some() || request.prompt_cache_retention.is_some())
        || target == ProtocolFormat::AnthropicMessages && request.prompt_cache_key.is_some()
    {
        return Err(ProtocolTransformRejection::CacheControlUnsupported);
    }
    if request.messages.is_empty() {
        return Err(ProtocolTransformRejection::IncompatibleRole);
    }

    for (position, message) in request.messages.iter().enumerate() {
        validate_target_message_extensions(message, target)?;
        for content in &message.content {
            validate_target_content(content, &message.role.0, target)?;
        }
        if !target_supports_role(target, &message.role.0) {
            return Err(ProtocolTransformRejection::IncompatibleRole);
        }
        validate_target_message(message, position, target)?;
    }

    for tool in &request.tools {
        if !(tool.extensions.is_empty()
            || target == ProtocolFormat::AnthropicMessages
                && tool.extensions.iter().all(|extension| {
                    extension.0 == "anthropic.cache_control"
                        && valid_anthropic_text_extension(extension)
                })
            || tool.extensions.iter().all(|(key, raw)| {
                key == match target {
                    ProtocolFormat::OpenAiChatCompletions => "openai.chat.tool.strict",
                    ProtocolFormat::OpenAiResponses => "strict",
                    ProtocolFormat::AnthropicMessages => "anthropic.strict",
                    ProtocolFormat::GeminiGenerateContent => "gemini.strict",
                } && serde_json::from_str::<Value>(raw.get()).is_ok_and(|value| value.is_boolean())
            }))
        {
            return Err(ProtocolTransformRejection::UnknownToolDefinitionExtensions);
        }
        if tool.name.is_empty()
            || !serde_json::from_str::<Value>(tool.input_schema.get())
                .is_ok_and(|value| value.is_object())
        {
            return Err(ProtocolTransformRejection::ToolHistoryUnsupported);
        }
    }

    validate_target_thinking(request.thinking.as_ref(), target)
}

fn validate_target_content(
    content: &MessageContent,
    role: &str,
    target: ProtocolFormat,
) -> Result<(), ProtocolTransformRejection> {
    match content {
        MessageContent::Text(text)
            if !(text.extensions.is_empty()
                || target == ProtocolFormat::OpenAiResponses
                    && role == "assistant"
                    && text.extensions.iter().all(|(key, raw)| {
                        serde_json::from_str::<Value>(raw.get()).is_ok_and(|value| match key {
                            "annotations" => value.as_array().is_some_and(|items| {
                                items.len() <= 64
                                    && items.iter().all(|item| {
                                        matches!(
                                            item.get("type").and_then(Value::as_str),
                                            Some(
                                                "url_citation"
                                                    | "file_citation"
                                                    | "container_file_citation"
                                                    | "file_path"
                                            )
                                        )
                                    })
                            }),
                            "logprobs" => {
                                value.is_null() || value.as_array().is_some_and(Vec::is_empty)
                            }
                            _ => false,
                        })
                    })
                || target == ProtocolFormat::AnthropicMessages
                    && text.extensions.iter().all(valid_anthropic_text_extension)) =>
        {
            return Err(ProtocolTransformRejection::UnknownContentExtensions);
        }
        MessageContent::Opaque(content)
            if !(target == ProtocolFormat::OpenAiResponses
                && role == "assistant"
                && protocol_openai_responses::web_search::history_item(
                    &MessageContent::Opaque(content.clone()),
                )
                .is_ok_and(|v| v.is_some())
                || target == ProtocolFormat::AnthropicMessages
                    && role == "assistant"
                    && valid_anthropic_thinking_history(content.raw())) =>
        {
            return Err(ProtocolTransformRejection::OpaqueContent);
        }
        MessageContent::Reasoning(_) if target != ProtocolFormat::OpenAiResponses => {
            return Err(ProtocolTransformRejection::ThinkingUnsupported);
        }
        MessageContent::ToolCall(call)
            if !(call.extensions.is_empty()
                || target == ProtocolFormat::OpenAiResponses
                    && call.extensions.iter().all(|(key, value)| {
                        serde_json::from_str::<serde_json::Value>(value.get()).is_ok_and(|value| {
                            match key {
                                "id" => valid_responses_item_id(&value),
                                "status" => value.as_str() == Some("completed"),
                                "namespace" => {
                                    value.is_null()
                                        || value
                                            .as_str()
                                            .is_some_and(|v| !v.is_empty() && v.len() <= 64)
                                }
                                _ => false,
                            }
                        })
                    })) =>
        {
            return Err(ProtocolTransformRejection::UnknownContentExtensions);
        }
        MessageContent::ToolResult(result)
            if !(result.extensions.is_empty()
                || target == ProtocolFormat::OpenAiResponses
                    && result.extensions.iter().all(|(key, raw)| match key {
                        "id" => serde_json::from_str::<Value>(raw.get())
                            .is_ok_and(|value| valid_responses_item_id(&value)),
                        "name" | "namespace" => {
                            protocol_openai_responses::optional_tool_identity_member(
                                &result.extensions,
                                key,
                            )
                            .is_ok()
                        }
                        _ => false,
                    })) =>
        {
            return Err(ProtocolTransformRejection::UnknownContentExtensions);
        }
        MessageContent::Opaque(_)
        | MessageContent::Reasoning(_)
        | MessageContent::Text(_)
        | MessageContent::ToolCall(_)
        | MessageContent::ToolResult(_) => {}
    }
    Ok(())
}

fn validate_target_message_extensions(
    message: &gateway_core::CanonicalMessage,
    target: ProtocolFormat,
) -> Result<(), ProtocolTransformRejection> {
    if message.extensions.is_empty()
        || target == ProtocolFormat::OpenAiResponses
            && matches!(message.role.0.as_str(), "user" | "developer" | "system")
            && protocol_openai_responses::input_message_ids::validate_message(message).is_ok()
            && message.extensions.get("id").is_some()
        || target == ProtocolFormat::OpenAiResponses
            && message.role.0 == "assistant"
            && message.extensions.iter().all(|(key, raw)| {
                let Ok(value) = serde_json::from_str::<Value>(raw.get()) else {
                    return false;
                };
                match key {
                    "id" => valid_responses_item_id(&value),
                    "status" => value.as_str() == Some("completed"),
                    "phase" => matches!(value.as_str(), Some("commentary" | "final_answer")),
                    _ => false,
                }
            })
        || target == ProtocolFormat::OpenAiChatCompletions
            && message.role.0 == "assistant"
            && message.extensions.iter().all(|(key, raw)| {
                key == "openai.chat.message.reasoning_content"
                    && serde_json::from_str::<Value>(raw.get()).is_ok_and(|value| value.is_string())
            })
    {
        Ok(())
    } else {
        Err(ProtocolTransformRejection::UnknownMessageExtensions)
    }
}

fn valid_anthropic_text_extension((key, raw): (&str, &RawJson)) -> bool {
    let Ok(value) = serde_json::from_str::<Value>(raw.get()) else {
        return false;
    };
    match key {
        "anthropic.citations" => value.as_array().is_some_and(|items| {
            items.len() <= 64
                && items.iter().all(|item| {
                    matches!(
                        item.get("type").and_then(Value::as_str),
                        Some(
                            "char_location"
                                | "page_location"
                                | "content_block_location"
                                | "web_search_result_location"
                                | "search_result_location"
                        )
                    )
                })
        }),
        "anthropic.cache_control" => value.as_object().is_some_and(|value| {
            value.get("type").and_then(Value::as_str) == Some("ephemeral")
                && value
                    .keys()
                    .all(|key| matches!(key.as_str(), "type" | "ttl"))
                && value
                    .get("ttl")
                    .is_none_or(|value| matches!(value.as_str(), Some("5m" | "1h")))
        }),
        _ => false,
    }
}

fn valid_anthropic_thinking_history(raw: &RawJson) -> bool {
    let Ok(value) = serde_json::from_str::<Value>(raw.get()) else {
        return false;
    };
    let Some(value) = value.as_object() else {
        return false;
    };
    match value.get("type").and_then(Value::as_str) {
        Some("thinking") => {
            value.len() == 3
                && value.get("thinking").is_some_and(Value::is_string)
                && value
                    .get("signature")
                    .and_then(Value::as_str)
                    .is_some_and(|value| !value.is_empty())
        }
        Some("redacted_thinking") => {
            value.len() == 2
                && value
                    .get("data")
                    .and_then(Value::as_str)
                    .is_some_and(|value| !value.is_empty())
        }
        _ => false,
    }
}

fn valid_responses_item_id(value: &serde_json::Value) -> bool {
    protocol_openai_responses::input_message_ids::valid_item_id(value)
}

fn validate_target_root_extensions(
    request: &CanonicalRequest,
    target: ProtocolFormat,
) -> Result<(), ProtocolTransformRejection> {
    let expected_output_limit = output_limit_name(target);
    let expected_tool_choice = tool_choice_name(target);
    let mut has_output_limit = false;
    for (name, raw) in request.extensions.iter() {
        if matches!(
            name.strip_prefix(compatibility::root_prefix(target)),
            Some("speed" | "service_tier")
        ) && !serde_json::from_str::<Value>(raw.get()).is_ok_and(|v| v.is_string())
        {
            return Err(ProtocolTransformRejection::UnknownRequestExtensions);
        }
        if is_output_limit_for(name, target) {
            if has_output_limit {
                return Err(ProtocolTransformRejection::OutputLimitCollision);
            }
            has_output_limit = true;
            validate_output_limit(raw)?;
        } else if name == expected_tool_choice {
            ToolExecutionConstraints::from_request(request, target)?;
        } else if target != ProtocolFormat::AnthropicMessages
            && name == tool_controls::parallel_name(target)
        {
            if !serde_json::from_str::<Value>(raw.get()).is_ok_and(|value| value.is_boolean()) {
                return Err(ProtocolTransformRejection::UnknownRequestExtensions);
            }
        } else if target == ProtocolFormat::OpenAiResponses
            && name == protocol_openai_responses::RESPONSES_TOOLS
        {
            protocol_openai_responses::ResponsesToolSet::from_request(request)
                .map_err(|_| ProtocolTransformRejection::UnknownToolDefinitionExtensions)?;
        } else if target == ProtocolFormat::OpenAiResponses && name == "openai.responses.reasoning"
        {
            // A summary request with no effort is distinct from an explicit Thinking effort.
            // Both representations together would invent precedence and must fail closed.
            // RawExtensions' map deserializer rejects duplicate names before Value can merge
            // them. The sole admitted value is a string, so no unchecked nested object remains.
            let valid = serde_json::from_str::<RawExtensions>(raw.get()).is_ok_and(|fields| {
                fields.iter().count() == 1
                    && fields.get("summary").is_some_and(|summary| {
                        serde_json::from_str::<Value>(summary.get()).is_ok_and(|value| {
                            matches!(value.as_str(), Some("auto" | "concise" | "detailed"))
                        })
                    })
            });
            if request.thinking.is_some() || !valid {
                return Err(ProtocolTransformRejection::ThinkingUnsupported);
            }
        } else if target == ProtocolFormat::OpenAiResponses && name == "openai.responses.include" {
            // Pi requests encrypted reasoning alongside summaries. Keep the reviewed selector
            // intact for the Responses builder; other output expansions remain unsupported.
            let valid = serde_json::from_str::<Value>(raw.get()).is_ok_and(|value| {
                value.as_array().is_some_and(|items| {
                    items
                        .iter()
                        .all(|item| item.as_str() == Some("reasoning.encrypted_content"))
                })
            });
            if !valid {
                return Err(ProtocolTransformRejection::UnknownRequestExtensions);
            }
        } else if target == ProtocolFormat::AnthropicMessages
            && name == "anthropic.messages.output_config"
        {
            let valid = serde_json::from_str::<RawExtensions>(raw.get()).is_ok_and(|fields| {
                fields
                    .get("effort")
                    .is_none_or(|effort| serde_json::from_str::<String>(effort.get()).is_ok())
            });
            if !valid {
                return Err(ProtocolTransformRejection::ThinkingUnsupported);
            }
        } else if name.starts_with(compatibility::root_prefix(target))
            && name != gateway_core::CODEX_CLIENT_METADATA
        {
            // The target builder preserves native root options, including future vendor
            // options. Collision and transport-owned fields remain the builder's boundary.
        } else {
            if matches!(
                name,
                CHAT_OUTPUT_LIMIT
                    | CHAT_LEGACY_OUTPUT_LIMIT
                    | RESPONSES_OUTPUT_LIMIT
                    | MESSAGES_OUTPUT_LIMIT
            ) {
                return Err(ProtocolTransformRejection::OutputLimitCollision);
            }
            return Err(ProtocolTransformRejection::UnknownRequestExtensions);
        }
    }
    if target == ProtocolFormat::AnthropicMessages
        && request.extensions.get(expected_output_limit).is_none()
    {
        return Err(ProtocolTransformRejection::OutputLimitMissing);
    }
    Ok(())
}

const fn tool_choice_name(protocol: ProtocolFormat) -> &'static str {
    match protocol {
        ProtocolFormat::OpenAiChatCompletions => CHAT_TOOL_CHOICE,
        ProtocolFormat::OpenAiResponses => RESPONSES_TOOL_CHOICE,
        ProtocolFormat::AnthropicMessages => MESSAGES_TOOL_CHOICE,
        ProtocolFormat::GeminiGenerateContent => "gemini.tool_choice",
    }
}

fn validate_target_thinking(
    thinking: Option<&Thinking>,
    target: ProtocolFormat,
) -> Result<(), ProtocolTransformRejection> {
    let Some(thinking) = thinking else {
        return Ok(());
    };
    match target {
        ProtocolFormat::OpenAiChatCompletions
        | ProtocolFormat::OpenAiResponses
        | ProtocolFormat::GeminiGenerateContent => {
            if !thinking.extensions.iter().all(|(name, raw)| {
                target == ProtocolFormat::OpenAiResponses
                    && name == "summary"
                    && serde_json::from_str::<Value>(raw.get()).is_ok_and(|value| {
                        matches!(value.as_str(), Some("auto" | "concise" | "detailed"))
                    })
            }) {
                return Err(ProtocolTransformRejection::ThinkingUnsupported);
            }
            match thinking.effort.as_str() {
                "none" | "auto" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max" => Ok(()),
                _ => Err(ProtocolTransformRejection::ThinkingUnsupported),
            }
        }
        ProtocolFormat::AnthropicMessages => {
            let budget = thinking.extensions.get(ANTHROPIC_THINKING_BUDGET);
            if thinking.extensions.iter().any(|(name, raw)| {
                name != ANTHROPIC_THINKING_BUDGET
                    && !(name == "anthropic.thinking.display"
                        && serde_json::from_str::<String>(raw.get()).is_ok())
            }) || !matches!(
                (thinking.effort.as_str(), budget),
                ("disabled" | "between_tools" | "adaptive", None) | ("enabled", Some(_))
            ) || budget.is_some_and(|raw| {
                !serde_json::from_str::<Value>(raw.get())
                    .is_ok_and(|value| value.as_u64().is_some_and(|value| value > 0))
            }) {
                return Err(ProtocolTransformRejection::ThinkingUnsupported);
            }
            Ok(())
        }
    }
}

fn validate_target_message(
    message: &gateway_core::CanonicalMessage,
    position: usize,
    target: ProtocolFormat,
) -> Result<(), ProtocolTransformRejection> {
    let reasoning_only_chat = target == ProtocolFormat::OpenAiChatCompletions
        && message.role.0 == "assistant"
        && message
            .extensions
            .get("openai.chat.message.reasoning_content")
            .is_some_and(|raw| {
                serde_json::from_str::<Value>(raw.get())
                    .is_ok_and(|value| value.as_str().is_some_and(|text| !text.is_empty()))
            });
    if message.content.is_empty() && !reasoning_only_chat {
        return Err(ProtocolTransformRejection::IncompatibleRole);
    }
    let role = message.role.0.as_str();
    match target {
        ProtocolFormat::OpenAiChatCompletions | ProtocolFormat::GeminiGenerateContent => match role
        {
            "system" | "developer" | "user"
                if matches!(message.content.as_slice(), [MessageContent::Text(_)]) => {}
            "assistant" if valid_assistant_tool_history(&message.content, target) => {}
            "tool" if valid_tool_result_message(&message.content, target) => {}
            _ => return Err(ProtocolTransformRejection::ToolHistoryUnsupported),
        },
        ProtocolFormat::OpenAiResponses => {
            if !valid_responses_content(role, &message.content) {
                return Err(ProtocolTransformRejection::ToolHistoryUnsupported);
            }
        }
        ProtocolFormat::AnthropicMessages => {
            if role == "system" && position != 0 {
                return Err(ProtocolTransformRejection::IncompatibleRole);
            }
            if role == "tool" && !valid_tool_result_message(&message.content, target) {
                return Err(ProtocolTransformRejection::ToolHistoryUnsupported);
            }
            if role == "assistant" && !valid_assistant_tool_history(&message.content, target) {
                return Err(ProtocolTransformRejection::ToolHistoryUnsupported);
            }
            if matches!(role, "system" | "user")
                && message
                    .content
                    .iter()
                    .any(|part| !matches!(part, MessageContent::Text(_)))
            {
                return Err(ProtocolTransformRejection::ToolHistoryUnsupported);
            }
        }
    }
    Ok(())
}

fn valid_assistant_tool_history(content: &[MessageContent], target: ProtocolFormat) -> bool {
    let mut saw_text = false;
    content.iter().enumerate().all(|(index, part)| match part {
        MessageContent::Text(_) if index == 0 && !saw_text => {
            saw_text = true;
            true
        }
        MessageContent::ToolCall(call) => !call.id.is_empty() && !call.name.is_empty(),
        MessageContent::Text(_) if target == ProtocolFormat::AnthropicMessages => true,
        MessageContent::Opaque(content) if target == ProtocolFormat::AnthropicMessages => {
            valid_anthropic_thinking_history(content.raw())
        }
        _ => false,
    })
}

fn valid_tool_result_message(content: &[MessageContent], target: ProtocolFormat) -> bool {
    let [MessageContent::ToolResult(result)] = content else {
        return false;
    };
    if result.call_id.is_empty() {
        return false;
    }
    match target {
        ProtocolFormat::OpenAiChatCompletions
        | ProtocolFormat::OpenAiResponses
        | ProtocolFormat::GeminiGenerateContent => {
            !result.is_error
                && serde_json::from_str::<Value>(result.output.get()).is_ok_and(|v| v.is_string())
        }
        ProtocolFormat::AnthropicMessages => true,
    }
}

fn valid_responses_content(role: &str, content: &[MessageContent]) -> bool {
    match role {
        "system" | "developer" | "user" => content
            .iter()
            .all(|part| matches!(part, MessageContent::Text(_))),
        "assistant" => {
            content
                .iter()
                .all(|part| matches!(part, MessageContent::Text(_)))
                || matches!(content, [MessageContent::Reasoning(_)])
                || matches!(content, [part] if protocol_openai_responses::web_search::history_item(part).is_ok_and(|v| v.is_some()))
                || valid_assistant_tool_history(content, ProtocolFormat::OpenAiResponses)
        }
        "tool" => valid_tool_result_message(content, ProtocolFormat::OpenAiResponses),
        _ => false,
    }
}

fn target_supports_role(target: ProtocolFormat, role: &str) -> bool {
    match target {
        ProtocolFormat::OpenAiChatCompletions | ProtocolFormat::GeminiGenerateContent => {
            matches!(role, "system" | "developer" | "user" | "assistant" | "tool")
        }
        ProtocolFormat::OpenAiResponses => {
            matches!(role, "system" | "developer" | "user" | "assistant" | "tool")
        }
        ProtocolFormat::AnthropicMessages => {
            matches!(role, "system" | "user" | "assistant" | "tool")
        }
    }
}

fn capability_rejection(
    input: ProtocolTransformInput<'_>,
    request: &CanonicalRequest,
) -> Result<(), ProtocolTransformRejection> {
    let capabilities = input.target_capabilities;
    if input.streaming && !capabilities.supports(SemanticCapability::Streaming) {
        return Err(ProtocolTransformRejection::StreamingUnsupported);
    }

    let has_tools = !request.tools.is_empty()
        || protocol_openai_responses::ResponsesToolSet::from_request(request)
            .map_err(|_| ProtocolTransformRejection::UnknownToolDefinitionExtensions)?
            .is_some_and(|tools| !tools.functions().is_empty())
        || request.messages.iter().any(|message| {
            message.content.iter().any(|content| {
                matches!(
                    content,
                    MessageContent::ToolCall(_) | MessageContent::ToolResult(_)
                )
            })
        });
    if (has_tools || input.requires_parallel_tools)
        && !capabilities.supports(SemanticCapability::Tools)
    {
        return Err(ProtocolTransformRejection::ToolsUnsupported);
    }
    if (has_tools || input.requires_json_schema)
        && !capabilities.supports(SemanticCapability::JsonSchema)
    {
        return Err(ProtocolTransformRejection::JsonSchemaUnsupported);
    }
    if (input.requires_parallel_tools
        || ToolExecutionConstraints::from_request(input.request, input.source)?
            .requires_parallel_tools())
        && !capabilities.supports(SemanticCapability::ParallelTools)
    {
        return Err(ProtocolTransformRejection::ParallelToolsUnsupported);
    }
    let has_reasoning = request.thinking.is_some()
        || request
            .extensions
            .get("openai.responses.reasoning")
            .is_some()
        || request.messages.iter().any(|message| {
            message
                .content
                .iter()
                .any(|part| matches!(part, MessageContent::Reasoning(_)))
        });
    if has_reasoning && !capabilities.supports(SemanticCapability::Reasoning) {
        return Err(ProtocolTransformRejection::ReasoningUnsupported);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use gateway_catalog::{CapabilitySet, SemanticCapability};
    use gateway_core::{
        CanonicalMessage, CanonicalRequest, MessageContent, MessageRole, OpaqueContent,
        RawExtensions, RawJson, TextContent, Thinking, ThinkingEffort, ToolCall, ToolDefinition,
        ToolResult,
    };
    use gateway_protocol::ApiFormat;
    use proptest::prelude::*;
    use protocol_anthropic::ResponseMode as AnthropicResponseMode;
    use protocol_openai_chat::ResponseMode as ChatResponseMode;
    use protocol_openai_responses::ResponseMode as ResponsesResponseMode;
    use provider_anthropic_compatible::{
        AnthropicMessagesApiKey, AnthropicMessagesEndpoint, AnthropicMessagesRequestBuilder,
    };
    use provider_openai_compatible::{
        OpenAiChatCompletionsApiKey, OpenAiChatCompletionsEndpoint,
        OpenAiChatCompletionsRequestBuilder, OpenAiResponsesApiKey, OpenAiResponsesEndpoint,
        OpenAiResponsesRequestBuilder,
    };
    use serde_json::Value;

    use super::{
        NativePayloadAvailability, ProjectedProtocolRequest, ProtocolFormat,
        ProtocolTransformAdmission, ProtocolTransformInput, ProtocolTransformRejection,
        analyze_protocol_transform, project_protocol_request, project_registered_protocol_request,
        protocol_pair_is_publishable, protocol_pair_is_registered,
    };
    use crate::SnapshotTransformMode;

    fn request() -> CanonicalRequest {
        CanonicalRequest {
            model_thinking: None,
            requested_model: "private-model".to_owned(),
            messages: vec![text_message("user", "private prompt")],
            tools: Vec::new(),
            thinking: None,
            prompt_cache_key: None,
            prompt_cache_retention: None,
            extensions: RawExtensions::default(),
        }
    }

    fn text_message(role: &str, text: &str) -> CanonicalMessage {
        CanonicalMessage {
            role: MessageRole(role.to_owned()),
            content: vec![MessageContent::Text(TextContent {
                text: text.to_owned(),
                extensions: RawExtensions::default(),
            })],
            extensions: RawExtensions::default(),
        }
    }

    fn extension() -> Result<RawExtensions, Box<dyn std::error::Error>> {
        let mut extensions = RawExtensions::default();
        extensions.try_insert(
            "vendor.private",
            RawJson::from_json_string(r#"{"private":true}"#.to_owned())?,
        )?;
        Ok(extensions)
    }

    fn with_output_limit(
        mut request: CanonicalRequest,
        protocol: ProtocolFormat,
        value: u64,
    ) -> Result<CanonicalRequest, Box<dyn std::error::Error>> {
        let name = super::output_limit_name(protocol);
        request
            .extensions
            .try_insert(name, RawJson::from_json_string(value.to_string())?)?;
        Ok(request)
    }

    fn capabilities(
        capabilities: impl IntoIterator<Item = SemanticCapability>,
    ) -> Result<CapabilitySet, Box<dyn std::error::Error>> {
        Ok(CapabilitySet::try_new(capabilities)?)
    }

    fn input<'a>(
        request: &'a CanonicalRequest,
        source: ProtocolFormat,
        target: ProtocolFormat,
        mode: SnapshotTransformMode,
        native_payload: NativePayloadAvailability,
        target_capabilities: &'a CapabilitySet,
    ) -> ProtocolTransformInput<'a> {
        ProtocolTransformInput {
            target_service_tier: crate::ServiceTierMapping::Mapped,
            target_model: None,
            source,
            target,
            mode,
            native_payload,
            request,
            streaming: false,
            requires_json_schema: false,
            requires_parallel_tools: false,
            target_capabilities,
        }
    }

    fn assert_rejected(
        admission: ProtocolTransformAdmission,
        expected: ProtocolTransformRejection,
    ) {
        assert_eq!(admission, ProtocolTransformAdmission::Rejected(expected));
    }

    #[test]
    fn endpoint_api_formats_are_exact_and_do_not_infer_unknown_protocols() {
        assert_eq!(
            ProtocolFormat::OpenAiChatCompletions.api_format(),
            "openai/chat-completions"
        );
        assert_eq!(
            ProtocolFormat::from_api_format("openai/chat-completions"),
            Some(ProtocolFormat::OpenAiChatCompletions)
        );
        assert_eq!(
            ProtocolFormat::OpenAiResponses.api_format(),
            "openai/responses"
        );
        assert_eq!(
            ProtocolFormat::OpenAiChatCompletions.as_api_format(),
            ApiFormat::OpenAiChatCompletions
        );
        assert_eq!(
            ProtocolFormat::AnthropicMessages.api_format(),
            "anthropic/messages"
        );
        assert_eq!(
            ProtocolFormat::from_api_format("openai/responses"),
            Some(ProtocolFormat::OpenAiResponses)
        );
        assert_eq!(
            ProtocolFormat::from_api_format("anthropic/messages"),
            Some(ProtocolFormat::AnthropicMessages)
        );
        assert_eq!(ProtocolFormat::from_api_format("openai_responses"), None);
        assert_eq!(
            ProtocolFormat::from_api_format("openai/chat_completions"),
            None
        );
    }

    #[test]
    fn reviewed_registry_publishes_only_the_nine_pairs_with_their_exact_modes() {
        let protocols = [
            ProtocolFormat::OpenAiChatCompletions,
            ProtocolFormat::OpenAiResponses,
            ProtocolFormat::AnthropicMessages,
        ];
        for source in protocols {
            for target in protocols {
                assert!(protocol_pair_is_registered(source, target));
                for mode in [
                    SnapshotTransformMode::Passthrough,
                    SnapshotTransformMode::Canonical,
                    SnapshotTransformMode::LosslessBridge,
                    SnapshotTransformMode::CanonicalBridge,
                ] {
                    assert_eq!(
                        protocol_pair_is_publishable(source, target, mode, &CapabilitySet::empty(),),
                        if mode == SnapshotTransformMode::CanonicalBridge {
                            true
                        } else if source == target {
                            matches!(
                                mode,
                                SnapshotTransformMode::Passthrough
                                    | SnapshotTransformMode::Canonical
                            )
                        } else {
                            mode == SnapshotTransformMode::LosslessBridge
                        },
                    );
                }
            }
        }
    }

    #[test]
    fn chat_response_reasoning_is_admitted_without_lowering_capabilities()
    -> Result<(), Box<dyn std::error::Error>> {
        let request = request();
        let reasoning = capabilities([SemanticCapability::Reasoning])?;
        assert!(
            project_registered_protocol_request(input(
                &request,
                ProtocolFormat::OpenAiChatCompletions,
                ProtocolFormat::OpenAiChatCompletions,
                SnapshotTransformMode::Canonical,
                NativePayloadAvailability::Exact,
                &reasoning,
            ))
            .is_ok(),
        );
        assert!(protocol_pair_is_publishable(
            ProtocolFormat::OpenAiChatCompletions,
            ProtocolFormat::OpenAiChatCompletions,
            SnapshotTransformMode::Canonical,
            &reasoning,
        ));
        Ok(())
    }

    #[test]
    fn protocol_formats_agree_with_the_shared_api_format_table() {
        use gateway_protocol::ApiFormat;

        for format in ApiFormat::ALL {
            let protocol = ProtocolFormat::from_api_format(format.as_str());
            assert_eq!(protocol.map(ProtocolFormat::as_api_format), Some(format));
            assert_eq!(
                protocol.map(ProtocolFormat::api_format),
                Some(format.as_str())
            );
        }
        assert_eq!(
            ProtocolFormat::OpenAiResponses.as_api_format(),
            ApiFormat::OpenAiResponses
        );
        assert_eq!(
            ProtocolFormat::AnthropicMessages.as_api_format(),
            ApiFormat::AnthropicMessages
        );
    }

    #[test]
    fn passthrough_requires_same_protocol_and_an_exact_native_payload()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut request = request();
        request.extensions = extension()?;
        let no_capabilities = CapabilitySet::empty();

        assert_rejected(
            analyze_protocol_transform(input(
                &request,
                ProtocolFormat::OpenAiResponses,
                ProtocolFormat::AnthropicMessages,
                SnapshotTransformMode::Passthrough,
                NativePayloadAvailability::Exact,
                &no_capabilities,
            )),
            ProtocolTransformRejection::PassthroughProtocolMismatch,
        );
        assert_rejected(
            analyze_protocol_transform(input(
                &request,
                ProtocolFormat::OpenAiResponses,
                ProtocolFormat::OpenAiResponses,
                SnapshotTransformMode::Passthrough,
                NativePayloadAvailability::Unavailable,
                &no_capabilities,
            )),
            ProtocolTransformRejection::PassthroughNativePayloadUnavailable,
        );
        assert_rejected(
            analyze_protocol_transform(input(
                &request,
                ProtocolFormat::OpenAiResponses,
                ProtocolFormat::OpenAiResponses,
                SnapshotTransformMode::Passthrough,
                NativePayloadAvailability::Exact,
                &no_capabilities,
            )),
            ProtocolTransformRejection::UnknownRequestExtensions,
        );
        Ok(())
    }

    #[test]
    fn canonical_and_lossless_bridge_enforce_their_topology() {
        let request = request();
        let no_capabilities = CapabilitySet::empty();

        assert_rejected(
            analyze_protocol_transform(input(
                &request,
                ProtocolFormat::OpenAiResponses,
                ProtocolFormat::AnthropicMessages,
                SnapshotTransformMode::Canonical,
                NativePayloadAvailability::Unavailable,
                &no_capabilities,
            )),
            ProtocolTransformRejection::CanonicalProtocolMismatch,
        );
        assert_rejected(
            analyze_protocol_transform(input(
                &request,
                ProtocolFormat::OpenAiResponses,
                ProtocolFormat::OpenAiResponses,
                SnapshotTransformMode::LosslessBridge,
                NativePayloadAvailability::Unavailable,
                &no_capabilities,
            )),
            ProtocolTransformRejection::LosslessBridgeProtocolMatch,
        );
    }

    #[test]
    fn canonical_bridge_supports_native_and_cross_protocol_projection() -> Result<(), Box<dyn Error>>
    {
        let request = request();
        let capabilities = all_capabilities()?;
        for (source, target) in [
            (
                ProtocolFormat::OpenAiResponses,
                ProtocolFormat::OpenAiResponses,
            ),
            (
                ProtocolFormat::OpenAiChatCompletions,
                ProtocolFormat::OpenAiResponses,
            ),
            (
                ProtocolFormat::AnthropicMessages,
                ProtocolFormat::OpenAiResponses,
            ),
        ] {
            assert_eq!(
                analyze_protocol_transform(input(
                    &request,
                    source,
                    target,
                    SnapshotTransformMode::CanonicalBridge,
                    NativePayloadAvailability::Unavailable,
                    &capabilities,
                )),
                ProtocolTransformAdmission::Approved,
            );
        }
        Ok(())
    }

    #[test]
    fn same_protocol_canonical_admits_only_valid_target_tool_choice()
    -> Result<(), Box<dyn std::error::Error>> {
        let all_capabilities = all_capabilities()?;
        for (protocol, raw_choice) in [
            (ProtocolFormat::OpenAiChatCompletions, r#""required""#),
            (ProtocolFormat::OpenAiResponses, r#""required""#),
            (ProtocolFormat::AnthropicMessages, r#"{"type":"any"}"#),
        ] {
            let mut request = request();
            request.tools.push(ToolDefinition {
                name: "private-tool".to_owned(),
                description: None,
                input_schema: RawJson::from_json_string(r#"{"type":"object"}"#.to_owned())?,
                extensions: RawExtensions::default(),
            });
            if protocol == ProtocolFormat::AnthropicMessages {
                request = with_output_limit(request, protocol, 64)?;
            }
            request.extensions.try_insert(
                super::tool_choice_name(protocol),
                RawJson::from_json_string(raw_choice.to_owned())?,
            )?;

            let projected = canonical_projection(project_protocol_request(input(
                &request,
                protocol,
                protocol,
                SnapshotTransformMode::Canonical,
                NativePayloadAvailability::Unavailable,
                &all_capabilities,
            )))?;
            assert_eq!(projected, request);
            let body = match protocol {
                ProtocolFormat::GeminiGenerateContent => {
                    return Err("Gemini is tested independently".into());
                }
                ProtocolFormat::OpenAiChatCompletions => {
                    OpenAiChatCompletionsRequestBuilder::build(
                        &OpenAiChatCompletionsEndpoint::try_new(
                            "https://relay.example",
                            "/v1/chat/completions",
                        )?,
                        &OpenAiChatCompletionsApiKey::try_new("secret")?,
                        "upstream-model",
                        &projected,
                        ChatResponseMode::NonStreaming,
                    )?
                    .body()
                    .to_vec()
                }
                ProtocolFormat::OpenAiResponses => OpenAiResponsesRequestBuilder::build(
                    &OpenAiResponsesEndpoint::try_new("https://relay.example", "/v1/responses")?,
                    &OpenAiResponsesApiKey::try_new("secret")?,
                    "upstream-model",
                    &projected,
                    ResponsesResponseMode::NonStreaming,
                )?
                .body()
                .to_vec(),
                ProtocolFormat::AnthropicMessages => AnthropicMessagesRequestBuilder::build(
                    &AnthropicMessagesEndpoint::try_new("https://relay.example", "/v1/messages")?,
                    &AnthropicMessagesApiKey::try_new("secret")?,
                    "upstream-model",
                    &projected,
                    AnthropicResponseMode::NonStreaming,
                )?
                .body()
                .to_vec(),
            };
            let wire: serde_json::Value = serde_json::from_slice(&body)?;
            assert_eq!(
                wire.get("tool_choice"),
                Some(&serde_json::from_str(raw_choice)?)
            );
        }
        Ok(())
    }

    #[test]
    fn summary_only_duplicate_keys_are_rejected_by_router_in_every_mode()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut request = protocol_openai_responses::decode_request(
            r#"{"model":"m","input":"direct Canonical boundary"}"#,
        )?
        .request;
        request.extensions.try_insert(
            "openai.responses.reasoning",
            RawJson::from_json_string(r#"{"summary":"auto","summary":"detailed"}"#.to_owned())?,
        )?;
        let capabilities = all_capabilities()?;
        for mode in [
            SnapshotTransformMode::Canonical,
            SnapshotTransformMode::CanonicalBridge,
            SnapshotTransformMode::Passthrough,
        ] {
            assert_eq!(
                project_protocol_request(input(
                    &request,
                    ProtocolFormat::OpenAiResponses,
                    ProtocolFormat::OpenAiResponses,
                    mode,
                    NativePayloadAvailability::Exact,
                    &capabilities
                )),
                Err(ProtocolTransformRejection::ThinkingUnsupported)
            );
        }
        Ok(())
    }

    #[test]
    fn summary_only_reasoning_keeps_effort_absent_and_requires_native_reasoning_capability()
    -> Result<(), Box<dyn std::error::Error>> {
        let capabilities = all_capabilities()?;
        let without_reasoning = CapabilitySet::try_new([SemanticCapability::Streaming])?;
        for summary in ["auto", "concise", "detailed"] {
            let decoded = protocol_openai_responses::decode_request(
                &serde_json::json!({"model":"m","input":"summary control","reasoning":{"summary":summary}}).to_string(),
            )?;
            assert!(decoded.request.thinking.is_none());
            for mode in [
                SnapshotTransformMode::Canonical,
                SnapshotTransformMode::CanonicalBridge,
                SnapshotTransformMode::Passthrough,
            ] {
                let projected = project_protocol_request(input(
                    &decoded.request,
                    ProtocolFormat::OpenAiResponses,
                    ProtocolFormat::OpenAiResponses,
                    mode,
                    NativePayloadAvailability::Exact,
                    &capabilities,
                ))?;
                if let ProjectedProtocolRequest::Canonical(projected) = projected {
                    assert_eq!(projected, decoded.request);
                    let outbound = OpenAiResponsesRequestBuilder::build(
                        &OpenAiResponsesEndpoint::try_new(
                            "https://relay.example",
                            "/v1/responses",
                        )?,
                        &OpenAiResponsesApiKey::try_new("synthetic-secret")?,
                        "m",
                        &projected,
                        decoded.mode,
                    )?;
                    let wire: Value = serde_json::from_slice(outbound.body())?;
                    assert_eq!(wire["reasoning"], serde_json::json!({"summary":summary}));
                    assert!(wire["reasoning"].get("effort").is_none());
                }
                assert_eq!(
                    project_protocol_request(input(
                        &decoded.request,
                        ProtocolFormat::OpenAiResponses,
                        ProtocolFormat::OpenAiResponses,
                        mode,
                        NativePayloadAvailability::Exact,
                        &without_reasoning
                    )),
                    Err(ProtocolTransformRejection::ReasoningUnsupported)
                );
            }
            for target in [
                ProtocolFormat::OpenAiChatCompletions,
                ProtocolFormat::AnthropicMessages,
            ] {
                assert!(
                    project_protocol_request(input(
                        &decoded.request,
                        ProtocolFormat::OpenAiResponses,
                        target,
                        SnapshotTransformMode::LosslessBridge,
                        NativePayloadAvailability::Exact,
                        &capabilities
                    ))
                    .is_err()
                );
            }
            let mut collision = decoded.request;
            collision.thinking = Some(Thinking {
                effort: ThinkingEffort::try_new("high")?,
                extensions: RawExtensions::default(),
            });
            assert_eq!(
                project_protocol_request(input(
                    &collision,
                    ProtocolFormat::OpenAiResponses,
                    ProtocolFormat::OpenAiResponses,
                    SnapshotTransformMode::Canonical,
                    NativePayloadAvailability::Exact,
                    &capabilities
                )),
                Err(ProtocolTransformRejection::ThinkingUnsupported)
            );
            assert!(
                OpenAiResponsesRequestBuilder::build(
                    &OpenAiResponsesEndpoint::try_new("https://relay.example", "/v1/responses")?,
                    &OpenAiResponsesApiKey::try_new("synthetic-secret")?,
                    "m",
                    &collision,
                    decoded.mode
                )
                .is_err()
            );
        }
        Ok(())
    }

    #[test]
    fn pi_responses_reasoning_controls_survive_projection_and_encoding()
    -> Result<(), Box<dyn std::error::Error>> {
        let decoded = protocol_openai_responses::decode_request(include_str!(
            "../../../tests/fixtures/openai-responses/request-pi-reasoning.json"
        ))?;
        let capabilities = all_capabilities()?;
        for mode in [
            SnapshotTransformMode::Canonical,
            SnapshotTransformMode::CanonicalBridge,
        ] {
            let mut transform = input(
                &decoded.request,
                ProtocolFormat::OpenAiResponses,
                ProtocolFormat::OpenAiResponses,
                mode,
                NativePayloadAvailability::Exact,
                &capabilities,
            );
            transform.streaming = true;
            let ProjectedProtocolRequest::Canonical(projected) =
                project_registered_protocol_request(transform)?
            else {
                return Err("Pi request must use the typed Responses builder".into());
            };
            assert_eq!(projected, decoded.request);
            let outbound = OpenAiResponsesRequestBuilder::build(
                &OpenAiResponsesEndpoint::try_new("https://relay.example", "/v1/responses")?,
                &OpenAiResponsesApiKey::try_new("synthetic-secret")?,
                "grok-4.5",
                &projected,
                decoded.mode,
            )?;
            let wire: Value = serde_json::from_slice(outbound.body())?;
            assert_eq!(
                wire["reasoning"],
                serde_json::json!({"effort":"low","summary":"auto"})
            );
            assert_eq!(
                wire["include"],
                serde_json::json!(["reasoning.encrypted_content"])
            );
            assert_eq!(wire["tools"][0]["name"], "read");
        }
        Ok(())
    }

    #[test]
    fn pi_responses_continuation_survives_projection_and_encoding()
    -> Result<(), Box<dyn std::error::Error>> {
        let decoded = protocol_openai_responses::decode_request(include_str!(
            "../../../tests/fixtures/openai-responses/request-pi-continuation.json"
        ))?;
        let capabilities = all_capabilities()?;
        for mode in [
            SnapshotTransformMode::Canonical,
            SnapshotTransformMode::CanonicalBridge,
        ] {
            let mut transform = input(
                &decoded.request,
                ProtocolFormat::OpenAiResponses,
                ProtocolFormat::OpenAiResponses,
                mode,
                NativePayloadAvailability::Exact,
                &capabilities,
            );
            transform.streaming = true;
            let ProjectedProtocolRequest::Canonical(projected) =
                project_registered_protocol_request(transform)?
            else {
                return Err("Pi request must use the typed Responses builder".into());
            };
            assert_eq!(projected, decoded.request);
            let outbound = OpenAiResponsesRequestBuilder::build(
                &OpenAiResponsesEndpoint::try_new("https://relay.example", "/v1/responses")?,
                &OpenAiResponsesApiKey::try_new("synthetic-secret")?,
                "grok-4.5",
                &projected,
                decoded.mode,
            )?;
            let wire: Value = serde_json::from_slice(outbound.body())?;
            assert_eq!(
                wire["reasoning"],
                serde_json::json!({"effort":"low","summary":"auto"})
            );
            assert_eq!(
                wire["include"],
                serde_json::json!(["reasoning.encrypted_content"])
            );
            let mut source: Value = serde_json::from_str(include_str!(
                "../../../tests/fixtures/openai-responses/request-pi-continuation.json"
            ))?;
            // The typed wire builder upgrades legacy content-only history for native Responses.
            source["input"][1]["summary"] = serde_json::json!([]);
            assert_eq!(wire["input"][1], source["input"][1]);
            assert_eq!(wire["input"][2], source["input"][2]);
            assert_eq!(wire["input"][3], source["input"][3]);
            for target in [
                ProtocolFormat::OpenAiChatCompletions,
                ProtocolFormat::AnthropicMessages,
            ] {
                assert!(
                    project_registered_protocol_request(input(
                        &decoded.request,
                        ProtocolFormat::OpenAiResponses,
                        target,
                        mode,
                        NativePayloadAvailability::Exact,
                        &capabilities,
                    ))
                    .is_err()
                );
            }
            let mut history_only = decoded.request.clone();
            history_only.thinking = None;
            let without_reasoning = CapabilitySet::try_new([
                SemanticCapability::Tools,
                SemanticCapability::JsonSchema,
                SemanticCapability::Streaming,
            ])?;
            assert!(
                project_registered_protocol_request(input(
                    &history_only,
                    ProtocolFormat::OpenAiResponses,
                    ProtocolFormat::OpenAiResponses,
                    mode,
                    NativePayloadAvailability::Exact,
                    &without_reasoning,
                ))
                .is_err()
            );
        }
        Ok(())
    }

    #[test]
    fn responses_reasoning_controls_keep_unknown_values_and_bridges_rejected()
    -> Result<(), Box<dyn std::error::Error>> {
        let capabilities = all_capabilities()?;
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/openai-responses/request-pi-reasoning.json"
        ))?;
        for include in [
            serde_json::json!(null),
            serde_json::json!("reasoning.encrypted_content"),
            serde_json::json!(["unknown"]),
            serde_json::json!(["reasoning.encrypted_content", 1]),
        ] {
            let mut body = fixture.clone();
            body["include"] = include;
            let decoded = protocol_openai_responses::decode_request(&body.to_string())?;
            assert_eq!(
                project_protocol_request(input(
                    &decoded.request,
                    ProtocolFormat::OpenAiResponses,
                    ProtocolFormat::OpenAiResponses,
                    SnapshotTransformMode::CanonicalBridge,
                    NativePayloadAvailability::Exact,
                    &capabilities,
                )),
                Err(ProtocolTransformRejection::UnknownRequestExtensions)
            );
        }
        for summary in [
            serde_json::json!(null),
            serde_json::json!(true),
            serde_json::json!("unknown"),
        ] {
            let mut body = fixture.clone();
            body["reasoning"]["summary"] = summary;
            let decoded = protocol_openai_responses::decode_request(&body.to_string())?;
            assert_eq!(
                project_protocol_request(input(
                    &decoded.request,
                    ProtocolFormat::OpenAiResponses,
                    ProtocolFormat::OpenAiResponses,
                    SnapshotTransformMode::CanonicalBridge,
                    NativePayloadAvailability::Exact,
                    &capabilities,
                )),
                Err(ProtocolTransformRejection::ThinkingUnsupported)
            );
        }
        for summary in ["auto", "concise", "detailed"] {
            let mut body = fixture.clone();
            body["reasoning"]["summary"] = summary.into();
            let decoded = protocol_openai_responses::decode_request(&body.to_string())?;
            for target in [
                ProtocolFormat::OpenAiResponses,
                ProtocolFormat::AnthropicMessages,
                ProtocolFormat::OpenAiChatCompletions,
            ] {
                let projected = project_protocol_request(input(
                    &decoded.request,
                    ProtocolFormat::OpenAiResponses,
                    target,
                    SnapshotTransformMode::CanonicalBridge,
                    NativePayloadAvailability::Exact,
                    &capabilities,
                ));
                assert_eq!(projected.is_ok(), target == ProtocolFormat::OpenAiResponses);
            }
        }
        Ok(())
    }

    #[test]
    fn target_tool_choice_validation_fails_closed() -> Result<(), Box<dyn std::error::Error>> {
        let all_capabilities = all_capabilities()?;
        for (protocol, raw_choice) in [
            (ProtocolFormat::OpenAiChatCompletions, r#""required""#),
            (ProtocolFormat::OpenAiResponses, r#""required""#),
            (ProtocolFormat::AnthropicMessages, r#"{"type":"any"}"#),
        ] {
            let mut request = request();
            if protocol == ProtocolFormat::AnthropicMessages {
                request = with_output_limit(request, protocol, 64)?;
            }
            request.extensions.try_insert(
                super::tool_choice_name(protocol),
                RawJson::from_json_string(raw_choice.to_owned())?,
            )?;
            assert_eq!(
                project_protocol_request(input(
                    &request,
                    protocol,
                    protocol,
                    SnapshotTransformMode::Canonical,
                    NativePayloadAvailability::Unavailable,
                    &all_capabilities,
                )),
                Err(ProtocolTransformRejection::ToolHistoryUnsupported),
            );
        }

        let mut malformed_messages =
            with_output_limit(request(), ProtocolFormat::AnthropicMessages, 64)?;
        malformed_messages.tools.push(ToolDefinition {
            name: "private-tool".to_owned(),
            description: None,
            input_schema: RawJson::from_json_string("{}".to_owned())?,
            extensions: RawExtensions::default(),
        });
        malformed_messages.extensions.try_insert(
            super::MESSAGES_TOOL_CHOICE,
            RawJson::from_json_string(r#"{"type":"any","extra":true}"#.to_owned())?,
        )?;
        assert_eq!(
            project_protocol_request(input(
                &malformed_messages,
                ProtocolFormat::AnthropicMessages,
                ProtocolFormat::AnthropicMessages,
                SnapshotTransformMode::Canonical,
                NativePayloadAvailability::Unavailable,
                &all_capabilities,
            )),
            Err(ProtocolTransformRejection::UnknownRequestExtensions),
        );
        Ok(())
    }

    #[test]
    fn forced_tool_choice_uses_the_reviewed_cross_protocol_mapping()
    -> Result<(), Box<dyn std::error::Error>> {
        let all_capabilities = all_capabilities()?;
        for source in [
            ProtocolFormat::OpenAiChatCompletions,
            ProtocolFormat::OpenAiResponses,
            ProtocolFormat::AnthropicMessages,
        ] {
            for target in [
                ProtocolFormat::OpenAiChatCompletions,
                ProtocolFormat::OpenAiResponses,
                ProtocolFormat::AnthropicMessages,
            ] {
                if source == target {
                    continue;
                }
                let mut request = with_output_limit(request(), source, 64)?;
                request.tools.push(ToolDefinition {
                    name: "private-tool".to_owned(),
                    description: None,
                    input_schema: RawJson::from_json_string(r#"{"type":"object"}"#.to_owned())?,
                    extensions: RawExtensions::default(),
                });
                let source_choice = match source {
                    ProtocolFormat::OpenAiChatCompletions
                    | ProtocolFormat::OpenAiResponses
                    | ProtocolFormat::GeminiGenerateContent => r#""required""#,
                    ProtocolFormat::AnthropicMessages => r#"{"type":"any"}"#,
                };
                request.extensions.try_insert(
                    super::tool_choice_name(source),
                    RawJson::from_json_string(source_choice.to_owned())?,
                )?;
                let projected = canonical_projection(project_protocol_request(input(
                    &request,
                    source,
                    target,
                    SnapshotTransformMode::LosslessBridge,
                    NativePayloadAvailability::Unavailable,
                    &all_capabilities,
                )))?;
                let expected = match target {
                    ProtocolFormat::OpenAiChatCompletions
                    | ProtocolFormat::OpenAiResponses
                    | ProtocolFormat::GeminiGenerateContent => {
                        serde_json::json!("required")
                    }
                    ProtocolFormat::AnthropicMessages => serde_json::json!({"type": "any"}),
                };
                let mapped = projected
                    .extensions
                    .get(super::tool_choice_name(target))
                    .ok_or("missing mapped tool choice")?;
                assert_eq!(serde_json::from_str::<Value>(mapped.get())?, expected);

                let body = match target {
                    ProtocolFormat::GeminiGenerateContent => {
                        return Err("Gemini is tested independently".into());
                    }
                    ProtocolFormat::OpenAiChatCompletions => {
                        OpenAiChatCompletionsRequestBuilder::build(
                            &OpenAiChatCompletionsEndpoint::try_new(
                                "https://relay.example",
                                "/v1/chat/completions",
                            )?,
                            &OpenAiChatCompletionsApiKey::try_new("secret")?,
                            "upstream-model",
                            &projected,
                            ChatResponseMode::NonStreaming,
                        )?
                        .body()
                        .to_vec()
                    }
                    ProtocolFormat::OpenAiResponses => OpenAiResponsesRequestBuilder::build(
                        &OpenAiResponsesEndpoint::try_new(
                            "https://relay.example",
                            "/v1/responses",
                        )?,
                        &OpenAiResponsesApiKey::try_new("secret")?,
                        "upstream-model",
                        &projected,
                        ResponsesResponseMode::NonStreaming,
                    )?
                    .body()
                    .to_vec(),
                    ProtocolFormat::AnthropicMessages => AnthropicMessagesRequestBuilder::build(
                        &AnthropicMessagesEndpoint::try_new(
                            "https://relay.example",
                            "/v1/messages",
                        )?,
                        &AnthropicMessagesApiKey::try_new("secret")?,
                        "upstream-model",
                        &projected,
                        AnthropicResponseMode::NonStreaming,
                    )?
                    .body()
                    .to_vec(),
                };
                let wire: Value = serde_json::from_slice(&body)?;
                assert_eq!(wire.get("tool_choice"), Some(&expected));
            }
        }
        Ok(())
    }

    #[test]
    fn automatic_tool_choice_is_exact_across_protocols() -> Result<(), Box<dyn std::error::Error>> {
        let all_capabilities = all_capabilities()?;
        let mut with_tools = with_output_limit(request(), ProtocolFormat::OpenAiResponses, 64)?;
        with_tools.tools.push(ToolDefinition {
            name: "private-tool".to_owned(),
            description: None,
            input_schema: RawJson::from_json_string("{}".to_owned())?,
            extensions: RawExtensions::default(),
        });
        with_tools.extensions.try_insert(
            super::RESPONSES_TOOL_CHOICE,
            RawJson::from_json_string(r#""auto""#.to_owned())?,
        )?;
        let projected = canonical_projection(project_protocol_request(input(
            &with_tools,
            ProtocolFormat::OpenAiResponses,
            ProtocolFormat::OpenAiChatCompletions,
            SnapshotTransformMode::LosslessBridge,
            NativePayloadAvailability::Unavailable,
            &all_capabilities,
        )))?;
        assert_eq!(
            projected
                .extensions
                .get(super::CHAT_TOOL_CHOICE)
                .map(RawJson::get),
            Some("\"auto\"")
        );

        let mut without_tools = with_output_limit(request(), ProtocolFormat::OpenAiResponses, 64)?;
        without_tools.extensions.try_insert(
            super::RESPONSES_TOOL_CHOICE,
            RawJson::from_json_string(r#""required""#.to_owned())?,
        )?;
        assert_eq!(
            project_protocol_request(input(
                &without_tools,
                ProtocolFormat::OpenAiResponses,
                ProtocolFormat::AnthropicMessages,
                SnapshotTransformMode::LosslessBridge,
                NativePayloadAvailability::Unavailable,
                &all_capabilities,
            )),
            Err(ProtocolTransformRejection::ToolHistoryUnsupported),
        );
        Ok(())
    }

    #[test]
    fn canonical_and_bridge_reject_extensions_and_opaque_content()
    -> Result<(), Box<dyn std::error::Error>> {
        let all_capabilities = all_capabilities()?;

        let mut with_request_extension = request();
        with_request_extension.extensions = extension()?;
        assert_rejection_for_bridge(
            &with_request_extension,
            &all_capabilities,
            ProtocolTransformRejection::UnknownRequestExtensions,
        )?;

        let mut with_message_extension = request();
        with_message_extension.messages[0].extensions = extension()?;
        assert_rejection_for_bridge(
            &with_message_extension,
            &all_capabilities,
            ProtocolTransformRejection::UnknownMessageExtensions,
        )?;

        let mut with_content_extension = request();
        with_content_extension.messages[0].content = vec![MessageContent::Text(TextContent {
            text: "private prompt".to_owned(),
            extensions: extension()?,
        })];
        assert_rejection_for_bridge(
            &with_content_extension,
            &all_capabilities,
            ProtocolTransformRejection::UnknownContentExtensions,
        )?;

        let mut with_opaque_content = request();
        with_opaque_content.messages[0].content = vec![MessageContent::Opaque(OpaqueContent::new(
            RawJson::from_json_string(r#"{"type":"private_content"}"#.to_owned())?,
        ))];
        assert_rejection_for_bridge(
            &with_opaque_content,
            &all_capabilities,
            ProtocolTransformRejection::OpaqueContent,
        )?;

        let mut with_tool_extension = request();
        with_tool_extension.tools.push(ToolDefinition {
            name: "private-tool".to_owned(),
            description: None,
            input_schema: RawJson::from_json_string("{}".to_owned())?,
            extensions: extension()?,
        });
        assert_rejection_for_bridge(
            &with_tool_extension,
            &all_capabilities,
            ProtocolTransformRejection::UnknownToolDefinitionExtensions,
        )?;
        Ok(())
    }

    #[test]
    fn bridge_rejects_unrepresentable_tool_cache_thinking_and_roles()
    -> Result<(), Box<dyn std::error::Error>> {
        let all_capabilities = all_capabilities()?;

        let mut with_historical_tool_call =
            with_output_limit(request(), ProtocolFormat::OpenAiResponses, 64)?;
        with_historical_tool_call.messages[0].content = vec![MessageContent::ToolCall(ToolCall {
            id: "private-call".to_owned(),
            name: "private-tool".to_owned(),
            arguments: RawJson::from_json_string("{}".to_owned())?,
            extensions: RawExtensions::default(),
        })];
        assert_rejection_for_bridge(
            &with_historical_tool_call,
            &all_capabilities,
            ProtocolTransformRejection::ToolHistoryUnsupported,
        )?;

        let mut with_historical_tool_result =
            with_output_limit(request(), ProtocolFormat::OpenAiResponses, 64)?;
        with_historical_tool_result.messages[0].content =
            vec![MessageContent::ToolResult(ToolResult {
                call_id: "private-call".to_owned(),
                output: RawJson::from_json_string(r#"{"private":"result"}"#.to_owned())?,
                is_error: true,
                extensions: RawExtensions::default(),
            })];
        assert_rejection_for_bridge(
            &with_historical_tool_result,
            &all_capabilities,
            ProtocolTransformRejection::ToolHistoryUnsupported,
        )?;

        let mut with_thinking = with_output_limit(request(), ProtocolFormat::OpenAiResponses, 64)?;
        with_thinking.thinking = Some(Thinking {
            effort: ThinkingEffort::try_new("private-thinking")?,
            extensions: RawExtensions::default(),
        });
        assert_rejection_for_bridge(
            &with_thinking,
            &all_capabilities,
            ProtocolTransformRejection::ThinkingUnsupported,
        )?;

        let mut with_cache_control =
            with_output_limit(request(), ProtocolFormat::OpenAiResponses, 64)?;
        with_cache_control.prompt_cache_key = Some("private-cache-key".to_owned());
        assert_rejection_for_bridge(
            &with_cache_control,
            &all_capabilities,
            ProtocolTransformRejection::CacheControlUnsupported,
        )?;

        let mut with_incompatible_role =
            with_output_limit(request(), ProtocolFormat::OpenAiResponses, 64)?;
        with_incompatible_role
            .messages
            .insert(0, text_message("user", "first"));
        with_incompatible_role.messages[1].role = MessageRole("developer".to_owned());
        assert_rejection_for_bridge(
            &with_incompatible_role,
            &all_capabilities,
            ProtocolTransformRejection::IncompatibleRole,
        )?;
        Ok(())
    }

    #[test]
    fn same_protocol_responses_preserves_typed_cache_controls()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut with_cache_control = request();
        with_cache_control.prompt_cache_key = Some("private-cache-key".to_owned());
        with_cache_control.prompt_cache_retention = Some("in-memory".to_owned());
        let target_capabilities = all_capabilities()?;
        let projected = project_registered_protocol_request(ProtocolTransformInput {
            target_service_tier: crate::ServiceTierMapping::Mapped,
            target_model: None,
            source: ProtocolFormat::OpenAiResponses,
            target: ProtocolFormat::OpenAiResponses,
            mode: SnapshotTransformMode::CanonicalBridge,
            native_payload: NativePayloadAvailability::Exact,
            request: &with_cache_control,
            streaming: false,
            requires_json_schema: false,
            requires_parallel_tools: false,
            target_capabilities: &target_capabilities,
        })?;
        assert_eq!(
            projected,
            ProjectedProtocolRequest::Canonical(with_cache_control)
        );
        Ok(())
    }

    #[test]
    fn requires_declared_target_capabilities_before_admission()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut tool_request = request();
        tool_request.tools.push(ToolDefinition {
            name: "private-tool".to_owned(),
            description: None,
            input_schema: RawJson::from_json_string("{}".to_owned())?,
            extensions: RawExtensions::default(),
        });
        let no_capabilities = CapabilitySet::empty();
        let tools_only = capabilities([SemanticCapability::Tools])?;
        let tool_schema =
            capabilities([SemanticCapability::Tools, SemanticCapability::JsonSchema])?;
        let all_capabilities = all_capabilities()?;

        assert_rejected(
            analyze_protocol_transform(input(
                &tool_request,
                ProtocolFormat::OpenAiResponses,
                ProtocolFormat::OpenAiResponses,
                SnapshotTransformMode::Canonical,
                NativePayloadAvailability::Unavailable,
                &no_capabilities,
            )),
            ProtocolTransformRejection::ToolsUnsupported,
        );
        assert_rejected(
            analyze_protocol_transform(input(
                &tool_request,
                ProtocolFormat::OpenAiResponses,
                ProtocolFormat::OpenAiResponses,
                SnapshotTransformMode::Canonical,
                NativePayloadAvailability::Unavailable,
                &tools_only,
            )),
            ProtocolTransformRejection::JsonSchemaUnsupported,
        );

        let schema_only_request = request();
        let mut explicit_schema_input = input(
            &schema_only_request,
            ProtocolFormat::OpenAiResponses,
            ProtocolFormat::OpenAiResponses,
            SnapshotTransformMode::Canonical,
            NativePayloadAvailability::Unavailable,
            &tools_only,
        );
        explicit_schema_input.requires_json_schema = true;
        assert_rejected(
            analyze_protocol_transform(explicit_schema_input),
            ProtocolTransformRejection::JsonSchemaUnsupported,
        );

        let mut streaming_input = input(
            &tool_request,
            ProtocolFormat::OpenAiResponses,
            ProtocolFormat::OpenAiResponses,
            SnapshotTransformMode::Canonical,
            NativePayloadAvailability::Unavailable,
            &tool_schema,
        );
        streaming_input.streaming = true;
        assert_rejected(
            analyze_protocol_transform(streaming_input),
            ProtocolTransformRejection::StreamingUnsupported,
        );

        let mut parallel_input = input(
            &tool_request,
            ProtocolFormat::OpenAiResponses,
            ProtocolFormat::OpenAiResponses,
            SnapshotTransformMode::Canonical,
            NativePayloadAvailability::Unavailable,
            &tool_schema,
        );
        parallel_input.requires_parallel_tools = true;
        assert_rejected(
            analyze_protocol_transform(parallel_input),
            ProtocolTransformRejection::ParallelToolsUnsupported,
        );

        assert_eq!(
            analyze_protocol_transform(input(
                &tool_request,
                ProtocolFormat::OpenAiResponses,
                ProtocolFormat::OpenAiResponses,
                SnapshotTransformMode::Canonical,
                NativePayloadAvailability::Unavailable,
                &all_capabilities,
            )),
            ProtocolTransformAdmission::Approved
        );
        Ok(())
    }

    #[test]
    fn a_clean_cross_protocol_bridge_is_admitted() -> Result<(), Box<dyn std::error::Error>> {
        let request = with_output_limit(request(), ProtocolFormat::OpenAiResponses, 64)?;
        let no_capabilities = CapabilitySet::empty();

        assert_eq!(
            analyze_protocol_transform(input(
                &request,
                ProtocolFormat::OpenAiResponses,
                ProtocolFormat::AnthropicMessages,
                SnapshotTransformMode::LosslessBridge,
                NativePayloadAvailability::Unavailable,
                &no_capabilities,
            )),
            ProtocolTransformAdmission::Approved
        );
        Ok(())
    }

    #[test]
    fn diagnostics_redact_client_values() {
        let request = request();
        let no_capabilities = CapabilitySet::empty();
        let input = input(
            &request,
            ProtocolFormat::OpenAiResponses,
            ProtocolFormat::AnthropicMessages,
            SnapshotTransformMode::LosslessBridge,
            NativePayloadAvailability::Unavailable,
            &no_capabilities,
        );
        let diagnostic = format!("{input:?}");

        assert!(!diagnostic.contains("private-model"));
        assert!(!diagnostic.contains("private prompt"));
        assert!(diagnostic.contains("ProtocolTransformInput"));
    }

    fn all_capabilities() -> Result<CapabilitySet, Box<dyn std::error::Error>> {
        capabilities([
            SemanticCapability::Tools,
            SemanticCapability::JsonSchema,
            SemanticCapability::Reasoning,
            SemanticCapability::Streaming,
            SemanticCapability::ParallelTools,
        ])
    }

    fn assert_rejection_for_bridge(
        request: &CanonicalRequest,
        capabilities: &CapabilitySet,
        expected: ProtocolTransformRejection,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let mut request = request.clone();
        if request.extensions.is_empty() {
            request.extensions.try_insert(
                super::RESPONSES_OUTPUT_LIMIT,
                RawJson::from_json_string("64".to_owned())?,
            )?;
        }
        assert_rejected(
            analyze_protocol_transform(input(
                &request,
                ProtocolFormat::OpenAiResponses,
                ProtocolFormat::AnthropicMessages,
                SnapshotTransformMode::LosslessBridge,
                NativePayloadAvailability::Unavailable,
                capabilities,
            )),
            expected,
        );
        Ok(())
    }

    fn canonical_projection(
        projection: Result<ProjectedProtocolRequest, ProtocolTransformRejection>,
    ) -> Result<CanonicalRequest, Box<dyn std::error::Error>> {
        match projection? {
            ProjectedProtocolRequest::Canonical(request) => Ok(request),
            ProjectedProtocolRequest::NativeExact => {
                Err(std::io::Error::other("typed mode returned native projection").into())
            }
        }
    }

    #[test]
    fn responses_tool_replay_preserves_item_id_without_admitting_unknown_extensions()
    -> Result<(), Box<dyn Error>> {
        let decoded = protocol_openai_responses::decode_request(
            r#"{"model":"test","input":[{"type":"function_call","id":"fc_replay","call_id":"call_replay","name":"echo","arguments":"{}"},{"type":"function_call_output","call_id":"call_replay","output":"ok"}]}"#,
        )?;
        super::canonical_rejection(&decoded.request, ProtocolFormat::OpenAiResponses)?;
        assert!(
            super::canonical_rejection(&decoded.request, ProtocolFormat::OpenAiChatCompletions)
                .is_err()
        );
        let MessageContent::ToolCall(call) = &decoded.request.messages[0].content[0] else {
            return Err("missing tool".into());
        };
        assert_eq!(
            call.extensions
                .iter()
                .next()
                .map(|(key, value)| (key, value.get())),
            Some(("id", "\"fc_replay\""))
        );
        for extra in [
            r#""id":null"#,
            r#""id":"""#,
            r#""id":"bad id""#,
            r#""unexpected":"value""#,
        ] {
            let body = format!(
                r#"{{"model":"test","input":[{{"type":"function_call","call_id":"call","name":"echo","arguments":"{{}}",{extra}}}]}}"#
            );
            let invalid = protocol_openai_responses::decode_request(&body)?;
            assert!(
                super::canonical_rejection(&invalid.request, ProtocolFormat::OpenAiResponses)
                    .is_err()
            );
        }
        Ok(())
    }

    #[test]
    fn responses_assistant_text_replay_preserves_known_metadata() -> Result<(), Box<dyn Error>> {
        let body = serde_json::json!({"model":"synthetic","input":[
            {"role":"user","content":"first"},
            {"type":"message","role":"assistant","id":"msg_replay","status":"completed","phase":"commentary","content":[{"type":"output_text","text":"Checking now","annotations":[]}]},
            {"type":"function_call","id":"fc_replay","call_id":"call_replay","name":"echo","arguments":"{}"},
            {"type":"function_call_output","call_id":"call_replay","output":"ok"},
            {"type":"message","role":"assistant","id":"msg_final","status":"completed","phase":"final_answer","content":[{"type":"output_text","text":"Done","annotations":[]}]},
            {"role":"user","content":"again"}
        ]});
        let decoded = protocol_openai_responses::decode_request(&body.to_string())?;
        let capabilities = all_capabilities()?;
        let projected = canonical_projection(project_protocol_request(input(
            &decoded.request,
            ProtocolFormat::OpenAiResponses,
            ProtocolFormat::OpenAiResponses,
            SnapshotTransformMode::Canonical,
            NativePayloadAvailability::Unavailable,
            &capabilities,
        )))?;
        assert_eq!(projected.messages, decoded.request.messages);
        for target in [
            ProtocolFormat::OpenAiChatCompletions,
            ProtocolFormat::AnthropicMessages,
        ] {
            assert!(
                project_protocol_request(input(
                    &decoded.request,
                    ProtocolFormat::OpenAiResponses,
                    target,
                    SnapshotTransformMode::LosslessBridge,
                    NativePayloadAvailability::Unavailable,
                    &capabilities
                ))
                .is_err()
            );
        }
        for (field, value) in [
            ("id", serde_json::json!(null)),
            ("id", serde_json::json!("bad id")),
            ("status", serde_json::json!("in_progress")),
            ("phase", serde_json::json!("unknown")),
            ("vendor", serde_json::json!(true)),
            ("role", serde_json::json!("user")),
        ] {
            let mut invalid = body.clone();
            invalid["input"][1][field] = value;
            let parsed = protocol_openai_responses::decode_request(&invalid.to_string())?;
            assert!(
                super::canonical_rejection(&parsed.request, ProtocolFormat::OpenAiResponses)
                    .is_err()
            );
        }
        for annotation in [
            serde_json::json!(null),
            serde_json::json!({}),
            serde_json::json!([{"type":"unknown"}]),
        ] {
            let mut invalid = body.clone();
            invalid["input"][1]["content"][0]["annotations"] = annotation;
            assert!(protocol_openai_responses::decode_request(&invalid.to_string()).is_err());
        }
        Ok(())
    }

    #[test]
    fn reasoning_only_chat_history_is_native_and_not_silently_bridged()
    -> Result<(), Box<dyn std::error::Error>> {
        let decoded = protocol_openai_chat::decode_request(
            r#"{
            "model":"public-model", "messages":[
                {"role":"assistant","content":null,"reasoning_content":"visible thought"},
                {"role":"user","content":"next"}
            ]
        }"#,
        )?;
        super::canonical_rejection(&decoded.request, ProtocolFormat::OpenAiChatCompletions)?;
        for target in [
            ProtocolFormat::OpenAiResponses,
            ProtocolFormat::AnthropicMessages,
        ] {
            assert!(super::canonical_rejection(&decoded.request, target).is_err());
        }
        Ok(())
    }

    #[test]
    fn all_nine_protocol_pairs_prepare_typed_requests() -> Result<(), Box<dyn std::error::Error>> {
        let protocols = [
            ProtocolFormat::OpenAiChatCompletions,
            ProtocolFormat::OpenAiResponses,
            ProtocolFormat::AnthropicMessages,
        ];
        let no_capabilities = CapabilitySet::empty();

        for source in protocols {
            let request = with_output_limit(request(), source, 64)?;
            for target in protocols {
                let mode = if source == target {
                    SnapshotTransformMode::Canonical
                } else {
                    SnapshotTransformMode::LosslessBridge
                };
                let projected = canonical_projection(project_protocol_request(input(
                    &request,
                    source,
                    target,
                    mode,
                    NativePayloadAvailability::Unavailable,
                    &no_capabilities,
                )))?;
                assert_eq!(projected.messages, request.messages);
                assert!(
                    projected
                        .extensions
                        .get(super::output_limit_name(target))
                        .is_some()
                );
                assert_eq!(projected.extensions.iter().len(), 1);
            }
        }
        Ok(())
    }

    #[test]
    fn all_three_native_pairs_keep_exact_payload_ownership()
    -> Result<(), Box<dyn std::error::Error>> {
        let no_capabilities = CapabilitySet::empty();
        for protocol in [
            ProtocolFormat::OpenAiChatCompletions,
            ProtocolFormat::OpenAiResponses,
            ProtocolFormat::AnthropicMessages,
        ] {
            let request = if protocol == ProtocolFormat::AnthropicMessages {
                with_output_limit(request(), protocol, 64)?
            } else {
                request()
            };
            assert_eq!(
                project_protocol_request(input(
                    &request,
                    protocol,
                    protocol,
                    SnapshotTransformMode::Passthrough,
                    NativePayloadAvailability::Exact,
                    &no_capabilities,
                ))?,
                ProjectedProtocolRequest::NativeExact
            );
        }
        Ok(())
    }

    #[test]
    fn ordered_tool_history_is_preserved_when_every_target_can_represent_it()
    -> Result<(), Box<dyn std::error::Error>> {
        let all_capabilities = all_capabilities()?;
        let mut request = request();
        request.messages = vec![
            text_message("user", "call the tool"),
            CanonicalMessage {
                role: MessageRole("assistant".to_owned()),
                content: vec![MessageContent::ToolCall(ToolCall {
                    id: "private-call".to_owned(),
                    name: "private-tool".to_owned(),
                    arguments: RawJson::from_json_string(r#"{"value":1}"#.to_owned())?,
                    extensions: RawExtensions::default(),
                })],
                extensions: RawExtensions::default(),
            },
            CanonicalMessage {
                role: MessageRole("tool".to_owned()),
                content: vec![MessageContent::ToolResult(ToolResult {
                    call_id: "private-call".to_owned(),
                    output: RawJson::from_json_string(r#""done""#.to_owned())?,
                    is_error: false,
                    extensions: RawExtensions::default(),
                })],
                extensions: RawExtensions::default(),
            },
        ];
        request.tools.push(ToolDefinition {
            name: "private-tool".to_owned(),
            description: None,
            input_schema: RawJson::from_json_string(r#"{"type":"object"}"#.to_owned())?,
            extensions: RawExtensions::default(),
        });
        let request = with_output_limit(request, ProtocolFormat::OpenAiResponses, 64)?;

        for target in [
            ProtocolFormat::OpenAiChatCompletions,
            ProtocolFormat::OpenAiResponses,
            ProtocolFormat::AnthropicMessages,
        ] {
            let projected = canonical_projection(project_protocol_request(input(
                &request,
                ProtocolFormat::OpenAiResponses,
                target,
                if target == ProtocolFormat::OpenAiResponses {
                    SnapshotTransformMode::Canonical
                } else {
                    SnapshotTransformMode::LosslessBridge
                },
                NativePayloadAvailability::Unavailable,
                &all_capabilities,
            )))?;
            assert_eq!(projected.messages, request.messages);
            assert_eq!(projected.tools, request.tools);
        }
        Ok(())
    }

    #[test]
    fn thinking_effort_is_exact_between_openai_protocols_and_not_a_numeric_budget()
    -> Result<(), Box<dyn std::error::Error>> {
        let reasoning = capabilities([SemanticCapability::Reasoning])?;
        for effort in ["minimal", "low", "medium", "high", "xhigh", "max"] {
            let mut request = with_output_limit(request(), ProtocolFormat::OpenAiResponses, 64)?;
            request.thinking = Some(Thinking {
                effort: ThinkingEffort::try_new(effort)?,
                extensions: RawExtensions::default(),
            });
            let chat = canonical_projection(project_protocol_request(input(
                &request,
                ProtocolFormat::OpenAiResponses,
                ProtocolFormat::OpenAiChatCompletions,
                SnapshotTransformMode::LosslessBridge,
                NativePayloadAvailability::Unavailable,
                &reasoning,
            )))?;
            assert_eq!(
                chat.thinking.as_ref().map(|value| value.effort.as_str()),
                Some(effort)
            );
            assert_eq!(
                project_protocol_request(input(
                    &request,
                    ProtocolFormat::OpenAiResponses,
                    ProtocolFormat::AnthropicMessages,
                    SnapshotTransformMode::LosslessBridge,
                    NativePayloadAvailability::Unavailable,
                    &reasoning
                )),
                Err(ProtocolTransformRejection::ThinkingUnsupported)
            );
        }
        Ok(())
    }

    #[test]
    fn chat_output_limits_preserve_native_spelling_and_bridge_total_budget()
    -> Result<(), Box<dyn std::error::Error>> {
        let capabilities = all_capabilities()?;
        for name in [super::CHAT_OUTPUT_LIMIT, super::CHAT_LEGACY_OUTPUT_LIMIT] {
            for value in [1, 4096, u64::MAX] {
                let mut source = request();
                source
                    .extensions
                    .try_insert(name, RawJson::from_json_string(value.to_string())?)?;
                for target in [
                    ProtocolFormat::OpenAiChatCompletions,
                    ProtocolFormat::OpenAiResponses,
                ] {
                    let projected = canonical_projection(project_protocol_request(input(
                        &source,
                        ProtocolFormat::OpenAiChatCompletions,
                        target,
                        SnapshotTransformMode::CanonicalBridge,
                        NativePayloadAvailability::Unavailable,
                        &capabilities,
                    )))?;
                    let expected = if target == ProtocolFormat::OpenAiChatCompletions {
                        name
                    } else {
                        super::RESPONSES_OUTPUT_LIMIT
                    };
                    assert_eq!(
                        projected.extensions.get(expected).map(RawJson::get),
                        Some(value.to_string().as_str())
                    );
                    assert_eq!(projected.extensions.iter().count(), 1);
                }
            }
        }
        let source = with_output_limit(request(), ProtocolFormat::OpenAiResponses, 4096)?;
        let projected = canonical_projection(project_protocol_request(input(
            &source,
            ProtocolFormat::OpenAiResponses,
            ProtocolFormat::OpenAiChatCompletions,
            SnapshotTransformMode::CanonicalBridge,
            NativePayloadAvailability::Unavailable,
            &capabilities,
        )))?;
        assert_eq!(
            projected
                .extensions
                .get(super::CHAT_OUTPUT_LIMIT)
                .map(RawJson::get),
            Some("4096")
        );
        assert!(
            projected
                .extensions
                .get(super::CHAT_LEGACY_OUTPUT_LIMIT)
                .is_none()
        );
        Ok(())
    }

    #[test]
    fn chat_output_limits_reject_invalid_values_and_every_collision_in_all_modes()
    -> Result<(), Box<dyn std::error::Error>> {
        let capabilities = all_capabilities()?;
        for (target, mode) in [
            (
                ProtocolFormat::OpenAiChatCompletions,
                SnapshotTransformMode::Passthrough,
            ),
            (
                ProtocolFormat::OpenAiChatCompletions,
                SnapshotTransformMode::Canonical,
            ),
            (
                ProtocolFormat::OpenAiChatCompletions,
                SnapshotTransformMode::CanonicalBridge,
            ),
            (
                ProtocolFormat::OpenAiResponses,
                SnapshotTransformMode::LosslessBridge,
            ),
            (
                ProtocolFormat::OpenAiResponses,
                SnapshotTransformMode::CanonicalBridge,
            ),
        ] {
            let reject = |source: &CanonicalRequest, reason| {
                assert_rejected(
                    analyze_protocol_transform(input(
                        source,
                        ProtocolFormat::OpenAiChatCompletions,
                        target,
                        mode,
                        NativePayloadAvailability::Exact,
                        &capabilities,
                    )),
                    reason,
                );
            };
            for name in [super::CHAT_OUTPUT_LIMIT, super::CHAT_LEGACY_OUTPUT_LIMIT] {
                for value in [
                    "null",
                    "0",
                    "-1",
                    "1.5",
                    "4096.0",
                    "\"4096\"",
                    "true",
                    "[]",
                    "{}",
                    "18446744073709551616",
                ] {
                    let mut source = request();
                    source
                        .extensions
                        .try_insert(name, RawJson::from_json_string(value.to_owned())?)?;
                    reject(&source, ProtocolTransformRejection::OutputLimitInvalid);
                }
                for other in [
                    super::CHAT_OUTPUT_LIMIT,
                    super::CHAT_LEGACY_OUTPUT_LIMIT,
                    super::RESPONSES_OUTPUT_LIMIT,
                    super::MESSAGES_OUTPUT_LIMIT,
                ] {
                    if other == name {
                        continue;
                    }
                    for value in ["4096", "8192"] {
                        let mut source = request();
                        source
                            .extensions
                            .try_insert(name, RawJson::from_json_string("4096".to_owned())?)?;
                        source
                            .extensions
                            .try_insert(other, RawJson::from_json_string(value.to_owned())?)?;
                        reject(&source, ProtocolTransformRejection::OutputLimitCollision);
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn typed_projection_rejects_missing_invalid_and_colliding_output_limits()
    -> Result<(), Box<dyn std::error::Error>> {
        let no_capabilities = CapabilitySet::empty();
        let plain = request();
        assert_rejected(
            analyze_protocol_transform(input(
                &plain,
                ProtocolFormat::OpenAiResponses,
                ProtocolFormat::AnthropicMessages,
                SnapshotTransformMode::LosslessBridge,
                NativePayloadAvailability::Unavailable,
                &no_capabilities,
            )),
            ProtocolTransformRejection::OutputLimitMissing,
        );

        let invalid = with_output_limit(request(), ProtocolFormat::OpenAiResponses, 0)?;
        assert_rejected(
            analyze_protocol_transform(input(
                &invalid,
                ProtocolFormat::OpenAiResponses,
                ProtocolFormat::OpenAiChatCompletions,
                SnapshotTransformMode::LosslessBridge,
                NativePayloadAvailability::Unavailable,
                &no_capabilities,
            )),
            ProtocolTransformRejection::OutputLimitInvalid,
        );

        let mut collision = with_output_limit(request(), ProtocolFormat::OpenAiResponses, 64)?;
        collision.extensions.try_insert(
            super::MESSAGES_OUTPUT_LIMIT,
            RawJson::from_json_string("64".to_owned())?,
        )?;
        assert_rejected(
            analyze_protocol_transform(input(
                &collision,
                ProtocolFormat::OpenAiResponses,
                ProtocolFormat::OpenAiChatCompletions,
                SnapshotTransformMode::LosslessBridge,
                NativePayloadAvailability::Unavailable,
                &no_capabilities,
            )),
            ProtocolTransformRejection::OutputLimitCollision,
        );
        Ok(())
    }

    #[test]
    fn every_target_builder_accepts_the_router_approved_tool_projection()
    -> Result<(), Box<dyn std::error::Error>> {
        let all_capabilities = all_capabilities()?;
        let request: CanonicalRequest = serde_json::from_str(include_str!(
            "../../../tests/fixtures/router/p12-08d1-typed-tool-history.json"
        ))?;

        for target in [
            ProtocolFormat::OpenAiChatCompletions,
            ProtocolFormat::OpenAiResponses,
            ProtocolFormat::AnthropicMessages,
        ] {
            let projected = canonical_projection(project_protocol_request(input(
                &request,
                ProtocolFormat::OpenAiResponses,
                target,
                if target == ProtocolFormat::OpenAiResponses {
                    SnapshotTransformMode::Canonical
                } else {
                    SnapshotTransformMode::LosslessBridge
                },
                NativePayloadAvailability::Unavailable,
                &all_capabilities,
            )))?;

            match target {
                ProtocolFormat::GeminiGenerateContent => {
                    return Err("Gemini is tested independently".into());
                }
                ProtocolFormat::OpenAiChatCompletions => {
                    OpenAiChatCompletionsRequestBuilder::build(
                        &OpenAiChatCompletionsEndpoint::try_new(
                            "https://relay.example",
                            "/v1/chat/completions",
                        )?,
                        &OpenAiChatCompletionsApiKey::try_new("secret")?,
                        "upstream-model",
                        &projected,
                        ChatResponseMode::NonStreaming,
                    )?;
                }
                ProtocolFormat::OpenAiResponses => {
                    OpenAiResponsesRequestBuilder::build(
                        &OpenAiResponsesEndpoint::try_new(
                            "https://relay.example",
                            "/v1/responses",
                        )?,
                        &OpenAiResponsesApiKey::try_new("secret")?,
                        "upstream-model",
                        &projected,
                        ResponsesResponseMode::NonStreaming,
                    )?;
                }
                ProtocolFormat::AnthropicMessages => {
                    AnthropicMessagesRequestBuilder::build(
                        &AnthropicMessagesEndpoint::try_new(
                            "https://relay.example",
                            "/v1/messages",
                        )?,
                        &AnthropicMessagesApiKey::try_new("secret")?,
                        "upstream-model",
                        &projected,
                        AnthropicResponseMode::NonStreaming,
                    )?;
                }
            }
        }
        Ok(())
    }

    proptest! {
        #[test]
        fn every_positive_output_limit_maps_exactly_across_all_pairs(limit in 1_u64..=u32::MAX.into()) {
            let protocols = [
                ProtocolFormat::OpenAiChatCompletions,
                ProtocolFormat::OpenAiResponses,
                ProtocolFormat::AnthropicMessages,
            ];
            let no_capabilities = CapabilitySet::empty();
            let expected = limit.to_string();
            for source in protocols {
                let request = with_output_limit(request(), source, limit)
                    .map_err(|error| TestCaseError::fail(error.to_string()))?;
                for target in protocols {
                    let mode = if source == target {
                        SnapshotTransformMode::Canonical
                    } else {
                        SnapshotTransformMode::LosslessBridge
                    };
                    let projection = project_protocol_request(input(
                        &request,
                        source,
                        target,
                        mode,
                        NativePayloadAvailability::Unavailable,
                        &no_capabilities,
                    )).map_err(|error| TestCaseError::fail(error.to_string()))?;
                    let ProjectedProtocolRequest::Canonical(projected) = projection else {
                        return Err(TestCaseError::fail("typed mode returned native projection"));
                    };
                    prop_assert_eq!(
                        projected.extensions.get(super::output_limit_name(target)).map(RawJson::get),
                        Some(expected.as_str())
                    );
                }
            }
        }
    }
}
