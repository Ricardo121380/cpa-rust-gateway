//! Native Gemini execution; shared admission, leases, deadlines and event lifecycle remain owned
//! by the runtime. Signed tool parts are bounded and scoped to this generation/client/account/model.
use super::{
    Arc, AttemptFailure, BTreeMap, BTreeSet, CanonicalEvent, CredentialLease, Duration,
    EndpointAdapter, EndpointAttemptDriver, EndpointConfiguration, EndpointRuntime, ErrorScope,
    GatewayError, GatewayErrorCode, HttpFailureProfile, Instant, Mutex,
    P12_STREAMING_PROGRESS_TIMEOUT, P12RoutedResponsesExecutor, ProjectedProtocolRequest,
    ResponseId, ResponsesEventSource, ResponsesFuture, ResponsesResponseMode, RuntimeCatalogTarget,
    RuntimeCompositionError, RuntimeModelCatalogWorker, SnapshotRouteCandidate, UpstreamClientPool,
    UpstreamHttpMethod, UpstreamHttpRequest, UpstreamHttpResponse, Usage, VecDeque,
    append_response_chunk, egress_rejected_error, has_expected_content_type, internal_error,
    provider_permanent_error, provider_transient_error, stale_runtime_error,
    upstream_protocol_error,
};
use provider_gemini::{
    GeminiDecoder, GeminiEndpoint,
    antigravity::{self, AntigravityCredential, AntigravityEndpoint},
};
use serde_json::Value;

type Scope = (String, String, u64, String);
type CallCache = BTreeMap<(Scope, String), (Instant, Value)>;

pub(super) struct GeminiRuntime {
    pub(super) endpoint: GoogleEndpoint,
    calls: Arc<Mutex<CallCache>>,
}

impl GeminiRuntime {
    pub(super) fn catalog_provider(
        &self,
        endpoint: &EndpointConfiguration,
    ) -> Result<super::RuntimeCatalogProvider, RuntimeCompositionError> {
        let path = endpoint
            .models_path
            .as_deref()
            .ok_or(RuntimeCompositionError::Unavailable)?;
        Ok(if self.endpoint.is_antigravity() {
            super::RuntimeCatalogProvider::Antigravity(
                AntigravityEndpoint::try_new(&endpoint.base_url, path)
                    .map_err(|_| RuntimeCompositionError::Unavailable)?
                    .catalog_target(),
            )
        } else {
            super::RuntimeCatalogProvider::Gemini(
                gateway_upstream::EndpointUrl::compose(&endpoint.base_url, path)
                    .map_err(|_| RuntimeCompositionError::Unavailable)?,
            )
        })
    }
    fn request_body(
        &self,
        request: &gateway_core::CanonicalRequest,
        model: &str,
        credential: &CredentialLease,
        scope: &Scope,
        request_id: &str,
    ) -> Result<Value, GatewayError> {
        let signed = signed_calls(self, scope)?;
        if self.endpoint.is_antigravity() {
            let material = AntigravityCredential::import(credential.secret_bytes())?;
            antigravity::build_request(
                request,
                &signed,
                model,
                material.project_id(),
                &format!("{}:{}", scope.0, scope.1),
                request_id,
            )
        } else {
            provider_gemini::build_request(request, &signed, model)
        }
    }
}

