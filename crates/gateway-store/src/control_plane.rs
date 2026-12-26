//! Typed version-scoped control-plane Repository and transactional write boundary.
//!
//! This module deliberately models persisted administrative configuration only. It never enters
//! a Provider trait or the inference request path. P2-06 compiles these rows into a validated
//! runtime view; P2-07 owns publication of that view.

mod account_restoration;
pub use account_restoration::{AccountRestorationReview, RestoredAccount};
mod configuration_diff;
use std::collections::BTreeMap;
mod configuration_edit;
pub use configuration_edit::{ConfigurationEditOrigin, ConfigurationEditSource};
mod catalog_inventory;
mod request_history;
pub use request_history::{RequestHistoryPage, RequestHistoryQuery};
mod resource_inventory;
pub use catalog_inventory::{
    CatalogModelPage, CatalogModelQuery, CatalogModelRow, CatalogTargetHeader,
};
pub use configuration_diff::{
    ConfigurationDiffError, ConfigurationDiffPage, ConfigurationDiffQuery, ConfigurationDiffReader,
    ConfigurationResourceChange,
};
pub use resource_inventory::{
    AccountConnection, CredentialIdentityProjector, ManagedCredential, ResourceInventoryPage,
    ResourceInventoryQuery, ResourceInventoryReader,
};

use std::{fmt, path::Path};

use gateway_core::{
    AccessGroupId, ClientKeyId, CredentialId, EgressPolicyId, EndpointId, InvalidIdentifier,
    PublicModelId, RouteCandidateId, RouteId, UpstreamId,
};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use crate::{
    StoreError, StoreResult,
    billing_ledger::{
        BillingPriceCatalog, insert_catalog_in_transaction, list_catalogs_bounded_from_connection,
        load_catalog_from_connection,
    },
    migrate,
    secret_store::{EncryptedSecret, KeyVersion},
};

/// Global management catalog capacity, shared by enumeration and atomic append admission.
pub const MAX_MANAGEMENT_BILLING_CATALOGS: usize = 256;

const CLIENT_KEY_DIGEST_BYTES: usize = 32;
const ROUTING_PRICE_CATALOG_ID_BYTES: usize = 128;

/// Validated bounds for a revision-consistent routing resource page.
#[derive(Clone, Copy, Debug)]
pub struct RoutingPageQuery<'query> {
    expected_revision: Option<i64>,
    after: &'query str,
    limit: u16,
}

impl<'query> RoutingPageQuery<'query> {
    /// Admits 1–200 rows. Continuations require a revision and a bounded nonempty key.
    #[must_use]
    pub fn try_new(
        expected_revision: Option<i64>,
        after: Option<&'query str>,
        limit: u16,
    ) -> Option<Self> {
        if !(1..=200).contains(&limit)
            || expected_revision.is_some_and(|value| value < 0)
            || after.is_some_and(|value| {
                value.is_empty() || value.len() > 256 || expected_revision.is_none()
            })
        {
            return None;
        }
        Some(Self {
            expected_revision,
            after: after.unwrap_or(""),
            limit,
        })
    }
}

/// One safe routing resource page and metadata read from the same `SQLite` transaction.
#[derive(Debug)]
pub struct RoutingResourcePage<T> {
    /// Configuration identity, status and revision for this page.
    pub version: ConfigVersion,
    /// At most the requested number of resources, ordered by their stable key.
    pub items: Vec<T>,
    /// Last returned key when another page exists; callers bind it to resource kind and version.
    pub next_after: Option<String>,
}

/// Stable identifier for one version-scoped administrative configuration graph.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ConfigVersionId(String);

impl ConfigVersionId {
    /// Creates a non-empty opaque Config Version identifier.
    ///
    /// `SQLite` retains the final bounded and non-whitespace admission checks. Keeping this type
    /// opaque preserves version identity without prematurely assigning publication semantics.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidIdentifier::Empty`] when `value` is empty.
    pub fn try_new(value: impl Into<String>) -> Result<Self, InvalidIdentifier> {
        let value = value.into();
        if value.is_empty() {
            return Err(InvalidIdentifier::Empty);
        }
        Ok(Self(value))
    }

    /// Returns the opaque Config Version representation.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for ConfigVersionId {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for ConfigVersionId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl TryFrom<String> for ConfigVersionId {
    type Error = InvalidIdentifier;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::try_new(value)
    }
}

impl TryFrom<&str> for ConfigVersionId {
    type Error = InvalidIdentifier;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::try_new(value)
    }
}

/// Persisted lifecycle state of a configuration graph.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConfigVersionStatus {
    /// A structurally writable configuration that has not been published.
    Draft,
    /// The only active configuration allowed by the schema.
    Active,
    /// A retained historical configuration that is not active.
    Archived,
}

impl ConfigVersionStatus {
    const fn as_sql(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Active => "active",
            Self::Archived => "archived",
        }
    }

    fn from_sql(value: &str) -> Option<Self> {
        match value {
            "draft" => Some(Self::Draft),
            "active" => Some(Self::Active),
            "archived" => Some(Self::Archived),
            _ => None,
        }
    }
}

/// Persisted lifecycle state of an upstream credential.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CredentialStatus {
    /// The encrypted credential is eligible for later scheduling.
    Active,
    /// The credential is retained while a future runtime cooldown is in effect.
    Cooling,
    /// The credential requires reauthorization before it can be eligible again.
    Unauthorized,
    /// The credential is administratively disabled.
    Disabled,
}

impl CredentialStatus {
    const fn as_sql(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Cooling => "cooling",
            Self::Unauthorized => "unauthorized",
            Self::Disabled => "disabled",
        }
    }

    fn from_sql(value: &str) -> Option<Self> {
        match value {
            "active" => Some(Self::Active),
            "cooling" => Some(Self::Cooling),
            "unauthorized" => Some(Self::Unauthorized),
            "disabled" => Some(Self::Disabled),
            _ => None,
        }
    }
}

/// Persisted administrative state shared by Public Models and Access Groups.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AdministrativeStatus {
    /// The record is administratively enabled.
    Active,
    /// The record remains stored but is administratively disabled.
    Disabled,
}

impl AdministrativeStatus {
    const fn as_sql(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Disabled => "disabled",
        }
    }

    fn from_sql(value: &str) -> Option<Self> {
        match value {
            "active" => Some(Self::Active),
            "disabled" => Some(Self::Disabled),
            _ => None,
        }
    }
}

/// Endpoint transport admitted by the P2-01 schema.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EndpointTransport {
    /// Plain request/response HTTP transport.
    Http,
    /// Server-sent events transport.
    Sse,
    /// WebSocket transport.
    Websocket,
}

impl EndpointTransport {
    const fn as_sql(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Sse => "sse",
            Self::Websocket => "websocket",
        }
    }

    fn from_sql(value: &str) -> Option<Self> {
        match value {
            "http" => Some(Self::Http),
            "sse" => Some(Self::Sse),
            "websocket" => Some(Self::Websocket),
            _ => None,
        }
    }
}

/// Closed comparison semantics for one Config-Version-bound routing price policy.
///
/// The Store deliberately persists an explicit algorithm version. A later implementation cannot
/// silently reinterpret an archived or rollback Config Version with different cost semantics.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RoutingPriceComparison {
    /// Compare immutable token-rate vectors by component-wise dominance without estimating usage.
    RateDominanceV1,
}

impl RoutingPriceComparison {
    const fn as_sql(self) -> &'static str {
        match self {
            Self::RateDominanceV1 => "rate_dominance_v1",
        }
    }

    fn from_sql(value: &str) -> Option<Self> {
        match value {
            "rate_dominance_v1" => Some(Self::RateDominanceV1),
            _ => None,
        }
    }
}

/// Exact immutable billing catalog and comparison semantics selected by one Config Version.
///
/// This is configuration identity only. It contains no credential, request, live quota, health,
/// or derived token estimate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RoutingPricePolicyConfiguration {
    /// Immutable P13-05 billing catalog version used by this Config Version.
    pub catalog_version_id: String,
    /// Closed comparison algorithm whose meaning is preserved across rollback.
    pub comparison: RoutingPriceComparison,
}

impl RoutingPricePolicyConfiguration {
    /// Creates a bounded catalog binding without changing its opaque identifier.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::InvalidRoutingPricePolicyConfiguration`] when the catalog identity
    /// is blank after trimming or exceeds 128 UTF-8 bytes.
    pub fn try_new(
        catalog_version_id: impl Into<String>,
        comparison: RoutingPriceComparison,
    ) -> StoreResult<Self> {
        let catalog_version_id = catalog_version_id.into();
        if catalog_version_id.trim().is_empty()
            || catalog_version_id.len() > ROUTING_PRICE_CATALOG_ID_BYTES
        {
            return Err(StoreError::InvalidRoutingPricePolicyConfiguration);
        }
        Ok(Self {
            catalog_version_id,
            comparison,
        })
    }
}

/// Persisted redirect behavior for one `EgressPolicy`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StoredEgressRedirectMode {
    /// Redirect responses must not be followed.
    Deny,
    /// Only same-origin, fully revalidated redirects may be followed.
    SameOrigin,
    /// Fully revalidated redirects to another configured Host may be followed.
    Revalidate,
}

impl StoredEgressRedirectMode {
    const fn as_sql(self) -> &'static str {
        match self {
            Self::Deny => "deny",
            Self::SameOrigin => "same_origin",
            Self::Revalidate => "revalidate",
        }
    }

    fn from_sql(value: &str) -> Option<Self> {
        match value {
            "deny" => Some(Self::Deny),
            "same_origin" => Some(Self::SameOrigin),
            "revalidate" => Some(Self::Revalidate),
            _ => None,
        }
    }
}

/// Persisted Client Key lifecycle state, independent from the cryptographic implementation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StoredClientKeyStatus {
    /// The Key may be used subject to its optional expiry.
    Active,
    /// The Key remains stored but cannot authenticate.
    Disabled,
    /// The Key has been permanently revoked.
    Revoked,
}

impl StoredClientKeyStatus {
    const fn as_sql(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Disabled => "disabled",
            Self::Revoked => "revoked",
        }
    }

    fn from_sql(value: &str) -> Option<Self> {
        match value {
            "active" => Some(Self::Active),
            "disabled" => Some(Self::Disabled),
            "revoked" => Some(Self::Revoked),
            _ => None,
        }
    }
}

/// Route scheduling policy stored by P2-02.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RoutePolicy {
    /// Select candidates in ordinary rotation.
    RoundRobin,
    /// Select candidates with a future smooth weighted round-robin scheduler.
    SmoothWeightedRoundRobin,
    /// Prefer lower-priority tiers and fail over only when needed.
    PriorityFailover,
    /// Explicit production weighted rotation, separate from the legacy default.
    WeightedRoundRobin,
    /// Fill the first eligible candidate and credential before falling back.
    FillFirst,
}

impl RoutePolicy {
    /// Whether production composition admits this policy; legacy failover remains unsupported.
    #[must_use]
    pub const fn is_serving_policy(self) -> bool {
        matches!(
            self,
            Self::SmoothWeightedRoundRobin
                | Self::RoundRobin
                | Self::WeightedRoundRobin
                | Self::FillFirst
        )
    }

    /// Explicit production strategy; legacy rows retain their original policy meaning.
    const fn selection_sql(self) -> &'static str {
        match self {
            Self::WeightedRoundRobin => "weighted_round_robin",
            Self::FillFirst => "fill_first",
            _ => "legacy",
        }
    }

    const fn as_sql(self) -> &'static str {
        match self {
            Self::RoundRobin => "round_robin",
            Self::SmoothWeightedRoundRobin | Self::WeightedRoundRobin | Self::FillFirst => {
                "smooth_weighted_round_robin"
            }
            Self::PriorityFailover => "priority_failover",
        }
    }

    fn from_sql(value: &str) -> Option<Self> {
        match value {
            "round_robin" => Some(Self::RoundRobin),
            "smooth_weighted_round_robin" => Some(Self::SmoothWeightedRoundRobin),
            "priority_failover" => Some(Self::PriorityFailover),
            _ => None,
        }
    }
}

/// The only Candidate credential scope admitted by P2-02.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CredentialScope {
    /// Later scheduling chooses among the selected Endpoint's bindings.
    EndpointBindings,
}

impl CredentialScope {
    const fn as_sql(self) -> &'static str {
        match self {
            Self::EndpointBindings => "endpoint_bindings",
        }
    }

    fn from_sql(value: &str) -> Option<Self> {
        match value {
            "endpoint_bindings" => Some(Self::EndpointBindings),
            _ => None,
        }
    }
}

/// The structural conversion mode for a Route Candidate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransformMode {
    /// The request may be forwarded without a canonical conversion.
    Passthrough,
    /// The request uses the canonical gateway representation.
    Canonical,
    /// The request uses a later lossless compatibility bridge.
    LosslessBridge,
    /// The request uses Canonical semantics for the native protocol and a proven lossless
    /// bridge when the client speaks another registered protocol.
    CanonicalBridge,
}

impl TransformMode {
    const fn as_sql(self) -> &'static str {
        match self {
            Self::Passthrough => "passthrough",
            Self::Canonical => "canonical",
            Self::LosslessBridge => "lossless_bridge",
            Self::CanonicalBridge => "canonical_bridge",
        }
    }

    fn from_sql(value: &str) -> Option<Self> {
        match value {
            "passthrough" => Some(Self::Passthrough),
            "canonical" => Some(Self::Canonical),
            "lossless_bridge" => Some(Self::LosslessBridge),
            "canonical_bridge" => Some(Self::CanonicalBridge),
            _ => None,
        }
    }
}

/// Root row of a version-scoped control-plane graph.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfigVersion {
    /// Stable graph identity.
    pub id: ConfigVersionId,
    /// Optional parent graph identity retained for later clone/rollback policy.
    pub parent_id: Option<ConfigVersionId>,
    /// Persisted configuration state; P2-05 does not publish it.
    pub status: ConfigVersionStatus,
    /// Monotonic draft-graph revision used for fail-closed management writes.
    pub revision: i64,
    /// Creation timestamp in Unix milliseconds.
    pub created_at_ms: i64,
    /// Non-secret operator description.
    pub description: String,
}

/// One configured upstream.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UpstreamConfiguration {
    /// Stable upstream identity within the version.
    pub id: UpstreamId,
    /// Non-secret unique upstream name within the version.
    pub name: String,
    /// Provider family or upstream kind.
    pub kind: String,
    /// Administrative eligibility bit.
    pub enabled: bool,
    /// Structural JSON array; semantic validation is deferred to P2-06.
    pub tags_json: String,
    /// Optional same-version `EgressPolicy` reference; enabled use is validated by P2-09.
    pub egress_policy_id: Option<EgressPolicyId>,
}

/// Version-scoped structural storage for one outbound `EgressPolicy`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EgressPolicyConfiguration {
    /// Stable policy identity within the Config Version.
    pub id: EgressPolicyId,
    /// Non-secret unique policy name within the Config Version.
    pub name: String,
    /// Structural JSON array of scheme labels, parsed semantically by P2-09.
    pub allowed_schemes_json: String,
    /// Structural JSON array of exact Host labels, parsed semantically by P2-09.
    pub allowed_hosts_json: String,
    /// Structural JSON array of effective port integers, parsed semantically by P2-09.
    pub allowed_ports_json: String,
    /// Structural JSON array of CIDR strings, parsed semantically by P2-09.
    pub allowed_cidrs_json: String,
    /// Redirect mode stored independently from the transport implementation.
    pub redirect_mode: StoredEgressRedirectMode,
    /// Bound for an enabled redirect mode; zero only when redirects are denied.
    pub max_redirects: i64,
}

/// Stable Config-Version-scoped identity for one compatible proxy pool.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct CompatibleProxyPoolId(String);

impl CompatibleProxyPoolId {
    /// Creates one bounded, trimmed opaque pool identity.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::InvalidCompatibleEgressConfiguration`] for an empty, overlong,
    /// whitespace-surrounded, or control-bearing identity.
    pub fn try_new(value: impl Into<String>) -> StoreResult<Self> {
        let value = value.into();
        validate_compatible_egress_text(&value, 128)?;
        Ok(Self(value))
    }

    /// Returns the opaque persisted representation.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for CompatibleProxyPoolId {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for CompatibleProxyPoolId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl TryFrom<String> for CompatibleProxyPoolId {
    type Error = StoreError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::try_new(value)
    }
}

impl TryFrom<&str> for CompatibleProxyPoolId {
    type Error = StoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::try_new(value)
    }
}

/// Stable Config-Version-scoped identity for one compatible proxy node.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct CompatibleProxyNodeId(String);

impl CompatibleProxyNodeId {
    /// Creates one bounded, trimmed opaque node identity.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::InvalidCompatibleEgressConfiguration`] for an empty, overlong,
    /// whitespace-surrounded, or control-bearing identity.
    pub fn try_new(value: impl Into<String>) -> StoreResult<Self> {
        let value = value.into();
        validate_compatible_egress_text(&value, 128)?;
        Ok(Self(value))
    }

    /// Returns the opaque persisted representation.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for CompatibleProxyNodeId {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for CompatibleProxyNodeId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl TryFrom<String> for CompatibleProxyNodeId {
    type Error = StoreError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::try_new(value)
    }
}

impl TryFrom<&str> for CompatibleProxyNodeId {
    type Error = StoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::try_new(value)
    }
}

/// Version-scoped metadata for one compatible proxy pool.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompatibleProxyPoolConfiguration {
    /// Stable pool identity within the Config Version.
    pub id: CompatibleProxyPoolId,
    /// Exact owning Upstream/Provider instance.
    pub upstream_id: UpstreamId,
    /// Non-secret operator display name.
    pub name: String,
    /// Administrative eligibility bit.
    pub enabled: bool,
}

/// Version-scoped encrypted compatible proxy node.
pub struct CompatibleProxyNodeConfiguration {
    /// Stable node identity within the Config Version.
    pub id: CompatibleProxyNodeId,
    /// Exact owning Upstream/Provider instance.
    pub upstream_id: UpstreamId,
    /// Optional same-Upstream pool. Absence makes this a standalone fixed proxy.
    pub pool_id: Option<CompatibleProxyPoolId>,
    /// Non-secret operator display name.
    pub name: String,
    /// AEAD-sealed local-DNS SOCKS5 endpoint.
    pub encrypted_proxy: EncryptedSecret,
    /// Administrative eligibility bit.
    pub enabled: bool,
    /// Smooth weighted pool-selection weight; standalone nodes require one.
    pub weight: u16,
    /// Maximum concurrent leases assigned to this node.
    pub maximum_concurrency: u32,
}

impl fmt::Debug for CompatibleProxyNodeConfiguration {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CompatibleProxyNodeConfiguration")
            .field("id", &self.id)
            .field("upstream_id", &self.upstream_id)
            .field("pool_id", &self.pool_id)
            .field("name", &self.name)
            .field("encrypted_proxy", &"<redacted>")
            .field("enabled", &self.enabled)
            .field("weight", &self.weight)
            .field("maximum_concurrency", &self.maximum_concurrency)
            .finish()
    }
}

/// Persisted target selected by one exact Endpoint-Credential binding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CompatibleEgressTargetConfiguration {
    /// Use the direct transport profile.
    Direct,
    /// Use one same-Upstream standalone proxy node.
    FixedProxy(CompatibleProxyNodeId),
    /// Select one member from one same-Upstream proxy pool.
    ProxyPool(CompatibleProxyPoolId),
}

/// Persisted failure-attribution owner for compatible egress.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StoredCompatibleFailureScope {
    /// Attribute transport failure to the Endpoint.
    Endpoint,
    /// Attribute transport failure to the exact Endpoint-Credential binding.
    Credential,
    /// Attribute transport failure to the selected egress node.
    EgressNode,
}

impl StoredCompatibleFailureScope {
    const fn as_sql(self) -> &'static str {
        match self {
            Self::Endpoint => "endpoint",
            Self::Credential => "credential",
            Self::EgressNode => "egress_node",
        }
    }

    fn from_sql(value: &str) -> Option<Self> {
        match value {
            "endpoint" => Some(Self::Endpoint),
            "credential" => Some(Self::Credential),
            "egress_node" => Some(Self::EgressNode),
            _ => None,
        }
    }
}

/// Persisted account-to-egress stickiness policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StoredCompatibleStickiness {
    /// No assignment is retained after the request.
    None,
    /// Retain stable behavior for the exact Credential while eligible.
    Credential,
    /// Retain the exact Credential and exact egress node pairing.
    CredentialAndEgress,
}

impl StoredCompatibleStickiness {
    const fn as_sql(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Credential => "credential",
            Self::CredentialAndEgress => "credential_and_egress",
        }
    }

    fn from_sql(value: &str) -> Option<Self> {
        match value {
            "none" => Some(Self::None),
            "credential" => Some(Self::Credential),
            "credential_and_egress" => Some(Self::CredentialAndEgress),
            _ => None,
        }
    }
}

/// Version-scoped compatible egress settings for one exact Endpoint-Credential binding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompatibleEgressBindingConfiguration {
    /// Existing Endpoint identity.
    pub endpoint_id: EndpointId,
    /// Existing Credential identity.
    pub credential_id: CredentialId,
    /// Direct, standalone fixed proxy, or named proxy pool target.
    pub target: CompatibleEgressTargetConfiguration,
    /// Exact state identity that owns a transport failure.
    pub failure_scope: StoredCompatibleFailureScope,
    /// Exact Credential/node stickiness behavior.
    pub stickiness: StoredCompatibleStickiness,
    /// Total pre-submit attempt bound, including the first attempt.
    pub pre_submit_max_attempts: u8,
}

/// One protocol-specific upstream endpoint.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EndpointConfiguration {
    /// Bounded versioned target request options and encrypted header references.
    pub request_policy: gateway_core::request_policy::RequestPolicy,
    /// Stable endpoint identity within the version.
    pub id: EndpointId,
    /// The owning upstream.
    pub upstream_id: UpstreamId,
    /// Later Provider adapter identifier.
    pub adapter_id: String,
    /// Single upstream protocol format.
    pub api_format: String,
    /// Configured base URL; P2-09 validates egress admission.
    pub base_url: String,
    /// Configured inference path.
    pub inference_path: String,
    /// Optional catalog path.
    pub models_path: Option<String>,
    /// Validated endpoint transport.
    pub transport: EndpointTransport,
    /// Administrative eligibility bit.
    pub enabled: bool,
}

/// One opaque AEAD-protected upstream credential.
pub struct CredentialConfiguration {
    /// Stable credential identity within the version.
    pub id: CredentialId,
    /// The owning upstream.
    pub upstream_id: UpstreamId,
    /// Non-secret credential kind.
    pub kind: String,
    /// Opaque encrypted envelope; never plaintext credential material.
    pub encrypted_secret: EncryptedSecret,
    /// Persisted lifecycle state.
    pub status: CredentialStatus,
    /// Non-negative record revision.
    pub revision: i64,
}

impl fmt::Debug for CredentialConfiguration {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CredentialConfiguration")
            .field("id", &self.id)
            .field("upstream_id", &self.upstream_id)
            .field("kind", &self.kind)
            .field("encrypted_secret", &self.encrypted_secret)
            .field("status", &self.status)
            .field("revision", &self.revision)
            .finish()
    }
}

/// One Endpoint-to-Credential scheduling binding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EndpointCredentialBindingConfiguration {
    /// The bound endpoint.
    pub endpoint_id: EndpointId,
    /// The bound encrypted credential.
    pub credential_id: CredentialId,
    /// The common owning upstream required by the composite foreign keys.
    pub upstream_id: UpstreamId,
    /// Administrative eligibility bit.
    pub enabled: bool,
    /// Lower value has higher future priority.
    pub priority: i64,
    /// Positive scheduling weight.
    pub weight: i64,
    /// Positive future concurrency limit.
    pub concurrency: i64,
}

/// One client-visible public model.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublicModelConfiguration {
    /// Stable public model identity within the version.
    pub id: PublicModelId,
    /// Exact public model name.
    pub model_name: String,
    /// Persisted administrative state.
    pub status: AdministrativeStatus,
    /// Non-secret display label.
    pub display_name: String,
    /// Structural JSON object; semantic validation is deferred to P2-06.
    pub capabilities_json: String,
}

/// One exact Alias-to-Public-Model relation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModelAliasConfiguration {
    /// Exact alias text.
    pub alias: String,
    /// Referenced public model.
    pub public_model_id: PublicModelId,
}

