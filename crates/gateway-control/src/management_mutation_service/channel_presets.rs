//! Backend-owned connection recipes. These are reference configurations, not Provider qualification.
//! Addresses were checked against sub2api 8e92c892 and CPA 62c58a74 (2026-11-05).
//! Only protocol facts are reused; no upstream implementation is copied.

use super::{
    AccessGroupConfiguration, AccessGroupId, AccessGroupRouteConfiguration, AdministrativeStatus,
    ConfigRevision, ConfigVersionId, ConfigVersionStatus, ControlPlaneConfiguration, CredentialId,
    CredentialScope, CredentialStatus, CredentialUpsert, EgressPolicyConfiguration, EgressPolicyId,
    EndpointConfiguration, EndpointCredentialBindingConfiguration, EndpointId, EndpointTransport,
    ManagementActor, ManagementMutationService, ManagementResourceError, ModelRouteConfiguration,
    PublicModelConfiguration, PublicModelId, Revisioned, RouteCandidateConfiguration,
    RouteCandidateId, RouteId, RoutePolicy, StoreError, StoredEgressRedirectMode, TransformMode,
    UpstreamConfiguration, UpstreamId,
};
use gateway_store::control_plane::ControlPlaneTransaction;
use serde::Serialize;

/// One existing adapter and its exact URL composition.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct PresetEndpoint {
    /// Stable choice within a preset.
    pub id: &'static str,
    /// Existing adapter identifier.
    pub adapter_id: &'static str,
    /// Existing protocol format.
    pub api_format: &'static str,
    /// HTTPS prefix; inference paths append to this prefix.
    pub base_url: &'static str,
    /// Exact inference suffix.
    pub inference_path: &'static str,
    /// Catalog suffix only where the reference explicitly defines it.
    pub models_path: Option<&'static str>,
}

/// A named supplier and plan, independent from runtime protocol adapters.
#[derive(Debug, Serialize)]
pub struct ChannelPreset {
    /// Stable supplier/plan identity.
    pub id: &'static str,
    /// Operator-facing name.
    pub name: &'static str,
    /// Short scope note.
    pub note: &'static str,
    /// Supported configuration choices; no implicit model-based protocol guessing.
    pub endpoints: &'static [PresetEndpoint],
    /// Why the preset cannot yet create a connection.
    pub unavailable_reason: Option<&'static str>,
}

const fn chat(
    base: &'static str,
    path: &'static str,
    models: Option<&'static str>,
) -> PresetEndpoint {
    PresetEndpoint {
        id: "chat",
        adapter_id: "openai-compatible.chat-completions",
        api_format: "openai/chat-completions",
        base_url: base,
        inference_path: path,
        models_path: models,
    }
}

const fn responses(
    base: &'static str,
    path: &'static str,
    models: Option<&'static str>,
) -> PresetEndpoint {
    PresetEndpoint {
        id: "responses",
        adapter_id: "openai-compatible.responses",
        api_format: "openai/responses",
        base_url: base,
        inference_path: path,
        models_path: models,
    }
}

const fn messages(base: &'static str) -> PresetEndpoint {
    PresetEndpoint {
        id: "messages",
        adapter_id: "anthropic-compatible.messages",
        api_format: "anthropic/messages",
        base_url: base,
        inference_path: "/v1/messages",
        models_path: None,
    }
}