pub(super) enum GoogleEndpoint {
    Gemini(GeminiEndpoint),
    Antigravity(AntigravityEndpoint),
}
impl GoogleEndpoint {
    pub(super) fn target(&self, model: &str, action: &str) -> Result<reqwest::Url, GatewayError> {
        match self {
            Self::Gemini(v) => v.target(model, action),
            Self::Antigravity(v) => v.target(model, action),
        }
    }
    pub(super) const fn is_antigravity(&self) -> bool {
        matches!(self, Self::Antigravity(_))
    }
}
pub(super) fn build(
    endpoint: &EndpointConfiguration,
) -> Result<EndpointAdapter, RuntimeCompositionError> {
    build_google(endpoint, false)
}
pub(super) fn build_antigravity(
    endpoint: &EndpointConfiguration,
) -> Result<EndpointAdapter, RuntimeCompositionError> {
    build_google(endpoint, true)
}
fn build_google(
    endpoint: &EndpointConfiguration,
    antigravity: bool,
) -> Result<EndpointAdapter, RuntimeCompositionError> {
    let endpoint = if antigravity {
        GoogleEndpoint::Antigravity(
            AntigravityEndpoint::try_new(&endpoint.base_url, &endpoint.inference_path)
                .map_err(|_| RuntimeCompositionError::Unavailable)?,
        )
    } else {
        GoogleEndpoint::Gemini(
            GeminiEndpoint::try_new(&endpoint.base_url, &endpoint.inference_path)
                .map_err(|_| RuntimeCompositionError::Unavailable)?,
        )
    };
    Ok(EndpointAdapter::Gemini(GeminiRuntime {
        endpoint,
        calls: Arc::new(Mutex::new(BTreeMap::new())),
    }))
}
fn request_headers(
    credential: &CredentialLease,
    antigravity: bool,
    streaming: bool,
) -> Result<Vec<(String, String)>, GatewayError> {
    let mut headers = if antigravity {
        let material = AntigravityCredential::import(credential.secret_bytes())?;
        let now = super::system_now_ms().map_err(|e| e.safe_error())?;
        vec![
            (
                "authorization".into(),
                format!("Bearer {}", material.access_token_at(now)?),
            ),
            ("user-agent".into(), antigravity::USER_AGENT.into()),
        ]
    } else {
        vec![("x-goog-api-key".into(), api_key(credential)?.to_owned())]
    };
    headers.push(("content-type".into(), "application/json".into()));
    headers.push((
        "accept".into(),
        if streaming {
            "text/event-stream"
        } else {
            "application/json"
        }
        .into(),
    ));
    Ok(headers)
}

fn account_scope(credential: &CredentialLease) -> Result<[u8; 32], GatewayError> {
    Ok(AntigravityCredential::import(credential.secret_bytes())?
        .transport_scope(credential.credential_id().as_str()))
}
fn api_key(credential: &CredentialLease) -> Result<&str, GatewayError> {
    let key = std::str::from_utf8(credential.secret_bytes()).map_err(|_| credential_error())?;
    if key.is_empty() || key.len() > 65_536 || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(credential_error());
    }
    Ok(key)
}
fn credential_error() -> GatewayError {
    GatewayError::new(
        GatewayErrorCode::CredentialUnauthorized,
        ErrorScope::Credential,
    )
}

fn retain_calls(
    cache: &Mutex<CallCache>,
    scope: &Scope,
    decoder: &mut GeminiDecoder,
) -> Result<(), GatewayError> {
    let calls = decoder.take_signed_calls();
    if calls.is_empty() {
        return Ok(());
    }
    let mut cache = cache.lock().map_err(|_| internal_error())?;
    cache.retain(|_, (created, _)| created.elapsed() < Duration::from_hours(1));
    for (id, part) in calls {
        // 128 * 64KiB bounds the retained payload to 8MiB per endpoint.
        if cache.len() >= 128 {
            let oldest = cache
                .iter()
                .min_by_key(|(_, v)| v.0)
                .map(|(k, _)| k.clone());
            if let Some(key) = oldest {
                cache.remove(&key);
            }
        }
        cache.insert((scope.clone(), id), (Instant::now(), part));
    }
    Ok(())
}

fn signed_calls(
    runtime: &GeminiRuntime,
    scope: &Scope,
) -> Result<BTreeMap<String, Value>, GatewayError> {
    Ok(runtime
        .calls
        .lock()
        .map_err(|_| internal_error())?
        .iter()
        .filter(|((owner, _), (created, _))| {
            owner == scope && created.elapsed() < Duration::from_hours(1)
        })
        .map(|((_, id), (_, part))| (id.clone(), part.clone()))
        .collect())
}

fn call_scope(
    driver: &EndpointAttemptDriver,
    candidate: &SnapshotRouteCandidate,
    credential: &CredentialLease,
) -> Scope {
    (
        driver.client_key_id.as_ref().map_or_else(
            || driver.request_id.as_str().to_owned(),
            |id| id.as_str().to_owned(),
        ),
        credential.credential_id().as_str().to_owned(),
        credential.credential_revision(),
        candidate.upstream_model().to_owned(),
    )
}

