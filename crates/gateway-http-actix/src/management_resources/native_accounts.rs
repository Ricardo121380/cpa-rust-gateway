//! Native Grok account enrollment uses the same encrypted store as the serving runtime.
mod deletion_impact;
mod maintenance;
pub mod usage;
use super::{ManagementResourceHttpState, invalid_input, parse_json, principal, read_operations};
use actix_web::{HttpRequest, HttpResponse, http::StatusCode, web};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
pub(super) use deletion_impact::read as deletion_impact;
pub(super) use maintenance::{apply_runtime, audit, remove, replace_credential, set_enabled};
use provider_grok::{GrokAccountPoolError, GrokAccountPoolStore};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use zeroize::Zeroizing;

/// Per-process native store and cursor ownership; construction does not contact any provider.
pub struct NativeAccountManagement {
    pub(super) store: Arc<GrokAccountPoolStore>,
    pub(super) device: super::grok_device::DeviceSessions,
    usage_transport: Option<Arc<dyn usage::NativeUsageTransport>>,
    identity_transport: Option<Arc<dyn provider_grok::GrokSessionIdentityTransport>>,
    epoch: String,
    runtime: Option<Arc<dyn NativeAccountRuntime>>,
}
/// Deployment-owned reconciliation; called on the bounded blocking pool after durable changes.
pub trait NativeAccountRuntime: Send + Sync {
    /// Current new-request admission state; None when this facade cannot observe it.
    fn accepting_requests(&self) -> Option<bool> {
        None
    }
    /// Rebuilds the current configuration with current native accounts, without Provider requests.
    /// `recovered` identifies the account and committed revision of the authorization being recovered.
    fn apply(&self, recovered: Option<(&str, u64)>) -> bool;
}
impl NativeAccountManagement {
    pub(super) fn accepting_requests(&self) -> Option<bool> {
        self.runtime
            .as_ref()
            .and_then(|runtime| runtime.accepting_requests())
    }
    /// Connects native account maintenance to the running data plane.
    #[must_use]
    pub fn with_runtime(mut self, runtime: Arc<dyn NativeAccountRuntime>) -> Self {
        self.runtime = Some(runtime);
        self
    }
    pub(super) fn apply_runtime(&self, recovered: Option<(&str, u64)>) -> bool {
        self.runtime
            .as_ref()
            .is_some_and(|runtime| runtime.apply(recovered))
    }
    /// Reads the immutable target of this import, even if the account has since changed.
    pub(super) fn imported_credential(
        &self,
        batch: &str,
    ) -> Result<(String, u64), GrokAccountPoolError> {
        let receipt = self.store.managed_import_receipt(batch)?;
        let id = receipt["account_id"]
            .as_str()
            .ok_or(GrokAccountPoolError::InvalidPersistedState)?;
        let revision = receipt["credential_revision"]
            .as_u64()
            .ok_or(GrokAccountPoolError::InvalidPersistedState)?;
        Ok((id.to_owned(), revision))
    }
    /// Attaches the serving environment's fixed-target SSO identity transport.
    #[must_use]
    pub fn with_identity_transport(
        mut self,
        transport: Arc<dyn provider_grok::GrokSessionIdentityTransport>,
    ) -> Self {
        self.identity_transport = Some(transport);
        self
    }
    /// Attaches fixed-target quota reads without changing native runtime state.
    #[must_use]
    pub fn with_usage_transport(mut self, transport: Arc<dyn usage::NativeUsageTransport>) -> Self {
        self.usage_transport = Some(transport);
        self
    }
    /// Replaces the fixed OAuth transport for controlled local tests or explicit deployment wiring.
    #[must_use]
    pub fn with_device_oauth_transport(
        mut self,
        transport: Arc<dyn provider_grok::GrokBuildOAuthTransport + Send + Sync>,
    ) -> Self {
        self.device = super::grok_device::DeviceSessions::with_transport(transport);
        self
    }

