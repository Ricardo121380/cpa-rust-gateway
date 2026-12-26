//! Immutable route snapshot and two-stage scheduling boundary.
//!
//! P1 also keeps the Provider execution contract behind this crate so an HTTP transport can
//! execute a canonical request without importing Provider traits or concrete Provider types.

#![deny(unsafe_code)]

mod attempt_orchestrator;
mod compatible_egress_runtime;
mod compatible_endpoint_runtime;
mod credential_scheduler;
mod execution_lineage;
mod messages_controls;
mod model_name;
mod protocol_transform;
pub use model_name::{is_prefixed_model_alias, parse_thinking_suffix, prefixed_model_alias};
mod provider_egress_state;
mod provider_scoped_selector;
mod response_transform;
mod route_explain;
mod route_scheduler;
mod route_snapshot;
mod runtime_health;
mod runtime_management_status;
mod runtime_probe;
mod runtime_quota;
mod token_count;
mod tool_controls;

use std::{fmt, future::Future, pin::Pin, sync::Arc, time::Duration};

use gateway_core::{
    CanonicalEvent, CanonicalRequest, GatewayError, GatewayEventSink, ProviderId, RequestContext,
    RouteId, TransparentRetryGate,
};
use gateway_provider::{
    CanonicalEventSource, DeterministicMockProvider, InferenceAdapter, MockEmission, MockFixture,
    ProviderFuture,
};