impl EndpointAttemptDriver {
    pub(super) async fn start_gemini(
        &self,
        runtime: &EndpointRuntime,
        gemini: &GeminiRuntime,
        candidate: &SnapshotRouteCandidate,
        credential: &CredentialLease,
        projected: &ProjectedProtocolRequest,
    ) -> Result<Box<dyn ResponsesEventSource>, AttemptFailure> {
        let fail = AttemptFailure::NonRetryable;
        let ProjectedProtocolRequest::Canonical(request) = projected else {
            return Err(fail(internal_error()));
        };
        let scope = call_scope(self, candidate, credential);
        let native = gemini.endpoint.is_antigravity();
        let body = gemini
            .request_body(
                request,
                candidate.upstream_model(),
                credential,
                &scope,
                self.request_id.as_str(),
            )
            .map_err(fail)?;
        let streaming = native || self.mode == ResponsesResponseMode::Streaming;
        let target = gemini
            .endpoint
            .target(
                candidate.upstream_model(),
                if streaming {
                    "streamGenerateContent"
                } else {
                    "generateContent"
                },
            )
            .map_err(fail)?;
        let admitted = runtime
            .policy
            .admit_url(target.as_str(), runtime.resolver.as_ref())
            .map_err(|_| fail(egress_rejected_error()))?;
        let headers = request_headers(credential, native, streaming).map_err(fail)?;
        let request = UpstreamHttpRequest::try_new(
            admitted,
            UpstreamHttpMethod::Post,
            headers,
            serde_json::to_vec(&body).map_err(|_| fail(internal_error()))?,
        )
        .map_err(|_| fail(internal_error()))?;
        let response = self
            .send_admitted_request(
                runtime,
                candidate,
                request,
                if native {
                    HttpFailureProfile::Antigravity(account_scope(credential).map_err(fail)?)
                } else {
                    HttpFailureProfile::Gemini
                },
                native,
                None,
            )
            .await?;
        let fallback = ResponseId::try_new(format!("gemini-{}", self.request_id.as_str()))
            .map_err(|_| fail(internal_error()))?;
        let mut source = GeminiSource {
            response,
            decoder: if native {
                GeminiDecoder::antigravity(fallback)
            } else {
                GeminiDecoder::new(fallback)
            },
            pending: VecDeque::new(),
            cache: Arc::clone(&gemini.calls),
            scope,
            spent: Duration::ZERO,
        };
        let result = if streaming {
            source.read(Some(&self.failed_usage)).await
        } else {
            source.read_json().await
        };
        if let Err(error) = result {
            if let Some(usage) = source.decoder.decoded_usage() {
                *self
                    .failed_usage
                    .lock()
                    .map_err(|_| fail(internal_error()))? =
                    Some((source.decoder.response_id(), usage));
            }
            return Err(match error.code() {
                GatewayErrorCode::UpstreamProtocolError => AttemptFailure::BootstrapTruncated,
                GatewayErrorCode::ProviderTransient => AttemptFailure::Connection,
                _ => fail(error),
            });
        }
        if !matches!(
            source.pending.front(),
            Some(CanonicalEvent::ResponseStart(_))
        ) {
            return Err(AttemptFailure::BootstrapTruncated);
        }
        *self
            .failed_usage
            .lock()
            .map_err(|_| fail(internal_error()))? = None;
        Ok(Box::new(source))
    }
}

struct GeminiSource {
    response: UpstreamHttpResponse,
    decoder: GeminiDecoder,
    pending: VecDeque<CanonicalEvent>,
    cache: Arc<Mutex<CallCache>>,
    scope: Scope,
    spent: Duration,
}

impl GeminiSource {
    async fn read_json(&mut self) -> Result<(), GatewayError> {
        let mut bytes = Vec::new();
        while let Some(chunk) = self.response.next_chunk().await? {
            append_response_chunk(&mut bytes, &chunk)?;
        }
        self.pending.extend(self.decoder.decode(&bytes)?);
        self.pending.extend(self.decoder.finish()?);
        retain_calls(&self.cache, &self.scope, &mut self.decoder)
    }
    async fn read(
        &mut self,
        bootstrap: Option<&Mutex<Option<(ResponseId, Usage)>>>,
    ) -> Result<(), GatewayError> {
        while self.pending.is_empty() && !self.decoder.is_finished() {
            if self.spent >= P12_STREAMING_PROGRESS_TIMEOUT {
                return Err(provider_transient_error());
            }
            let started = Instant::now();
            let next = self.response.next_chunk().await?;
            self.spent = self.spent.saturating_add(started.elapsed());
            let events = match next {
                Some(chunk) => self.decoder.push(&chunk),
                None => self.decoder.finish(),
            };
            // Publish measured counters before awaiting another chunk: timeout/cancel drops
            // the bootstrap future without visiting its error-return branch.
            if let Some(slot) = bootstrap
                && let Some(usage) = self.decoder.decoded_usage()
            {
                *slot.lock().map_err(|_| internal_error())? =
                    Some((self.decoder.response_id(), usage));
            }
            let events = events?;
            if !events.is_empty() {
                self.spent = Duration::ZERO;
            }
            retain_calls(&self.cache, &self.scope, &mut self.decoder)?;
            self.pending.extend(events);
        }
        Ok(())
    }
}
impl ResponsesEventSource for GeminiSource {
    fn decoded_usage(&self) -> Option<Usage> {
        self.decoder.decoded_usage()
    }
    fn next_event(&mut self) -> ResponsesFuture<'_, Result<Option<CanonicalEvent>, GatewayError>> {
        Box::pin(async move {
            if self.pending.is_empty() {
                self.read(None).await?;
            }
            Ok(self.pending.pop_front())
        })
    }
}