/// One public-model routing configuration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModelRouteConfiguration {
    /// Stable Route identity within the version.
    pub id: RouteId,
    /// Referenced public model.
    pub public_model_id: PublicModelId,
    /// Later runtime selection policy.
    pub policy: RoutePolicy,
    /// Positive attempt bound.
    pub max_attempts: i64,
    /// Positive first-event bootstrap timeout.
    pub bootstrap_timeout_ms: i64,
}

/// One structural candidate for a Route.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RouteCandidateConfiguration {
    /// Stable Candidate identity within the version.
    pub id: RouteCandidateId,
    /// Referenced route.
    pub route_id: RouteId,
    /// Referenced endpoint.
    pub endpoint_id: EndpointId,
    /// Model text sent to the upstream.
    pub upstream_model: String,
    /// Credential selection scope.
    pub credential_scope: CredentialScope,
    /// Requested conversion mode.
    pub transform_mode: TransformMode,
    /// Administrative eligibility bit.
    pub enabled: bool,
    /// Lower value has higher future priority.
    pub priority: i64,
    /// Positive scheduling weight.
    pub weight: i64,
    /// Structural JSON object; semantic validation is deferred to P2-06.
    pub capability_override_json: String,
}

/// One Access Group definition.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccessGroupConfiguration {
    /// Stable Access Group identity within the version.
    pub id: AccessGroupId,
    /// Non-secret unique group name within the version.
    pub name: String,
    /// Persisted administrative state.
    pub status: AdministrativeStatus,
    /// Structural JSON object; semantic validation is deferred to P2-06.
    pub limits_json: String,
}

/// One Access Group-to-Route permission relation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccessGroupRouteConfiguration {
    /// Referenced Access Group.
    pub access_group_id: AccessGroupId,
    /// Referenced Route.
    pub route_id: RouteId,
    /// Administrative eligibility bit.
    pub enabled: bool,
}

/// Persisted non-secret Client Key fields. Its digest is opaque and always redacted from `Debug`.
#[derive(Clone, Eq, PartialEq)]
pub struct StoredClientKey {
    id: ClientKeyId,
    access_group_id: AccessGroupId,
    prefix: String,
    secret_digest: [u8; CLIENT_KEY_DIGEST_BYTES],
    status: StoredClientKeyStatus,
    expires_at_ms: Option<i64>,
}

impl StoredClientKey {
    /// Creates a storage-safe Client Key row from opaque HMAC material.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::InvalidClientKeyDigestLength`] unless `secret_digest` is exactly
    /// 32 bytes, or [`StoreError::InvalidPersistedControlPlaneRecord`] for a negative expiry.
    pub fn try_new(
        id: ClientKeyId,
        access_group_id: AccessGroupId,
        prefix: impl Into<String>,
        secret_digest: impl AsRef<[u8]>,
        status: StoredClientKeyStatus,
        expires_at_ms: Option<i64>,
    ) -> StoreResult<Self> {
        let secret_digest = secret_digest.as_ref();
        if secret_digest.len() != CLIENT_KEY_DIGEST_BYTES {
            return Err(StoreError::InvalidClientKeyDigestLength {
                actual: secret_digest.len(),
            });
        }
        if expires_at_ms.is_some_and(|value| value < 0) {
            return Err(StoreError::InvalidPersistedControlPlaneRecord {
                table: "client_keys",
            });
        }

        let mut digest = [0_u8; CLIENT_KEY_DIGEST_BYTES];
        digest.copy_from_slice(secret_digest);
        Ok(Self {
            id,
            access_group_id,
            prefix: prefix.into(),
            secret_digest: digest,
            status,
            expires_at_ms,
        })
    }

    /// Returns the stable non-secret Client Key identifier.
    #[must_use]
    pub fn id(&self) -> &ClientKeyId {
        &self.id
    }

    /// Returns the referenced Access Group identity.
    #[must_use]
    pub fn access_group_id(&self) -> &AccessGroupId {
        &self.access_group_id
    }

    /// Returns the non-secret indexed Prefix.
    #[must_use]
    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    /// Returns the opaque HMAC digest only for persistence or later snapshot compilation.
    #[must_use]
    pub fn secret_digest(&self) -> &[u8; CLIENT_KEY_DIGEST_BYTES] {
        &self.secret_digest
    }

    /// Returns the persisted lifecycle state.
    #[must_use]
    pub const fn status(&self) -> StoredClientKeyStatus {
        self.status
    }

    /// Returns the optional expiry in Unix milliseconds.
    #[must_use]
    pub const fn expires_at_ms(&self) -> Option<i64> {
        self.expires_at_ms
    }
}

impl fmt::Debug for StoredClientKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StoredClientKey")
            .field("id", &self.id)
            .field("access_group_id", &self.access_group_id)
            .field("prefix", &self.prefix)
            .field("secret_digest", &"<redacted>")
            .field("status", &self.status)
            .field("expires_at_ms", &self.expires_at_ms)
            .finish()
    }
}

/// Every P2-01/P2-02 table belonging to one configuration version.
#[derive(Debug)]
pub struct ControlPlaneConfiguration {
    /// The graph root.
    pub version: ConfigVersion,
    /// Optional immutable routing-price catalog binding for this exact Config Version.
    pub routing_price_policy: Option<RoutingPricePolicyConfiguration>,
    /// Version-scoped outbound `EgressPolicies`.
    pub egress_policies: Vec<EgressPolicyConfiguration>,
    /// Version-scoped Upstreams.
    pub upstreams: Vec<UpstreamConfiguration>,
    /// Version-scoped compatible proxy pools.
    pub compatible_proxy_pools: Vec<CompatibleProxyPoolConfiguration>,
    /// Version-scoped AEAD-sealed compatible proxy nodes.
    pub compatible_proxy_nodes: Vec<CompatibleProxyNodeConfiguration>,
    /// Version-scoped Endpoints.
    pub endpoints: Vec<EndpointConfiguration>,
    /// Version-scoped opaque Credentials.
    pub credentials: Vec<CredentialConfiguration>,
    /// Version-scoped Endpoint/Credential bindings.
    pub endpoint_credential_bindings: Vec<EndpointCredentialBindingConfiguration>,
    /// Version-scoped compatible egress settings for exact Endpoint/Credential bindings.
    pub compatible_egress_bindings: Vec<CompatibleEgressBindingConfiguration>,
    /// Version-scoped public models.
    pub public_models: Vec<PublicModelConfiguration>,
    /// Version-scoped aliases.
    pub model_aliases: Vec<ModelAliasConfiguration>,
    /// Version-scoped routes.
    pub model_routes: Vec<ModelRouteConfiguration>,
    /// Version-scoped route candidates.
    pub route_candidates: Vec<RouteCandidateConfiguration>,
    /// Version-scoped Access Groups.
    pub access_groups: Vec<AccessGroupConfiguration>,
    /// Version-scoped Access Group-to-Route relations.
    pub access_group_routes: Vec<AccessGroupRouteConfiguration>,
    /// Version-scoped Client Key records with opaque digests.
    pub client_keys: Vec<StoredClientKey>,
}

/// One atomic persisted Config Version activation result.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfigVersionActivation {
    activated_version_id: ConfigVersionId,
    replaced_active_version_id: Option<ConfigVersionId>,
}

impl ConfigVersionActivation {
    fn new(
        activated_version_id: ConfigVersionId,
        replaced_active_version_id: Option<ConfigVersionId>,
    ) -> Self {
        Self {
            activated_version_id,
            replaced_active_version_id,
        }
    }

    /// Returns the Version that became active.
    #[must_use]
    pub fn activated_version_id(&self) -> &ConfigVersionId {
        &self.activated_version_id
    }

    /// Returns the active Version archived by this transition, if one existed.
    #[must_use]
    pub fn replaced_active_version_id(&self) -> Option<&ConfigVersionId> {
        self.replaced_active_version_id.as_ref()
    }
}

/// Audited management operation that changed durable configuration visibility.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManagementAuditAction {
    /// A complete draft Config Version was created in one transaction.
    Created,
    /// A draft or archived Config Version became active and replaced the prior active Version.
    Published,
    /// A retained predecessor became active through an explicit rollback.
    RolledBack,
}

impl ManagementAuditAction {
    const fn as_sql(self) -> &'static str {
        match self {
            Self::Created => "config_created",
            Self::Published => "config_published",
            Self::RolledBack => "config_rolled_back",
        }
    }

    fn from_sql(value: &str) -> Option<Self> {
        match value {
            "config_created" => Some(Self::Created),
            "config_published" => Some(Self::Published),
            "config_rolled_back" => Some(Self::RolledBack),
            _ => None,
        }
    }
}

/// Bounded, non-secret metadata supplied while recording one management audit event.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagementAuditEventDraft {
    action: ManagementAuditAction,
    actor: String,
    occurred_at_ms: i64,
}

impl ManagementAuditEventDraft {
    /// Creates bounded metadata for one management event.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::InvalidManagementAuditEvent`] when the actor is empty, exceeds the
    /// persisted 128-character bound, or the supplied Unix timestamp is negative.
    pub fn try_new(
        action: ManagementAuditAction,
        actor: impl Into<String>,
        occurred_at_ms: i64,
    ) -> StoreResult<Self> {
        let actor = actor.into();
        if actor.is_empty() || actor.chars().count() > 128 || occurred_at_ms < 0 {
            return Err(StoreError::InvalidManagementAuditEvent);
        }
        Ok(Self {
            action,
            actor,
            occurred_at_ms,
        })
    }

    /// Returns the operation that this draft records.
    #[must_use]
    pub const fn action(&self) -> ManagementAuditAction {
        self.action
    }

    /// Returns the non-secret actor label.
    #[must_use]
    pub fn actor(&self) -> &str {
        &self.actor
    }

    /// Returns the supplied Unix-millisecond timestamp.
    #[must_use]
    pub const fn occurred_at_ms(&self) -> i64 {
        self.occurred_at_ms
    }
}

/// One durable, append-only management audit event.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagementAuditEvent {
    id: i64,
    action: ManagementAuditAction,
    actor: String,
    occurred_at_ms: i64,
    config_version_id: ConfigVersionId,
    replaced_config_version_id: Option<ConfigVersionId>,
}

/// Bounded, non-secret identity metadata for one versioned resource mutation.
///
/// This audit stream is separate from the P2 Config Version lifecycle stream so a later audit
/// page can distinguish a graph publication from a protected draft-resource edit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagementResourceAuditEventDraft {
    action: String,
    actor: String,
    occurred_at_ms: i64,
    resource_kind: String,
    resource_id: String,
}

/// One durable append-only record of a protected resource mutation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagementResourceAuditEvent {
    id: i64,
    action: String,
    actor: String,
    occurred_at_ms: i64,
    config_version_id: ConfigVersionId,
    resource_kind: String,
    resource_id: String,
}

impl ManagementResourceAuditEvent {
    /// Returns the monotonic durable event identifier.
    #[must_use]
    pub const fn id(&self) -> i64 {
        self.id
    }

    /// Returns the bounded mutation operation label.
    #[must_use]
    pub fn action(&self) -> &str {
        &self.action
    }

    /// Returns the protected request actor identity.
    #[must_use]
    pub fn actor(&self) -> &str {
        &self.actor
    }

    /// Returns the event time in Unix milliseconds.
    #[must_use]
    pub const fn occurred_at_ms(&self) -> i64 {
        self.occurred_at_ms
    }

    /// Returns the Version whose draft graph changed.
    #[must_use]
    pub fn config_version_id(&self) -> &ConfigVersionId {
        &self.config_version_id
    }

    /// Returns the audited resource category.
    #[must_use]
    pub fn resource_kind(&self) -> &str {
        &self.resource_kind
    }

    /// Returns the opaque audited resource ID.
    #[must_use]
    pub fn resource_id(&self) -> &str {
        &self.resource_id
    }
}

impl ManagementResourceAuditEventDraft {
    /// Creates bounded resource mutation audit metadata without accepting any Secret or payload.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::InvalidManagementAuditEvent`] when a supplied field is empty,
    /// oversized, or the timestamp is negative.
    pub fn try_new(
        action: impl Into<String>,
        actor: impl Into<String>,
        occurred_at_ms: i64,
        resource_kind: impl Into<String>,
        resource_id: impl Into<String>,
    ) -> StoreResult<Self> {
        let action = action.into();
        let actor = actor.into();
        let resource_kind = resource_kind.into();
        let resource_id = resource_id.into();
        if !bounded_non_empty(&action, 64)
            || !bounded_non_empty(&actor, 128)
            || occurred_at_ms < 0
            || !bounded_non_empty(&resource_kind, 64)
            || !bounded_non_empty(&resource_id, 128)
        {
            return Err(StoreError::InvalidManagementAuditEvent);
        }
        Ok(Self {
            action,
            actor,
            occurred_at_ms,
            resource_kind,
            resource_id,
        })
    }

    /// Returns the bounded non-secret operation label.
    #[must_use]
    pub fn action(&self) -> &str {
        &self.action
    }

    /// Returns the request-principal actor label.
    #[must_use]
    pub fn actor(&self) -> &str {
        &self.actor
    }

    /// Returns the associated timestamp.
    #[must_use]
    pub const fn occurred_at_ms(&self) -> i64 {
        self.occurred_at_ms
    }

    /// Returns the audited resource category.
    #[must_use]
    pub fn resource_kind(&self) -> &str {
        &self.resource_kind
    }

    /// Returns the audited opaque resource identifier.
    #[must_use]
    pub fn resource_id(&self) -> &str {
        &self.resource_id
    }
}

impl ManagementAuditEvent {
    fn from_draft(
        id: i64,
        draft: &ManagementAuditEventDraft,
        config_version_id: ConfigVersionId,
        replaced_config_version_id: Option<ConfigVersionId>,
    ) -> StoreResult<Self> {
        if id <= 0 {
            return Err(StoreError::InvalidPersistedControlPlaneRecord {
                table: "management_audit_events",
            });
        }
        Ok(Self {
            id,
            action: draft.action,
            actor: draft.actor.clone(),
            occurred_at_ms: draft.occurred_at_ms,
            config_version_id,
            replaced_config_version_id,
        })
    }

    /// Returns the monotonically increasing durable audit identifier.
    #[must_use]
    pub const fn id(&self) -> i64 {
        self.id
    }

    /// Returns the audited management operation.
    #[must_use]
    pub const fn action(&self) -> ManagementAuditAction {
        self.action
    }

    /// Returns the non-secret actor label.
    #[must_use]
    pub fn actor(&self) -> &str {
        &self.actor
    }

    /// Returns the operation timestamp in Unix milliseconds.
    #[must_use]
    pub const fn occurred_at_ms(&self) -> i64 {
        self.occurred_at_ms
    }

    /// Returns the Config Version made or kept by the operation.
    #[must_use]
    pub fn config_version_id(&self) -> &ConfigVersionId {
        &self.config_version_id
    }

    /// Returns the active Config Version replaced by a publish or rollback, if one existed.
    #[must_use]
    pub fn replaced_config_version_id(&self) -> Option<&ConfigVersionId> {
        self.replaced_config_version_id.as_ref()
    }
}

impl ControlPlaneConfiguration {
    /// Starts an empty graph rooted at `version`.
    #[must_use]
    pub fn new(version: ConfigVersion) -> Self {
        Self {
            version,
            routing_price_policy: None,
            egress_policies: Vec::new(),
            upstreams: Vec::new(),
            compatible_proxy_pools: Vec::new(),
            compatible_proxy_nodes: Vec::new(),
            endpoints: Vec::new(),
            credentials: Vec::new(),
            endpoint_credential_bindings: Vec::new(),
            compatible_egress_bindings: Vec::new(),
            public_models: Vec::new(),
            model_aliases: Vec::new(),
            model_routes: Vec::new(),
            route_candidates: Vec::new(),
            access_groups: Vec::new(),
            access_group_routes: Vec::new(),
            client_keys: Vec::new(),
        }
    }
}

/// A `SQLite`-backed Repository for versioned control-plane graphs.
pub struct SqliteControlPlaneRepository {
    connection: Connection,
}

impl SqliteControlPlaneRepository {
    /// Opens, migrates, and owns a file-backed control-plane database.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the database cannot be opened, foreign keys cannot be enabled,
    /// or the migration history is not supported.
    pub fn open(path: impl AsRef<Path>) -> StoreResult<Self> {
        let connection = crate::open(path)?;
        Self::from_connection(connection)
    }

    /// Opens, migrates, and owns an in-memory control-plane database.
    ///
    /// This is primarily useful for isolated tests and command-line validation.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] for a `SQLite` or migration failure.
    pub fn open_in_memory() -> StoreResult<Self> {
        let connection = crate::open_in_memory()?;
        Self::from_connection(connection)
    }

    /// Takes an existing `SQLite` connection, applies all known migrations, and owns it.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when migration or foreign-key enforcement fails.
    pub fn from_connection(mut connection: Connection) -> StoreResult<Self> {
        migrate(&mut connection)?;
        Ok(Self { connection })
    }