pub use attempt_orchestrator::{
    AttemptDriver, AttemptExclusionSet, AttemptFailure, AttemptFuture, AttemptOrchestrator,
    AttemptOrchestratorConfig, AttemptOrchestratorConfigError, DEFAULT_RATE_LIMIT_COOLDOWN,
    DEFAULT_TRANSIENT_COOLDOWN, StartedAttempt,
};
pub use compatible_egress_runtime::{
    CompatibleEgressNodeAvailability, CompatibleEgressNodeInput,
    CompatibleEgressTargetAvailability, CompatibleEgressTargetObservation,
    CompatibleEgressTransportBuildError, CompatibleEgressTransportError,
    CompatibleEgressTransportLease, CompatibleEgressTransportRegistry,
    CompatibleEgressTransportRegistryInput, CompatibleFixedProxyInput, CompatibleProxyPoolInput,
    MAX_COMPATIBLE_EGRESS_NODES_PER_POOL, MAX_COMPATIBLE_EGRESS_PROXY_POOLS,
    MAX_COMPATIBLE_EGRESS_SCHEDULE_SLOTS, MAX_COMPATIBLE_EGRESS_TOTAL_NODES,
};
pub use compatible_endpoint_runtime::{
    CompatibleEndpointBindingObservation, CompatibleEndpointEgressLease, CompatibleEndpointRuntime,
    CompatibleEndpointRuntimeBindingInput, CompatibleEndpointRuntimeBuildError,
    CompatibleEndpointRuntimeError, CompatibleEndpointRuntimeInput, CompatibleEndpointRuntimeLease,
    MAX_COMPATIBLE_ENDPOINT_BINDINGS,
};
pub use credential_scheduler::{RouteCredentialScheduler, SelectedRouteCredential};
pub use execution_lineage::{
    ResponsesContinuationKind, ResponsesContinuationPin, ResponsesExecutionLineage,
    ResponsesExecutionLineageRecorder,
};
pub use gateway_catalog::CapabilitySet;
pub use gateway_core::TransparentRetryGate as AttemptRetryGate;
pub use messages_controls::{MESSAGES_CONTEXT_MANAGEMENT, messages_keep_all};
pub use protocol_transform::{
    NativePayloadAvailability, ProjectedProtocolRequest, ProtocolFormat,
    ProtocolTransformAdmission, ProtocolTransformInput, ProtocolTransformRejection,
    ServiceTierMapping, analyze_protocol_transform, model_name_native_payload,
    project_protocol_request, project_registered_protocol_request, protocol_pair_is_publishable,
    protocol_pair_is_registered, validate_model_name_control, validate_model_name_thinking,
};
pub use provider_egress_state::{
    MAX_PROVIDER_EGRESS_AUXILIARY_REQUESTS, MAX_PROVIDER_EGRESS_CAPABILITIES,
    MAX_PROVIDER_EGRESS_IDENTITY_LENGTH, MAX_PROVIDER_EGRESS_PRE_SUBMIT_RECOVERIES,
    MAX_PROVIDER_EGRESS_STATES_PER_DOMAIN, ProviderAccountEvidence, ProviderChannelCapability,
    ProviderChannelCapabilityRegistry, ProviderChannelIdentity, ProviderClearanceRefreshFailure,
    ProviderClearanceRefreshTicket, ProviderClearanceRuntimeState, ProviderClearanceStateKey,
    ProviderClearanceStateObservation, ProviderEgressChannel, ProviderEgressFailureDisposition,
    ProviderEgressFailureEvidence, ProviderEgressFailureOwner, ProviderEgressRecoveryAction,
    ProviderEgressRuntime, ProviderEgressRuntimeError, ProviderEgressRuntimeSnapshot,
    ProviderEgressRuntimeState, ProviderEgressStateKey, ProviderEgressStateObservation,
    ProviderEgressTargetIdentity, ProviderSessionRuntimeState, ProviderSessionStateKey,
    ProviderSessionStateObservation, ProviderStickinessCapability, ProviderTransportAttemptBudget,
    ProviderTransportAttemptBudgetError, classify_provider_egress_failure,
};
pub use provider_scoped_selector::{
    ProviderScopedCandidate, ProviderScopedCandidateDecision, ProviderScopedHealth,
    ProviderScopedPriceEvidence, ProviderScopedPriceRates, ProviderScopedQuota,
    ProviderScopedRejection, ProviderScopedSelection, ProviderScopedSelector,
    ProviderScopedSelectorError,
};
pub use response_transform::{
    ProtocolResponseProjector, ProtocolResponseRejection, project_protocol_response,
};
pub use route_explain::{
    ProviderScopedRouteExplainError, ProviderScopedRouteExplainInput,
    ProviderScopedRouteExplainSnapshot, RouteExplainCandidate, RouteExplainCandidateReason,
    RouteExplainCredential, RouteExplainCredentialReason, RouteExplainError, RouteExplainInput,
    RouteExplainProjectedSelection, RouteExplainSnapshot,
};
pub use route_scheduler::RouteCandidateScheduler;
pub use route_snapshot::{
    MAX_SCHEDULE_SLOTS_PER_PRIORITY_TIER, PreparedSnapshotPublication, RouteSnapshot,
    RouteSnapshotBuildError, RouteSnapshotInput, RouteSnapshotRegistry, SnapshotAccessGroup,
    SnapshotAuthenticatedClient, SnapshotCatalogAdmission, SnapshotCatalogEvidence,
    SnapshotClientKeyAuthenticator, SnapshotClientKeyClock, SnapshotClientKeyClockError,
    SnapshotClientKeyView, SnapshotCredentialCatalog, SnapshotEffectiveModel,
    SnapshotExactModelResolution, SnapshotPriorityTierSchedule, SnapshotPublicModel,
    SnapshotRegistryError, SnapshotRoute, SnapshotRouteCandidate, SnapshotRouteCandidateInput,
    SnapshotRoutePolicy, SnapshotRouteSchedule, SnapshotTransformMode, SnapshotTransition,
    SnapshotVersion, SystemSnapshotClientKeyClock,
};
pub use runtime_health::{
    DEFAULT_RUNTIME_HEALTH_SHARD_COUNT, MAX_RUNTIME_HEALTH_ENTRIES_PER_SHARD,
    MAX_RUNTIME_HEALTH_SHARD_COUNT, RuntimeCredentialAccountStatus,
    RuntimeHealthAccountRecoveryProbe, RuntimeHealthAccountRecoveryResult,
    RuntimeHealthAvailability, RuntimeHealthCircuitProbe, RuntimeHealthCircuitProbeResult,
    RuntimeHealthClock, RuntimeHealthClockError, RuntimeHealthError, RuntimeHealthKey,
    RuntimeHealthRegistry, RuntimeHealthRegistryBuildError, SystemRuntimeHealthClock,
};
pub use runtime_management_status::{
    RuntimeManagementQuotaStatus, RuntimeManagementStatusQuery, RuntimeManagementStatusQueryError,
    RuntimeManagementStatusSnapshot, RuntimeManagementStatusTarget,
    RuntimeManagementStatusTargetError,
};
pub use runtime_probe::{
    DEFAULT_RUNTIME_HEALTH_PROBE_EWMA_ALPHA_PER_MILLE, RUNTIME_HEALTH_PROBE_EWMA_SCALE_PER_MILLE,
    RuntimeHealthCircuitProbeOutcome, RuntimeHealthProbeCompletionError, RuntimeHealthProbeError,
    RuntimeHealthProbeOutcome, RuntimeHealthProbePolicy, RuntimeHealthProbePolicyError,
    RuntimeHealthProbeRegistry, RuntimeHealthProbeSnapshot, RuntimeHealthProbeTarget,
    RuntimeHealthProbeTargetError,
};
pub use runtime_quota::{
    DEFAULT_RUNTIME_QUOTA_SHARD_COUNT, MAX_QUOTA_WINDOW_LABEL_BYTES,
    MAX_QUOTA_WINDOWS_PER_SNAPSHOT, MAX_RUNTIME_QUOTA_ENTRIES_PER_SHARD,
    MAX_RUNTIME_QUOTA_SHARD_COUNT, QuotaConfidence, QuotaSnapshot, QuotaSnapshotError, QuotaSource,
    QuotaWindow, QuotaWindowError, RuntimeQuotaAvailability, RuntimeQuotaError,
    RuntimeQuotaRecoveryProbe, RuntimeQuotaRegistry, RuntimeQuotaRegistryBuildError,
    RuntimeQuotaStatusSnapshot, RuntimeQuotaTarget, RuntimeQuotaTargetError,
};
pub use token_count::{
    CountTokensExecution, CountTokensExecutor, CountTokensFuture, ExactTokenCountSource,
    ProviderCountTokensExecutor, UnsupportedCountTokensExecutor,
};
pub use tool_controls::{ToolExecutionConstraints, ToolSelection};