/// Single source of truth for the management API and console.
pub const CHANNEL_PRESETS: &[ChannelPreset] = &[
    ChannelPreset {
        id: "gemini-api",
        name: "Google Gemini · API Key",
        note: "AI Studio API Key，使用原生 generateContent；与 Google OAuth 分开。模型权限以目标账号为准。",
        endpoints: &[PresetEndpoint {
            id: "gemini",
            adapter_id: "gemini.generate-content",
            api_format: "google/generate-content",
            base_url: "https://generativelanguage.googleapis.com",
            inference_path: "/v1beta/models",
            models_path: Some("/v1beta/models"),
        }],
        unavailable_reason: None,
    },
    ChannelPreset {
        id: "deepseek",
        name: "DeepSeek API",
        note: "DeepSeek 直接 API；与 CommandCode 账号分别配置。模型及套餐能力需要用目标账号验证。",
        endpoints: &[
            chat("https://api.deepseek.com", "/v1/chat/completions", None),
            responses("https://api.deepseek.com", "/responses", None),
            messages("https://api.deepseek.com/anthropic"),
        ],
        unavailable_reason: None,
    },
    ChannelPreset {
        id: "zhipu-api",
        name: "智谱 GLM · 按量",
        note: "按量 API；请选择目标模型支持的协议。",
        endpoints: &[
            chat(
                "https://open.bigmodel.cn/api/paas/v4",
                "/chat/completions",
                None,
            ),
            messages("https://open.bigmodel.cn/api/anthropic"),
        ],
        unavailable_reason: None,
    },
    ChannelPreset {
        id: "zhipu-coding",
        name: "智谱 GLM · Coding",
        note: "Coding 套餐使用独立 Chat 地址；Messages 地址与按量相同。",
        endpoints: &[
            chat(
                "https://open.bigmodel.cn/api/coding/paas/v4",
                "/chat/completions",
                None,
            ),
            messages("https://open.bigmodel.cn/api/anthropic"),
        ],
        unavailable_reason: None,
    },
    ChannelPreset {
        id: "minimax-api",
        name: "MiniMax · 按量",
        note: "中国区 API；需使用对应地区和套餐的 Key。",
        endpoints: &[
            chat("https://api.minimaxi.com/v1", "/chat/completions", None),
            responses("https://api.minimaxi.com/v1", "/responses", None),
            messages("https://api.minimaxi.com/anthropic"),
        ],
        unavailable_reason: None,
    },
    ChannelPreset {
        id: "minimax-coding",
        name: "MiniMax · Coding",
        note: "Coding 套餐；地址与按量相同，凭据和额度分别管理。",
        endpoints: &[
            chat("https://api.minimaxi.com/v1", "/chat/completions", None),
            responses("https://api.minimaxi.com/v1", "/responses", None),
            messages("https://api.minimaxi.com/anthropic"),
        ],
        unavailable_reason: None,
    },
    ChannelPreset {
        id: "kimi-api",
        name: "Kimi · API Key",
        note: "Moonshot 按量 API Key；不使用 Kimi OAuth。",
        endpoints: &[
            chat("https://api.moonshot.cn/v1", "/chat/completions", None),
            responses("https://api.moonshot.cn/v1", "/responses", None),
            messages("https://api.moonshot.cn/anthropic"),
        ],
        unavailable_reason: None,
    },
    ChannelPreset {
        id: "kimi-coding-key",
        name: "Kimi Coding · API Key",
        note: "Coding API Key；与已有 Kimi 设备授权账号分开。",
        endpoints: &[
            chat("https://api.kimi.com/coding/v1", "/chat/completions", None),
            responses("https://api.kimi.com/coding/v1", "/responses", None),
            messages("https://api.kimi.com/coding"),
        ],
        unavailable_reason: None,
    },
    ChannelPreset {
        id: "opencode-go",
        name: "OpenCode Go",
        note: "需要会话头和按模型选择协议。",
        endpoints: &[],
        unavailable_reason: Some("等待 OpenCode 会话与模型分流适配"),
    },
    ChannelPreset {
        id: "opencode-zen",
        name: "OpenCode Zen",
        note: "需要会话头和按模型选择协议。",
        endpoints: &[],
        unavailable_reason: Some("等待 OpenCode 会话与模型分流适配"),
    },
    ChannelPreset {
        id: "cline",
        name: "Cline",
        note: "OpenAI Chat 兼容入口；不推断其 Messages 或 Responses 能力。",
        endpoints: &[chat(
            "https://api.cline.bot/api/v1",
            "/chat/completions",
            Some("/models"),
        )],
        unavailable_reason: None,
    },
    ChannelPreset {
        id: "typesafe",
        name: "TypeSafe / Jev",
        note: "使用 System One 协议，不是通用 Messages 接口。",
        endpoints: &[],
        unavailable_reason: Some("等待 System One 专用适配器"),
    },
    ChannelPreset {
        id: "commandcode",
        name: "CommandCode",
        note: "按账号实际可用模型和协议配置；新增模型仍需调用验证。",
        endpoints: &[
            chat(
                "https://api.commandcode.ai/provider/v1",
                "/chat/completions",
                Some("/models"),
            ),
            responses(
                "https://api.commandcode.ai/provider/v1",
                "/responses",
                Some("/models"),
            ),
            messages("https://api.commandcode.ai/provider"),
        ],
        unavailable_reason: None,
    },
    ChannelPreset {
        id: "openrouter",
        name: "OpenRouter",
        note: "Chat 兼容入口；能力、价格及用量以目标模型和账号为准。",
        endpoints: &[chat(
            "https://openrouter.ai/api/v1",
            "/chat/completions",
            None,
        )],
        unavailable_reason: None,
    },
];