    /// Starts one write transaction. Dropping the returned value before [`ControlPlaneTransaction::commit`]
    /// rolls back all of its writes.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when `SQLite` cannot begin the transaction.
    pub fn begin_transaction(&mut self) -> StoreResult<ControlPlaneTransaction<'_>> {
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        Ok(ControlPlaneTransaction { transaction })
    }

    /// Writes one complete configuration graph in one transaction.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] and leaves no partial graph when any later row violates a `SQLite`
    /// constraint or cannot be written.
    pub fn write_configuration(
        &mut self,
        configuration: &ControlPlaneConfiguration,
    ) -> StoreResult<()> {
        let mut transaction = self.begin_transaction()?;
        transaction.write_configuration(configuration)?;
        transaction.commit()
    }

    /// Writes one complete draft configuration and its `config_created` audit event atomically.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] and leaves neither a partial graph nor an audit event when the
    /// configuration or its audit metadata is invalid.
    pub fn write_configuration_with_audit(
        &mut self,
        configuration: &ControlPlaneConfiguration,
        audit_draft: &ManagementAuditEventDraft,
    ) -> StoreResult<ManagementAuditEvent> {
        if audit_draft.action() != ManagementAuditAction::Created {
            return Err(StoreError::InvalidManagementAuditEvent);
        }
        let mut transaction = self.begin_transaction()?;
        transaction.write_configuration(configuration)?;
        let audit_event = transaction.record_management_audit_event(
            audit_draft,
            configuration.version.id.clone(),
            None,
        )?;
        transaction.commit()?;
        Ok(audit_event)
    }

    /// Loads every persisted P2-01/P2-02 row belonging to one Config Version.
    ///
    /// An absent Config Version returns `Ok(None)`. Malformed stored encrypted envelopes, Key
    /// Versions, or Client Key digests fail closed and are never returned as a partial graph.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] for `SQLite` failures or malformed persisted control-plane records.
    pub fn load_configuration(
        &mut self,
        config_version_id: &ConfigVersionId,
    ) -> StoreResult<Option<ControlPlaneConfiguration>> {
        let transaction = self.connection.transaction()?;
        let configuration = load_configuration(&transaction, config_version_id)?;
        transaction.commit()?;
        Ok(configuration)
    }

    /// Reads a bounded model routes page, including unbound draft resources.
    ///
    /// # Errors
    /// Returns an error for an absent Version, changed revision or invalid stored rows.
    pub fn list_model_routes_page(
        &mut self,
        config_version_id: &ConfigVersionId,
        query: RoutingPageQuery<'_>,
    ) -> StoreResult<RoutingResourcePage<ModelRouteConfiguration>> {
        let transaction = self.connection.transaction()?;
        let page = load_routing_resource_page(
            &transaction,
            config_version_id,
            query,
            load_model_routes,
            |item| item.id.as_str(),
        )?;
        transaction.commit()?;
        Ok(page)
    }

    /// Reads a bounded route candidates page, including unbound draft resources.
    ///
    /// # Errors
    /// Returns an error for an absent Version, changed revision or invalid stored rows.
    pub fn list_route_candidates_page(
        &mut self,
        config_version_id: &ConfigVersionId,
        query: RoutingPageQuery<'_>,
    ) -> StoreResult<RoutingResourcePage<RouteCandidateConfiguration>> {
        let transaction = self.connection.transaction()?;
        let page = load_routing_resource_page(
            &transaction,
            config_version_id,
            query,
            load_route_candidates,
            |item| item.id.as_str(),
        )?;
        transaction.commit()?;
        Ok(page)
    }

    /// Reads a bounded model aliases page, including unbound draft resources.
    ///
    /// # Errors
    /// Returns an error for an absent Version, changed revision or invalid stored rows.
    pub fn list_model_aliases_page(
        &mut self,
        config_version_id: &ConfigVersionId,
        query: RoutingPageQuery<'_>,
    ) -> StoreResult<RoutingResourcePage<ModelAliasConfiguration>> {
        let transaction = self.connection.transaction()?;
        let page = load_routing_resource_page(
            &transaction,
            config_version_id,
            query,
            load_model_aliases,
            |item| item.alias.as_str(),
        )?;
        transaction.commit()?;
        Ok(page)
    }

    /// Lists safe Config Version root metadata in deterministic identifier order.
    ///
    /// This projection deliberately excludes every graph resource, Credential envelope, Client
    /// Key digest, and audit payload. It is the safe metadata view needed by a management UI;
    /// callers that require a complete graph must continue to use [`Self::load_configuration`].
    ///
    /// # Errors
    ///
    /// Returns a fail-closed error if any persisted Config Version row is malformed or cannot be
    /// read consistently.
    pub fn list_config_versions(&mut self) -> StoreResult<Vec<ConfigVersion>> {
        let transaction = self.connection.transaction()?;
        let versions = load_config_versions(&transaction)?;
        transaction.commit()?;
        Ok(versions)
    }

    /// Loads one immutable billing price catalog from the same migrated control-plane database.
    ///
    /// # Errors
    ///
    /// Returns a fail-closed [`StoreError`] when the catalog is malformed or cannot be read.
    pub fn load_billing_catalog(
        &mut self,
        catalog_version_id: &str,
    ) -> StoreResult<Option<BillingPriceCatalog>> {
        load_catalog_from_connection(&self.connection, catalog_version_id)
    }

    /// Returns a bounded, deterministic list of immutable billing price catalogs.
    ///
    /// # Errors
    ///
    /// Returns a fail-closed [`StoreError`] when the bound or persisted catalog is invalid.
    pub fn list_billing_catalogs_bounded(
        &self,
        limit: usize,
    ) -> StoreResult<Vec<BillingPriceCatalog>> {
        let transaction = self.connection.unchecked_transaction()?;
        let catalogs = list_catalogs_bounded_from_connection(&transaction, limit)?;
        transaction.commit()?;
        Ok(catalogs)
    }

    /// Loads retained, secret-free review evidence for a catalog. Legacy imports have none.
    /// # Errors
    /// Returns a safe storage error on read failure.
    pub fn load_billing_catalog_review(&self, id: &str) -> StoreResult<Option<String>> {
        Ok(self
            .connection
            .query_row(
                "SELECT review_json FROM billing_catalog_reviews WHERE catalog_version_id = ?1",
                [id],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Loads the optional routing price policy bound to one exact Config Version.
    ///
    /// The returned record contains only immutable catalog identity and closed comparison
    /// semantics. An absent Version or an unconfigured Version returns `Ok(None)`.
    ///
    /// # Errors
    ///
    /// Returns a fail-closed [`StoreError`] when a persisted policy is malformed.
    pub fn load_routing_price_policy(
        &mut self,
        config_version_id: &ConfigVersionId,
    ) -> StoreResult<Option<RoutingPricePolicyConfiguration>> {
        let transaction = self.connection.transaction()?;
        let policy = load_routing_price_policy(&transaction, config_version_id)?;
        transaction.commit()?;
        Ok(policy)
    }

    /// Atomically advances one draft revision and creates or replaces its routing price policy.
    ///
    /// # Errors
    ///
    /// Returns a typed revision/draft error or a fail-closed foreign-key error when the immutable
    /// billing catalog does not exist. No revision or policy row commits on failure.
    pub fn upsert_routing_price_policy(
        &mut self,
        config_version_id: &ConfigVersionId,
        expected_revision: i64,
        policy: &RoutingPricePolicyConfiguration,
    ) -> StoreResult<i64> {
        let ((), next_revision) =
            self.mutate_draft_configuration(config_version_id, expected_revision, |transaction| {
                transaction.upsert_routing_price_policy(config_version_id, policy)
            })?;
        Ok(next_revision)
    }

    /// Atomically advances one draft revision and removes its routing price policy.
    ///
    /// # Errors
    ///
    /// Returns a typed revision, draft, or resource-not-found error. A rejected delete leaves the
    /// exact prior revision and policy row unchanged.
    pub fn delete_routing_price_policy(
        &mut self,
        config_version_id: &ConfigVersionId,
        expected_revision: i64,
    ) -> StoreResult<i64> {
        let ((), next_revision) =
            self.mutate_draft_configuration(config_version_id, expected_revision, |transaction| {
                transaction.delete_routing_price_policy(config_version_id)
            })?;
        Ok(next_revision)
    }

    /// Loads exactly one safe Config Version root metadata record.
    ///
    /// Unlike [`Self::load_configuration`], this projection reads no graph rows, Credential
    /// envelope, Client Key digest, or resource definition. It is suitable for control-plane
    /// read views that need only a Version identity, status, revision, timestamp, and
    /// description.
    ///
    /// # Errors
    ///
    /// Returns a fail-closed error if the persisted Config Version root cannot be decoded.
    pub fn load_config_version(
        &mut self,
        config_version_id: &ConfigVersionId,
    ) -> StoreResult<Option<ConfigVersion>> {
        let transaction = self.connection.transaction()?;
        let version = load_config_version(&transaction, config_version_id)?;
        transaction.commit()?;
        Ok(version)
    }

    /// Loads the one currently active Config Version, if a publication has occurred.
    ///
    /// # Errors
    ///
    /// Returns a fail-closed error if the active row cannot be decoded into the complete typed
    /// configuration graph.
    pub fn load_active_configuration(&mut self) -> StoreResult<Option<ControlPlaneConfiguration>> {
        let active_id: Option<String> = self
            .connection
            .query_row(
                "SELECT id FROM config_versions WHERE status = ?1",
                [ConfigVersionStatus::Active.as_sql()],
                |row| row.get(0),
            )
            .optional()?;
        let Some(active_id) = active_id else {
            return Ok(None);
        };
        let active_id =
            ConfigVersionId::try_new(active_id).map_err(|_| malformed("config_versions"))?;
        let configuration = self
            .load_configuration(&active_id)?
            .ok_or_else(|| malformed("config_versions"))?;
        if configuration.version.status != ConfigVersionStatus::Active {
            return Err(malformed("config_versions"));
        }
        Ok(Some(configuration))
    }

    /// Returns durable management audit events in increasing append order.
    ///
    /// The event records contain only operation metadata and Config Version identifiers; they
    /// never contain credentials, ciphertext, Client Key material, or request content.
    ///
    /// # Errors
    ///
    /// Returns a fail-closed [`StoreError`] if an audit row is malformed or `SQLite` cannot read
    /// the append-only event sequence.
    pub fn list_management_audit_events(&mut self) -> StoreResult<Vec<ManagementAuditEvent>> {
        let transaction = self.connection.transaction()?;
        let audit_events = load_management_audit_events(&transaction)?;
        transaction.commit()?;
        Ok(audit_events)
    }

    /// Returns resource mutation audit events in durable append order.
    ///
    /// # Errors
    ///
    /// Returns a fail-closed [`StoreError`] if an audit row is malformed or `SQLite` cannot read
    /// the append-only event sequence.
    pub fn list_management_resource_audit_events(
        &mut self,
    ) -> StoreResult<Vec<ManagementResourceAuditEvent>> {
        let transaction = self.connection.transaction()?;
        let audit_events = load_management_resource_audit_events(&transaction)?;
        transaction.commit()?;
        Ok(audit_events)
    }

    /// Reads at most 101 resource audit rows for one version, newest first.
    /// The exclusive append-ID boundary keeps continuation stable across new mutations.
    ///
    /// # Errors
    /// Returns a store error for invalid bounds or malformed persisted records.
    pub fn list_management_resource_audit_page(
        &mut self,
        version: &ConfigVersionId,
        before_id: Option<i64>,
        limit: u16,
    ) -> StoreResult<Vec<ManagementResourceAuditEvent>> {
        if !(1..=101).contains(&limit) || before_id.is_some_and(|id| id <= 0) {
            return Err(malformed("management_resource_audit_query"));
        }
        let transaction = self.connection.transaction()?;
        let events = load_resource_audit_rows(
            &transaction,
            Some(version.as_str()),
            before_id,
            i64::from(limit),
            true,
        )?;
        transaction.commit()?;
        Ok(events)
    }

    /// Loads the durable predecessor recorded for the active Config Version, if one exists.
    ///
    /// This reconstructs the one-step rollback slot after a process restart from the latest
    /// successful publication or rollback audit event. An absent predecessor is a normal result
    /// for the first active Version.
    ///
    /// # Errors
    ///
    /// Returns a fail-closed [`StoreError`] if the audit reference is malformed, absent from the
    /// configuration store, or no longer archived as a valid rollback predecessor.
    pub fn load_rollback_predecessor(
        &mut self,
        active_config_version_id: &ConfigVersionId,
    ) -> StoreResult<Option<ControlPlaneConfiguration>> {
        let transaction = self.connection.transaction()?;
        let predecessor_id =
            latest_rollback_predecessor_id(&transaction, active_config_version_id)?;
        transaction.commit()?;
        let Some(predecessor_id) = predecessor_id else {
            return Ok(None);
        };
        let predecessor = self
            .load_configuration(&predecessor_id)?
            .ok_or_else(|| malformed("management_audit_events"))?;
        if predecessor.version.status != ConfigVersionStatus::Archived {
            return Err(malformed("management_audit_events"));
        }
        Ok(Some(predecessor))
    }

    /// Atomically activates a draft or archived Config Version.
    ///
    /// The current active Version, if any, becomes archived in the same `SQLite` transaction. This
    /// is a state transition only: callers must compile and reserve a matching immutable runtime
    /// Snapshot before invoking it.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the Version is absent, already active, malformed in storage, or
    /// `SQLite` cannot commit the transition.
    pub fn activate_version(
        &mut self,
        config_version_id: &ConfigVersionId,
    ) -> StoreResult<ConfigVersionActivation> {
        let mut transaction = self.begin_transaction()?;
        let activation = transaction.activate_version(config_version_id)?;
        transaction.commit()?;
        Ok(activation)
    }

    /// Atomically activates one Version and appends its matching publish or rollback audit event.
    ///
    /// The durable activation and audit append commit before a caller can make a matching
    /// `ArcSwap` publication visible. A failed event insert rolls back the status transition.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::InvalidManagementAuditEvent`] when a creation audit is supplied for
    /// an activation, and otherwise preserves the same failure behavior as [`Self::activate_version`].
    pub fn activate_version_with_audit(
        &mut self,
        config_version_id: &ConfigVersionId,
        audit_draft: &ManagementAuditEventDraft,
    ) -> StoreResult<(ConfigVersionActivation, ManagementAuditEvent)> {
        if !matches!(
            audit_draft.action(),
            ManagementAuditAction::Published | ManagementAuditAction::RolledBack
        ) {
            return Err(StoreError::InvalidManagementAuditEvent);
        }
        let mut transaction = self.begin_transaction()?;
        let activation = transaction.activate_version(config_version_id)?;
        let audit_event = transaction.record_management_audit_event(
            audit_draft,
            activation.activated_version_id().clone(),
            activation.replaced_active_version_id().cloned(),
        )?;
        transaction.commit()?;
        Ok((activation, audit_event))
    }

    /// Activates only the exact graph and runtime sources that were prepared by the caller.
    /// The target revision, previous active identity, optional native inventory clock and audit
    /// are checked in the same immediate transaction as the lifecycle transition.
    /// # Errors
    /// Returns a revision conflict when any source changed during preparation, without activation.
    pub fn activate_prepared_version(
        &mut self,
        version: &ConfigVersionId,
        expected_revision: i64,
        expected_active: Option<&ConfigVersionId>,
        expected_credentials: &[CredentialConfiguration],
        native_generation: Option<i64>,
        audit: Option<&ManagementAuditEventDraft>,
    ) -> StoreResult<(ConfigVersionActivation, Option<ManagementAuditEvent>)> {
        self.activate_prepared_version_with_account_review(
            version,
            expected_revision,
            expected_active,
            expected_credentials,
            native_generation,
            audit,
            None,
        )
    }

    /// Activates the reviewed graph, requiring an exact review digest for deleted accounts.
    /// # Errors
    /// Returns a revision conflict for missing or stale account restoration confirmation.
    #[allow(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "graph, runtime sources, restoration review and audit commit in one transaction"
    )]
    pub fn activate_prepared_version_with_account_review(
        &mut self,
        version: &ConfigVersionId,
        expected_revision: i64,
        expected_active: Option<&ConfigVersionId>,
        expected_credentials: &[CredentialConfiguration],
        native_generation: Option<i64>,
        audit: Option<&ManagementAuditEventDraft>,
        account_review: Option<&str>,
    ) -> StoreResult<(ConfigVersionActivation, Option<ManagementAuditEvent>)> {
        if audit.is_some_and(|value| {
            !matches!(
                value.action(),
                ManagementAuditAction::Published | ManagementAuditAction::RolledBack
            )
        }) {
            return Err(StoreError::InvalidManagementAuditEvent);
        }
        let mut transaction = self.begin_transaction()?;
        let revision: Option<i64> = transaction
            .transaction
            .query_row(
                "SELECT revision FROM config_versions WHERE id=?1",
                [version.as_str()],
                |row| row.get(0),
            )
            .optional()?;
        let active: Option<String> = transaction
            .transaction
            .query_row(
                "SELECT id FROM config_versions WHERE status='active'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        if revision != Some(expected_revision)
            || active.as_deref() != expected_active.map(ConfigVersionId::as_str)
        {
            return Err(StoreError::ConfigVersionRevisionConflict);
        }
        if let Some(expected) = native_generation {
            let current: i64 = transaction.transaction.query_row(
                "SELECT generation FROM native_account_inventory_generation WHERE singleton=1",
                [],
                |row| row.get(0),
            )?;
            if current != expected {
                return Err(StoreError::ConfigVersionRevisionConflict);
            }
        }
        // Active OAuth rotation has its own revision and deliberately does not edit graph
        // revision. Detect rotation during preparation, and reject a draft/rollback carrying
        // older material for an identity still present in the currently serving graph.
        let revisions = |id: &ConfigVersionId| -> StoreResult<BTreeMap<(String, String), i64>> {
            let mut query = transaction.transaction.prepare(
                "SELECT id, upstream_id, revision FROM upstream_credentials WHERE config_version_id=?1")?;
            let rows = query.query_map([id.as_str()], |row| {
                Ok(((row.get(0)?, row.get(1)?), row.get(2)?))
            })?;
            Ok(rows.collect::<Result<BTreeMap<_, _>, _>>()?)
        };
        let expected = expected_credentials
            .iter()
            .map(|value| {
                (
                    (
                        value.id.as_str().to_owned(),
                        value.upstream_id.as_str().to_owned(),
                    ),
                    value.revision,
                )
            })
            .collect::<BTreeMap<_, _>>();
        if revisions(version)? != expected {
            return Err(StoreError::ConfigVersionRevisionConflict);
        }
        if let Some(active) = expected_active
            && revisions(active)?.iter().any(|(identity, revision)| {
                expected
                    .get(identity)
                    .is_some_and(|prepared| prepared < revision)
            })
        {
            return Err(StoreError::ConfigVersionRevisionConflict);
        }
        let restoration = account_restoration::review(&transaction.transaction, version)?;
        if !restoration.accounts.is_empty()
            && account_review != Some(restoration.review_token.as_str())
        {
            return Err(StoreError::ConfigVersionRevisionConflict);
        }
        let activation = transaction.activate_version(version)?;
        if let Some(audit) = audit {
            for account in &restoration.accounts {
                transaction.record_management_resource_audit_event(
                    &ManagementResourceAuditEventDraft::try_new(
                        "credential_restored_from_history",
                        audit.actor(),
                        audit.occurred_at_ms(),
                        "credential",
                        &account.credential_id,
                    )?,
                    version,
                )?;
            }
        }
        let event = audit
            .map(|draft| {
                transaction.record_management_audit_event(
                    draft,
                    activation.activated_version_id().clone(),
                    activation.replaced_active_version_id().cloned(),
                )
            })
            .transpose()?;
        transaction.commit()?;
        Ok((activation, event))
    }

    /// Verifies an account-driven runtime rebuild against one coherent durable snapshot.
    /// # Errors
    /// Rejects changed active configuration, rotated credentials or native inventory.
    pub fn check_runtime_sources(
        &mut self,
        configuration: Option<&ControlPlaneConfiguration>,
        native_generation: i64,
    ) -> StoreResult<()> {
        let (sources, _) = self.prepare_native_recovery(configuration, native_generation, None)?;
        sources.commit()
    }

    /// Holds the build sources stable while the caller applies a proven recovery in memory.
    /// The returned immediate transaction excludes credential writers until the caller commits.
    /// A superseded authorization yields no recovery target and still permits a runtime rebuild.
    /// # Errors
    /// Returns the same source conflicts and store errors as [`Self::check_runtime_sources`].
    pub fn prepare_native_recovery<'a>(
        &mut self,
        configuration: Option<&ControlPlaneConfiguration>,
        native_generation: i64,
        recovered: Option<(&'a str, u64)>,
    ) -> StoreResult<(ControlPlaneTransaction<'_>, Option<&'a str>)> {
        let transaction = self.begin_transaction()?;
        let active = transaction
            .transaction
            .query_row(
                "SELECT id,revision FROM config_versions WHERE status='active'",
                [],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
            )
            .optional()?;
        if active
            .as_ref()
            .map(|(id, revision)| (id.as_str(), *revision))
            != configuration.map(|value| (value.version.id.as_str(), value.version.revision))
        {
            return Err(StoreError::ConfigVersionRevisionConflict);
        }
        let generation: i64 = transaction.transaction.query_row(
            "SELECT generation FROM native_account_inventory_generation WHERE singleton=1",
            [],
            |row| row.get(0),
        )?;
        if generation != native_generation {
            return Err(StoreError::ConfigVersionRevisionConflict);
        }
        if let Some(configuration) = configuration {
            let mut query = transaction.transaction.prepare(
                "SELECT id,revision FROM upstream_credentials WHERE config_version_id=?1",
            )?;
            let revisions = query
                .query_map([configuration.version.id.as_str()], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
                })?
                .collect::<Result<BTreeMap<_, _>, _>>()?;
            if revisions.len() != configuration.credentials.len()
                || configuration.credentials.iter().any(|credential| {
                    revisions.get(credential.id.as_str()) != Some(&credential.revision)
                })
            {
                return Err(StoreError::ConfigVersionRevisionConflict);
            }
        }
        let current = if let Some((id, revision)) = recovered {
            let matches: bool = transaction.transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM grok_accounts WHERE id=?1 AND revision=?2 AND enabled=1 AND auth_status='active')",
                params![id, i64::try_from(revision).ok()], |row| row.get(0),
            )?;
            matches.then_some(id)
        } else {
            None
        };
        Ok((transaction, current))
    }

    /// Runs one draft-only graph mutation with an exact expected revision.
    ///
    /// The revision compare-and-increment and every callback write share one immediate `SQLite`
    /// transaction. A stale caller cannot leave a partial graph mutation behind.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::ConfigVersionRevisionConflict`] when the Version is still a draft
    /// but its stored revision differs from `expected_revision`; the rejected token is never
    /// included in the error.
    pub fn mutate_draft_configuration<T, F>(
        &mut self,
        config_version_id: &ConfigVersionId,
        expected_revision: i64,
        mutate: F,
    ) -> StoreResult<(T, i64)>
    where
        F: FnOnce(&mut ControlPlaneTransaction<'_>) -> StoreResult<T>,
    {
        let mut transaction = self.begin_transaction()?;
        let next_revision =
            transaction.require_and_bump_draft_revision(config_version_id, expected_revision)?;
        let result = mutate(&mut transaction)?;
        transaction.commit()?;
        Ok((result, next_revision))
    }

    /// Appends a resource audit event without changing a graph row.
    ///
    /// OAuth operation state is deliberately outside the immutable configuration graph, so its
    /// cancellation can be auditable without pretending it is a draft resource edit.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the Config Version does not exist, the event is invalid, or
    /// the append-only write cannot commit.
    pub fn record_management_resource_audit_event(
        &mut self,
        config_version_id: &ConfigVersionId,
        audit_draft: &ManagementResourceAuditEventDraft,
    ) -> StoreResult<()> {
        let mut transaction = self.begin_transaction()?;
        let exists: Option<i64> = transaction
            .transaction
            .query_row(
                "SELECT 1 FROM config_versions WHERE id = ?1",
                [config_version_id.as_str()],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(StoreError::ConfigVersionNotFound);
        }
        transaction.record_management_resource_audit_event(audit_draft, config_version_id)?;
        transaction.commit()
    }
}

impl fmt::Debug for SqliteControlPlaneRepository {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SqliteControlPlaneRepository(<connection redacted>)")
    }
}

/// A typed, all-or-nothing control-plane write transaction.
pub struct ControlPlaneTransaction<'connection> {
    transaction: Transaction<'connection>,
}