    /// Attaches a store and generates a fresh cursor namespace.
    /// # Errors
    /// Rejects unavailable operating-system randomness.
    pub fn new(store: Arc<GrokAccountPoolStore>) -> Result<Self, std::io::Error> {
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(|_| std::io::Error::other("randomness unavailable"))?;
        Ok(Self {
            store,
            device: super::grok_device::DeviceSessions::new(),
            identity_transport: None,
            usage_transport: None,
            epoch: URL_SAFE_NO_PAD.encode(bytes),
            runtime: None,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Query {
    limit: Option<usize>,
    cursor: Option<String>,
    q: Option<String>,
}
#[derive(Serialize, Deserialize)]
struct Cursor {
    epoch: String,
    after: String,
    search: String,
    limit: usize,
    stamp: i64,
}
fn failure(status: StatusCode, code: &str) -> HttpResponse {
    let message = if code == "management_native_account_conflict" {
        "账号名称已存在或账号列表已改变，请刷新后核对。"
    } else {
        "Grok 账号服务暂不可用。"
    };
    HttpResponse::build(status)
        .insert_header(("Cache-Control", "no-store"))
        .json(serde_json::json!({"error":{"code":code,"message":message}}))
}
fn unavailable() -> HttpResponse {
    failure(
        StatusCode::SERVICE_UNAVAILABLE,
        "management_native_accounts_unavailable",
    )
}
fn conflict() -> HttpResponse {
    failure(StatusCode::CONFLICT, "management_native_account_conflict")
}

fn now_ms() -> Option<i64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|v| i64::try_from(v.as_millis()).ok())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IdentityInput {
    revision: u64,
}

#[derive(Clone, Copy)]
enum IdentityFailure {
    Conflict,
    Unavailable,
    Unauthorized,
    Forbidden,
}

async fn lookup_identity(
    state: &web::Data<ManagementResourceHttpState>,
    native: Arc<NativeAccountManagement>,
    id: &str,
    revision: Option<u64>,
) -> Result<gateway_store::account_identity::AccountIdentity, IdentityFailure> {
    let store = Arc::clone(&native.store);
    let id = id.to_owned();
    let snapshot = read_operations(state, move || Ok(store.identity_snapshot(&id)))
        .await
        .map_err(|_| IdentityFailure::Unavailable)?
        .map_err(|_| IdentityFailure::Unavailable)?;
    if revision.is_some_and(|r| r != snapshot.revision) {
        return Err(IdentityFailure::Conflict);
    }
    let now = now_ms().ok_or(IdentityFailure::Unavailable)?;
    let (snapshot, identity) = if snapshot.provider == provider_grok::GrokAccountProvider::Build {
        read_operations(state, move || {
            let identity = provider_grok::GrokBuildCredential::import_refreshable_runtime(
                snapshot.credential.as_bytes(),
                now,
            )
            .ok()
            .and_then(|mut credential| {
                native.device.read_identity(&mut credential).ok()?;
                (!credential.identity().is_empty()).then(|| credential.identity().clone())
            });
            Ok((snapshot, identity))
        })
        .await
        .map_err(|_| IdentityFailure::Unavailable)?
    } else {
        let transport = native
            .identity_transport
            .as_ref()
            .ok_or(IdentityFailure::Unavailable)?;
        let request = provider_grok::GrokSessionIdentityRequest::from_credential(
            snapshot.provider,
            snapshot.credential.as_bytes(),
            now,
        )
        .map_err(|_| IdentityFailure::Unauthorized)?;
        let identity = transport.fetch(request).await.map_err(|e| match e {
            provider_grok::GrokSessionIdentityError::Unauthorized => IdentityFailure::Unauthorized,
            provider_grok::GrokSessionIdentityError::Forbidden => IdentityFailure::Forbidden,
            _ => IdentityFailure::Unavailable,
        })?;
        (snapshot, Some(identity))
    };
    let identity = identity.ok_or(IdentityFailure::Unavailable)?;
    let result = identity.clone();
    let native = state
        .native_accounts
        .as_ref()
        .ok_or(IdentityFailure::Unavailable)?;
    let store = Arc::clone(&native.store);
    read_operations(state, move || {
        Ok(store.save_observed_identity(&snapshot, &identity, now))
    })
    .await
    .map_err(|_| IdentityFailure::Unavailable)?
    .map_err(|e| match e {
        GrokAccountPoolError::ExistingAccountConflict => IdentityFailure::Conflict,
        _ => IdentityFailure::Unavailable,
    })?;
    Ok(result)
}

pub(super) async fn refresh_identity(
    request: HttpRequest,
    body: web::Bytes,
    state: web::Data<ManagementResourceHttpState>,
) -> HttpResponse {
    if let Err(response) = principal(&request) {
        return response;
    }
    let Some(native) = state.native_accounts.clone() else {
        return unavailable();
    };
    let input: IdentityInput = match parse_json(&body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let Some(id) = request
        .match_info()
        .get("account_id")
        .filter(|v| !v.is_empty() && v.len() <= 128)
    else {
        return invalid_input();
    };
    match lookup_identity(&state,native,id,Some(input.revision)).await {
        Ok(identity)=>HttpResponse::Ok().insert_header(("Cache-Control","no-store")).json(serde_json::json!({"identity":identity,"identity_state":"observed"})),
        Err(IdentityFailure::Conflict)=>HttpResponse::Conflict().insert_header(("Cache-Control","no-store")).json(serde_json::json!({"error":{"code":"management_native_account_conflict","message":"账号或身份资料已改变，请刷新后重试。"}})),
        Err(IdentityFailure::Forbidden)=>HttpResponse::BadGateway().insert_header(("Cache-Control","no-store")).json(serde_json::json!({"error":{"code":"management_identity_rejected","message":"渠道拒绝了身份读取（403），请检查会话有效性与出口后重试。"}})),
        Err(IdentityFailure::Unauthorized)=>HttpResponse::BadGateway().insert_header(("Cache-Control","no-store")).json(serde_json::json!({"error":{"code":"management_identity_unauthenticated","message":"渠道会话已失效，完成授权后再读取身份。"}})),
        Err(IdentityFailure::Unavailable)=>HttpResponse::BadGateway().insert_header(("Cache-Control","no-store")).json(serde_json::json!({"error":{"code":"management_identity_unavailable","message":"暂时无法从渠道读取身份，请稍后重试。"}})),
    }
}

pub(super) async fn list(
    request: HttpRequest,
    query: web::Query<Query>,
    state: web::Data<ManagementResourceHttpState>,
) -> HttpResponse {
    if let Err(response) = principal(&request) {
        return response;
    }
    let Some(native) = state.native_accounts.clone() else {
        return unavailable();
    };
    let limit = query.limit.unwrap_or(100);
    let search = query.q.clone().unwrap_or_default();
    if !(1..=100).contains(&limit) || search.len() > 256 {
        return invalid_input();
    }
    let cursor = match query.cursor.as_deref() {
        None => None,
        Some(value) if value.len() <= 2048 => match URL_SAFE_NO_PAD
            .decode(value)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Cursor>(&bytes).ok())
        {
            Some(value)
                if value.epoch == native.epoch
                    && value.search == search
                    && value.limit == limit =>
            {
                Some(value)
            }
            _ => return conflict(),
        },
        Some(_) => return invalid_input(),
    };
    let result=read_operations(&state,move || {
        let page=native.store.managed_account_page(limit,cursor.as_ref().map_or("",|c|c.after.as_str()),&search,cursor.as_ref().map(|c|c.stamp));
        Ok(page.and_then(|page| {
            let next=if page.has_more {page.items.last().and_then(|last|serde_json::to_vec(&Cursor {epoch:native.epoch.clone(),after:last.id.clone(),search,limit,stamp:page.stamp}).ok()).map(|bytes|URL_SAFE_NO_PAD.encode(bytes))} else {None};
            let items=page.items.into_iter().map(|row| { let identity=native.store.observed_identity(&row.id,now_ms().unwrap_or(0)).unwrap_or_default(); serde_json::json!({"id":row.id,"provider":match row.provider {provider_grok::GrokAccountProvider::Build=>"grok_build",provider_grok::GrokAccountProvider::Console=>"grok_console",provider_grok::GrokAccountProvider::Web=>"grok_web"},"auth_status":match row.auth_status {provider_grok::GrokAccountAuthStatus::Active=>"active",provider_grok::GrokAccountAuthStatus::ReauthRequired=>"reauth_required",provider_grok::GrokAccountAuthStatus::Disabled=>"disabled"},"enabled":row.enabled,"revision":row.revision,"import_batch_id":row.import_batch_id,"identity":identity,"adapter_models":match row.provider {provider_grok::GrokAccountProvider::Build=>None,provider_grok::GrokAccountProvider::Console=>Some(provider_grok::grok_console_supported_models()),provider_grok::GrokAccountProvider::Web=>Some(provider_grok::grok_web_supported_models())}})}).collect::<Vec<_>>();
            native.store.managed_account_page(1,"","",Some(page.stamp))?;
            Ok(serde_json::json!({"items":items,"next_cursor":next}))
        }))
    }).await;
    match result {
        Ok(Ok(page)) => HttpResponse::Ok()
            .insert_header(("Cache-Control", "no-store"))
            .json(page),
        Ok(Err(GrokAccountPoolError::ExistingAccountConflict)) => conflict(),
        _ => unavailable(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    id: String,
    channel: String,
    #[serde(deserialize_with = "secret_input")]
    secret: Zeroizing<String>,
}
fn secret_input<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Zeroizing<String>, D::Error> {
    String::deserialize(d).map(Zeroizing::new)
}
pub(super) async fn import(
    request: HttpRequest,
    body: web::Bytes,
    state: web::Data<ManagementResourceHttpState>,
) -> HttpResponse {
    if let Err(response) = principal(&request) {
        return response;
    }
    let Some(native) = state.native_accounts.clone() else {
        return unavailable();
    };
    let input: Input = match parse_json(&body) {
        Ok(value) => value,
        Err(response) => return response,
    };
    if input.id.trim().is_empty()
        || input.id.len() > 128
        || input.secret.is_empty()
        || input.secret.len() > 65536
    {
        return invalid_input();
    }
    let provider = match input.channel.as_str() {
        "grok.build" => return import_build(state, native, input).await,
        "grok.console" => provider_grok::GrokAccountProvider::Console,
        "grok.web" => provider_grok::GrokAccountProvider::Web,
        _ => return invalid_input(),
    };
    let Some(now) = now_ms() else {
        return unavailable();
    };
    let Ok(credential) =
        provider_grok::GrokAccountCredential::try_from_sso(provider, input.secret.as_bytes(), now)
    else {
        return invalid_input();
    };
    let identity = maintenance::identity_for(&native, provider, &credential, now).await;
    let result = read_operations(&state, move || {
        Ok((|| {
            let account = provider_grok::GrokAccountImport {
                provider,
                identity: credential.enrollment_identity(provider, now, identity.as_ref())?,
                credential,
                auth_status: provider_grok::GrokAccountAuthStatus::Active,
                enabled: true,
                priority: 0,
                weight: 1,
                max_concurrency: 1,
                refresh_due_at_ms: None,
                quota_sync_due_at_ms: None,
                cooldown_until_ms: None,
            };
            let outcome = native.store.import_managed_account_with_identity(
                &input.id,
                &account,
                identity.as_ref(),
                now,
            )?;
            let (imported, revision) = native.imported_credential(&input.id)?;
            let observed = !native.store.observed_identity(&imported, now)?.is_empty();
            Ok::<_, GrokAccountPoolError>((
                outcome,
                native.apply_runtime(
                    (outcome.updated > 0
                        && identity.as_ref().is_some_and(|value| !value.is_empty()))
                    .then_some((imported.as_str(), revision)),
                ),
                observed,
            ))
        })())
    })
    .await;
    match result {
        Ok(Ok((value, applied, observed))) => HttpResponse::Created().insert_header(("Cache-Control","no-store"))
            .json(serde_json::json!({"created":value.created,"unchanged":value.unchanged,"updated":value.updated,"identity_state":if observed {"observed"} else {"unavailable"},"runtime_applied":applied})),
        Ok(Err(GrokAccountPoolError::ExistingAccountConflict | GrokAccountPoolError::BatchAlreadyExists)) => conflict(),
        Ok(Err(GrokAccountPoolError::InvalidCredential | GrokAccountPoolError::InvalidRequest)) => invalid_input(),
        _ => unavailable(),
    }
}

// Build imports use the same identity capture and encrypted compact format as device grants.
async fn import_build(
    state: web::Data<ManagementResourceHttpState>,
    native: Arc<NativeAccountManagement>,
    input: Input,
) -> HttpResponse {
    let runtime_native = Arc::clone(&native);
    let result = read_operations(&state, move || {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .and_then(|v| i64::try_from(v.as_millis()).ok())
            .ok_or(super::ManagementOperationsError::SourceUnavailable)?;
        let Ok(mut credential) =
            provider_grok::GrokBuildCredential::import_active_runtime(input.secret.as_bytes(), now)
        else {
            return Ok(Err(GrokAccountPoolError::InvalidCredential));
        };
        native.device.acquire_identity(&mut credential);
        let material = provider_grok::GrokAccountCredential::try_from_build_credential(&credential)
            .map_err(|_| super::ManagementOperationsError::SourceUnavailable)?;
        let account = provider_grok::GrokAccountImport {
            provider: provider_grok::GrokAccountProvider::Build,
            identity: material
                .enrollment_identity(provider_grok::GrokAccountProvider::Build, now, None)
                .map_err(|_| super::ManagementOperationsError::SourceUnavailable)?,
            credential: material,
            auth_status: provider_grok::GrokAccountAuthStatus::Active,
            enabled: true,
            priority: 0,
            weight: 1,
            max_concurrency: 1,
            refresh_due_at_ms: Some(credential.expires_at_ms().saturating_sub(60_000).max(now)),
            quota_sync_due_at_ms: None,
            cooldown_until_ms: None,
        };
        Ok((|| {
            let value = native
                .store
                .import_managed_account(&input.id, &account, now)?;
            let target = native.imported_credential(&input.id)?;
            Ok::<_, GrokAccountPoolError>((value, target))
        })())
    })
    .await;
    match result {
        Ok(Ok((value, (id, revision)))) => {
            let runtime_applied = read_operations(&state, move || {
                Ok(runtime_native
                    .apply_runtime((value.updated > 0).then_some((id.as_str(), revision))))
            })
            .await
            .unwrap_or(false);
            HttpResponse::Created()
            .insert_header(("Cache-Control", "no-store"))
            .json(serde_json::json!({"created":value.created,"unchanged":value.unchanged,"updated":value.updated,"runtime_applied":runtime_applied}))
        }
        Ok(Err(GrokAccountPoolError::InvalidCredential)) => invalid_input(),
        Ok(Err(GrokAccountPoolError::ExistingAccountConflict)) => conflict(),
        _ => unavailable(),
    }
}

pub(super) async fn import_receipt(
    request: HttpRequest,
    path: web::Path<String>,
    state: web::Data<ManagementResourceHttpState>,
) -> HttpResponse {
    if let Err(response) = principal(&request) {
        return response;
    }
    let Some(native) = state.native_accounts.clone() else {
        return unavailable();
    };
    let batch = path.into_inner();
    match read_operations(&state, move || {
        Ok(native.store.managed_import_receipt(&batch))
    })
    .await
    {
        Ok(Ok(value)) => HttpResponse::Ok()
            .insert_header(("Cache-Control", "no-store"))
            .json(value),
        Ok(Err(GrokAccountPoolError::NotFound)) => {
            failure(StatusCode::NOT_FOUND, "management_native_import_not_found")
        }
        Ok(Err(GrokAccountPoolError::InvalidRequest)) => invalid_input(),
        _ => unavailable(),
    }
}