/// Stable component identifier used by architecture smoke tests.
pub const COMPONENT: &str = "gateway-router";

/// A boxed, sendable route-execution operation without coupling this facade to an async-trait
/// macro or a Provider type.
pub type ResponsesFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Client-visible representation requested from the `OpenAI` Responses route.
///
/// This belongs to the Router-owned execution seam rather than a protocol adapter so an executor
/// can choose the already-approved upstream request shape without importing HTTP or wire types.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResponsesResponseMode {
    /// The caller expects one completed JSON response.
    NonStreaming,
    /// The caller expects a server-sent event response.
    Streaming,
}

/// Downstream transport selected by the public Responses ingress.
///
/// This is intentionally independent of the upstream Endpoint transport. A WebSocket client may
/// consume the same bounded Canonical lifecycle while the selected Provider remains HTTP/SSE.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResponsesClientTransport {
    /// Ordinary HTTP response or server-sent events.
    Http,
    /// Persistent `OpenAI` Responses WebSocket mode.
    WebSocket,
}

/// One fully admitted request handed from the HTTP boundary to a Responses executor.
///
/// The request keeps its original client model reference for observability and provider encoding,
/// while `route_id` is the exact Snapshot-approved Route selected by the HTTP boundary when
/// Snapshot authentication is active. The retry gate is created by the bounded downstream
/// transport before execution starts, so pre-first-semantic-event retry and cancellation share one
/// request lifetime without making the Router depend on `gateway-stream`.
#[derive(Clone)]
pub struct ResponsesExecution {
    context: RequestContext,
    request: CanonicalRequest,
    admitted_public_model: Option<String>,
    client_protocol: ProtocolFormat,
    native_payload: Option<Arc<[u8]>>,
    route_id: Option<RouteId>,
    exact_upstream_model: Option<String>,
    route_snapshot: Option<Arc<RouteSnapshot>>,
    mode: ResponsesResponseMode,
    client_transport: ResponsesClientTransport,
    requires_stored_response: bool,
    retry_gate: Arc<dyn TransparentRetryGate>,
    lineage_recorder: Option<Arc<ResponsesExecutionLineageRecorder>>,
    continuation_pin: Option<ResponsesContinuationPin>,
    event_sink: Option<Arc<dyn GatewayEventSink>>,
}