impl ControlPlaneTransaction<'_> {
    /// Inserts one immutable billing catalog inside this control-plane transaction.
    ///
    /// The management mutation boundary is create-only: any existing catalog identity fails
    /// closed, even though the lower billing Store retains exact-replay idempotence for crash
    /// recovery. This method exists so a catalog write, Config Version revision bump, and
    /// management audit event can commit atomically.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] for malformed or conflicting catalog data.
    pub fn insert_billing_catalog(&mut self, catalog: &BillingPriceCatalog) -> StoreResult<()> {
        if load_catalog_from_connection(&self.transaction, &catalog.catalog_version_id)?.is_some() {
            return Err(StoreError::ConflictingBillingCatalogVersion);
        }
        let count: i64 = self.transaction.query_row(
            "SELECT COUNT(*) FROM billing_price_catalog_versions",
            [],
            |row| row.get(0),
        )?;
        if count
            >= i64::try_from(MAX_MANAGEMENT_BILLING_CATALOGS)
                .map_err(|_| StoreError::InvalidPersistedBillingRecord)?
        {
            return Err(StoreError::BillingCatalogCapacityReached);
        }
        insert_catalog_in_transaction(&self.transaction, catalog)
    }

    /// Compares the global price set and appends a reviewed version and provenance atomically.
    /// # Errors
    /// A changed global catalog set returns a revision conflict and rolls back the caller's bump.
    pub fn insert_reviewed_billing_catalog(
        &mut self,
        catalog: &BillingPriceCatalog,
        expected_fingerprint: &str,
        review_json: &str,
    ) -> StoreResult<()> {
        let catalogs = list_catalogs_bounded_from_connection(
            &self.transaction,
            MAX_MANAGEMENT_BILLING_CATALOGS + 1,
        )?;
        if crate::billing_ledger::billing_catalog_fingerprint(&catalogs)? != expected_fingerprint {
            return Err(StoreError::ConfigVersionRevisionConflict);
        }
        if review_json.len() > 524_288
            || serde_json::from_str::<serde_json::Value>(review_json).is_err()
        {
            return Err(StoreError::InvalidPersistedBillingRecord);
        }
        self.insert_billing_catalog(catalog)?;
        self.transaction.execute(
            "INSERT INTO billing_catalog_reviews (catalog_version_id, review_json) VALUES (?1, ?2)",
            params![catalog.catalog_version_id, review_json],
        )?;
        Ok(())
    }

    /// Verifies a draft graph's exact revision and advances it once for the current transaction.
    ///
    /// The method is public only so management-time services can compose one bounded resource
    /// mutation with this transaction. It does not expose the raw `SQLite` transaction.
    ///
    /// # Errors
    ///
    /// Returns a typed not-found, non-draft, or revision-conflict error without mutating rows.
    pub fn require_and_bump_draft_revision(
        &mut self,
        config_version_id: &ConfigVersionId,
        expected_revision: i64,
    ) -> StoreResult<i64> {
        if expected_revision < 0 {
            return Err(StoreError::ConfigVersionRevisionConflict);
        }

        let updated = self.transaction.execute(
            "UPDATE config_versions SET revision = revision + 1 \
             WHERE id = ?1 AND status = ?2 AND revision = ?3",
            params![
                config_version_id.as_str(),
                ConfigVersionStatus::Draft.as_sql(),
                expected_revision,
            ],
        )?;
        if updated == 1 {
            return Ok(expected_revision + 1);
        }

        let status: Option<String> = self
            .transaction
            .query_row(
                "SELECT status FROM config_versions WHERE id = ?1",
                [config_version_id.as_str()],
                |row| row.get(0),
            )
            .optional()?;
        match status.as_deref() {
            None => Err(StoreError::ConfigVersionNotFound),
            Some("draft") => Err(StoreError::ConfigVersionRevisionConflict),
            Some("active" | "archived") => Err(StoreError::ControlPlaneMutationRequiresDraft),
            Some(_) => Err(malformed("config_versions")),
        }
    }
    /// Inserts every row from `configuration` in foreign-key order.
    ///
    /// The call does not publish or semantically validate the graph. A later error leaves the
    /// transaction uncommitted, and its `Drop` implementation rolls back all prior inserts.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the configuration violates an existing `SQLite` constraint.
    pub fn write_configuration(
        &mut self,
        configuration: &ControlPlaneConfiguration,
    ) -> StoreResult<()> {
        if configuration.version.status != ConfigVersionStatus::Draft {
            return Err(StoreError::ControlPlaneMutationRequiresDraft);
        }
        self.insert_config_version(&configuration.version)?;
        let config_version_id = &configuration.version.id;

        if let Some(policy) = &configuration.routing_price_policy {
            self.upsert_routing_price_policy(config_version_id, policy)?;
        }

        for egress_policy in &configuration.egress_policies {
            self.insert_egress_policy(config_version_id, egress_policy)?;
        }
        for upstream in &configuration.upstreams {
            self.insert_upstream(config_version_id, upstream)?;
        }
        for pool in &configuration.compatible_proxy_pools {
            self.insert_compatible_proxy_pool(config_version_id, pool)?;
        }
        for node in &configuration.compatible_proxy_nodes {
            self.insert_compatible_proxy_node(config_version_id, node)?;
        }
        for endpoint in &configuration.endpoints {
            self.insert_endpoint(config_version_id, endpoint)?;
        }
        for credential in &configuration.credentials {
            self.insert_credential(config_version_id, credential)?;
        }
        for binding in &configuration.endpoint_credential_bindings {
            self.insert_endpoint_credential_binding(config_version_id, binding)?;
        }
        for binding in &configuration.compatible_egress_bindings {
            self.insert_compatible_egress_binding(config_version_id, binding)?;
        }
        for public_model in &configuration.public_models {
            self.insert_public_model(config_version_id, public_model)?;
        }
        for alias in &configuration.model_aliases {
            self.insert_model_alias(config_version_id, alias)?;
        }
        for route in &configuration.model_routes {
            self.insert_model_route(config_version_id, route)?;
        }
        for candidate in &configuration.route_candidates {
            self.insert_route_candidate(config_version_id, candidate)?;
        }
        for access_group in &configuration.access_groups {
            self.insert_access_group(config_version_id, access_group)?;
        }
        for access_group_route in &configuration.access_group_routes {
            self.insert_access_group_route(config_version_id, access_group_route)?;
        }
        for client_key in &configuration.client_keys {
            self.insert_client_key(config_version_id, client_key)?;
        }
        Ok(())
    }

    /// Loads the optional routing price policy within this transaction's consistent view.
    ///
    /// # Errors
    ///
    /// Returns a fail-closed [`StoreError`] when the row is malformed.
    pub fn load_routing_price_policy(
        &self,
        config_version_id: &ConfigVersionId,
    ) -> StoreResult<Option<RoutingPricePolicyConfiguration>> {
        load_routing_price_policy(&self.transaction, config_version_id)
    }

    /// Creates or replaces the single routing price policy owned by an existing draft Version.
    ///
    /// This method intentionally does not advance the Version revision itself. Callers that need
    /// the public optimistic-concurrency boundary compose it through
    /// [`SqliteControlPlaneRepository::mutate_draft_configuration`].
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the Version is not a draft, the policy is invalid, or its
    /// immutable billing catalog does not exist.
    pub fn upsert_routing_price_policy(
        &mut self,
        config_version_id: &ConfigVersionId,
        policy: &RoutingPricePolicyConfiguration,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        validate_routing_price_policy(policy)?;
        self.transaction.execute(
            "INSERT INTO routing_price_policies (config_version_id, catalog_version_id, comparison) \
             VALUES (?1, ?2, ?3) \
             ON CONFLICT(config_version_id) DO UPDATE SET \
                 catalog_version_id = excluded.catalog_version_id, \
                 comparison = excluded.comparison",
            params![
                config_version_id.as_str(),
                &policy.catalog_version_id,
                policy.comparison.as_sql(),
            ],
        )?;
        Ok(())
    }

    /// Removes the single routing price policy owned by an existing draft Version.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the Version is not a draft or has no routing price policy.
    pub fn delete_routing_price_policy(
        &mut self,
        config_version_id: &ConfigVersionId,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        let deleted = self.transaction.execute(
            "DELETE FROM routing_price_policies WHERE config_version_id = ?1",
            [config_version_id.as_str()],
        )?;
        resource_updated(deleted)
    }

    /// Inserts one opaque encrypted credential into an existing Config Version.
    ///
    /// The Store receives no plaintext credential bytes.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the Config Version/Upstream relationship or another `SQLite`
    /// constraint rejects the row.
    pub fn insert_credential(
        &mut self,
        config_version_id: &ConfigVersionId,
        credential: &CredentialConfiguration,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        self.transaction.execute(
            "INSERT INTO upstream_credentials (\
                config_version_id, id, upstream_id, kind, ciphertext, key_version, status, revision\
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                config_version_id.as_str(),
                credential.id.as_str(),
                credential.upstream_id.as_str(),
                &credential.kind,
                credential.encrypted_secret.ciphertext(),
                credential.encrypted_secret.key_version().as_sqlite_i64(),
                credential.status.as_sql(),
                credential.revision,
            ],
        )?;
        Ok(())
    }

    /// Replaces one existing Egress Policy's non-identity fields.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the Version is not draft, the policy is absent, or the update
    /// cannot commit.
    pub fn update_egress_policy(
        &mut self,
        config_version_id: &ConfigVersionId,
        egress_policy: &EgressPolicyConfiguration,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        let updated = self.transaction.execute(
            "UPDATE egress_policies SET name = ?3, allowed_schemes_json = ?4, \
             allowed_hosts_json = ?5, allowed_ports_json = ?6, allowed_cidrs_json = ?7, \
             redirect_mode = ?8, max_redirects = ?9 \
             WHERE config_version_id = ?1 AND id = ?2",
            params![
                config_version_id.as_str(),
                egress_policy.id.as_str(),
                &egress_policy.name,
                &egress_policy.allowed_schemes_json,
                &egress_policy.allowed_hosts_json,
                &egress_policy.allowed_ports_json,
                &egress_policy.allowed_cidrs_json,
                egress_policy.redirect_mode.as_sql(),
                egress_policy.max_redirects,
            ],
        )?;
        resource_updated(updated)
    }

    /// Deletes one Egress Policy. The existing schema explicitly clears dependent Upstream
    /// policy references before the delete, preserving a structurally valid draft graph.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the Version is not draft, the policy is absent, or the delete
    /// cannot commit.
    pub fn delete_egress_policy(
        &mut self,
        config_version_id: &ConfigVersionId,
        egress_policy_id: &EgressPolicyId,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        let deleted = self.transaction.execute(
            "DELETE FROM egress_policies WHERE config_version_id = ?1 AND id = ?2",
            params![config_version_id.as_str(), egress_policy_id.as_str()],
        )?;
        resource_updated(deleted)
    }

    /// Replaces one existing Upstream's non-identity fields.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the Version is not draft, the Upstream is absent, or the update
    /// cannot commit.
    pub fn update_upstream(
        &mut self,
        config_version_id: &ConfigVersionId,
        upstream: &UpstreamConfiguration,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        let updated = self.transaction.execute(
            "UPDATE upstreams SET name = ?3, kind = ?4, enabled = ?5, tags_json = ?6, \
             egress_policy_id = ?7 WHERE config_version_id = ?1 AND id = ?2",
            params![
                config_version_id.as_str(),
                upstream.id.as_str(),
                &upstream.name,
                &upstream.kind,
                boolean_to_sql(upstream.enabled),
                &upstream.tags_json,
                upstream
                    .egress_policy_id
                    .as_ref()
                    .map(EgressPolicyId::as_str),
            ],
        )?;
        resource_updated(updated)
    }

    /// Deletes one Upstream and the schema-owned Endpoint/Credential/Binding descendants.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the Version is not draft, the Upstream is absent, or the delete
    /// cannot commit.
    pub fn delete_upstream(
        &mut self,
        config_version_id: &ConfigVersionId,
        upstream_id: &UpstreamId,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        for table in ["model_catalog_targets", "model_catalog_failures"] {
            self.transaction.execute(
                &format!("DELETE FROM {table} WHERE config_version_id = ?1 AND endpoint_id IN (SELECT id FROM upstream_endpoints WHERE config_version_id = ?1 AND upstream_id = ?2)"),
                params![config_version_id.as_str(),upstream_id.as_str()],
            )?;
        }
        let deleted = self.transaction.execute(
            "DELETE FROM upstreams WHERE config_version_id = ?1 AND id = ?2",
            params![config_version_id.as_str(), upstream_id.as_str()],
        )?;
        resource_updated(deleted)
    }

    /// Replaces one existing Endpoint's non-identity fields without moving it to another
    /// Upstream. The caller must preserve the stored owning Upstream identity.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the Version is not draft, the Endpoint is absent, or the update
    /// cannot commit.
    pub fn update_endpoint(
        &mut self,
        config_version_id: &ConfigVersionId,
        endpoint: &EndpointConfiguration,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        for table in ["model_catalog_targets", "model_catalog_failures"] {
            self.transaction.execute(
                &format!("DELETE FROM {table} WHERE config_version_id = ?1 AND endpoint_id = ?2 AND EXISTS (SELECT 1 FROM upstream_endpoints WHERE config_version_id = ?1 AND id = ?2 AND (adapter_id != ?3 OR api_format != ?4 OR base_url != ?5 OR inference_path != ?6 OR models_path IS NOT ?7))"),
                params![config_version_id.as_str(),endpoint.id.as_str(),endpoint.adapter_id,endpoint.api_format,endpoint.base_url,endpoint.inference_path,endpoint.models_path],
            )?;
        }
        let updated = self.transaction.execute(
            "UPDATE upstream_endpoints SET adapter_id = ?3, api_format = ?4, base_url = ?5, \
             inference_path = ?6, models_path = ?7, transport = ?8, enabled = ?9, request_policy_json = ?11 \
             WHERE config_version_id = ?1 AND id = ?2 AND upstream_id = ?10",
            params![
                config_version_id.as_str(),
                endpoint.id.as_str(),
                &endpoint.adapter_id,
                &endpoint.api_format,
                &endpoint.base_url,
                &endpoint.inference_path,
                &endpoint.models_path,
                endpoint.transport.as_sql(),
                boolean_to_sql(endpoint.enabled),
                endpoint.upstream_id.as_str(),
                serde_json::to_string(&endpoint.request_policy).map_err(|_| malformed("upstream_endpoints"))?,
            ],
        )?;
        resource_updated(updated)
    }

    /// Deletes one Endpoint and schema-owned Bindings and Route Candidates.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the Version is not draft, the Endpoint is absent, or the delete
    /// cannot commit.
    pub fn delete_endpoint(
        &mut self,
        config_version_id: &ConfigVersionId,
        endpoint_id: &EndpointId,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        for table in ["model_catalog_targets", "model_catalog_failures"] {
            self.transaction.execute(
                &format!("DELETE FROM {table} WHERE config_version_id = ?1 AND endpoint_id = ?2"),
                params![config_version_id.as_str(), endpoint_id.as_str()],
            )?;
        }
        let deleted = self.transaction.execute(
            "DELETE FROM upstream_endpoints WHERE config_version_id = ?1 AND id = ?2",
            params![config_version_id.as_str(), endpoint_id.as_str()],
        )?;
        resource_updated(deleted)
    }

    /// Replaces one existing opaque Credential without exposing plaintext to the Repository.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the Version is not draft, the Credential is absent, or the
    /// update cannot commit.
    pub fn update_credential(
        &mut self,
        config_version_id: &ConfigVersionId,
        credential: &CredentialConfiguration,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        for table in ["model_catalog_targets", "model_catalog_failures"] {
            self.transaction.execute(
                &format!("DELETE FROM {table} WHERE config_version_id = ?1 AND credential_id = ?2 AND EXISTS (SELECT 1 FROM upstream_credentials WHERE config_version_id = ?1 AND id = ?2 AND (ciphertext != ?3 OR kind != ?4))"),
                params![config_version_id.as_str(),credential.id.as_str(),credential.encrypted_secret.ciphertext(),credential.kind],
            )?;
        }
        let updated = self.transaction.execute(
            "UPDATE upstream_credentials SET kind = ?3, ciphertext = ?4, key_version = ?5, \
             status = ?6, revision = ?7 WHERE config_version_id = ?1 AND id = ?2 \
             AND upstream_id = ?8",
            params![
                config_version_id.as_str(),
                credential.id.as_str(),
                &credential.kind,
                credential.encrypted_secret.ciphertext(),
                credential.encrypted_secret.key_version().as_sqlite_i64(),
                credential.status.as_sql(),
                credential.revision,
                credential.upstream_id.as_str(),
            ],
        )?;
        resource_updated(updated)
    }

    /// Replaces one active Credential's encrypted secret as a dedicated runtime OAuth rotation.
    ///
    /// Ordinary graph mutations remain draft-only. OAuth login/refresh is different: it changes
    /// only the opaque credential material, not the Endpoint, Route, binding, or Client Key
    /// topology. This narrow operation therefore admits an `active` Version while still using an
    /// exact per-Credential revision compare-and-swap. The caller must publish any topology change
    /// through the normal draft lifecycle; this method cannot alter the Config Version revision or
    /// any graph row other than the selected Credential.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::ControlPlaneMutationRequiresDraft`] for a non-active Version,
    /// [`StoreError::ConfigVersionRevisionConflict`] when the Credential revision is stale, or
    /// [`StoreError::ControlPlaneResourceNotFound`] when the Credential is absent.
    pub fn rotate_active_credential(
        &mut self,
        config_version_id: &ConfigVersionId,
        credential: &CredentialConfiguration,
        expected_credential_revision: i64,
    ) -> StoreResult<()> {
        let status: Option<String> = self
            .transaction
            .query_row(
                "SELECT status FROM config_versions WHERE id = ?1",
                [config_version_id.as_str()],
                |row| row.get(0),
            )
            .optional()?;
        let Some(status) = status else {
            return Err(StoreError::ConfigVersionNotFound);
        };
        if status != ConfigVersionStatus::Active.as_sql() {
            return Err(StoreError::ControlPlaneMutationRequiresDraft);
        }
        let Some(next_revision) = expected_credential_revision.checked_add(1) else {
            return Err(StoreError::ConfigVersionRevisionConflict);
        };
        if expected_credential_revision < 0 || credential.revision != next_revision {
            return Err(StoreError::ConfigVersionRevisionConflict);
        }
        let updated = self.transaction.execute(
            "UPDATE upstream_credentials SET kind = ?3, ciphertext = ?4, key_version = ?5, \
             status = ?6, revision = ?7 WHERE config_version_id = ?1 AND id = ?2 \
             AND upstream_id = ?8 AND revision = ?9",
            params![
                config_version_id.as_str(),
                credential.id.as_str(),
                &credential.kind,
                credential.encrypted_secret.ciphertext(),
                credential.encrypted_secret.key_version().as_sqlite_i64(),
                credential.status.as_sql(),
                credential.revision,
                credential.upstream_id.as_str(),
                expected_credential_revision,
            ],
        )?;
        if updated == 1 {
            Ok(())
        } else {
            Err(StoreError::ConfigVersionRevisionConflict)
        }
    }

    /// Deletes one Credential and its schema-owned Endpoint Bindings.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the Version is not draft, the Credential is absent, or the
    /// delete cannot commit.
    pub fn delete_credential(
        &mut self,
        config_version_id: &ConfigVersionId,
        credential_id: &CredentialId,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        for table in ["model_catalog_targets", "model_catalog_failures"] {
            self.transaction.execute(
                &format!("DELETE FROM {table} WHERE config_version_id = ?1 AND credential_id = ?2"),
                params![config_version_id.as_str(), credential_id.as_str()],
            )?;
        }
        let deleted = self.transaction.execute(
            "DELETE FROM upstream_credentials WHERE config_version_id = ?1 AND id = ?2",
            params![config_version_id.as_str(), credential_id.as_str()],
        )?;
        resource_updated(deleted)
    }

    /// Inserts one storage-safe Client Key record into an existing Config Version.
    ///
    /// The Store receives no complete presented Client Key.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the Access Group reference or a unique constraint rejects the
    /// row. Callers can rely on transaction rollback to remove prior writes.
    pub fn insert_client_key(
        &mut self,
        config_version_id: &ConfigVersionId,
        client_key: &StoredClientKey,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        self.transaction.execute(
            "INSERT INTO client_keys (\
                config_version_id, id, prefix, secret_digest, access_group_id, status, expires_at_ms\
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                config_version_id.as_str(),
                client_key.id.as_str(),
                client_key.prefix(),
                client_key.secret_digest().as_slice(),
                client_key.access_group_id.as_str(),
                client_key.status.as_sql(),
                client_key.expires_at_ms,
            ],
        )?;
        Ok(())
    }

    /// Atomically makes a draft or archived Config Version active and archives the prior active
    /// Version, if any.
    ///
    /// This is the only P2-07 status-transition operation. It intentionally does not write graph
    /// rows, decrypt Credentials, or construct a runtime Snapshot.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::ConfigVersionNotFound`] for an absent Version,
    /// [`StoreError::ConfigVersionAlreadyActive`] for a no-op request, or a fail-closed store error
    /// for malformed persistent state.
    pub fn activate_version(
        &mut self,
        config_version_id: &ConfigVersionId,
    ) -> StoreResult<ConfigVersionActivation> {
        let target_status: Option<String> = self
            .transaction
            .query_row(
                "SELECT status FROM config_versions WHERE id = ?1",
                [config_version_id.as_str()],
                |row| row.get(0),
            )
            .optional()?;
        let target_status = target_status.ok_or(StoreError::ConfigVersionNotFound)?;
        match ConfigVersionStatus::from_sql(&target_status) {
            Some(ConfigVersionStatus::Draft) => {
                configuration_edit::validate_origin(&self.transaction, config_version_id)?;
            }
            Some(ConfigVersionStatus::Archived) => {}
            Some(ConfigVersionStatus::Active) => {
                return Err(StoreError::ConfigVersionAlreadyActive);
            }
            None => return Err(malformed("config_versions")),
        }

        let replaced_active_version_id: Option<String> = self
            .transaction
            .query_row(
                "SELECT id FROM config_versions WHERE status = ?1",
                [ConfigVersionStatus::Active.as_sql()],
                |row| row.get(0),
            )
            .optional()?;
        let replaced_active_version_id = replaced_active_version_id
            .map(ConfigVersionId::try_new)
            .transpose()
            .map_err(|_| malformed("config_versions"))?;

        self.transaction.execute(
            "UPDATE config_versions SET status = ?1 WHERE status = ?2",
            [
                ConfigVersionStatus::Archived.as_sql(),
                ConfigVersionStatus::Active.as_sql(),
            ],
        )?;
        let updated = self.transaction.execute(
            "UPDATE config_versions SET status = ?1 WHERE id = ?2",
            [
                ConfigVersionStatus::Active.as_sql(),
                config_version_id.as_str(),
            ],
        )?;
        if updated == 1 {
            Ok(ConfigVersionActivation::new(
                config_version_id.clone(),
                replaced_active_version_id,
            ))
        } else {
            Err(StoreError::ConfigVersionNotFound)
        }
    }

    fn record_management_audit_event(
        &mut self,
        audit_draft: &ManagementAuditEventDraft,
        config_version_id: ConfigVersionId,
        replaced_config_version_id: Option<ConfigVersionId>,
    ) -> StoreResult<ManagementAuditEvent> {
        self.transaction.execute(
            "INSERT INTO management_audit_events (\
                action, actor, occurred_at_ms, config_version_id, replaced_config_version_id\
             ) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                audit_draft.action().as_sql(),
                audit_draft.actor(),
                audit_draft.occurred_at_ms(),
                config_version_id.as_str(),
                replaced_config_version_id
                    .as_ref()
                    .map(ConfigVersionId::as_str),
            ],
        )?;
        ManagementAuditEvent::from_draft(
            self.transaction.last_insert_rowid(),
            audit_draft,
            config_version_id,
            replaced_config_version_id,
        )
    }

    /// Appends one non-secret resource-mutation audit record inside the caller's transaction.
    ///
    /// The row contains only the bounded action, protected request actor, Version, resource kind
    /// and opaque resource ID. It cannot carry a request body, credential plaintext, ciphertext,
    /// Header, or response value.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the bounded audit event cannot be appended to this transaction.
    pub fn record_management_resource_audit_event(
        &mut self,
        audit_draft: &ManagementResourceAuditEventDraft,
        config_version_id: &ConfigVersionId,
    ) -> StoreResult<()> {
        self.transaction.execute(
            "INSERT INTO management_resource_audit_events (\
                action, actor, occurred_at_ms, config_version_id, resource_kind, resource_id\
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                audit_draft.action(),
                audit_draft.actor(),
                audit_draft.occurred_at_ms(),
                config_version_id.as_str(),
                audit_draft.resource_kind(),
                audit_draft.resource_id(),
            ],
        )?;
        Ok(())
    }

    /// Commits every prior write in this transaction.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when `SQLite` cannot commit the transaction.
    pub fn commit(self) -> StoreResult<()> {
        self.transaction.commit()?;
        Ok(())
    }

    fn insert_config_version(&mut self, version: &ConfigVersion) -> StoreResult<()> {
        self.transaction.execute(
            "INSERT INTO config_versions (id, parent_id, status, revision, created_at_ms, description) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                version.id.as_str(),
                version.parent_id.as_ref().map(ConfigVersionId::as_str),
                version.status.as_sql(),
                version.revision,
                version.created_at_ms,
                &version.description,
            ],
        )?;
        Ok(())
    }

    fn ensure_draft_config_version(&self, config_version_id: &ConfigVersionId) -> StoreResult<()> {
        let status = self.transaction.query_row(
            "SELECT status FROM config_versions WHERE id = ?1",
            [config_version_id.as_str()],
            |row| row.get::<_, String>(0),
        );
        match status {
            Ok(status) if status == ConfigVersionStatus::Draft.as_sql() => Ok(()),
            Ok(_) | Err(rusqlite::Error::QueryReturnedNoRows) => {
                Err(StoreError::ControlPlaneMutationRequiresDraft)
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Inserts one Upstream into a Version that was admitted for the current transaction.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if an owning reference or a database constraint rejects the row.
    pub fn insert_upstream(
        &mut self,
        config_version_id: &ConfigVersionId,
        upstream: &UpstreamConfiguration,
    ) -> StoreResult<()> {
        self.transaction.execute(
            "INSERT INTO upstreams (\
                config_version_id, id, name, kind, enabled, tags_json, egress_policy_id\
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                config_version_id.as_str(),
                upstream.id.as_str(),
                &upstream.name,
                &upstream.kind,
                boolean_to_sql(upstream.enabled),
                &upstream.tags_json,
                upstream
                    .egress_policy_id
                    .as_ref()
                    .map(EgressPolicyId::as_str),
            ],
        )?;
        Ok(())
    }

    /// Inserts one Egress Policy into a Version that was admitted for the current transaction.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if a database constraint rejects the row.
    pub fn insert_egress_policy(
        &mut self,
        config_version_id: &ConfigVersionId,
        egress_policy: &EgressPolicyConfiguration,
    ) -> StoreResult<()> {
        self.transaction.execute(
            "INSERT INTO egress_policies (\
                config_version_id, id, name, allowed_schemes_json, allowed_hosts_json, \
                allowed_ports_json, allowed_cidrs_json, redirect_mode, max_redirects\
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                config_version_id.as_str(),
                egress_policy.id.as_str(),
                &egress_policy.name,
                &egress_policy.allowed_schemes_json,
                &egress_policy.allowed_hosts_json,
                &egress_policy.allowed_ports_json,
                &egress_policy.allowed_cidrs_json,
                egress_policy.redirect_mode.as_sql(),
                egress_policy.max_redirects,
            ],
        )?;
        Ok(())
    }

    /// Inserts one Config-Version-owned compatible proxy pool.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the identity/name is invalid, the owning Upstream is absent,
    /// or a database constraint rejects the row.
    pub fn insert_compatible_proxy_pool(
        &mut self,
        config_version_id: &ConfigVersionId,
        pool: &CompatibleProxyPoolConfiguration,
    ) -> StoreResult<()> {
        validate_compatible_proxy_pool(pool)?;
        self.transaction.execute(
            "INSERT INTO compatible_egress_proxy_pools (\
                config_version_id, id, upstream_id, name, enabled\
             ) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                config_version_id.as_str(),
                pool.id.as_str(),
                pool.upstream_id.as_str(),
                &pool.name,
                boolean_to_sql(pool.enabled),
            ],
        )?;
        Ok(())
    }

    /// Replaces one compatible proxy pool without changing its stable identity or owner.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the Version is not a draft, the pool is absent, or a
    /// constraint rejects the replacement.
    pub fn update_compatible_proxy_pool(
        &mut self,
        config_version_id: &ConfigVersionId,
        pool: &CompatibleProxyPoolConfiguration,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        validate_compatible_proxy_pool(pool)?;
        let updated = self.transaction.execute(
            "UPDATE compatible_egress_proxy_pools SET name = ?4, enabled = ?5 \
             WHERE config_version_id = ?1 AND id = ?2 AND upstream_id = ?3",
            params![
                config_version_id.as_str(),
                pool.id.as_str(),
                pool.upstream_id.as_str(),
                &pool.name,
                boolean_to_sql(pool.enabled),
            ],
        )?;
        resource_updated(updated)
    }

    /// Deletes one compatible proxy pool; schema triggers reject referenced pools.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the Version is not a draft, the pool is absent/referenced,
    /// or `SQLite` rejects the deletion.
    pub fn delete_compatible_proxy_pool(
        &mut self,
        config_version_id: &ConfigVersionId,
        pool_id: &CompatibleProxyPoolId,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        let deleted = self.transaction.execute(
            "DELETE FROM compatible_egress_proxy_pools WHERE config_version_id = ?1 AND id = ?2",
            params![config_version_id.as_str(), pool_id.as_str()],
        )?;
        resource_updated(deleted)
    }

    /// Inserts one Config-Version-owned AEAD-sealed compatible proxy node.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when a bound, owner, pool relation, encrypted envelope, or database
    /// constraint rejects the row. No proxy plaintext is accepted by this Store method.
    pub fn insert_compatible_proxy_node(
        &mut self,
        config_version_id: &ConfigVersionId,
        node: &CompatibleProxyNodeConfiguration,
    ) -> StoreResult<()> {
        validate_compatible_proxy_node(node)?;
        self.transaction.execute(
            "INSERT INTO compatible_egress_proxy_nodes (\
                config_version_id, id, upstream_id, pool_id, name, ciphertext, key_version, \
                enabled, weight, maximum_concurrency\
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                config_version_id.as_str(),
                node.id.as_str(),
                node.upstream_id.as_str(),
                node.pool_id.as_ref().map(CompatibleProxyPoolId::as_str),
                &node.name,
                node.encrypted_proxy.ciphertext(),
                node.encrypted_proxy.key_version().as_sqlite_i64(),
                boolean_to_sql(node.enabled),
                i64::from(node.weight),
                i64::from(node.maximum_concurrency),
            ],
        )?;
        Ok(())
    }

    /// Replaces one compatible proxy node while preserving its stable identity and owner.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the Version is not a draft, the node is absent, or a
    /// constraint rejects the replacement.
    pub fn update_compatible_proxy_node(
        &mut self,
        config_version_id: &ConfigVersionId,
        node: &CompatibleProxyNodeConfiguration,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        validate_compatible_proxy_node(node)?;
        let updated = self.transaction.execute(
            "UPDATE compatible_egress_proxy_nodes SET pool_id = ?4, name = ?5, ciphertext = ?6, \
             key_version = ?7, enabled = ?8, weight = ?9, maximum_concurrency = ?10 \
             WHERE config_version_id = ?1 AND id = ?2 AND upstream_id = ?3",
            params![
                config_version_id.as_str(),
                node.id.as_str(),
                node.upstream_id.as_str(),
                node.pool_id.as_ref().map(CompatibleProxyPoolId::as_str),
                &node.name,
                node.encrypted_proxy.ciphertext(),
                node.encrypted_proxy.key_version().as_sqlite_i64(),
                boolean_to_sql(node.enabled),
                i64::from(node.weight),
                i64::from(node.maximum_concurrency),
            ],
        )?;
        resource_updated(updated)
    }

    /// Deletes one compatible proxy node; schema triggers reject referenced nodes.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the Version is not a draft, the node is absent/referenced,
    /// or `SQLite` rejects the deletion.
    pub fn delete_compatible_proxy_node(
        &mut self,
        config_version_id: &ConfigVersionId,
        node_id: &CompatibleProxyNodeId,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        let deleted = self.transaction.execute(
            "DELETE FROM compatible_egress_proxy_nodes WHERE config_version_id = ?1 AND id = ?2",
            params![config_version_id.as_str(), node_id.as_str()],
        )?;
        resource_updated(deleted)
    }

    /// Inserts one Endpoint into a Version that was admitted for the current transaction.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the owning Upstream reference or a database constraint rejects
    /// the row.
    pub fn insert_endpoint(
        &mut self,
        config_version_id: &ConfigVersionId,
        endpoint: &EndpointConfiguration,
    ) -> StoreResult<()> {
        self.transaction.execute(
            "INSERT INTO upstream_endpoints (\
                config_version_id, id, upstream_id, adapter_id, api_format, base_url, \
                inference_path, models_path, transport, enabled, request_policy_json\
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                config_version_id.as_str(),
                endpoint.id.as_str(),
                endpoint.upstream_id.as_str(),
                &endpoint.adapter_id,
                &endpoint.api_format,
                &endpoint.base_url,
                &endpoint.inference_path,
                &endpoint.models_path,
                endpoint.transport.as_sql(),
                boolean_to_sql(endpoint.enabled),
                serde_json::to_string(&endpoint.request_policy)
                    .map_err(|_| malformed("upstream_endpoints"))?,
            ],
        )?;
        Ok(())
    }

    /// Inserts one Endpoint Credential binding into an admitted Version transaction.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if an Endpoint/Credential/Upstream reference or a database
    /// constraint rejects the row.
    pub fn insert_endpoint_credential_binding(
        &mut self,
        config_version_id: &ConfigVersionId,
        binding: &EndpointCredentialBindingConfiguration,
    ) -> StoreResult<()> {
        self.transaction.execute(
            "INSERT INTO endpoint_credential_bindings (\
                config_version_id, endpoint_id, credential_id, upstream_id, enabled, priority, weight, concurrency\
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                config_version_id.as_str(),
                binding.endpoint_id.as_str(),
                binding.credential_id.as_str(),
                binding.upstream_id.as_str(),
                boolean_to_sql(binding.enabled),
                binding.priority,
                binding.weight,
                binding.concurrency,
            ],
        )?;
        Ok(())
    }

    /// Updates scheduling fields without changing the binding's owner or either identity.
    ///
    /// # Errors
    ///
    /// Returns an error if the exact owned pair is absent or a constraint rejects the update.
    pub fn update_endpoint_credential_binding(
        &mut self,
        version: &ConfigVersionId,
        binding: &EndpointCredentialBindingConfiguration,
    ) -> StoreResult<()> {
        resource_updated(self.transaction.execute(
            "UPDATE endpoint_credential_bindings SET enabled = ?5, priority = ?6, \
             weight = ?7, concurrency = ?8 WHERE config_version_id = ?1 \
             AND endpoint_id = ?2 AND credential_id = ?3 AND upstream_id = ?4",
            params![
                version.as_str(),
                binding.endpoint_id.as_str(),
                binding.credential_id.as_str(),
                binding.upstream_id.as_str(),
                boolean_to_sql(binding.enabled),
                binding.priority,
                binding.weight,
                binding.concurrency
            ],
        )?)
    }

    /// Unlinks one exact pair, cascading only its binding-specific egress profile.
    ///
    /// # Errors
    ///
    /// Returns an error if the pair is absent or the database write fails.
    pub fn delete_endpoint_credential_binding(
        &mut self,
        version: &ConfigVersionId,
        endpoint: &EndpointId,
        credential: &CredentialId,
    ) -> StoreResult<()> {
        resource_updated(self.transaction.execute(
            "DELETE FROM endpoint_credential_bindings WHERE config_version_id = ?1 \
             AND endpoint_id = ?2 AND credential_id = ?3",
            params![version.as_str(), endpoint.as_str(), credential.as_str()],
        )?)
    }

    /// Inserts compatible egress settings for one exact Endpoint-Credential binding.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the closed target/policy semantics are invalid, the existing
    /// binding is absent, the target crosses Upstream ownership, or a database constraint rejects
    /// the row.
    pub fn insert_compatible_egress_binding(
        &mut self,
        config_version_id: &ConfigVersionId,
        binding: &CompatibleEgressBindingConfiguration,
    ) -> StoreResult<()> {
        validate_compatible_egress_binding(binding)?;
        let (target_kind, target_id) = match &binding.target {
            CompatibleEgressTargetConfiguration::Direct => ("direct", None),
            CompatibleEgressTargetConfiguration::FixedProxy(node_id) => {
                ("fixed_proxy", Some(node_id.as_str()))
            }
            CompatibleEgressTargetConfiguration::ProxyPool(pool_id) => {
                ("proxy_pool", Some(pool_id.as_str()))
            }
        };
        self.transaction.execute(
            "INSERT INTO compatible_egress_binding_profiles (\
                config_version_id, endpoint_id, credential_id, target_kind, target_id, \
                failure_scope, stickiness, pre_submit_max_attempts\
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                config_version_id.as_str(),
                binding.endpoint_id.as_str(),
                binding.credential_id.as_str(),
                target_kind,
                target_id,
                binding.failure_scope.as_sql(),
                binding.stickiness.as_sql(),
                i64::from(binding.pre_submit_max_attempts),
            ],
        )?;
        Ok(())
    }

    /// Replaces one exact Endpoint-Credential compatible egress profile.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the Version is not a draft, the profile is absent, its target
    /// crosses ownership, or a database constraint rejects the replacement.
    pub fn update_compatible_egress_binding(
        &mut self,
        config_version_id: &ConfigVersionId,
        binding: &CompatibleEgressBindingConfiguration,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        validate_compatible_egress_binding(binding)?;
        let (target_kind, target_id) = compatible_egress_target_sql(&binding.target);
        let updated = self.transaction.execute(
            "UPDATE compatible_egress_binding_profiles SET target_kind = ?4, target_id = ?5, \
             failure_scope = ?6, stickiness = ?7, pre_submit_max_attempts = ?8 \
             WHERE config_version_id = ?1 AND endpoint_id = ?2 AND credential_id = ?3",
            params![
                config_version_id.as_str(),
                binding.endpoint_id.as_str(),
                binding.credential_id.as_str(),
                target_kind,
                target_id,
                binding.failure_scope.as_sql(),
                binding.stickiness.as_sql(),
                i64::from(binding.pre_submit_max_attempts),
            ],
        )?;
        resource_updated(updated)
    }

    /// Deletes one exact Endpoint-Credential compatible egress profile.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the Version is not a draft, the profile is absent, or `SQLite`
    /// rejects the deletion.
    pub fn delete_compatible_egress_binding(
        &mut self,
        config_version_id: &ConfigVersionId,
        endpoint_id: &EndpointId,
        credential_id: &CredentialId,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        let deleted = self.transaction.execute(
            "DELETE FROM compatible_egress_binding_profiles \
             WHERE config_version_id = ?1 AND endpoint_id = ?2 AND credential_id = ?3",
            params![
                config_version_id.as_str(),
                endpoint_id.as_str(),
                credential_id.as_str(),
            ],
        )?;
        resource_updated(deleted)
    }

    /// Inserts one Public Model into an existing draft configuration graph.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the Version is not a writable draft or the database rejects the graph
    /// mutation.
    pub fn insert_public_model(
        &mut self,
        config_version_id: &ConfigVersionId,
        public_model: &PublicModelConfiguration,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        self.transaction.execute(
            "INSERT INTO public_models (\
                config_version_id, id, model_name, status, display_name, capabilities_json\
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                config_version_id.as_str(),
                public_model.id.as_str(),
                &public_model.model_name,
                public_model.status.as_sql(),
                &public_model.display_name,
                &public_model.capabilities_json,
            ],
        )?;
        Ok(())
    }

    /// Replaces one existing Public Model without changing its stable identity.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the Version is not a writable draft, the Public Model is absent,
    /// or the database rejects the mutation.
    pub fn update_public_model(
        &mut self,
        config_version_id: &ConfigVersionId,
        public_model: &PublicModelConfiguration,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        let updated = self.transaction.execute(
            "UPDATE public_models SET model_name = ?3, status = ?4, display_name = ?5, \
             capabilities_json = ?6 WHERE config_version_id = ?1 AND id = ?2",
            params![
                config_version_id.as_str(),
                public_model.id.as_str(),
                &public_model.model_name,
                public_model.status.as_sql(),
                &public_model.display_name,
                &public_model.capabilities_json,
            ],
        )?;
        resource_updated(updated)
    }

    /// Deletes one Public Model and its schema-owned Alias/Route descendants.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the Version is not a writable draft, the Public Model is absent,
    /// or the database rejects the deletion.
    pub fn delete_public_model(
        &mut self,
        config_version_id: &ConfigVersionId,
        public_model_id: &PublicModelId,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        let deleted = self.transaction.execute(
            "DELETE FROM public_models WHERE config_version_id = ?1 AND id = ?2",
            params![config_version_id.as_str(), public_model_id.as_str()],
        )?;
        resource_updated(deleted)
    }

    /// Inserts one exact Alias-to-Public-Model relation into an existing draft graph.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the Version is not a writable draft, the Public Model relation
    /// is invalid or duplicated, or the database rejects the mutation.
    pub fn insert_model_alias(
        &mut self,
        config_version_id: &ConfigVersionId,
        alias: &ModelAliasConfiguration,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        self.transaction.execute(
            "INSERT INTO model_aliases (config_version_id, alias, public_model_id) \
             VALUES (?1, ?2, ?3)",
            params![
                config_version_id.as_str(),
                &alias.alias,
                alias.public_model_id.as_str(),
            ],
        )?;
        Ok(())
    }

    /// Deletes only the named alias owned by the expected model; routes and grants remain intact.
    /// # Errors
    /// Rejects non-drafts, a missing/changed relation, or storage failure.
    pub fn delete_model_alias(
        &mut self,
        config_version_id: &ConfigVersionId,
        public_model_id: &PublicModelId,
        alias: &str,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        let deleted = self.transaction.execute(
            "DELETE FROM model_aliases WHERE config_version_id=?1 AND public_model_id=?2 AND alias=?3",
            params![config_version_id.as_str(), public_model_id.as_str(), alias],
        )?;
        resource_updated(deleted)
    }

    /// Inserts one Route under an existing Public Model into an existing draft graph.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the Version is not a writable draft, the owning Public Model is
    /// absent, the Route conflicts, or the database rejects the mutation.
    pub fn insert_model_route(
        &mut self,
        config_version_id: &ConfigVersionId,
        route: &ModelRouteConfiguration,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        self.transaction.execute(
            "INSERT INTO model_routes (\
                config_version_id, id, public_model_id, policy, max_attempts, bootstrap_timeout_ms, selection_policy\
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                config_version_id.as_str(),
                route.id.as_str(),
                route.public_model_id.as_str(),
                route.policy.as_sql(),
                route.max_attempts,
                route.bootstrap_timeout_ms,
                route.policy.selection_sql(),
            ],
        )?;
        Ok(())
    }

    /// Replaces one Route while preserving its owning Public Model identity.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the Version is not a writable draft, the Route/owner does not
    /// exist, or the database rejects the mutation.
    pub fn update_model_route(
        &mut self,
        config_version_id: &ConfigVersionId,
        route: &ModelRouteConfiguration,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        let updated = self.transaction.execute(
            "UPDATE model_routes SET policy = ?3, max_attempts = ?4, bootstrap_timeout_ms = ?5, selection_policy = ?7 \
             WHERE config_version_id = ?1 AND id = ?2 AND public_model_id = ?6",
            params![
                config_version_id.as_str(),
                route.id.as_str(),
                route.policy.as_sql(),
                route.max_attempts,
                route.bootstrap_timeout_ms,
                route.public_model_id.as_str(),
                route.policy.selection_sql(),
            ],
        )?;
        resource_updated(updated)
    }

    /// Deletes one Route and its schema-owned Candidate and Access Group grant descendants.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the Version is not a writable draft, the Route is absent, or
    /// the database rejects the deletion.
    pub fn delete_model_route(
        &mut self,
        config_version_id: &ConfigVersionId,
        route_id: &RouteId,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        let deleted = self.transaction.execute(
            "DELETE FROM model_routes WHERE config_version_id = ?1 AND id = ?2",
            params![config_version_id.as_str(), route_id.as_str()],
        )?;
        resource_updated(deleted)
    }

    /// Inserts one Candidate under an existing Route into an existing draft graph.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the Version is not a writable draft, Route/Endpoint references
    /// are invalid, the Candidate conflicts, or the database rejects the mutation.
    pub fn insert_route_candidate(
        &mut self,
        config_version_id: &ConfigVersionId,
        candidate: &RouteCandidateConfiguration,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        self.transaction.execute(
            "INSERT INTO route_candidates (\
                config_version_id, id, route_id, endpoint_id, upstream_model, credential_scope, \
                transform_mode, enabled, priority, weight, capability_override_json\
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                config_version_id.as_str(),
                candidate.id.as_str(),
                candidate.route_id.as_str(),
                candidate.endpoint_id.as_str(),
                &candidate.upstream_model,
                candidate.credential_scope.as_sql(),
                candidate.transform_mode.as_sql(),
                boolean_to_sql(candidate.enabled),
                candidate.priority,
                candidate.weight,
                &candidate.capability_override_json,
            ],
        )?;
        Ok(())
    }

    /// Replaces a Candidate without changing its owning Route.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] for an absent Candidate/owner, a non-draft Version,
    /// invalid references or a rejected structural constraint.
    pub fn update_route_candidate(
        &mut self,
        config_version_id: &ConfigVersionId,
        candidate: &RouteCandidateConfiguration,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        let updated = self.transaction.execute(
            "UPDATE route_candidates SET endpoint_id = ?4, upstream_model = ?5, \
             credential_scope = ?6, transform_mode = ?7, enabled = ?8, priority = ?9, \
             weight = ?10, capability_override_json = ?11 \
             WHERE config_version_id = ?1 AND id = ?2 AND route_id = ?3",
            params![
                config_version_id.as_str(),
                candidate.id.as_str(),
                candidate.route_id.as_str(),
                candidate.endpoint_id.as_str(),
                &candidate.upstream_model,
                candidate.credential_scope.as_sql(),
                candidate.transform_mode.as_sql(),
                boolean_to_sql(candidate.enabled),
                candidate.priority,
                candidate.weight,
                &candidate.capability_override_json,
            ],
        )?;
        resource_updated(updated)
    }

    /// Deletes only the exact Candidate under its owning Route.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] for an absent Candidate/owner, a non-draft Version
    /// or a failed deletion. The owning Route is retained for later editing.
    pub fn delete_route_candidate(
        &mut self,
        config_version_id: &ConfigVersionId,
        route_id: &RouteId,
        candidate_id: &RouteCandidateId,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        let deleted = self.transaction.execute(
            "DELETE FROM route_candidates WHERE config_version_id = ?1 AND id = ?2 AND route_id = ?3",
            params![config_version_id.as_str(), candidate_id.as_str(), route_id.as_str()],
        )?;
        resource_updated(deleted)
    }

    /// Inserts one Access Group into an existing draft configuration graph.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the Version is not a writable draft or the database rejects the graph
    /// mutation.
    pub fn insert_access_group(
        &mut self,
        config_version_id: &ConfigVersionId,
        access_group: &AccessGroupConfiguration,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        self.transaction.execute(
            "INSERT INTO access_groups (config_version_id, id, name, status, limits_json) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                config_version_id.as_str(),
                access_group.id.as_str(),
                &access_group.name,
                access_group.status.as_sql(),
                &access_group.limits_json,
            ],
        )?;
        Ok(())
    }

    /// Replaces one Access Group without changing its stable identity.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the Version is not a writable draft, the Access Group is absent,
    /// or the database rejects the mutation.
    pub fn update_access_group(
        &mut self,
        config_version_id: &ConfigVersionId,
        access_group: &AccessGroupConfiguration,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        let updated = self.transaction.execute(
            "UPDATE access_groups SET name = ?3, status = ?4, limits_json = ?5 \
             WHERE config_version_id = ?1 AND id = ?2",
            params![
                config_version_id.as_str(),
                access_group.id.as_str(),
                &access_group.name,
                access_group.status.as_sql(),
                &access_group.limits_json,
            ],
        )?;
        resource_updated(updated)
    }

    /// Deletes one Access Group and its schema-owned grants and Client Keys.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the Version is not a writable draft, the Access Group is absent,
    /// or the database rejects the deletion.
    pub fn delete_access_group(
        &mut self,
        config_version_id: &ConfigVersionId,
        access_group_id: &AccessGroupId,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        let deleted = self.transaction.execute(
            "DELETE FROM access_groups WHERE config_version_id = ?1 AND id = ?2",
            params![config_version_id.as_str(), access_group_id.as_str()],
        )?;
        resource_updated(deleted)
    }

    /// Inserts one Access Group-to-Route permission relation into an existing draft graph.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the Version is not a writable draft, the Access Group/Route
    /// references are invalid or duplicated, or the database rejects the mutation.
    pub fn insert_access_group_route(
        &mut self,
        config_version_id: &ConfigVersionId,
        access_group_route: &AccessGroupRouteConfiguration,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        self.transaction.execute(
            "INSERT INTO access_group_routes (config_version_id, access_group_id, route_id, enabled) \
             VALUES (?1, ?2, ?3, ?4)",
            params![
                config_version_id.as_str(),
                access_group_route.access_group_id.as_str(),
                access_group_route.route_id.as_str(),
                boolean_to_sql(access_group_route.enabled),
            ],
        )?;
        Ok(())
    }

    /// Replaces non-secret Client Key lifecycle metadata without changing its Prefix or digest.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the Version is not a writable draft, the Client Key or Access
    /// Group is absent, or the database rejects the mutation.
    pub fn update_client_key_metadata(
        &mut self,
        config_version_id: &ConfigVersionId,
        client_key_id: &ClientKeyId,
        access_group_id: &AccessGroupId,
        status: StoredClientKeyStatus,
        expires_at_ms: Option<i64>,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        let updated = self.transaction.execute(
            "UPDATE client_keys SET access_group_id = ?3, status = ?4, expires_at_ms = ?5 \
             WHERE config_version_id = ?1 AND id = ?2",
            params![
                config_version_id.as_str(),
                client_key_id.as_str(),
                access_group_id.as_str(),
                status.as_sql(),
                expires_at_ms,
            ],
        )?;
        resource_updated(updated)
    }

    /// Permanently revokes one Client Key while retaining its Prefix and digest record.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] if the Version is not a writable draft, the Client Key is absent,
    /// or the database rejects the mutation.
    pub fn revoke_client_key(
        &mut self,
        config_version_id: &ConfigVersionId,
        client_key_id: &ClientKeyId,
    ) -> StoreResult<()> {
        self.ensure_draft_config_version(config_version_id)?;
        let updated = self.transaction.execute(
            "UPDATE client_keys SET status = 'revoked' WHERE config_version_id = ?1 AND id = ?2",
            params![config_version_id.as_str(), client_key_id.as_str()],
        )?;
        resource_updated(updated)
    }
}