pub(super) fn classify(response: &mut UpstreamHttpResponse, status: u16) -> AttemptFailure {
    let retry_after = response
        .header("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok());
    match status {
        429 => AttemptFailure::RateLimited {
            retry_after: retry_after.map(Duration::from_secs),
        },
        500..=599 => AttemptFailure::ServerError,
        401 => AttemptFailure::NonRetryable(credential_error()),
        403 => AttemptFailure::NonRetryable(GatewayError::new(
            GatewayErrorCode::CredentialForbidden,
            ErrorScope::Credential,
        )),
        _ => AttemptFailure::NonRetryable(provider_permanent_error()),
    }
}

impl P12RoutedResponsesExecutor {
    pub(super) async fn count_gemini(
        &self,
        execution: &gateway_router::CountTokensExecution,
        runtime: &EndpointRuntime,
        gemini: &GeminiRuntime,
        candidate: &SnapshotRouteCandidate,
        credential: &CredentialLease,
    ) -> Result<gateway_core::InputTokenCount, GatewayError> {
        let target = gemini
            .endpoint
            .target(candidate.upstream_model(), "countTokens")?;
        let admitted = runtime
            .policy
            .admit_url(target.as_str(), runtime.resolver.as_ref())
            .map_err(|_| egress_rejected_error())?;
        let native = gemini.endpoint.is_antigravity();
        let body = if native {
            antigravity::build_count_request(execution.request(), candidate.upstream_model())
        } else {
            provider_gemini::build_count_request(execution.request(), candidate.upstream_model())
        }?;
        let headers = request_headers(credential, native, false)?;
        let request = UpstreamHttpRequest::try_new(
            admitted,
            UpstreamHttpMethod::Post,
            headers,
            serde_json::to_vec(&body).map_err(|_| internal_error())?,
        )
        .map_err(|_| internal_error())?;
        #[cfg(test)]
        let request = match &runtime.transports.http {
            Some(peer) => peer.handoff(&request)?,
            None => request,
        };
        if !self.snapshot_is_current() {
            return Err(stale_runtime_error());
        }
        let profile = runtime
            .transports
            .for_mode(ResponsesResponseMode::NonStreaming)
            .clone();
        let profile = if native {
            profile.with_http1_account_scope(account_scope(credential)?)
        } else {
            profile
        };
        tokio::time::timeout(Duration::from_secs(30), async {
            let mut response = self.client_pool.send(request, &profile).await?;
            let bytes = read_native_json(&mut response, 64 * 1024).await?;
            provider_gemini::decode_count(&bytes)
        })
        .await
        .map_err(|_| provider_transient_error())?
    }
}

async fn read_native_json(
    response: &mut UpstreamHttpResponse,
    limit: usize,
) -> Result<Vec<u8>, GatewayError> {
    if response.status() != 200 {
        return Err(classify(response, response.status()).safe_error());
    }
    if !has_expected_content_type(response, ResponsesResponseMode::NonStreaming, false) {
        return Err(upstream_protocol_error());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.next_chunk().await? {
        if bytes.len().saturating_add(chunk.len()) > limit {
            return Err(upstream_protocol_error());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

impl RuntimeModelCatalogWorker {
    pub(super) async fn discover_antigravity(
        &self,
        target: &RuntimeCatalogTarget,
        url: &reqwest::Url,
        lease: &CredentialLease,
    ) -> Result<Vec<gateway_catalog::DiscoveredModel>, GatewayError> {
        let material = AntigravityCredential::import(lease.secret_bytes())?;
        discover_antigravity_models(
            &self.client_pool,
            target,
            url,
            &material,
            lease.credential_id().as_str(),
        )
        .await
    }
    pub(super) async fn discover_gemini(
        &self,
        target: &RuntimeCatalogTarget,
        url: &gateway_upstream::EndpointUrl,
        lease: &CredentialLease,
    ) -> Result<Vec<gateway_catalog::DiscoveredModel>, GatewayError> {
        tokio::time::timeout(
            Duration::from_secs(30),
            discover_models(&self.client_pool, target, url, api_key(lease)?),
        )
        .await
        .map_err(|_| provider_transient_error())?
    }
}

pub(super) async fn discover_models(
    client: &UpstreamClientPool,
    target: &RuntimeCatalogTarget,
    url: &gateway_upstream::EndpointUrl,
    key: &str,
) -> Result<Vec<gateway_catalog::DiscoveredModel>, GatewayError> {
    let mut cursor: Option<String> = None;
    let mut seen = BTreeSet::new();
    let mut models = BTreeMap::new();
    for _ in 0..100 {
        let mut page = url.as_url().clone();
        page.query_pairs_mut().append_pair("pageSize", "1000");
        if let Some(token) = &cursor {
            page.query_pairs_mut().append_pair("pageToken", token);
        }
        let admitted = target
            .policy
            .admit_url(page.as_str(), target.resolver.as_ref())
            .map_err(|_| egress_rejected_error())?;
        let request = UpstreamHttpRequest::try_new(
            admitted,
            UpstreamHttpMethod::Get,
            [
                ("x-goog-api-key".into(), key.to_owned()),
                ("accept".into(), "application/json".into()),
            ],
            Vec::new(),
        )
        .map_err(|_| internal_error())?;
        let mut response = client.send(request, &target.profile).await?;
        let bytes = read_native_json(&mut response, 2 * 1024 * 1024).await?;
        let (names, next) = provider_gemini::parse_catalog(&bytes)?;
        for name in names {
            let model = gateway_catalog::DiscoveredModel::try_new(name.clone())
                .map_err(|_| upstream_protocol_error())?;
            models.insert(name, model);
        }
        if models.len() > 10_000 {
            return Err(upstream_protocol_error());
        }
        match next {
            None => return Ok(models.into_values().collect()),
            Some(next) => {
                if !seen.insert(next.clone()) {
                    return Err(upstream_protocol_error());
                }
                cursor = Some(next);
            }
        }
    }
    Err(upstream_protocol_error())
}

pub(super) async fn discover_antigravity_models(
    client: &UpstreamClientPool,
    target: &RuntimeCatalogTarget,
    url: &reqwest::Url,
    material: &AntigravityCredential,
    credential_id: &str,
) -> Result<Vec<gateway_catalog::DiscoveredModel>, GatewayError> {
    let admitted = target
        .policy
        .admit_url(url.as_str(), target.resolver.as_ref())
        .map_err(|_| egress_rejected_error())?;
    let mut headers = vec![
        (
            "authorization".into(),
            format!(
                "Bearer {}",
                material.access_token_at(super::system_now_ms().map_err(|e| e.safe_error())?)?
            ),
        ),
        ("user-agent".into(), antigravity::USER_AGENT.into()),
    ];
    headers.push(("content-type".into(), "application/json".into()));
    let request = UpstreamHttpRequest::try_new(
        admitted,
        UpstreamHttpMethod::Post,
        headers,
        serde_json::to_vec(&serde_json::json!({"project":material.project_id()}))
            .map_err(|_| internal_error())?,
    )
    .map_err(|_| internal_error())?;
    let profile = target
        .profile
        .clone()
        .with_http1_account_scope(material.transport_scope(credential_id));
    tokio::time::timeout(Duration::from_secs(30), async {
        let mut response = client.send(request, &profile).await?;
        let bytes = read_native_json(&mut response, 2 * 1024 * 1024).await?;
        antigravity::parse_catalog(&bytes)?
            .into_iter()
            .map(|name| {
                gateway_catalog::DiscoveredModel::try_new(name)
                    .map_err(|_| upstream_protocol_error())
            })
            .collect()
    })
    .await
    .map_err(|_| provider_transient_error())?
}