/// Borrowed, secret-bearing input; never derives Debug or Serialize.
pub struct PresetConnectionInput<'a> {
    /// Recipe selected from the backend catalog.
    pub preset_id: &'a str,
    /// Protocol choice selected within the recipe.
    pub endpoint: &'a str,
    /// Bounded ASCII identity shared by the generated graph.
    pub id: &'a str,
    /// Operator-facing upstream name.
    pub name: &'a str,
    /// Write-only API Key.
    pub api_key: &'a [u8],
    /// Exact upstream model identity.
    pub upstream_model: &'a str,
    /// Public model identity shown to clients.
    pub public_model_name: &'a str,
    /// Existing active group, or None to create a dedicated group.
    pub access_group_id: Option<&'a str>,
}

/// Secret-free identifiers for the next validation/publish/Key-issuance steps.
#[derive(Debug, Serialize)]
#[allow(clippy::struct_field_names)] // Explicit IDs are the management wire contract.
pub struct PresetConnectionReceipt {
    /// Created upstream.
    pub upstream_id: String,
    /// Created endpoint.
    pub endpoint_id: String,
    /// Sealed credential.
    pub credential_id: String,
    /// Public model.
    pub public_model_id: String,
    /// Model route.
    pub route_id: String,
    /// Granted group; no Key is automatically issued.
    pub access_group_id: String,
}

fn valid_text(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 256
        && text.trim() == text
        && !text.chars().any(char::is_control)
}

fn selected_endpoint(
    input: &PresetConnectionInput<'_>,
) -> Result<&'static PresetEndpoint, ManagementResourceError> {
    let invalid = || ManagementResourceError::InvalidChannelPreset;
    let preset = CHANNEL_PRESETS
        .iter()
        .find(|p| p.id == input.preset_id)
        .ok_or_else(invalid)?;
    if preset.unavailable_reason.is_some()
        || input.id.is_empty()
        || input.id.len() > 64
        || !input
            .id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        || ![input.name, input.upstream_model, input.public_model_name]
            .into_iter()
            .all(valid_text)
        || input.api_key.is_empty()
        || input.api_key.len() > 65_536
        || !input.api_key.iter().all(u8::is_ascii_graphic)
        || input.api_key.first() == Some(&b'{')
    {
        return Err(invalid());
    }
    preset
        .endpoints
        .iter()
        .find(|e| e.id == input.endpoint)
        .ok_or_else(invalid)
}

/// Connects an already authorized Google account to a model and access group without copying its secret.
pub struct AuthorizedModelConnectionInput<'a> {
    /// Unique connection identity.
    pub id: &'a str,
    /// Name for a newly created access group.
    pub name: &'a str,
    /// Existing native endpoint.
    pub endpoint_id: &'a str,
    /// Existing encrypted OAuth credential.
    pub credential_id: &'a str,
    /// Provider model identifier.
    pub upstream_model: &'a str,
    /// Client-visible model identifier.
    pub public_model_name: &'a str,
    /// Existing active access group, or a new dedicated group.
    pub access_group_id: Option<&'a str>,
}
struct RoutingFields<'a> {
    id: &'a str,
    name: &'a str,
    upstream_model: &'a str,
    public_model_name: &'a str,
    access_group_id: Option<&'a str>,
    bridge: bool,
}
impl<'a> From<&PresetConnectionInput<'a>> for RoutingFields<'a> {
    fn from(value: &PresetConnectionInput<'a>) -> Self {
        Self {
            id: value.id,
            name: value.name,
            upstream_model: value.upstream_model,
            public_model_name: value.public_model_name,
            access_group_id: value.access_group_id,
            bridge: value.preset_id == "gemini-api",
        }
    }
}

struct ConnectionIds {
    upstream: UpstreamId,
    policy: EgressPolicyId,
    endpoint: EndpointId,
    credential: CredentialId,
    model: PublicModelId,
    route: RouteId,
    candidate: RouteCandidateId,
    group: AccessGroupId,
}