fn boolean_to_sql(value: bool) -> i64 {
    i64::from(value)
}

fn resource_updated(affected_rows: usize) -> StoreResult<()> {
    if affected_rows == 1 {
        Ok(())
    } else {
        Err(StoreError::ControlPlaneResourceNotFound)
    }
}

fn bounded_non_empty(value: &str, maximum_characters: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= maximum_characters
}

fn validate_routing_price_policy(policy: &RoutingPricePolicyConfiguration) -> StoreResult<()> {
    RoutingPricePolicyConfiguration::try_new(policy.catalog_version_id.clone(), policy.comparison)
        .map(|_| ())
}

fn validate_compatible_egress_text(value: &str, maximum_bytes: usize) -> StoreResult<()> {
    if value.is_empty()
        || value.len() > maximum_bytes
        || value.trim() != value
        || value.chars().any(char::is_control)
    {
        return Err(StoreError::InvalidCompatibleEgressConfiguration);
    }
    Ok(())
}

fn validate_compatible_proxy_pool(pool: &CompatibleProxyPoolConfiguration) -> StoreResult<()> {
    validate_compatible_egress_text(pool.id.as_str(), 128)?;
    validate_compatible_egress_text(pool.upstream_id.as_str(), 128)?;
    validate_compatible_egress_text(&pool.name, 256)
}

fn validate_compatible_proxy_node(node: &CompatibleProxyNodeConfiguration) -> StoreResult<()> {
    validate_compatible_egress_text(node.id.as_str(), 128)?;
    validate_compatible_egress_text(node.upstream_id.as_str(), 128)?;
    validate_compatible_egress_text(&node.name, 256)?;
    if let Some(pool_id) = &node.pool_id {
        validate_compatible_egress_text(pool_id.as_str(), 128)?;
    } else if node.weight != 1 {
        return Err(StoreError::InvalidCompatibleEgressConfiguration);
    }
    if node.weight == 0
        || node.weight > 1024
        || node.maximum_concurrency == 0
        || node.maximum_concurrency > 100_000
    {
        return Err(StoreError::InvalidCompatibleEgressConfiguration);
    }
    Ok(())
}

fn validate_compatible_egress_binding(
    binding: &CompatibleEgressBindingConfiguration,
) -> StoreResult<()> {
    validate_compatible_egress_text(binding.endpoint_id.as_str(), 128)?;
    validate_compatible_egress_text(binding.credential_id.as_str(), 128)?;
    if !(1..=3).contains(&binding.pre_submit_max_attempts) {
        return Err(StoreError::InvalidCompatibleEgressConfiguration);
    }
    if matches!(binding.target, CompatibleEgressTargetConfiguration::Direct)
        && (matches!(
            binding.failure_scope,
            StoredCompatibleFailureScope::EgressNode
        ) || matches!(
            binding.stickiness,
            StoredCompatibleStickiness::CredentialAndEgress
        ))
    {
        return Err(StoreError::InvalidCompatibleEgressConfiguration);
    }
    Ok(())
}

fn compatible_egress_target_sql(
    target: &CompatibleEgressTargetConfiguration,
) -> (&'static str, Option<&str>) {
    match target {
        CompatibleEgressTargetConfiguration::Direct => ("direct", None),
        CompatibleEgressTargetConfiguration::FixedProxy(node_id) => {
            ("fixed_proxy", Some(node_id.as_str()))
        }
        CompatibleEgressTargetConfiguration::ProxyPool(pool_id) => {
            ("proxy_pool", Some(pool_id.as_str()))
        }
    }
}

fn load_configuration(
    transaction: &Transaction<'_>,
    config_version_id: &ConfigVersionId,
) -> StoreResult<Option<ControlPlaneConfiguration>> {
    let Some(version) = load_config_version(transaction, config_version_id)? else {
        return Ok(None);
    };

    Ok(Some(ControlPlaneConfiguration {
        version,
        routing_price_policy: load_routing_price_policy(transaction, config_version_id)?,
        egress_policies: load_egress_policies(transaction, config_version_id)?,
        upstreams: load_upstreams(transaction, config_version_id)?,
        compatible_proxy_pools: load_compatible_proxy_pools(transaction, config_version_id)?,
        compatible_proxy_nodes: load_compatible_proxy_nodes(transaction, config_version_id)?,
        endpoints: load_endpoints(transaction, config_version_id)?,
        credentials: load_credentials(transaction, config_version_id)?,
        endpoint_credential_bindings: load_endpoint_credential_bindings(
            transaction,
            config_version_id,
        )?,
        compatible_egress_bindings: load_compatible_egress_bindings(
            transaction,
            config_version_id,
        )?,
        public_models: load_public_models(transaction, config_version_id)?,
        model_aliases: load_model_aliases(transaction, config_version_id, "", i64::MAX)?,
        model_routes: load_model_routes(transaction, config_version_id, "", i64::MAX)?,
        route_candidates: load_route_candidates(transaction, config_version_id, "", i64::MAX)?,
        access_groups: load_access_groups(transaction, config_version_id)?,
        access_group_routes: load_access_group_routes(transaction, config_version_id)?,
        client_keys: load_client_keys(transaction, config_version_id)?,
    }))
}