impl ResponsesExecution {
    /// Shares the ingress-owned durable event scope with the concrete router.
    #[must_use]
    pub fn with_event_sink(mut self, sink: Arc<dyn GatewayEventSink>) -> Self {
        self.event_sink = Some(sink);
        self
    }
    /// Optional request-local sink; legacy embeddings use their configured sink.
    #[must_use]
    pub fn event_sink(&self) -> Option<&Arc<dyn GatewayEventSink>> {
        self.event_sink.as_ref()
    }

    /// Creates one execution handoff after HTTP authentication, decoding, and model resolution.
    #[must_use]
    pub fn new(
        context: RequestContext,
        request: CanonicalRequest,
        route_id: Option<RouteId>,
        mode: ResponsesResponseMode,
        retry_gate: Arc<dyn TransparentRetryGate>,
    ) -> Self {
        Self {
            context,
            request,
            admitted_public_model: None,
            client_protocol: ProtocolFormat::OpenAiResponses,
            native_payload: None,
            route_id,
            exact_upstream_model: None,
            route_snapshot: None,
            mode,
            client_transport: ResponsesClientTransport::Http,
            requires_stored_response: false,
            retry_gate,
            lineage_recorder: None,
            continuation_pin: None,
            event_sink: None,
        }
    }

    /// Creates an execution with the ingress-decided protocol and its strictly decoded payload.
    ///
    /// The payload is available only to a same-protocol native adapter. Cross-protocol candidates
    /// must use the Canonical request and the lossless transform admission matrix.
    #[must_use]
    pub fn new_for_protocol(
        context: RequestContext,
        request: CanonicalRequest,
        client_protocol: ProtocolFormat,
        native_payload: Arc<[u8]>,
        route_id: Option<RouteId>,
        mode: ResponsesResponseMode,
        retry_gate: Arc<dyn TransparentRetryGate>,
    ) -> Self {
        Self {
            context,
            request,
            admitted_public_model: None,
            client_protocol,
            native_payload: Some(native_payload),
            route_id,
            exact_upstream_model: None,
            route_snapshot: None,
            mode,
            client_transport: ResponsesClientTransport::Http,
            requires_stored_response: false,
            retry_gate,
            lineage_recorder: None,
            continuation_pin: None,
            event_sink: None,
        }
    }

    /// Returns the correlation context allocated by the ingress boundary.
    #[must_use]
    pub fn context(&self) -> &RequestContext {
        &self.context
    }

    /// Returns the canonical request without exposing any HTTP transport type.
    #[must_use]
    pub fn request(&self) -> &CanonicalRequest {
        &self.request
    }