impl ConnectionIds {
    fn new(input: &RoutingFields<'_>) -> Result<Self, ManagementResourceError> {
        let invalid = |_| ManagementResourceError::InvalidChannelPreset;
        let resource = |prefix: &str| format!("{prefix}-{}", input.id);
        Ok(Self {
            upstream: UpstreamId::try_new(resource("up")).map_err(invalid)?,
            policy: EgressPolicyId::try_new(resource("eg")).map_err(invalid)?,
            endpoint: EndpointId::try_new(resource("ep")).map_err(invalid)?,
            credential: CredentialId::try_new(resource("cr")).map_err(invalid)?,
            model: PublicModelId::try_new(resource("model")).map_err(invalid)?,
            route: RouteId::try_new(resource("route")).map_err(invalid)?,
            candidate: RouteCandidateId::try_new(resource("candidate")).map_err(invalid)?,
            group: AccessGroupId::try_new(
                input
                    .access_group_id
                    .map_or_else(|| resource("group"), str::to_owned),
            )
            .map_err(invalid)?,
        })
    }

    fn admit(
        &self,
        graph: &ControlPlaneConfiguration,
        input: &PresetConnectionInput<'_>,
    ) -> Result<(), ManagementResourceError> {
        if input.access_group_id.is_some()
            && !graph
                .access_groups
                .iter()
                .any(|g| g.id == self.group && g.status == AdministrativeStatus::Active)
        {
            return Err(ManagementResourceError::InvalidChannelPreset);
        }
        if graph
            .upstreams
            .iter()
            .any(|u| u.id == self.upstream || u.name == input.name)
            || graph
                .egress_policies
                .iter()
                .any(|p| p.id == self.policy || p.name == self.policy.as_str())
            || graph.endpoints.iter().any(|e| e.id == self.endpoint)
            || graph.credentials.iter().any(|c| c.id == self.credential)
            || graph
                .public_models
                .iter()
                .any(|m| m.id == self.model || m.model_name == input.public_model_name)
            || graph
                .model_aliases
                .iter()
                .any(|a| a.alias == input.public_model_name)
            || graph.model_routes.iter().any(|r| r.id == self.route)
            || graph
                .route_candidates
                .iter()
                .any(|c| c.id == self.candidate)
            || (input.access_group_id.is_none()
                && graph
                    .access_groups
                    .iter()
                    .any(|g| g.id == self.group || g.name == input.name))
        {
            return Err(ManagementResourceError::ChannelPresetConflict);
        }
        Ok(())
    }

    fn targets(
        &self,
        input: &PresetConnectionInput<'_>,
        choice: &PresetEndpoint,
    ) -> Result<
        (
            EgressPolicyConfiguration,
            UpstreamConfiguration,
            EndpointConfiguration,
        ),
        ManagementResourceError,
    > {
        let host = choice
            .base_url
            .strip_prefix("https://")
            .and_then(|s| s.split('/').next())
            .ok_or(ManagementResourceError::InvalidChannelPreset)?;
        let policy = EgressPolicyConfiguration {
            id: self.policy.clone(),
            name: self.policy.as_str().into(),
            allowed_schemes_json: "[\"https\"]".into(),
            allowed_hosts_json: serde_json::json!([host]).to_string(),
            allowed_ports_json: "[443]".into(),
            allowed_cidrs_json: "[]".into(),
            redirect_mode: StoredEgressRedirectMode::Deny,
            max_redirects: 0,
        };
        let upstream = UpstreamConfiguration {
            id: self.upstream.clone(),
            name: input.name.into(),
            kind: if choice.id == "gemini" {
                "gemini-api"
            } else if choice.id == "messages" {
                "anthropic-compatible"
            } else {
                "openai-compatible"
            }
            .into(),
            enabled: true,
            tags_json: serde_json::json!(["preset", input.preset_id]).to_string(),
            egress_policy_id: Some(self.policy.clone()),
        };
        let endpoint = EndpointConfiguration {
            id: self.endpoint.clone(),
            upstream_id: self.upstream.clone(),
            adapter_id: choice.adapter_id.into(),
            api_format: choice.api_format.into(),
            base_url: choice.base_url.into(),
            inference_path: choice.inference_path.into(),
            models_path: choice.models_path.map(str::to_owned),
            transport: EndpointTransport::Http,
            enabled: true,
            request_policy: gateway_core::request_policy::RequestPolicy::default(),
        };
        Ok((policy, upstream, endpoint))
    }