fn load_routing_price_policy(
    transaction: &Transaction<'_>,
    config_version_id: &ConfigVersionId,
) -> StoreResult<Option<RoutingPricePolicyConfiguration>> {
    let record = transaction
        .query_row(
            "SELECT catalog_version_id, comparison FROM routing_price_policies \
             WHERE config_version_id = ?1",
            [config_version_id.as_str()],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()?;
    let Some((catalog_version_id, comparison)) = record else {
        return Ok(None);
    };
    let comparison = RoutingPriceComparison::from_sql(&comparison)
        .ok_or_else(|| malformed("routing_price_policies"))?;
    RoutingPricePolicyConfiguration::try_new(catalog_version_id, comparison)
        .map(Some)
        .map_err(|_| malformed("routing_price_policies"))
}

fn load_management_audit_events(
    transaction: &Transaction<'_>,
) -> StoreResult<Vec<ManagementAuditEvent>> {
    let mut statement = transaction.prepare(
        "SELECT id, action, actor, occurred_at_ms, config_version_id, replaced_config_version_id \
         FROM management_audit_events ORDER BY id",
    )?;
    let mut rows = statement.query([])?;
    let mut audit_events = Vec::new();
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        if id <= 0 {
            return Err(malformed("management_audit_events"));
        }
        let action_value: String = row.get(1)?;
        let action = ManagementAuditAction::from_sql(&action_value)
            .ok_or_else(|| malformed("management_audit_events"))?;
        let actor: String = row.get(2)?;
        let occurred_at_ms: i64 = row.get(3)?;
        let draft = ManagementAuditEventDraft::try_new(action, actor, occurred_at_ms)
            .map_err(|_| malformed("management_audit_events"))?;
        let config_version_id =
            read_identifier(row, 4, ConfigVersionId::try_new, "management_audit_events")?;
        let replaced_config_version_id =
            read_optional_identifier(row, 5, ConfigVersionId::try_new, "management_audit_events")?;
        audit_events.push(ManagementAuditEvent::from_draft(
            id,
            &draft,
            config_version_id,
            replaced_config_version_id,
        )?);
    }
    Ok(audit_events)
}

fn load_management_resource_audit_events(
    transaction: &Transaction<'_>,
) -> StoreResult<Vec<ManagementResourceAuditEvent>> {
    load_resource_audit_rows(transaction, None, None, i64::MAX, false)
}

fn load_resource_audit_rows(
    transaction: &Transaction<'_>,
    version: Option<&str>,
    before_id: Option<i64>,
    limit: i64,
    newest_first: bool,
) -> StoreResult<Vec<ManagementResourceAuditEvent>> {
    let order = if newest_first { "DESC" } else { "ASC" };
    let version_filter = if version.is_some() {
        "config_version_id = ?1"
    } else {
        "?1 IS NULL"
    };
    let mut statement = transaction.prepare(&format!(
        "SELECT id, action, actor, occurred_at_ms, config_version_id, resource_kind, resource_id \
         FROM management_resource_audit_events \
         WHERE {version_filter} AND (?2 IS NULL OR id < ?2) \
         ORDER BY id {order} LIMIT ?3"
    ))?;
    let mut rows = statement.query(params![version, before_id, limit])?;
    let mut audit_events = Vec::new();
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        let action: String = row.get(1)?;
        let actor: String = row.get(2)?;
        let occurred_at_ms: i64 = row.get(3)?;
        let config_version_id = read_identifier(
            row,
            4,
            ConfigVersionId::try_new,
            "management_resource_audit_events",
        )?;
        let resource_kind: String = row.get(5)?;
        let resource_id: String = row.get(6)?;
        if id <= 0
            || occurred_at_ms < 0
            || !bounded_non_empty(&action, 64)
            || !bounded_non_empty(&actor, 128)
            || !bounded_non_empty(&resource_kind, 64)
            || !bounded_non_empty(&resource_id, 128)
        {
            return Err(malformed("management_resource_audit_events"));
        }
        audit_events.push(ManagementResourceAuditEvent {
            id,
            action,
            actor,
            occurred_at_ms,
            config_version_id,
            resource_kind,
            resource_id,
        });
    }
    Ok(audit_events)
}

fn latest_rollback_predecessor_id(
    transaction: &Transaction<'_>,
    active_config_version_id: &ConfigVersionId,
) -> StoreResult<Option<ConfigVersionId>> {
    let predecessor_id: Option<Option<String>> = transaction
        .query_row(
            "SELECT replaced_config_version_id FROM management_audit_events \
             WHERE config_version_id = ?1 \
               AND action IN ('config_published', 'config_rolled_back') \
             ORDER BY id DESC LIMIT 1",
            [active_config_version_id.as_str()],
            |row| row.get(0),
        )
        .optional()?;
    predecessor_id
        .flatten()
        .map(ConfigVersionId::try_new)
        .transpose()
        .map_err(|_| malformed("management_audit_events"))
}

fn load_config_version(
    transaction: &Transaction<'_>,
    config_version_id: &ConfigVersionId,
) -> StoreResult<Option<ConfigVersion>> {
    let mut statement = transaction.prepare(
        "SELECT id, parent_id, status, revision, created_at_ms, description \
         FROM config_versions WHERE id = ?1",
    )?;
    let mut rows = statement.query([config_version_id.as_str()])?;
    let Some(row) = rows.next()? else {
        return Ok(None);
    };

    Ok(Some(config_version_from_row(row)?))
}

fn load_config_versions(transaction: &Transaction<'_>) -> StoreResult<Vec<ConfigVersion>> {
    let mut statement = transaction.prepare(
        "SELECT id, parent_id, status, revision, created_at_ms, description \
         FROM config_versions ORDER BY id",
    )?;
    let mut rows = statement.query([])?;
    let mut versions = Vec::new();
    while let Some(row) = rows.next()? {
        versions.push(config_version_from_row(row)?);
    }
    Ok(versions)
}

fn config_version_from_row(row: &rusqlite::Row<'_>) -> StoreResult<ConfigVersion> {
    let id = read_identifier(row, 0, ConfigVersionId::try_new, "config_versions")?;
    let parent_id = read_optional_identifier(row, 1, ConfigVersionId::try_new, "config_versions")?;
    let status_value: String = row.get(2)?;
    let status =
        ConfigVersionStatus::from_sql(&status_value).ok_or_else(|| malformed("config_versions"))?;
    let revision: i64 = row.get(3)?;
    if revision < 0 {
        return Err(malformed("config_versions"));
    }
    let created_at_ms: i64 = row.get(4)?;
    if created_at_ms < 0 {
        return Err(malformed("config_versions"));
    }
    let description: String = row.get(5)?;
    Ok(ConfigVersion {
        id,
        parent_id,
        status,
        revision,
        created_at_ms,
        description,
    })
}

fn load_egress_policies(
    transaction: &Transaction<'_>,
    config_version_id: &ConfigVersionId,
) -> StoreResult<Vec<EgressPolicyConfiguration>> {
    let mut statement = transaction.prepare(
        "SELECT id, name, allowed_schemes_json, allowed_hosts_json, allowed_ports_json, \
         allowed_cidrs_json, redirect_mode, max_redirects \
         FROM egress_policies WHERE config_version_id = ?1 ORDER BY id",
    )?;
    let mut rows = statement.query([config_version_id.as_str()])?;
    let mut egress_policies = Vec::new();
    while let Some(row) = rows.next()? {
        let redirect_mode_value: String = row.get(6)?;
        let redirect_mode = StoredEgressRedirectMode::from_sql(&redirect_mode_value)
            .ok_or_else(|| malformed("egress_policies"))?;
        let max_redirects: i64 = row.get(7)?;
        if max_redirects < 0 {
            return Err(malformed("egress_policies"));
        }
        egress_policies.push(EgressPolicyConfiguration {
            id: read_identifier(row, 0, EgressPolicyId::try_new, "egress_policies")?,
            name: row.get(1)?,
            allowed_schemes_json: row.get(2)?,
            allowed_hosts_json: row.get(3)?,
            allowed_ports_json: row.get(4)?,
            allowed_cidrs_json: row.get(5)?,
            redirect_mode,
            max_redirects,
        });
    }
    Ok(egress_policies)
}

fn load_upstreams(
    transaction: &Transaction<'_>,
    config_version_id: &ConfigVersionId,
) -> StoreResult<Vec<UpstreamConfiguration>> {
    let mut statement = transaction.prepare(
        "SELECT id, name, kind, enabled, tags_json, egress_policy_id \
         FROM upstreams WHERE config_version_id = ?1 ORDER BY id",
    )?;
    let mut rows = statement.query([config_version_id.as_str()])?;
    let mut upstreams = Vec::new();
    while let Some(row) = rows.next()? {
        upstreams.push(UpstreamConfiguration {
            id: read_identifier(row, 0, UpstreamId::try_new, "upstreams")?,
            name: row.get(1)?,
            kind: row.get(2)?,
            enabled: read_boolean(row, 3, "upstreams")?,
            tags_json: row.get(4)?,
            egress_policy_id: read_optional_identifier(
                row,
                5,
                EgressPolicyId::try_new,
                "upstreams",
            )?,
        });
    }
    Ok(upstreams)
}

fn load_compatible_proxy_pools(
    transaction: &Transaction<'_>,
    config_version_id: &ConfigVersionId,
) -> StoreResult<Vec<CompatibleProxyPoolConfiguration>> {
    let mut statement = transaction.prepare(
        "SELECT id, upstream_id, name, enabled \
         FROM compatible_egress_proxy_pools \
         WHERE config_version_id = ?1 ORDER BY id",
    )?;
    let mut rows = statement.query([config_version_id.as_str()])?;
    let mut pools = Vec::new();
    while let Some(row) = rows.next()? {
        let pool = CompatibleProxyPoolConfiguration {
            id: read_identifier(
                row,
                0,
                CompatibleProxyPoolId::try_new,
                "compatible_egress_proxy_pools",
            )?,
            upstream_id: read_identifier(
                row,
                1,
                UpstreamId::try_new,
                "compatible_egress_proxy_pools",
            )?,
            name: row.get(2)?,
            enabled: read_boolean(row, 3, "compatible_egress_proxy_pools")?,
        };
        validate_compatible_proxy_pool(&pool)
            .map_err(|_| malformed("compatible_egress_proxy_pools"))?;
        pools.push(pool);
    }
    Ok(pools)
}

fn load_compatible_proxy_nodes(
    transaction: &Transaction<'_>,
    config_version_id: &ConfigVersionId,
) -> StoreResult<Vec<CompatibleProxyNodeConfiguration>> {
    let mut statement = transaction.prepare(
        "SELECT id, upstream_id, pool_id, name, ciphertext, key_version, enabled, weight, \
                maximum_concurrency \
         FROM compatible_egress_proxy_nodes \
         WHERE config_version_id = ?1 ORDER BY id",
    )?;
    let mut rows = statement.query([config_version_id.as_str()])?;
    let mut nodes = Vec::new();
    while let Some(row) = rows.next()? {
        let key_version = KeyVersion::try_from_sqlite_i64(row.get(5)?)
            .map_err(|_| malformed("compatible_egress_proxy_nodes"))?;
        let ciphertext: Vec<u8> = row.get(4)?;
        let encrypted_proxy = EncryptedSecret::try_from_persisted(key_version, ciphertext)
            .map_err(|_| malformed("compatible_egress_proxy_nodes"))?;
        let weight = u16::try_from(row.get::<_, i64>(7)?)
            .map_err(|_| malformed("compatible_egress_proxy_nodes"))?;
        let maximum_concurrency = u32::try_from(row.get::<_, i64>(8)?)
            .map_err(|_| malformed("compatible_egress_proxy_nodes"))?;
        let node = CompatibleProxyNodeConfiguration {
            id: read_identifier(
                row,
                0,
                CompatibleProxyNodeId::try_new,
                "compatible_egress_proxy_nodes",
            )?,
            upstream_id: read_identifier(
                row,
                1,
                UpstreamId::try_new,
                "compatible_egress_proxy_nodes",
            )?,
            pool_id: read_optional_identifier(
                row,
                2,
                CompatibleProxyPoolId::try_new,
                "compatible_egress_proxy_nodes",
            )?,
            name: row.get(3)?,
            encrypted_proxy,
            enabled: read_boolean(row, 6, "compatible_egress_proxy_nodes")?,
            weight,
            maximum_concurrency,
        };
        validate_compatible_proxy_node(&node)
            .map_err(|_| malformed("compatible_egress_proxy_nodes"))?;
        nodes.push(node);
    }
    Ok(nodes)
}

fn load_endpoints(
    transaction: &Transaction<'_>,
    config_version_id: &ConfigVersionId,
) -> StoreResult<Vec<EndpointConfiguration>> {
    let mut statement = transaction.prepare(
        "SELECT id, upstream_id, adapter_id, api_format, base_url, inference_path, models_path, transport, enabled, request_policy_json \
         FROM upstream_endpoints WHERE config_version_id = ?1 ORDER BY id",
    )?;
    let mut rows = statement.query([config_version_id.as_str()])?;
    let mut endpoints = Vec::new();
    while let Some(row) = rows.next()? {
        endpoints.push(EndpointConfiguration {
            id: read_identifier(row, 0, EndpointId::try_new, "upstream_endpoints")?,
            upstream_id: read_identifier(row, 1, UpstreamId::try_new, "upstream_endpoints")?,
            adapter_id: row.get(2)?,
            api_format: row.get(3)?,
            base_url: row.get(4)?,
            inference_path: row.get(5)?,
            models_path: row.get(6)?,
            transport: EndpointTransport::from_sql(&row.get::<_, String>(7)?)
                .ok_or_else(|| malformed("upstream_endpoints"))?,
            enabled: read_boolean(row, 8, "upstream_endpoints")?,
            request_policy: serde_json::from_str(&row.get::<_, String>(9)?)
                .map_err(|_| malformed("upstream_endpoints"))?,
        });
    }
    Ok(endpoints)
}

fn load_credentials(
    transaction: &Transaction<'_>,
    config_version_id: &ConfigVersionId,
) -> StoreResult<Vec<CredentialConfiguration>> {
    let mut statement = transaction.prepare(
        "SELECT id, upstream_id, kind, ciphertext, key_version, status, revision \
         FROM upstream_credentials WHERE config_version_id = ?1 ORDER BY id",
    )?;
    let mut rows = statement.query([config_version_id.as_str()])?;
    let mut credentials = Vec::new();
    while let Some(row) = rows.next()? {
        let key_version = KeyVersion::try_from_sqlite_i64(row.get(4)?)
            .map_err(|_| malformed("upstream_credentials"))?;
        let ciphertext: Vec<u8> = row.get(3)?;
        let encrypted_secret = EncryptedSecret::try_from_persisted(key_version, ciphertext)
            .map_err(|_| malformed("upstream_credentials"))?;
        let status_value: String = row.get(5)?;
        let status = CredentialStatus::from_sql(&status_value)
            .ok_or_else(|| malformed("upstream_credentials"))?;
        let revision: i64 = row.get(6)?;
        if revision < 0 {
            return Err(malformed("upstream_credentials"));
        }
        credentials.push(CredentialConfiguration {
            id: read_identifier(row, 0, CredentialId::try_new, "upstream_credentials")?,
            upstream_id: read_identifier(row, 1, UpstreamId::try_new, "upstream_credentials")?,
            kind: row.get(2)?,
            encrypted_secret,
            status,
            revision,
        });
    }
    Ok(credentials)
}

fn load_endpoint_credential_bindings(
    transaction: &Transaction<'_>,
    config_version_id: &ConfigVersionId,
) -> StoreResult<Vec<EndpointCredentialBindingConfiguration>> {
    let mut statement = transaction.prepare(
        "SELECT endpoint_id, credential_id, upstream_id, enabled, priority, weight, concurrency \
         FROM endpoint_credential_bindings WHERE config_version_id = ?1 ORDER BY endpoint_id, credential_id",
    )?;
    let mut rows = statement.query([config_version_id.as_str()])?;
    let mut bindings = Vec::new();
    while let Some(row) = rows.next()? {
        let priority: i64 = row.get(4)?;
        let weight: i64 = row.get(5)?;
        let concurrency: i64 = row.get(6)?;
        if priority < 0 || weight <= 0 || concurrency <= 0 {
            return Err(malformed("endpoint_credential_bindings"));
        }
        bindings.push(EndpointCredentialBindingConfiguration {
            endpoint_id: read_identifier(
                row,
                0,
                EndpointId::try_new,
                "endpoint_credential_bindings",
            )?,
            credential_id: read_identifier(
                row,
                1,
                CredentialId::try_new,
                "endpoint_credential_bindings",
            )?,
            upstream_id: read_identifier(
                row,
                2,
                UpstreamId::try_new,
                "endpoint_credential_bindings",
            )?,
            enabled: read_boolean(row, 3, "endpoint_credential_bindings")?,
            priority,
            weight,
            concurrency,
        });
    }
    Ok(bindings)
}

fn load_compatible_egress_bindings(
    transaction: &Transaction<'_>,
    config_version_id: &ConfigVersionId,
) -> StoreResult<Vec<CompatibleEgressBindingConfiguration>> {
    let mut statement = transaction.prepare(
        "SELECT endpoint_id, credential_id, target_kind, target_id, failure_scope, stickiness, \
                pre_submit_max_attempts \
         FROM compatible_egress_binding_profiles \
         WHERE config_version_id = ?1 ORDER BY endpoint_id, credential_id",
    )?;
    let mut rows = statement.query([config_version_id.as_str()])?;
    let mut bindings = Vec::new();
    while let Some(row) = rows.next()? {
        let target_kind: String = row.get(2)?;
        let target_id: Option<String> = row.get(3)?;
        let target = match (target_kind.as_str(), target_id) {
            ("direct", None) => CompatibleEgressTargetConfiguration::Direct,
            ("fixed_proxy", Some(id)) => CompatibleEgressTargetConfiguration::FixedProxy(
                CompatibleProxyNodeId::try_new(id)
                    .map_err(|_| malformed("compatible_egress_binding_profiles"))?,
            ),
            ("proxy_pool", Some(id)) => CompatibleEgressTargetConfiguration::ProxyPool(
                CompatibleProxyPoolId::try_new(id)
                    .map_err(|_| malformed("compatible_egress_binding_profiles"))?,
            ),
            _ => return Err(malformed("compatible_egress_binding_profiles")),
        };
        let failure_scope = StoredCompatibleFailureScope::from_sql(&row.get::<_, String>(4)?)
            .ok_or_else(|| malformed("compatible_egress_binding_profiles"))?;
        let stickiness = StoredCompatibleStickiness::from_sql(&row.get::<_, String>(5)?)
            .ok_or_else(|| malformed("compatible_egress_binding_profiles"))?;
        let pre_submit_max_attempts = u8::try_from(row.get::<_, i64>(6)?)
            .map_err(|_| malformed("compatible_egress_binding_profiles"))?;
        let binding = CompatibleEgressBindingConfiguration {
            endpoint_id: read_identifier(
                row,
                0,
                EndpointId::try_new,
                "compatible_egress_binding_profiles",
            )?,
            credential_id: read_identifier(
                row,
                1,
                CredentialId::try_new,
                "compatible_egress_binding_profiles",
            )?,
            target,
            failure_scope,
            stickiness,
            pre_submit_max_attempts,
        };
        validate_compatible_egress_binding(&binding)
            .map_err(|_| malformed("compatible_egress_binding_profiles"))?;
        bindings.push(binding);
    }
    Ok(bindings)
}

fn load_public_models(
    transaction: &Transaction<'_>,
    config_version_id: &ConfigVersionId,
) -> StoreResult<Vec<PublicModelConfiguration>> {
    let mut statement = transaction.prepare(
        "SELECT id, model_name, status, display_name, capabilities_json \
         FROM public_models WHERE config_version_id = ?1 ORDER BY id",
    )?;
    let mut rows = statement.query([config_version_id.as_str()])?;
    let mut public_models = Vec::new();
    while let Some(row) = rows.next()? {
        let status = AdministrativeStatus::from_sql(&row.get::<_, String>(2)?)
            .ok_or_else(|| malformed("public_models"))?;
        public_models.push(PublicModelConfiguration {
            id: read_identifier(row, 0, PublicModelId::try_new, "public_models")?,
            model_name: row.get(1)?,
            status,
            display_name: row.get(3)?,
            capabilities_json: row.get(4)?,
        });
    }
    Ok(public_models)
}