    /// Consumes only the reviewed local diagnostic field after composition qualification.
    /// The caller must confirm the returned evidence before executing this handoff.
    ///
    /// # Errors
    /// Rejects invalid source-specific shapes without changing the execution request.
    pub fn take_request_metadata(
        &mut self,
    ) -> Result<Option<gateway_core::RequestMetadataEvidence>, GatewayError> {
        let field = match self.client_protocol {
            ProtocolFormat::OpenAiResponses => gateway_core::CODEX_CLIENT_METADATA,
            ProtocolFormat::AnthropicMessages => gateway_core::ANTHROPIC_MESSAGES_METADATA,
            ProtocolFormat::OpenAiChatCompletions | ProtocolFormat::GeminiGenerateContent => {
                return Ok(None);
            }
        };
        let Some(raw) = self.request.extensions.get(field) else {
            return Ok(None);
        };
        let evidence = if self.client_protocol == ProtocolFormat::AnthropicMessages {
            gateway_core::RequestMetadataEvidence::try_new_anthropic(raw.get().to_owned())?
        } else {
            gateway_core::RequestMetadataEvidence::try_new(raw.get().to_owned())?
        };
        let mut remaining = gateway_core::RawExtensions::default();
        for (name, value) in self.request.extensions.iter() {
            if name != field {
                remaining.try_insert(name, value.clone()).map_err(|_| {
                    GatewayError::new(
                        gateway_core::GatewayErrorCode::ClientRequestError,
                        gateway_core::ErrorScope::Request,
                    )
                })?;
            }
        }
        self.request.extensions = remaining;
        Ok(Some(evidence))
    }

    /// Carries the ingress-resolved public identity separately from the original alias.
    #[must_use]
    pub fn with_admitted_public_model(mut self, model: String) -> Self {
        self.admitted_public_model = Some(model);
        self
    }

    /// Returns the resolved public identity; legacy embeddings retain their requested name.
    #[must_use]
    pub fn admitted_public_model(&self) -> &str {
        self.admitted_public_model
            .as_deref()
            .unwrap_or(&self.request.requested_model)
    }

    /// Returns the trusted protocol selected by the ingress decoder.
    #[must_use]
    pub const fn client_protocol(&self) -> ProtocolFormat {
        self.client_protocol
    }

    /// Returns the strictly decoded native body retained for same-protocol forwarding.
    #[must_use]
    pub fn native_payload(&self) -> Option<&Arc<[u8]>> {
        self.native_payload.as_ref()
    }

    /// Returns the Snapshot-approved Route when Snapshot authentication selected one.
    #[must_use]
    pub fn route_id(&self) -> Option<&RouteId> {
        self.route_id.as_ref()
    }

    /// Constrains execution to Candidates carrying one ingress-resolved exact upstream model.
    #[must_use]
    pub fn with_exact_upstream_model(mut self, upstream_model: Option<String>) -> Self {
        self.exact_upstream_model = upstream_model;
        self
    }

    /// Returns the exact upstream-model constraint selected from the pinned authorized Snapshot.
    #[must_use]
    pub fn exact_upstream_model(&self) -> Option<&str> {
        self.exact_upstream_model.as_deref()
    }

    /// Pins execution to the exact immutable Catalog snapshot used by ingress admission.
    #[must_use]
    pub fn with_route_snapshot(mut self, snapshot: Option<Arc<RouteSnapshot>>) -> Self {
        self.route_snapshot = snapshot;
        self
    }

    /// Returns the ingress-pinned Catalog snapshot, when Snapshot authentication was active.
    #[must_use]
    pub fn route_snapshot(&self) -> Option<&Arc<RouteSnapshot>> {
        self.route_snapshot.as_ref()
    }

    /// Returns the requested public response representation.
    #[must_use]
    pub const fn mode(&self) -> ResponsesResponseMode {
        self.mode
    }

    /// Selects the downstream Responses transport without changing the upstream protocol.
    #[must_use]
    pub const fn with_client_transport(
        mut self,
        client_transport: ResponsesClientTransport,
    ) -> Self {
        self.client_transport = client_transport;
        self
    }