    fn insert_routing(
        &self,
        tx: &mut ControlPlaneTransaction<'_>,
        version: &ConfigVersionId,
        input: &RoutingFields<'_>,
        bind: bool,
    ) -> Result<(), StoreError> {
        if bind {
            tx.insert_endpoint_credential_binding(
                version,
                &EndpointCredentialBindingConfiguration {
                    endpoint_id: self.endpoint.clone(),
                    credential_id: self.credential.clone(),
                    upstream_id: self.upstream.clone(),
                    enabled: true,
                    priority: 0,
                    weight: 1,
                    concurrency: 1,
                },
            )?;
        }
        tx.insert_public_model(
            version,
            &PublicModelConfiguration {
                id: self.model.clone(),
                model_name: input.public_model_name.into(),
                display_name: input.public_model_name.into(),
                status: AdministrativeStatus::Active,
                capabilities_json: "{}".into(),
            },
        )?;
        tx.insert_model_route(
            version,
            &ModelRouteConfiguration {
                id: self.route.clone(),
                public_model_id: self.model.clone(),
                policy: RoutePolicy::SmoothWeightedRoundRobin,
                max_attempts: 1,
                bootstrap_timeout_ms: 10_000,
            },
        )?;
        tx.insert_route_candidate(
            version,
            &RouteCandidateConfiguration {
                id: self.candidate.clone(),
                route_id: self.route.clone(),
                endpoint_id: self.endpoint.clone(),
                upstream_model: input.upstream_model.into(),
                credential_scope: CredentialScope::EndpointBindings,
                transform_mode: if input.bridge {
                    TransformMode::CanonicalBridge
                } else {
                    TransformMode::Canonical
                },
                enabled: true,
                priority: 0,
                weight: 1,
                // The operator supplied this model explicitly; no discovery result is fabricated.
                capability_override_json: r#"{"allow_unlisted_model":true}"#.into(),
            },
        )?;
        if input.access_group_id.is_none() {
            tx.insert_access_group(
                version,
                &AccessGroupConfiguration {
                    id: self.group.clone(),
                    name: input.name.into(),
                    status: AdministrativeStatus::Active,
                    limits_json: "{}".into(),
                },
            )?;
        }
        tx.insert_access_group_route(
            version,
            &AccessGroupRouteConfiguration {
                access_group_id: self.group.clone(),
                route_id: self.route.clone(),
                enabled: true,
            },
        )
    }

    fn receipt(&self) -> PresetConnectionReceipt {
        PresetConnectionReceipt {
            upstream_id: self.upstream.as_str().into(),
            endpoint_id: self.endpoint.as_str().into(),
            credential_id: self.credential.as_str().into(),
            public_model_id: self.model.as_str().into(),
            route_id: self.route.as_str().into(),
            access_group_id: self.group.as_str().into(),
        }
    }
}

impl ManagementMutationService {
    /// Creates one complete connection graph in one revision and audit transaction.
    ///
    /// # Errors
    /// Rejects unknown/unsupported presets, invalid inputs, stale revisions, non-drafts,
    /// missing/disabled groups and conflicts. Any failure rolls back the entire graph.
    pub fn create_preset_connection(
        &mut self,
        actor: &ManagementActor,
        version: &ConfigVersionId,
        revision: ConfigRevision,
        input: &PresetConnectionInput<'_>,
    ) -> Result<Revisioned<PresetConnectionReceipt>, ManagementResourceError> {
        let choice = selected_endpoint(input)?;
        let graph = self.configuration(version)?;
        if graph.version.revision != revision.as_i64() {
            return Err(StoreError::ConfigVersionRevisionConflict.into());
        }
        if graph.version.status != ConfigVersionStatus::Draft {
            return Err(StoreError::ControlPlaneMutationRequiresDraft.into());
        }
        let routing = RoutingFields::from(input);
        let ids = ConnectionIds::new(&routing)?;
        ids.admit(&graph, input)?;
        let (policy, upstream, endpoint) = ids.targets(input, choice)?;
        let credential = self.seal_credential(
            version,
            ids.upstream.clone(),
            CredentialUpsert {
                id: ids.credential.clone(),
                kind: "bearer".into(),
                plaintext_secret: input.api_key,
                status: CredentialStatus::Active,
            },
            0,
        )?;
        let audit = self.audit(
            "channel_preset_connected",
            actor,
            version,
            "upstream",
            ids.upstream.as_str(),
        )?;
        let ((), next) =
            self.repository
                .mutate_draft_configuration(version, revision.as_i64(), |tx| {
                    tx.insert_egress_policy(version, &policy)?;
                    tx.insert_upstream(version, &upstream)?;
                    tx.insert_endpoint(version, &endpoint)?;
                    tx.insert_credential(version, &credential)?;
                    ids.insert_routing(tx, version, &routing, true)?;
                    tx.record_management_resource_audit_event(&audit, version)
                })?;
        Ok(Revisioned::new(
            ids.receipt(),
            ConfigRevision::try_new(next)?,
        ))
    }
}