fn load_routing_resource_page<T>(
    transaction: &Transaction<'_>,
    config_version_id: &ConfigVersionId,
    query: RoutingPageQuery<'_>,
    load: impl FnOnce(&Transaction<'_>, &ConfigVersionId, &str, i64) -> StoreResult<Vec<T>>,
    key: impl Fn(&T) -> &str,
) -> StoreResult<RoutingResourcePage<T>> {
    let version = load_config_version(transaction, config_version_id)?
        .ok_or(StoreError::ConfigVersionNotFound)?;
    if query
        .expected_revision
        .is_some_and(|expected| expected != version.revision)
    {
        return Err(StoreError::ConfigVersionRevisionConflict);
    }
    let mut items = load(
        transaction,
        config_version_id,
        query.after,
        i64::from(query.limit) + 1,
    )?;
    let next_after = if items.len() > usize::from(query.limit) {
        items.truncate(usize::from(query.limit));
        items.last().map(|item| key(item).to_owned())
    } else {
        None
    };
    Ok(RoutingResourcePage {
        version,
        items,
        next_after,
    })
}

fn load_model_aliases(
    transaction: &Transaction<'_>,
    config_version_id: &ConfigVersionId,
    after: &str,
    limit: i64,
) -> StoreResult<Vec<ModelAliasConfiguration>> {
    let mut statement = transaction.prepare(
        "SELECT alias, public_model_id FROM model_aliases \
         WHERE config_version_id = ?1 AND alias > ?2 ORDER BY alias LIMIT ?3",
    )?;
    let mut rows = statement.query(params![config_version_id.as_str(), after, limit])?;
    let mut aliases = Vec::new();
    while let Some(row) = rows.next()? {
        aliases.push(ModelAliasConfiguration {
            alias: row.get(0)?,
            public_model_id: read_identifier(row, 1, PublicModelId::try_new, "model_aliases")?,
        });
    }
    Ok(aliases)
}

fn load_model_routes(
    transaction: &Transaction<'_>,
    config_version_id: &ConfigVersionId,
    after: &str,
    limit: i64,
) -> StoreResult<Vec<ModelRouteConfiguration>> {
    let mut statement = transaction.prepare(
        "SELECT id, public_model_id, policy, max_attempts, bootstrap_timeout_ms, selection_policy \
         FROM model_routes WHERE config_version_id = ?1 AND id > ?2 ORDER BY id LIMIT ?3",
    )?;
    let mut rows = statement.query(params![config_version_id.as_str(), after, limit])?;
    let mut routes = Vec::new();
    while let Some(row) = rows.next()? {
        let policy_value: String = row.get(2)?;
        let policy =
            RoutePolicy::from_sql(&policy_value).ok_or_else(|| malformed("model_routes"))?;
        let selection: String = row.get(5)?;
        let policy = match (selection.as_str(), policy) {
            ("legacy", policy) => policy,
            ("weighted_round_robin", RoutePolicy::SmoothWeightedRoundRobin) => {
                RoutePolicy::WeightedRoundRobin
            }
            ("fill_first", RoutePolicy::SmoothWeightedRoundRobin) => RoutePolicy::FillFirst,
            _ => return Err(malformed("model_routes")),
        };
        let max_attempts: i64 = row.get(3)?;
        let bootstrap_timeout_ms: i64 = row.get(4)?;
        if max_attempts <= 0 || bootstrap_timeout_ms <= 0 {
            return Err(malformed("model_routes"));
        }
        routes.push(ModelRouteConfiguration {
            id: read_identifier(row, 0, RouteId::try_new, "model_routes")?,
            public_model_id: read_identifier(row, 1, PublicModelId::try_new, "model_routes")?,
            policy,
            max_attempts,
            bootstrap_timeout_ms,
        });
    }
    Ok(routes)
}

fn load_route_candidates(
    transaction: &Transaction<'_>,
    config_version_id: &ConfigVersionId,
    after: &str,
    limit: i64,
) -> StoreResult<Vec<RouteCandidateConfiguration>> {
    let mut statement = transaction.prepare(
        "SELECT id, route_id, endpoint_id, upstream_model, credential_scope, transform_mode, \
                enabled, priority, weight, capability_override_json \
         FROM route_candidates WHERE config_version_id = ?1 AND id > ?2 ORDER BY id LIMIT ?3",
    )?;
    let mut rows = statement.query(params![config_version_id.as_str(), after, limit])?;
    let mut candidates = Vec::new();
    while let Some(row) = rows.next()? {
        let credential_scope_value: String = row.get(4)?;
        let credential_scope = CredentialScope::from_sql(&credential_scope_value)
            .ok_or_else(|| malformed("route_candidates"))?;
        let transform_mode_value: String = row.get(5)?;
        let transform_mode = TransformMode::from_sql(&transform_mode_value)
            .ok_or_else(|| malformed("route_candidates"))?;
        let priority: i64 = row.get(7)?;
        let weight: i64 = row.get(8)?;
        if priority < 0 || weight <= 0 {
            return Err(malformed("route_candidates"));
        }
        candidates.push(RouteCandidateConfiguration {
            id: read_identifier(row, 0, RouteCandidateId::try_new, "route_candidates")?,
            route_id: read_identifier(row, 1, RouteId::try_new, "route_candidates")?,
            endpoint_id: read_identifier(row, 2, EndpointId::try_new, "route_candidates")?,
            upstream_model: row.get(3)?,
            credential_scope,
            transform_mode,
            enabled: read_boolean(row, 6, "route_candidates")?,
            priority,
            weight,
            capability_override_json: row.get(9)?,
        });
    }
    Ok(candidates)
}

fn load_access_groups(
    transaction: &Transaction<'_>,
    config_version_id: &ConfigVersionId,
) -> StoreResult<Vec<AccessGroupConfiguration>> {
    let mut statement = transaction.prepare(
        "SELECT id, name, status, limits_json FROM access_groups \
         WHERE config_version_id = ?1 ORDER BY id",
    )?;
    let mut rows = statement.query([config_version_id.as_str()])?;
    let mut access_groups = Vec::new();
    while let Some(row) = rows.next()? {
        let status = AdministrativeStatus::from_sql(&row.get::<_, String>(2)?)
            .ok_or_else(|| malformed("access_groups"))?;
        access_groups.push(AccessGroupConfiguration {
            id: read_identifier(row, 0, AccessGroupId::try_new, "access_groups")?,
            name: row.get(1)?,
            status,
            limits_json: row.get(3)?,
        });
    }
    Ok(access_groups)
}

fn load_access_group_routes(
    transaction: &Transaction<'_>,
    config_version_id: &ConfigVersionId,
) -> StoreResult<Vec<AccessGroupRouteConfiguration>> {
    let mut statement = transaction.prepare(
        "SELECT access_group_id, route_id, enabled FROM access_group_routes \
         WHERE config_version_id = ?1 ORDER BY access_group_id, route_id",
    )?;
    let mut rows = statement.query([config_version_id.as_str()])?;
    let mut access_group_routes = Vec::new();
    while let Some(row) = rows.next()? {
        access_group_routes.push(AccessGroupRouteConfiguration {
            access_group_id: read_identifier(
                row,
                0,
                AccessGroupId::try_new,
                "access_group_routes",
            )?,
            route_id: read_identifier(row, 1, RouteId::try_new, "access_group_routes")?,
            enabled: read_boolean(row, 2, "access_group_routes")?,
        });
    }
    Ok(access_group_routes)
}

fn load_client_keys(
    transaction: &Transaction<'_>,
    config_version_id: &ConfigVersionId,
) -> StoreResult<Vec<StoredClientKey>> {
    let mut statement = transaction.prepare(
        "SELECT id, access_group_id, prefix, secret_digest, status, expires_at_ms \
         FROM client_keys WHERE config_version_id = ?1 ORDER BY id",
    )?;
    let mut rows = statement.query([config_version_id.as_str()])?;
    let mut client_keys = Vec::new();
    while let Some(row) = rows.next()? {
        let status_value: String = row.get(4)?;
        let status = StoredClientKeyStatus::from_sql(&status_value)
            .ok_or_else(|| malformed("client_keys"))?;
        let digest: Vec<u8> = row.get(3)?;
        client_keys.push(StoredClientKey::try_new(
            read_identifier(row, 0, ClientKeyId::try_new, "client_keys")?,
            read_identifier(row, 1, AccessGroupId::try_new, "client_keys")?,
            row.get::<_, String>(2)?,
            digest,
            status,
            row.get(5)?,
        )?);
    }
    Ok(client_keys)
}

fn read_identifier<T, E>(
    row: &rusqlite::Row<'_>,
    index: usize,
    create: impl FnOnce(String) -> Result<T, E>,
    table: &'static str,
) -> StoreResult<T> {
    let value: String = row.get(index)?;
    create(value).map_err(|_| malformed(table))
}

fn read_optional_identifier<T, E>(
    row: &rusqlite::Row<'_>,
    index: usize,
    create: impl FnOnce(String) -> Result<T, E> + Copy,
    table: &'static str,
) -> StoreResult<Option<T>> {
    let value: Option<String> = row.get(index)?;
    value.map(create).transpose().map_err(|_| malformed(table))
}

fn read_boolean(row: &rusqlite::Row<'_>, index: usize, table: &'static str) -> StoreResult<bool> {
    match row.get::<_, i64>(index)? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(malformed(table)),
    }
}