    /// Returns the public Responses transport selected at ingress.
    #[must_use]
    pub const fn client_transport(&self) -> ResponsesClientTransport {
        self.client_transport
    }

    /// Requires the selected candidate to declare CPAR stored-response semantics.
    #[must_use]
    pub const fn with_stored_response_required(mut self, required: bool) -> Self {
        self.requires_stored_response = required;
        self
    }

    /// Returns the ingress requirement for an owned stored-response root.
    #[must_use]
    pub const fn requires_stored_response(&self) -> bool {
        self.requires_stored_response
    }

    /// Returns the request's downstream-owned retry and cancellation gate.
    #[must_use]
    pub fn retry_gate(&self) -> &Arc<dyn TransparentRetryGate> {
        &self.retry_gate
    }

    /// Attaches the request-local successful-attempt lineage recorder used by opt-in storage.
    #[must_use]
    pub fn with_lineage_recorder(
        mut self,
        recorder: Arc<ResponsesExecutionLineageRecorder>,
    ) -> Self {
        self.lineage_recorder = Some(recorder);
        self
    }

    /// Returns the optional request-local successful-attempt lineage recorder.
    #[must_use]
    pub fn lineage_recorder(&self) -> Option<&Arc<ResponsesExecutionLineageRecorder>> {
        self.lineage_recorder.as_ref()
    }

    /// Attaches exact Client-Key-owned stored lineage for a no-fallback execution.
    #[must_use]
    pub fn with_continuation_pin(mut self, pin: ResponsesContinuationPin) -> Self {
        self.native_payload = None;
        self.continuation_pin = Some(pin);
        self
    }

    /// Returns the optional exact stored-history execution pin.
    #[must_use]
    pub const fn continuation_pin(&self) -> Option<&ResponsesContinuationPin> {
        self.continuation_pin.as_ref()
    }

    fn into_legacy_parts(self) -> (RequestContext, CanonicalRequest) {
        (self.context, self.request)
    }
}

impl fmt::Debug for ResponsesExecution {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ResponsesExecution")
            .field("context", &self.context)
            .field("request", &self.request)
            .field("admitted_public_model", &"<redacted>")
            .field("client_protocol", &self.client_protocol)
            .field(
                "native_payload_len",
                &self.native_payload.as_ref().map(|payload| payload.len()),
            )
            .field("route_id", &self.route_id)
            .field(
                "exact_upstream_model_present",
                &self.exact_upstream_model.is_some(),
            )
            .field("route_snapshot_pinned", &self.route_snapshot.is_some())
            .field("mode", &self.mode)
            .field("client_transport", &self.client_transport)
            .field("requires_stored_response", &self.requires_stored_response)
            .field("retry_gate", &"<downstream-owned>")
            .field("lineage_recorder", &self.lineage_recorder.is_some())
            .field("continuation_pin", &self.continuation_pin.is_some())
            .field("event_sink", &self.event_sink.is_some())
            .finish()
    }
}

/// Starts one selected Responses execution without exposing a Provider boundary to transport
/// crates.
///
/// P1 deliberately has no catalog lookup, retry policy, credential selection, or route snapshot.
/// A later router implementation can add those internals while preserving this core-only surface.
pub trait ResponsesExecutor: Send + Sync {
    /// Qualifies local Request metadata consumption before admission, without lease or I/O.
    /// Unsupported compositions keep the original request and fail closed.
    ///
    /// # Errors
    /// Rejects fields without an explicit adapter/protocol/mode local-consumer contract.
    fn prepare_request_metadata(
        &self,
        execution: &mut ResponsesExecution,
    ) -> Result<Option<gateway_core::RequestMetadataEvidence>, GatewayError> {
        if [
            gateway_core::CODEX_CLIENT_METADATA,
            gateway_core::ANTHROPIC_MESSAGES_METADATA,
        ]
        .into_iter()
        .any(|field| execution.request().extensions.get(field).is_some())
        {
            return Err(GatewayError::new(
                gateway_core::GatewayErrorCode::ClientRequestError,
                gateway_core::ErrorScope::Request,
            ));
        }
        Ok(None)
    }
    /// Returns whether this executor can publish exact successful-attempt lineage for local store.
    #[must_use]
    fn supports_stored_response_lineage(&self) -> bool {
        false
    }