impl ManagementMutationService {
    /// Atomically adds binding, model, route and grant after Google authorization.
    /// # Errors
    /// Rejects stale/non-draft state, wrong owners, disabled credentials/bindings/groups and duplicate model identities.
    pub fn connect_authorized_antigravity(
        &mut self,
        actor: &ManagementActor,
        version: &ConfigVersionId,
        revision: ConfigRevision,
        input: &AuthorizedModelConnectionInput<'_>,
    ) -> Result<Revisioned<PresetConnectionReceipt>, ManagementResourceError> {
        let invalid = || ManagementResourceError::InvalidChannelPreset;
        input.validate()?;
        let graph = self.configuration(version)?;
        if graph.version.revision != revision.as_i64() {
            return Err(StoreError::ConfigVersionRevisionConflict.into());
        }
        if graph.version.status != ConfigVersionStatus::Draft {
            return Err(StoreError::ControlPlaneMutationRequiresDraft.into());
        }
        let endpoint = graph
            .endpoints
            .iter()
            .find(|e| {
                e.id.as_str() == input.endpoint_id
                    && e.enabled
                    && e.adapter_id == "antigravity.generate-content"
                    && e.api_format == "google/generate-content"
            })
            .ok_or_else(invalid)?;
        if !graph
            .upstreams
            .iter()
            .any(|u| u.id == endpoint.upstream_id && u.enabled && u.kind == "antigravity")
        {
            return Err(invalid());
        }
        let credential = graph
            .credentials
            .iter()
            .find(|c| {
                c.id.as_str() == input.credential_id
                    && c.upstream_id == endpoint.upstream_id
                    && c.kind == "bearer"
                    && c.status == CredentialStatus::Active
            })
            .ok_or_else(invalid)?;
        let routing = RoutingFields {
            id: input.id,
            name: input.name,
            upstream_model: input.upstream_model,
            public_model_name: input.public_model_name,
            access_group_id: input.access_group_id,
            bridge: true,
        };
        let mut ids = ConnectionIds::new(&routing)?;
        ids.upstream.clone_from(&endpoint.upstream_id);
        ids.endpoint.clone_from(&endpoint.id);
        ids.credential.clone_from(&credential.id);
        if input.access_group_id.is_some()
            && !graph
                .access_groups
                .iter()
                .any(|g| g.id == ids.group && g.status == AdministrativeStatus::Active)
        {
            return Err(invalid());
        }
        if graph
            .public_models
            .iter()
            .any(|m| m.id == ids.model || m.model_name == input.public_model_name)
            || graph
                .model_aliases
                .iter()
                .any(|a| a.alias == input.public_model_name)
            || graph.model_routes.iter().any(|r| r.id == ids.route)
            || graph.route_candidates.iter().any(|c| c.id == ids.candidate)
            || (input.access_group_id.is_none()
                && graph
                    .access_groups
                    .iter()
                    .any(|g| g.id == ids.group || g.name == input.name))
        {
            return Err(ManagementResourceError::ChannelPresetConflict);
        }
        let binding = graph
            .endpoint_credential_bindings
            .iter()
            .find(|b| b.endpoint_id == ids.endpoint && b.credential_id == ids.credential);
        if binding.is_some_and(|b| !b.enabled || b.upstream_id != ids.upstream) {
            return Err(invalid());
        }
        let bind = binding.is_none();
        let audit = self.audit(
            "authorized_model_connected",
            actor,
            version,
            "credential",
            ids.credential.as_str(),
        )?;
        let ((), next) =
            self.repository
                .mutate_draft_configuration(version, revision.as_i64(), |tx| {
                    ids.insert_routing(tx, version, &routing, bind)?;
                    tx.record_management_resource_audit_event(&audit, version)
                })?;
        Ok(Revisioned::new(
            ids.receipt(),
            ConfigRevision::try_new(next)?,
        ))
    }
}

impl AuthorizedModelConnectionInput<'_> {
    fn validate(&self) -> Result<(), ManagementResourceError> {
        if self.id.is_empty()
            || self.id.len() > 64
            || !self
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            || ![self.name, self.upstream_model, self.public_model_name]
                .into_iter()
                .all(valid_text)
            || !self
                .upstream_model
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        {
            return Err(ManagementResourceError::InvalidChannelPreset);
        }
        Ok(())
    }
}