fn malformed(table: &'static str) -> StoreError {
    StoreError::InvalidPersistedControlPlaneRecord { table }
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use gateway_core::{AccessGroupId, ClientKeyId, CredentialId, EndpointId, UpstreamId};
    use rusqlite::params;

    use crate::{
        StoreError,
        billing_ledger::{BillingCatalogSource, BillingPriceCatalog, BillingPriceEntry},
        secret_store::{KeyVersion, MasterKey, MasterKeyRing, SecretStore},
    };

    use super::{
        AccessGroupConfiguration, AdministrativeStatus, CompatibleEgressBindingConfiguration,
        CompatibleEgressTargetConfiguration, CompatibleProxyNodeConfiguration,
        CompatibleProxyNodeId, CompatibleProxyPoolConfiguration, CompatibleProxyPoolId,
        ConfigVersion, ConfigVersionId, ConfigVersionStatus, ControlPlaneConfiguration,
        CredentialConfiguration, CredentialStatus, EndpointConfiguration,
        EndpointCredentialBindingConfiguration, EndpointTransport, ManagementAuditAction,
        ManagementAuditEventDraft, RoutingPriceComparison, RoutingPricePolicyConfiguration,
        SqliteControlPlaneRepository, StoredClientKey, StoredClientKeyStatus,
        StoredCompatibleFailureScope, StoredCompatibleStickiness, UpstreamConfiguration,
    };

    type TestResult = Result<(), Box<dyn Error>>;

    #[test]
    fn checked_recovery_excludes_other_writers_until_health_is_updated() -> TestResult {
        use std::time::{Duration, SystemTime, UNIX_EPOCH};
        let path = std::env::temp_dir().join(format!(
            "cpar-recovery-{}-{}.sqlite",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        ));
        let mut store = SqliteControlPlaneRepository::open(&path)?;
        let other = crate::open(&path)?;
        other.busy_timeout(Duration::ZERO)?;
        let (sources, _) = store.prepare_native_recovery(None, 0, None)?;
        let blocked = other
            .execute_batch("BEGIN IMMEDIATE")
            .err()
            .and_then(|e| e.sqlite_error_code());
        assert_eq!(blocked, Some(rusqlite::ErrorCode::DatabaseBusy));
        sources.commit()?;
        other.execute_batch("BEGIN IMMEDIATE; ROLLBACK")?;
        drop(other);
        drop(store);
        std::fs::remove_file(path)?;
        Ok(())
    }

    #[test]
    fn competing_catalog_appends_share_one_atomic_global_capacity() -> TestResult {
        use std::sync::{Arc, Barrier};
        use std::time::{Duration, SystemTime, UNIX_EPOCH};
        let path = std::env::temp_dir().join(format!(
            "prism-catalog-capacity-{}-{}.sqlite",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        ));
        let mut repository = SqliteControlPlaneRepository::open(&path)?;
        let first = ConfigVersionId::try_new("capacity-first")?;
        let second = ConfigVersionId::try_new("capacity-second")?;
        repository.write_configuration(&draft_configuration(first.clone(), None))?;
        repository.write_configuration(&draft_configuration(second.clone(), None))?;
        for index in 0..super::MAX_MANAGEMENT_BILLING_CATALOGS - 1 {
            insert_billing_catalog(&mut repository, &billing_catalog(&format!("seed-{index}")))?;
        }
        let barrier = Arc::new(Barrier::new(2));
        let mut handles = Vec::new();
        for (index, id) in [first.clone(), second.clone()].into_iter().enumerate() {
            let connection = rusqlite::Connection::open(&path)?;
            connection.busy_timeout(Duration::from_secs(5))?;
            let mut writer = SqliteControlPlaneRepository::from_connection(connection)?;
            let ready = barrier.clone();
            handles.push(std::thread::spawn(move || {
                ready.wait();
                writer.mutate_draft_configuration(&id, 0, |transaction| {
                    transaction.insert_billing_catalog(&billing_catalog(&format!("winner-{index}")))
                })
            }));
        }
        let outcomes = handles
            .into_iter()
            .map(|handle| {
                handle
                    .join()
                    .map_err(|_| std::io::Error::other("catalog writer panicked"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(outcomes.iter().filter(|result| result.is_ok()).count(), 1);
        assert_eq!(
            outcomes
                .iter()
                .filter(|result| matches!(result, Err(StoreError::BillingCatalogCapacityReached)))
                .count(),
            1
        );
        assert_eq!(repository.list_billing_catalogs_bounded(257)?.len(), 256);
        let revisions = [first, second]
            .iter()
            .map(|id| {
                repository.load_configuration(id).and_then(|configuration| {
                    configuration
                        .map(|value| value.version.revision)
                        .ok_or(StoreError::ConfigVersionNotFound)
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(revisions.iter().sum::<i64>(), 1);
        drop(repository);
        std::fs::remove_file(path)?;
        Ok(())
    }

    #[test]
    fn prepared_activation_rejects_changed_sources_without_a_partial_transition() -> TestResult {
        let mut repository = SqliteControlPlaneRepository::open_in_memory()?;
        let first = draft_configuration(ConfigVersionId::try_new("prepared-first")?, None);
        let next = draft_configuration(ConfigVersionId::try_new("prepared-next")?, None);
        repository.write_configuration(&first)?;
        repository.write_configuration(&next)?;
        repository.activate_prepared_version(&first.version.id, 0, None, &[], Some(0), None)?;
        for (revision, active, native) in [
            (1, Some(&first.version.id), 0),
            (0, None, 0),
            (0, Some(&first.version.id), 1),
        ] {
            assert!(matches!(
                repository.activate_prepared_version(
                    &next.version.id,
                    revision,
                    active,
                    &[],
                    Some(native),
                    None
                ),
                Err(StoreError::ConfigVersionRevisionConflict)
            ));
            assert_eq!(
                repository
                    .load_active_configuration()?
                    .ok_or("active")?
                    .version
                    .id,
                first.version.id
            );
        }
        repository.activate_prepared_version(
            &next.version.id,
            0,
            Some(&first.version.id),
            &[],
            Some(0),
            None,
        )?;
        assert_eq!(
            repository
                .load_active_configuration()?
                .ok_or("active")?
                .version
                .id,
            next.version.id
        );
        Ok(())
    }

    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "exercises rotation during preparation and stale rollback in one durable scenario"
    )]
    fn prepared_activation_never_restores_rotated_oauth_material() -> TestResult {
        let key_version = KeyVersion::try_new(1)?;
        let secrets = SecretStore::new(MasterKeyRing::try_new(
            key_version,
            [(key_version, MasterKey::try_from_bytes([7; 32])?)],
        )?);
        let mut repository = SqliteControlPlaneRepository::open_in_memory()?;
        let build = |name, revision| -> Result<ControlPlaneConfiguration, Box<dyn Error>> {
            let mut graph = draft_configuration(ConfigVersionId::try_new(name)?, None);
            graph.upstreams.push(UpstreamConfiguration {
                id: UpstreamId::try_new("provider")?,
                name: "Provider".to_owned(),
                kind: "relay".to_owned(),
                enabled: true,
                tags_json: "[]".to_owned(),
                egress_policy_id: None,
            });
            graph.credentials.push(CredentialConfiguration {
                id: CredentialId::try_new("account")?,
                upstream_id: UpstreamId::try_new("provider")?,
                kind: "oauth_json".to_owned(),
                status: CredentialStatus::Active,
                revision,
                encrypted_secret: secrets.seal(b"synthetic-oauth", b"store-only-test")?,
            });
            Ok(graph)
        };
        let first = build("rotation-active", 2)?;
        let stale = build("rotation-draft", 1)?;
        repository.write_configuration(&first)?;
        repository.write_configuration(&stale)?;
        repository.activate_version(&first.version.id)?;
        assert!(matches!(
            repository.activate_prepared_version(
                &stale.version.id,
                0,
                Some(&first.version.id),
                &stale.credentials,
                None,
                None
            ),
            Err(StoreError::ConfigVersionRevisionConflict)
        ));
        repository.connection.execute(
            "UPDATE upstream_credentials SET revision=3 WHERE config_version_id=?1",
            [first.version.id.as_str()],
        )?;
        assert!(matches!(
            repository.activate_prepared_version(
                &first.version.id,
                0,
                Some(&first.version.id),
                &first.credentials,
                None,
                None
            ),
            Err(StoreError::ConfigVersionRevisionConflict)
        ));
        assert_eq!(
            repository
                .load_active_configuration()?
                .ok_or("active")?
                .version
                .id,
            first.version.id
        );
        let mut deleted = build("after-account-deletion", 3)?;
        deleted.credentials.clear();
        repository.write_configuration(&deleted)?;
        repository.connection.execute("INSERT INTO management_resource_audit_events(action,actor,occurred_at_ms,config_version_id,resource_kind,resource_id) VALUES('credential_deleted','operator',1,?1,'credential','account')",[deleted.version.id.as_str()])?;
        repository.activate_version(&deleted.version.id)?;
        assert!(
            matches!(
                repository.activate_prepared_version(
                    &stale.version.id,
                    0,
                    Some(&deleted.version.id),
                    &stale.credentials,
                    None,
                    None
                ),
                Err(StoreError::ConfigVersionRevisionConflict)
            ),
            "Historical publication must require an explicit account restoration review"
        );
        let review = repository.account_restoration_review(&stale.version.id)?;
        assert_eq!(review.accounts.len(), 1);
        assert_eq!(review.accounts[0].credential_revision, 1);
        repository.connection.execute("INSERT INTO management_resource_audit_events(action,actor,occurred_at_ms,config_version_id,resource_kind,resource_id) VALUES('credential_deleted','operator',2,?1,'credential','another-account')",[deleted.version.id.as_str()])?;
        assert!(matches!(
            repository.activate_prepared_version_with_account_review(
                &stale.version.id,
                0,
                Some(&deleted.version.id),
                &stale.credentials,
                None,
                None,
                Some(&review.review_token)
            ),
            Err(StoreError::ConfigVersionRevisionConflict)
        ));
        let review = repository.account_restoration_review(&stale.version.id)?;
        repository.activate_prepared_version_with_account_review(
            &stale.version.id,
            0,
            Some(&deleted.version.id),
            &stale.credentials,
            None,
            None,
            Some(&review.review_token),
        )?;
        assert_eq!(
            repository
                .load_active_configuration()?
                .ok_or("active")?
                .version
                .id,
            stale.version.id
        );
        Ok(())
    }

    #[test]
    fn resource_audit_pages_keep_version_and_append_boundary() -> TestResult {
        let mut repository = SqliteControlPlaneRepository::open_in_memory()?;
        let first = draft_configuration(ConfigVersionId::try_new("audit-page-a")?, None);
        let second = draft_configuration(ConfigVersionId::try_new("audit-page-b")?, None);
        repository.write_configuration(&first)?;
        repository.write_configuration(&second)?;
        for id in 1..=205 {
            repository.connection.execute(
                "INSERT INTO management_resource_audit_events (action, actor, occurred_at_ms, config_version_id, resource_kind, resource_id) VALUES ('route_candidate_updated','local-test',1,?1,'route_candidate',?2)",
                params![if id % 2 == 0 { first.version.id.as_str() } else { second.version.id.as_str() }, format!("candidate-{id}")],
            )?;
        }
        let page = repository.list_management_resource_audit_page(&first.version.id, None, 100)?;
        assert_eq!(page.len(), 100);
        assert_eq!(page[0].id(), 204);
        let boundary = page.last().ok_or("empty page")?.id();
        assert!(
            page.iter()
                .all(|event| event.config_version_id() == &first.version.id)
        );
        repository.connection.execute(
            "INSERT INTO management_resource_audit_events (action, actor, occurred_at_ms, config_version_id, resource_kind, resource_id) VALUES ('route_candidate_deleted','local-test',2,?1,'route_candidate','newer-candidate')",
            [first.version.id.as_str()],
        )?;
        let tail = repository.list_management_resource_audit_page(
            &first.version.id,
            Some(boundary),
            100,
        )?;
        assert_eq!(
            tail.iter()
                .map(super::ManagementResourceAuditEvent::id)
                .collect::<Vec<_>>(),
            vec![4, 2]
        );
        assert!(
            repository
                .list_management_resource_audit_page(&first.version.id, None, 102)
                .is_err()
        );
        assert!(
            repository
                .list_management_resource_audit_page(&first.version.id, Some(0), 1)
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn malformed_persisted_crypto_records_fail_closed() -> TestResult {
        let mut repository = SqliteControlPlaneRepository::open_in_memory()?;
        let version_id = ConfigVersionId::try_new("v1")?;
        let mut configuration = ControlPlaneConfiguration::new(ConfigVersion {
            id: version_id.clone(),
            parent_id: None,
            status: ConfigVersionStatus::Draft,
            revision: 0,
            created_at_ms: 1,
            description: "test graph".to_owned(),
        });
        configuration.upstreams.push(UpstreamConfiguration {
            id: UpstreamId::try_new("upstream-a")?,
            name: "station-a".to_owned(),
            kind: "relay".to_owned(),
            enabled: true,
            tags_json: "[]".to_owned(),
            egress_policy_id: None,
        });
        configuration.access_groups.push(AccessGroupConfiguration {
            id: AccessGroupId::try_new("access-group-a")?,
            name: "default".to_owned(),
            status: AdministrativeStatus::Active,
            limits_json: "{}".to_owned(),
        });
        repository.write_configuration(&configuration)?;

        repository.connection.execute(
            "INSERT INTO upstream_credentials (\
                config_version_id, id, upstream_id, kind, ciphertext, key_version, status, revision\
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                version_id.as_str(),
                "credential-malformed",
                "upstream-a",
                "api_key",
                &[1_u8],
                1_i64,
                "active",
                0_i64,
            ],
        )?;

        let result = repository.load_configuration(&version_id);
        assert!(matches!(
            result,
            Err(StoreError::InvalidPersistedControlPlaneRecord {
                table: "upstream_credentials"
            })
        ));
        let metadata = repository
            .load_config_version(&version_id)?
            .ok_or("safe Config Version metadata was not found")?;
        assert_eq!(metadata.id, version_id);
        assert_eq!(metadata.status, ConfigVersionStatus::Draft);
        assert_eq!(metadata.description, "test graph");
        assert_eq!(repository.list_config_versions()?.len(), 1);
        Ok(())
    }

    #[test]
    fn client_key_debug_redacts_the_digest() -> TestResult {
        let client_key = StoredClientKey::try_new(
            ClientKeyId::try_new("client-key-a")?,
            AccessGroupId::try_new("access-group-a")?,
            "rgw_0123456789abcdef",
            [0xA5_u8; 32],
            StoredClientKeyStatus::Active,
            None,
        )?;
        let debug = format!("{client_key:?}");
        assert!(debug.contains("<redacted>"));
        assert!(!debug.contains("165"));
        Ok(())
    }

    #[test]
    fn routing_price_policy_is_bounded_and_contains_no_secret_material() -> TestResult {
        assert!(matches!(
            RoutingPricePolicyConfiguration::try_new(
                "   ",
                RoutingPriceComparison::RateDominanceV1
            ),
            Err(StoreError::InvalidRoutingPricePolicyConfiguration)
        ));
        assert!(matches!(
            RoutingPricePolicyConfiguration::try_new(
                "x".repeat(129),
                RoutingPriceComparison::RateDominanceV1
            ),
            Err(StoreError::InvalidRoutingPricePolicyConfiguration)
        ));

        let policy = RoutingPricePolicyConfiguration::try_new(
            "catalog-safe",
            RoutingPriceComparison::RateDominanceV1,
        )?;
        let debug = format!("{policy:?}");
        assert!(debug.contains("catalog-safe"));
        assert!(debug.contains("RateDominanceV1"));
        assert!(!debug.contains("ciphertext"));
        assert!(!debug.contains("credential"));
        Ok(())
    }

    #[test]
    fn complete_graph_round_trip_preserves_exact_routing_price_policy() -> TestResult {
        let version_id = ConfigVersionId::try_new("price-round-trip")?;
        let mut repository = SqliteControlPlaneRepository::open_in_memory()?;
        insert_billing_catalog(&mut repository, &billing_catalog("catalog-round-trip"))?;
        let policy = RoutingPricePolicyConfiguration::try_new(
            "catalog-round-trip",
            RoutingPriceComparison::RateDominanceV1,
        )?;
        let mut configuration = draft_configuration(version_id.clone(), None);
        configuration.routing_price_policy = Some(policy.clone());

        repository.write_configuration(&configuration)?;

        let loaded = repository
            .load_configuration(&version_id)?
            .ok_or("configuration was not found")?;
        assert_eq!(loaded.routing_price_policy, Some(policy.clone()));
        assert_eq!(
            repository.load_routing_price_policy(&version_id)?,
            Some(policy)
        );
        Ok(())
    }

    #[test]
    fn compatible_egress_graph_round_trip_preserves_targets_and_redacts_proxy_plaintext()
    -> TestResult {
        let version_id = ConfigVersionId::try_new("egress-round-trip")?;
        let mut repository = SqliteControlPlaneRepository::open_in_memory()?;
        let (configuration, secret_store) = compatible_egress_fixture(version_id.clone())?;

        repository.write_configuration(&configuration)?;
        let loaded = repository
            .load_configuration(&version_id)?
            .ok_or("compatible egress configuration was not found")?;
        assert_eq!(loaded.compatible_proxy_pools.len(), 1);
        assert_eq!(loaded.compatible_proxy_nodes.len(), 1);
        assert_eq!(loaded.compatible_egress_bindings.len(), 1);
        assert_eq!(loaded.compatible_proxy_nodes[0].weight, 3);
        assert_eq!(loaded.compatible_proxy_nodes[0].maximum_concurrency, 8);
        assert!(format!("{:?}", loaded.compatible_proxy_nodes[0]).contains("<redacted>"));
        assert!(
            !format!("{:?}", loaded.compatible_proxy_nodes[0]).contains("socks5://127.0.0.1:1080")
        );
        let plaintext = secret_store.open(
            &loaded.compatible_proxy_nodes[0].encrypted_proxy,
            b"compatible-egress-fixture-aad",
        )?;
        assert_eq!(plaintext.as_bytes(), b"socks5://127.0.0.1:1080");
        Ok(())
    }

    fn compatible_egress_fixture(
        version_id: ConfigVersionId,
    ) -> Result<(ControlPlaneConfiguration, SecretStore), Box<dyn Error>> {
        let key_version = KeyVersion::try_new(11)?;
        let secret_store = SecretStore::new(MasterKeyRing::try_new(
            key_version,
            [(key_version, MasterKey::try_from_bytes([0x37_u8; 32])?)],
        )?);
        let upstream_id = UpstreamId::try_new("upstream-egress")?;
        let endpoint_id = EndpointId::try_new("endpoint-egress")?;
        let credential_id = CredentialId::try_new("credential-egress")?;
        let pool_id = CompatibleProxyPoolId::try_new("pool-egress")?;
        let node_id = CompatibleProxyNodeId::try_new("node-egress")?;
        let mut configuration = draft_configuration(version_id, None);
        configuration.upstreams.push(UpstreamConfiguration {
            id: upstream_id.clone(),
            name: "egress upstream".to_owned(),
            kind: "compatible".to_owned(),
            enabled: true,
            tags_json: "[]".to_owned(),
            egress_policy_id: None,
        });
        configuration
            .compatible_proxy_pools
            .push(CompatibleProxyPoolConfiguration {
                id: pool_id.clone(),
                upstream_id: upstream_id.clone(),
                name: "egress pool".to_owned(),
                enabled: true,
            });
        configuration
            .compatible_proxy_nodes
            .push(CompatibleProxyNodeConfiguration {
                id: node_id,
                upstream_id: upstream_id.clone(),
                pool_id: Some(pool_id.clone()),
                name: "egress node".to_owned(),
                encrypted_proxy: secret_store
                    .seal(b"socks5://127.0.0.1:1080", b"compatible-egress-fixture-aad")?,
                enabled: true,
                weight: 3,
                maximum_concurrency: 8,
            });
        configuration.endpoints.push(EndpointConfiguration {
            request_policy: gateway_core::request_policy::RequestPolicy::default(),
            id: endpoint_id.clone(),
            upstream_id: upstream_id.clone(),
            adapter_id: "openai-compatible.responses".to_owned(),
            api_format: "responses".to_owned(),
            base_url: "https://upstream.invalid".to_owned(),
            inference_path: "/v1/responses".to_owned(),
            models_path: None,
            transport: EndpointTransport::Http,
            enabled: true,
        });
        configuration.credentials.push(CredentialConfiguration {
            id: credential_id.clone(),
            upstream_id: upstream_id.clone(),
            kind: "api_key".to_owned(),
            encrypted_secret: secret_store.seal(b"credential-value", b"credential-aad")?,
            status: CredentialStatus::Active,
            revision: 4,
        });
        configuration
            .endpoint_credential_bindings
            .push(EndpointCredentialBindingConfiguration {
                endpoint_id: endpoint_id.clone(),
                credential_id: credential_id.clone(),
                upstream_id,
                enabled: true,
                priority: 0,
                weight: 1,
                concurrency: 2,
            });
        configuration
            .compatible_egress_bindings
            .push(CompatibleEgressBindingConfiguration {
                endpoint_id,
                credential_id,
                target: CompatibleEgressTargetConfiguration::ProxyPool(pool_id),
                failure_scope: StoredCompatibleFailureScope::EgressNode,
                stickiness: StoredCompatibleStickiness::CredentialAndEgress,
                pre_submit_max_attempts: 2,
            });
        Ok((configuration, secret_store))
    }

    #[test]
    fn compatible_egress_rejects_cross_upstream_node_and_rolls_back_graph() -> TestResult {
        let version_id = ConfigVersionId::try_new("egress-cross-owner")?;
        let mut repository = SqliteControlPlaneRepository::open_in_memory()?;
        let mut configuration = draft_configuration(version_id.clone(), None);
        configuration.upstreams.extend([
            UpstreamConfiguration {
                id: UpstreamId::try_new("upstream-a")?,
                name: "a".to_owned(),
                kind: "compatible".to_owned(),
                enabled: true,
                tags_json: "[]".to_owned(),
                egress_policy_id: None,
            },
            UpstreamConfiguration {
                id: UpstreamId::try_new("upstream-b")?,
                name: "b".to_owned(),
                kind: "compatible".to_owned(),
                enabled: true,
                tags_json: "[]".to_owned(),
                egress_policy_id: None,
            },
        ]);
        configuration
            .compatible_proxy_pools
            .push(CompatibleProxyPoolConfiguration {
                id: CompatibleProxyPoolId::try_new("pool-a")?,
                upstream_id: UpstreamId::try_new("upstream-a")?,
                name: "pool".to_owned(),
                enabled: true,
            });
        let key_version = KeyVersion::try_new(1)?;
        let secret_store = SecretStore::new(MasterKeyRing::try_new(
            key_version,
            [(key_version, MasterKey::try_from_bytes([0x52_u8; 32])?)],
        )?);
        configuration
            .compatible_proxy_nodes
            .push(CompatibleProxyNodeConfiguration {
                id: CompatibleProxyNodeId::try_new("node-cross-owner")?,
                upstream_id: UpstreamId::try_new("upstream-b")?,
                pool_id: Some(CompatibleProxyPoolId::try_new("pool-a")?),
                name: "cross owner".to_owned(),
                encrypted_proxy: secret_store.seal(b"socks5://127.0.0.1:1081", b"aad")?,
                enabled: true,
                weight: 1,
                maximum_concurrency: 1,
            });

        assert!(repository.write_configuration(&configuration).is_err());
        assert!(repository.load_configuration(&version_id)?.is_none());
        Ok(())
    }

    #[test]
    fn draft_routing_price_policy_upsert_and_delete_are_revision_atomic() -> TestResult {
        let version_id = ConfigVersionId::try_new("price-draft")?;
        let mut repository = SqliteControlPlaneRepository::open_in_memory()?;
        insert_billing_catalog(&mut repository, &billing_catalog("catalog-a"))?;
        insert_billing_catalog(&mut repository, &billing_catalog("catalog-b"))?;
        repository.write_configuration(&draft_configuration(version_id.clone(), None))?;

        let policy_a = RoutingPricePolicyConfiguration::try_new(
            "catalog-a",
            RoutingPriceComparison::RateDominanceV1,
        )?;
        assert_eq!(
            repository.upsert_routing_price_policy(&version_id, 0, &policy_a)?,
            1
        );
        assert_eq!(
            repository.load_routing_price_policy(&version_id)?,
            Some(policy_a)
        );

        let policy_b = RoutingPricePolicyConfiguration::try_new(
            "catalog-b",
            RoutingPriceComparison::RateDominanceV1,
        )?;
        assert_eq!(
            repository.upsert_routing_price_policy(&version_id, 1, &policy_b)?,
            2
        );
        assert_eq!(
            repository.load_routing_price_policy(&version_id)?,
            Some(policy_b)
        );

        assert_eq!(repository.delete_routing_price_policy(&version_id, 2)?, 3);
        assert_eq!(repository.load_routing_price_policy(&version_id)?, None);
        assert!(matches!(
            repository.delete_routing_price_policy(&version_id, 3),
            Err(StoreError::ControlPlaneResourceNotFound)
        ));
        assert_eq!(
            repository
                .load_config_version(&version_id)?
                .ok_or("draft version was not found")?
                .revision,
            3
        );
        Ok(())
    }

    #[test]
    fn active_and_archived_versions_reject_routing_price_policy_mutation() -> TestResult {
        let first_id = ConfigVersionId::try_new("price-archived")?;
        let second_id = ConfigVersionId::try_new("price-active")?;
        let mut repository = SqliteControlPlaneRepository::open_in_memory()?;
        insert_billing_catalog(&mut repository, &billing_catalog("catalog-state"))?;
        repository.write_configuration(&draft_configuration(first_id.clone(), None))?;
        repository.write_configuration(&draft_configuration(
            second_id.clone(),
            Some(first_id.clone()),
        ))?;
        repository.activate_version(&first_id)?;
        repository.activate_version(&second_id)?;
        let policy = RoutingPricePolicyConfiguration::try_new(
            "catalog-state",
            RoutingPriceComparison::RateDominanceV1,
        )?;

        assert!(matches!(
            repository.upsert_routing_price_policy(&first_id, 0, &policy),
            Err(StoreError::ControlPlaneMutationRequiresDraft)
        ));
        assert!(matches!(
            repository.upsert_routing_price_policy(&second_id, 0, &policy),
            Err(StoreError::ControlPlaneMutationRequiresDraft)
        ));
        assert_eq!(repository.load_routing_price_policy(&first_id)?, None);
        assert_eq!(repository.load_routing_price_policy(&second_id)?, None);
        Ok(())
    }

    #[test]
    fn missing_catalog_rolls_back_policy_and_revision_together() -> TestResult {
        let version_id = ConfigVersionId::try_new("price-missing-catalog")?;
        let mut repository = SqliteControlPlaneRepository::open_in_memory()?;
        repository.write_configuration(&draft_configuration(version_id.clone(), None))?;
        let policy = RoutingPricePolicyConfiguration::try_new(
            "missing-catalog",
            RoutingPriceComparison::RateDominanceV1,
        )?;

        assert!(matches!(
            repository.upsert_routing_price_policy(&version_id, 0, &policy),
            Err(StoreError::Sqlite(_))
        ));
        assert_eq!(repository.load_routing_price_policy(&version_id)?, None);
        assert_eq!(
            repository
                .load_config_version(&version_id)?
                .ok_or("draft version was not found")?
                .revision,
            0
        );

        let complete_id = ConfigVersionId::try_new("price-missing-complete")?;
        let mut complete = draft_configuration(complete_id.clone(), None);
        complete.routing_price_policy = Some(policy);
        assert!(matches!(
            repository.write_configuration(&complete),
            Err(StoreError::Sqlite(_))
        ));
        assert!(repository.load_configuration(&complete_id)?.is_none());
        Ok(())
    }

    #[test]
    fn version_delete_cascades_policy_while_catalog_delete_is_restricted() -> TestResult {
        let version_id = ConfigVersionId::try_new("price-foreign-keys")?;
        let mut repository = SqliteControlPlaneRepository::open_in_memory()?;
        insert_billing_catalog(&mut repository, &billing_catalog("catalog-foreign-keys"))?;
        let policy = RoutingPricePolicyConfiguration::try_new(
            "catalog-foreign-keys",
            RoutingPriceComparison::RateDominanceV1,
        )?;
        let mut configuration = draft_configuration(version_id.clone(), None);
        configuration.routing_price_policy = Some(policy);
        repository.write_configuration(&configuration)?;

        let catalog_delete = repository.connection.execute(
            "DELETE FROM billing_price_catalog_versions WHERE catalog_version_id = ?1",
            ["catalog-foreign-keys"],
        );
        assert!(catalog_delete.is_err());
        assert!(repository.load_routing_price_policy(&version_id)?.is_some());

        repository.connection.execute(
            "DELETE FROM config_versions WHERE id = ?1",
            [version_id.as_str()],
        )?;
        let policy_count: i64 = repository.connection.query_row(
            "SELECT COUNT(*) FROM routing_price_policies WHERE config_version_id = ?1",
            [version_id.as_str()],
            |row| row.get(0),
        )?;
        assert_eq!(policy_count, 0);
        repository.connection.execute(
            "DELETE FROM billing_price_catalog_versions WHERE catalog_version_id = ?1",
            ["catalog-foreign-keys"],
        )?;
        Ok(())
    }

    #[test]
    fn encrypted_credentials_remain_opaque_when_written() -> TestResult {
        let key_version = KeyVersion::try_new(1)?;
        let secret_store = SecretStore::new(MasterKeyRing::try_new(
            key_version,
            [(key_version, MasterKey::try_from_bytes([7_u8; 32])?)],
        )?);
        let encrypted_secret = secret_store.seal(b"test-credential", b"test-aad")?;
        let version_id = ConfigVersionId::try_new("v1")?;
        let mut configuration = ControlPlaneConfiguration::new(ConfigVersion {
            id: version_id.clone(),
            parent_id: None,
            status: ConfigVersionStatus::Draft,
            revision: 0,
            created_at_ms: 1,
            description: "test graph".to_owned(),
        });
        configuration.upstreams.push(UpstreamConfiguration {
            id: UpstreamId::try_new("upstream-a")?,
            name: "station-a".to_owned(),
            kind: "relay".to_owned(),
            enabled: true,
            tags_json: "[]".to_owned(),
            egress_policy_id: None,
        });
        configuration.credentials.push(CredentialConfiguration {
            id: CredentialId::try_new("credential-a")?,
            upstream_id: UpstreamId::try_new("upstream-a")?,
            kind: "api_key".to_owned(),
            encrypted_secret,
            status: CredentialStatus::Active,
            revision: 0,
        });

        let mut repository = SqliteControlPlaneRepository::open_in_memory()?;
        repository.write_configuration(&configuration)?;
        let loaded = repository
            .load_configuration(&version_id)?
            .ok_or("configuration was not found")?;
        let debug = format!("{loaded:?}");
        assert!(!debug.contains("test-credential"));
        assert!(debug.contains("<redacted>"));
        Ok(())
    }

    #[test]
    fn non_draft_graphs_cannot_be_written_before_snapshot_publication_exists() -> TestResult {
        let version_id = ConfigVersionId::try_new("active-version")?;
        let configuration = ControlPlaneConfiguration::new(ConfigVersion {
            id: version_id.clone(),
            parent_id: None,
            status: ConfigVersionStatus::Active,
            revision: 0,
            created_at_ms: 1,
            description: "must not publish from P2-05".to_owned(),
        });
        let mut repository = SqliteControlPlaneRepository::open_in_memory()?;

        assert!(matches!(
            repository.write_configuration(&configuration),
            Err(StoreError::ControlPlaneMutationRequiresDraft)
        ));
        assert!(repository.load_configuration(&version_id)?.is_none());
        Ok(())
    }

    #[test]
    fn activation_archives_the_prior_active_version_in_one_transition() -> TestResult {
        let version_one = ConfigVersionId::try_new("version-one")?;
        let version_two = ConfigVersionId::try_new("version-two")?;
        let mut repository = SqliteControlPlaneRepository::open_in_memory()?;
        repository.write_configuration(&draft_configuration(version_one.clone(), None))?;
        repository.write_configuration(&draft_configuration(
            version_two.clone(),
            Some(version_one.clone()),
        ))?;

        let first = repository.activate_version(&version_one)?;
        assert_eq!(first.activated_version_id(), &version_one);
        assert!(first.replaced_active_version_id().is_none());
        assert_eq!(
            repository
                .load_configuration(&version_one)?
                .ok_or("version one is missing")?
                .version
                .status,
            ConfigVersionStatus::Active
        );

        let second = repository.activate_version(&version_two)?;
        assert_eq!(second.activated_version_id(), &version_two);
        assert_eq!(second.replaced_active_version_id(), Some(&version_one));
        assert_eq!(
            repository
                .load_configuration(&version_one)?
                .ok_or("version one is missing")?
                .version
                .status,
            ConfigVersionStatus::Archived
        );
        assert_eq!(
            repository
                .load_configuration(&version_two)?
                .ok_or("version two is missing")?
                .version
                .status,
            ConfigVersionStatus::Active
        );
        assert!(matches!(
            repository.activate_version(&version_two),
            Err(StoreError::ConfigVersionAlreadyActive)
        ));
        assert!(matches!(
            repository.activate_version(&ConfigVersionId::try_new("missing-version")?),
            Err(StoreError::ConfigVersionNotFound)
        ));
        Ok(())
    }

    #[test]
    fn credential_and_client_key_mutations_require_an_existing_draft() -> TestResult {
        let version_id = ConfigVersionId::try_new("active-version")?;
        let mut repository = SqliteControlPlaneRepository::open_in_memory()?;
        repository.connection.execute(
            "INSERT INTO config_versions (id, parent_id, status, created_at_ms, description) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                version_id.as_str(),
                Option::<&str>::None,
                "active",
                1_i64,
                "future publisher fixture",
            ],
        )?;
        repository.connection.execute(
            "INSERT INTO upstreams (\
                config_version_id, id, name, kind, enabled, tags_json, egress_policy_id\
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                version_id.as_str(),
                "upstream-a",
                "station-a",
                "relay",
                1_i64,
                "[]",
                Option::<&str>::None,
            ],
        )?;
        repository.connection.execute(
            "INSERT INTO access_groups (config_version_id, id, name, status, limits_json) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                version_id.as_str(),
                "access-group-a",
                "default",
                "active",
                "{}",
            ],
        )?;

        let key_version = KeyVersion::try_new(1)?;
        let secret_store = SecretStore::new(MasterKeyRing::try_new(
            key_version,
            [(key_version, MasterKey::try_from_bytes([9_u8; 32])?)],
        )?);
        let credential = CredentialConfiguration {
            id: CredentialId::try_new("credential-a")?,
            upstream_id: UpstreamId::try_new("upstream-a")?,
            kind: "api_key".to_owned(),
            encrypted_secret: secret_store.seal(b"non-persisted", b"fixture-aad")?,
            status: CredentialStatus::Active,
            revision: 0,
        };
        let client_key = StoredClientKey::try_new(
            ClientKeyId::try_new("client-key-a")?,
            AccessGroupId::try_new("access-group-a")?,
            "rgw_0123456789abcdef",
            [0xA5_u8; 32],
            StoredClientKeyStatus::Active,
            None,
        )?;

        let mut transaction = repository.begin_transaction()?;
        assert!(matches!(
            transaction.insert_credential(&version_id, &credential),
            Err(StoreError::ControlPlaneMutationRequiresDraft)
        ));
        assert!(matches!(
            transaction.insert_client_key(&version_id, &client_key),
            Err(StoreError::ControlPlaneMutationRequiresDraft)
        ));
        drop(transaction);

        let loaded = repository
            .load_configuration(&version_id)?
            .ok_or("active configuration was not found")?;
        assert!(loaded.credentials.is_empty());
        assert!(loaded.client_keys.is_empty());
        Ok(())
    }

    #[test]
    fn active_oauth_rotation_is_cas_guarded_and_keeps_graph_revision() -> TestResult {
        let version_id = ConfigVersionId::try_new("active-oauth")?;
        let mut repository = SqliteControlPlaneRepository::open_in_memory()?;
        repository.connection.execute(
            "INSERT INTO config_versions (id, parent_id, status, revision, created_at_ms, description) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                version_id.as_str(),
                Option::<&str>::None,
                "active",
                7_i64,
                1_i64,
                "active OAuth fixture",
            ],
        )?;
        repository.connection.execute(
            "INSERT INTO upstreams (config_version_id, id, name, kind, enabled, tags_json, egress_policy_id) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                version_id.as_str(),
                "upstream-a",
                "station-a",
                "relay",
                1_i64,
                "[]",
                Option::<&str>::None,
            ],
        )?;
        let key_version = KeyVersion::try_new(1)?;
        let secret_store = SecretStore::new(MasterKeyRing::try_new(
            key_version,
            [(key_version, MasterKey::try_from_bytes([8_u8; 32])?)],
        )?);
        let original = secret_store.seal(b"old-oauth", b"old-aad")?;
        repository.connection.execute(
            "INSERT INTO upstream_credentials (config_version_id, id, upstream_id, kind, ciphertext, key_version, status, revision) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                version_id.as_str(),
                "credential-a",
                "upstream-a",
                "oauth_json",
                original.ciphertext(),
                original.key_version().as_sqlite_i64(),
                "active",
                3_i64,
            ],
        )?;
        let replacement = CredentialConfiguration {
            id: CredentialId::try_new("credential-a")?,
            upstream_id: UpstreamId::try_new("upstream-a")?,
            kind: "oauth_json".to_owned(),
            encrypted_secret: secret_store.seal(b"new-oauth", b"new-aad")?,
            status: CredentialStatus::Active,
            revision: 4,
        };
        let audit = super::ManagementResourceAuditEventDraft::try_new(
            "credential_oauth_rotated",
            "test-operator",
            10,
            "credential",
            "credential-a",
        )?;
        let mut transaction = repository.begin_transaction()?;
        transaction.rotate_active_credential(&version_id, &replacement, 3)?;
        transaction.record_management_resource_audit_event(&audit, &version_id)?;
        transaction.commit()?;

        let loaded = repository
            .load_configuration(&version_id)?
            .ok_or("active OAuth configuration was not found")?;
        assert_eq!(loaded.version.status, ConfigVersionStatus::Active);
        assert_eq!(loaded.version.revision, 7);
        assert_eq!(loaded.credentials[0].revision, 4);
        assert!(matches!(
            repository
                .begin_transaction()?
                .rotate_active_credential(&version_id, &replacement, 3),
            Err(StoreError::ConfigVersionRevisionConflict)
        ));
        Ok(())
    }

    #[test]
    fn audit_events_are_durable_and_reconstruct_the_rollback_predecessor() -> TestResult {
        let version_one = ConfigVersionId::try_new("version-one")?;
        let version_two = ConfigVersionId::try_new("version-two")?;
        let mut repository = SqliteControlPlaneRepository::open_in_memory()?;

        let created_one = ManagementAuditEventDraft::try_new(
            ManagementAuditAction::Created,
            "test-operator",
            10,
        )?;
        let first_event = repository.write_configuration_with_audit(
            &draft_configuration(version_one.clone(), None),
            &created_one,
        )?;
        assert_eq!(first_event.action(), ManagementAuditAction::Created);
        assert_eq!(first_event.config_version_id(), &version_one);
        assert!(first_event.replaced_config_version_id().is_none());

        let created_two = ManagementAuditEventDraft::try_new(
            ManagementAuditAction::Created,
            "test-operator",
            20,
        )?;
        repository.write_configuration_with_audit(
            &draft_configuration(version_two.clone(), Some(version_one.clone())),
            &created_two,
        )?;

        let published_one = ManagementAuditEventDraft::try_new(
            ManagementAuditAction::Published,
            "test-operator",
            30,
        )?;
        let (_, first_publication_event) =
            repository.activate_version_with_audit(&version_one, &published_one)?;
        assert!(
            first_publication_event
                .replaced_config_version_id()
                .is_none()
        );

        let published_two = ManagementAuditEventDraft::try_new(
            ManagementAuditAction::Published,
            "test-operator",
            40,
        )?;
        let (_, second_publication_event) =
            repository.activate_version_with_audit(&version_two, &published_two)?;
        assert_eq!(
            second_publication_event.replaced_config_version_id(),
            Some(&version_one)
        );

        let active = repository
            .load_active_configuration()?
            .ok_or("expected active configuration")?;
        assert_eq!(&active.version.id, &version_two);
        let predecessor = repository
            .load_rollback_predecessor(&active.version.id)?
            .ok_or("expected rollback predecessor")?;
        assert_eq!(predecessor.version.id, version_one);
        assert_eq!(predecessor.version.status, ConfigVersionStatus::Archived);

        let events = repository.list_management_audit_events()?;
        assert_eq!(events.len(), 4);
        assert!(events.windows(2).all(|pair| pair[0].id() < pair[1].id()));

        let update = repository.connection.execute(
            "UPDATE management_audit_events SET actor = ?1 WHERE id = ?2",
            params!["different-actor", first_event.id()],
        );
        assert!(update.is_err());
        let delete = repository.connection.execute(
            "DELETE FROM management_audit_events WHERE id = ?1",
            [first_event.id()],
        );
        assert!(delete.is_err());
        assert_eq!(repository.list_management_audit_events()?.len(), 4);
        Ok(())
    }

    fn draft_configuration(
        id: ConfigVersionId,
        parent_id: Option<ConfigVersionId>,
    ) -> ControlPlaneConfiguration {
        ControlPlaneConfiguration::new(ConfigVersion {
            id,
            parent_id,
            status: ConfigVersionStatus::Draft,
            revision: 0,
            created_at_ms: 1,
            description: "P2-07 activation fixture".to_owned(),
        })
    }

    fn billing_catalog(catalog_version_id: &str) -> BillingPriceCatalog {
        BillingPriceCatalog {
            catalog_version_id: catalog_version_id.to_owned(),
            effective_at_ms: 1,
            source: BillingCatalogSource::Test,
            created_at_ms: 1,
            entries: vec![BillingPriceEntry {
                provider_id: "provider-a".to_owned(),
                channel_id: "channel-a".to_owned(),
                model: "model-a".to_owned(),
                input_microunits_per_million: 1,
                output_microunits_per_million: 2,
                reasoning_microunits_per_million: 3,
                cache_read_microunits_per_million: 4,
                cache_creation_microunits_per_million: 5,
                cached_microunits_per_million: 6,
            }],
        }
    }

    fn insert_billing_catalog(
        repository: &mut SqliteControlPlaneRepository,
        catalog: &BillingPriceCatalog,
    ) -> Result<(), StoreError> {
        let mut transaction = repository.begin_transaction()?;
        transaction.insert_billing_catalog(catalog)?;
        transaction.commit()
    }
}