    /// Returns whether this executor enforces exact stored-history lineage without fallback.
    #[must_use]
    fn supports_stored_response_continuity(&self) -> bool {
        false
    }

    /// Starts one execution and returns its pull-only canonical event source.
    fn execute(
        &self,
        context: RequestContext,
        request: CanonicalRequest,
    ) -> ResponsesFuture<'_, Result<Box<dyn ResponsesEventSource>, GatewayError>>;

    /// Starts an execution after the HTTP boundary has supplied route, response-mode, and
    /// downstream retry context.
    ///
    /// The default retains the P1 execution surface for legacy embeddings. P3 aggregation
    /// executors override it to consume the Snapshot-approved Route and shared retry gate.
    fn execute_routed(
        &self,
        execution: ResponsesExecution,
    ) -> ResponsesFuture<'_, Result<Box<dyn ResponsesEventSource>, GatewayError>> {
        let (context, request) = execution.into_legacy_parts();
        self.execute(context, request)
    }
}

/// Pull-only canonical output available to an HTTP or other downstream transport.
///
/// It is intentionally distinct from `gateway_provider::CanonicalEventSource`: transports see
/// only router-owned canonical types, never Provider traits or concrete Provider implementations.
pub trait ResponsesEventSource: Send {
    /// Returns only confirmed summary items already received on a qualified Messages path.
    /// No upstream reads occur; absent evidence remains unknown.
    fn decoded_messages_summary(&self) -> Option<gateway_core::MessagesSummaryEvidence> {
        None
    }
    /// Returns the next canonical event or normal end-of-source.
    fn next_event(&mut self) -> ResponsesFuture<'_, Result<Option<CanonicalEvent>, GatewayError>>;

    /// Returns Usage already validated by the current attempt's decoder but still buffered.
    ///
    /// This never reads more upstream data or predicts counters. A transport may retain this
    /// evidence when content projection fails or the client cancels before the Usage event is
    /// consumed. Sources without buffered evidence retain the default `None`.
    fn decoded_usage(&self) -> Option<gateway_core::Usage> {
        None
    }
}

/// One deterministic P1 mock event scheduled relative to the preceding source pull.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeterministicMockEmission {
    after: Duration,
    event: CanonicalEvent,
}

impl DeterministicMockEmission {
    /// Creates one scheduled event for [`DeterministicMockResponsesExecutor`].
    #[must_use]
    pub const fn new(after: Duration, event: CanonicalEvent) -> Self {
        Self { after, event }
    }

    /// Returns the delay before this event becomes available.
    #[must_use]
    pub const fn after(&self) -> Duration {
        self.after
    }

    /// Returns the canonical event retained by this fixture entry.
    #[must_use]
    pub const fn event(&self) -> &CanonicalEvent {
        &self.event
    }
}

/// P1's router-facing deterministic executor backed internally by the P1-06 Mock Provider.
///
/// Its public constructor accepts only canonical data, so `gateway-http-actix` can use the P1
/// vertical slice without a direct dependency on `gateway-provider` or leaked Provider types.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeterministicMockResponsesExecutor {
    provider: DeterministicMockProvider,
}

/// Router-facing bridge for two real Provider execution modes.
///
/// The ingress protocol decides whether the downstream response is streaming.  This bridge
/// selects the matching already-configured Provider adapter while preserving the Router rule that
/// HTTP crates never import a concrete Provider type.  The two adapters may share credentials and
/// a transport, but their wire modes are explicit and cannot be silently substituted.
#[derive(Clone)]
pub struct RoutedProviderResponsesExecutor {
    non_streaming: Arc<dyn InferenceAdapter>,
    streaming: Arc<dyn InferenceAdapter>,
}

impl RoutedProviderResponsesExecutor {
    /// Creates an executor from explicit non-streaming and streaming Provider adapters.
    #[must_use]
    pub fn new(
        non_streaming: Arc<dyn InferenceAdapter>,
        streaming: Arc<dyn InferenceAdapter>,
    ) -> Self {
        Self {
            non_streaming,
            streaming,
        }
    }

    fn provider_for_mode(&self, mode: ResponsesResponseMode) -> Arc<dyn InferenceAdapter> {
        match mode {
            ResponsesResponseMode::NonStreaming => Arc::clone(&self.non_streaming),
            ResponsesResponseMode::Streaming => Arc::clone(&self.streaming),
        }
    }
}

impl fmt::Debug for RoutedProviderResponsesExecutor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RoutedProviderResponsesExecutor")
            .field("non_streaming", &"<injected>")
            .field("streaming", &"<injected>")
            .finish()
    }
}

impl ResponsesExecutor for RoutedProviderResponsesExecutor {
    fn execute(
        &self,
        context: RequestContext,
        request: CanonicalRequest,
    ) -> ResponsesFuture<'_, Result<Box<dyn ResponsesEventSource>, GatewayError>> {
        let provider = Arc::clone(&self.non_streaming);
        Box::pin(async move {
            let source = provider.execute(context, request).await?;
            Ok(Box::new(ProviderResponsesEventSource { source }) as Box<dyn ResponsesEventSource>)
        })
    }

    fn execute_routed(
        &self,
        execution: ResponsesExecution,
    ) -> ResponsesFuture<'_, Result<Box<dyn ResponsesEventSource>, GatewayError>> {
        let provider = self.provider_for_mode(execution.mode());
        let (context, request) = execution.into_legacy_parts();
        Box::pin(async move {
            let source = provider.execute(context, request).await?;
            Ok(Box::new(ProviderResponsesEventSource { source }) as Box<dyn ResponsesEventSource>)
        })
    }
}

impl DeterministicMockResponsesExecutor {
    /// Validates a canonical mock script and creates a reusable P1 executor.
    ///
    /// # Errors
    ///
    /// Returns the existing canonical stream lifecycle error when `emissions` is malformed or
    /// incomplete.
    pub fn try_new(
        provider_id: ProviderId,
        emissions: Vec<DeterministicMockEmission>,
    ) -> Result<Self, GatewayError> {
        let emissions = emissions
            .into_iter()
            .map(|emission| MockEmission::new(emission.after, emission.event))
            .collect();
        let fixture = MockFixture::try_events(emissions)?;

        Ok(Self {
            provider: DeterministicMockProvider::new(provider_id, fixture),
        })
    }
}

impl ResponsesExecutor for DeterministicMockResponsesExecutor {
    fn execute(
        &self,
        context: RequestContext,
        request: CanonicalRequest,
    ) -> ResponsesFuture<'_, Result<Box<dyn ResponsesEventSource>, GatewayError>> {
        let provider = self.provider.clone();

        Box::pin(async move {
            let source = provider.execute(context, request).await?;
            Ok(Box::new(ProviderResponsesEventSource { source }) as Box<dyn ResponsesEventSource>)
        })
    }
}

/// Private adapter that keeps the Provider source behind the router facade.
struct ProviderResponsesEventSource {
    source: Box<dyn CanonicalEventSource>,
}

impl ResponsesEventSource for ProviderResponsesEventSource {
    fn next_event(&mut self) -> ResponsesFuture<'_, Result<Option<CanonicalEvent>, GatewayError>> {
        let future: ProviderFuture<'_, Result<Option<CanonicalEvent>, GatewayError>> =
            self.source.next_event();
        future
    }
}
