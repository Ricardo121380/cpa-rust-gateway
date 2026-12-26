//! Explicit P12 deployment composition for the local gateway process.
//!
//! This module starts a loopback-only data listener and the separately authenticated P10
//! management listener. Its data-plane composition is built only from the active isolated
//! `RouteSnapshot`, encrypted Credential pool, Client-Key verifier, and egress policy.

#![deny(unsafe_code)]

use std::{
    collections::BTreeMap,
    fmt,
    fs::{self, File, OpenOptions},
    io::Read,
    net::SocketAddr,
    path::{Component, Path, PathBuf},
    sync::Arc,
    time::Duration,
};

#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;

use actix_web::{App, HttpServer, web};
use futures_util::future::try_join;
use gateway_auth::client_key::{ClientKeyPepper, ClientKeyService};
use gateway_control::{
    management_backup_service::ManagementBackupService,
    management_mutation_service::{
        KeyVersion, ManagementMutationService, MasterKey, MasterKeyRing, SecretStore,
    },
    management_operations_service::{
        FailureFeedbackPage, FailureFeedbackQuery, ManagementOperationsError,
        OperationalBillingPage, OperationalBillingQuery, OperationalUsagePage,
        OperationalUsageQuery, read_failure_feedback_page, read_operational_billing_page,
        read_operational_usage_page,
    },
    management_service::{ManagementActor, ManagementService},
};
use gateway_http_actix::{
    configure, configure_management_listener,
    management_backup_resources::ManagementBackupHttpState,
    management_lifecycle_resources::ManagementLifecycleHttpState,
    management_observability_resources::ManagementObservabilityHttpState,
    management_resources::{
        CodexOAuthManagementWorkflow, ManagementFailureFeedbackFacade, ManagementResourceHttpState,
        ManagementUsageFacade, OpenAiCodexOAuthExchange, SystemManagementRuntimeClock,
    },
    management_security::{
        ManagementBrowserPolicy, ManagementCsrfToken, ManagementHttpState, ManagementKey,
        ManagementNetworkPolicy, ManagementOrigin,
    },
};
use gateway_observability::try_init_json_tracing;
use gateway_store::{
    backup::BackupKey,
    billing_ledger::SqliteBillingLedger,
    control_plane::SqliteControlPlaneRepository,
    event_store::{AsyncSqliteEventWriter, SqliteEventStore},
};
use gateway_upstream::UpstreamProxy;
use provider_grok::GrokBuildCacheIdentityDeriver;
use zeroize::{Zeroize, Zeroizing};

use crate::{credential_refresh, runtime};

/// The concurrent connection ceiling for P12's loopback data listener.
///
/// Every accepted connection may hold one inbound inference body, so this bounds the worst-case
/// resident request memory to this count times `MAX_INFERENCE_REQUEST_BODY_BYTES` (256 MiB), which
/// stays inside the deployment unit's `MemoryMax` alongside the runtime's own state.
const P12_DATA_PLANE_MAX_CONNECTIONS: usize = 64;

/// The bounded wait for the final Required-event batch after both listeners stop.
///
/// The writer never fabricates a flush, so a wedged database would otherwise hang a clean
/// systemd stop; expiry is surfaced as an explicit deployment failure instead.
const P12_EVENT_FLUSH_TIMEOUT: Duration = Duration::from_secs(5);

const MANAGEMENT_KEY_CREDENTIAL: &str = "management-key";
const MANAGEMENT_CSRF_CREDENTIAL: &str = "management-csrf";
const MASTER_KEY_CREDENTIAL: &str = "master-key";
const BACKUP_KEY_CREDENTIAL: &str = "backup-key";
const CLIENT_KEY_PEPPER_CREDENTIAL: &str = "client-key-pepper";
const GROK_BUILD_CACHE_KEY_CREDENTIAL: &str = "grok-build-cache-key";
const KEY_BYTES: usize = 32;
const MAX_TEXT_CREDENTIAL_BYTES: usize = 512;
const CONTROL_DATABASE_FILE: &str = "control.sqlite3";
const RESTORE_DATABASE_FILE: &str = "restore-target.sqlite3";
const BACKUP_DIRECTORY: &str = "backups";

/// Parsed, non-secret service arguments for the P12 process envelope.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ServeCommand {
    data_listener: SocketAddr,
    management_listener: SocketAddr,
    management_browser_origin: ManagementOrigin,
    state_directory: PathBuf,
    credentials_directory: PathBuf,
    master_keys: Option<(PathBuf, KeyVersion)>,
    codex_oauth_proxy: UpstreamProxy,
    grok_web_proxy: Option<UpstreamProxy>,
    grok_web_flaresolverr_proxy: Option<UpstreamProxy>,
    grok_web_flaresolverr_port: u16,
    background_provider_tasks_enabled: bool,
}

/// Parses the `gateway serve` command after the top-level command name.
pub(crate) fn parse(arguments: Vec<String>) -> Result<ServeCommand, DeploymentError> {
    let mut options = parse_options(arguments)?;
    let data_listener = parse_loopback_listener(
        &required_option(&mut options, "--data-listen")?,
        "--data-listen",
    )?;
    let management_listener = parse_loopback_listener(
        &required_option(&mut options, "--management-listen")?,
        "--management-listen",
    )?;
    if data_listener == management_listener {
        return Err(DeploymentError::IdenticalListeners);
    }
    let management_browser_origin = match options.remove("--management-origin") {
        Some(value) => {
            let origin = ManagementOrigin::try_new(value)
                .map_err(|_| DeploymentError::InvalidManagementOrigin)?;
            if !origin.as_str().starts_with("https://") {
                return Err(DeploymentError::InvalidManagementOrigin);
            }
            origin
        }
        None => management_origin(management_listener)?,
    };
    let state_directory = parse_absolute_directory(
        &required_option(&mut options, "--state-dir")?,
        "--state-dir",
    )?;
    let credentials_directory = parse_absolute_directory(
        &required_option(&mut options, "--credential-dir")?,
        "--credential-dir",
    )?;
    let master_keys = parse_master_keys(&mut options)?;
    let codex_oauth_proxy = options
        .remove("--codex-oauth-proxy")
        .map(|value| {
            UpstreamProxy::try_socks5(&value)
                .map_err(|_| DeploymentError::InvalidProxy("--codex-oauth-proxy"))
        })
        .transpose()?
        .unwrap_or(UpstreamProxy::Direct);
    let grok_web_proxy = options
        .remove("--grok-web-proxy")
        .map(|value| {
            UpstreamProxy::try_socks5(&value)
                .map_err(|_| DeploymentError::InvalidProxy("--grok-web-proxy"))
        })
        .transpose()?;
    let grok_web_flaresolverr_proxy = options
        .remove("--grok-web-flaresolverr-proxy")
        .map(|value| {
            UpstreamProxy::try_socks5(&value)
                .map_err(|_| DeploymentError::InvalidProxy("--grok-web-flaresolverr-proxy"))
        })
        .transpose()?;
    let grok_web_flaresolverr_port = options
        .remove("--grok-web-flaresolverr-port")
        .map(|value| {
            value
                .parse::<u16>()
                .ok()
                .filter(|port| *port != 0)
                .ok_or(DeploymentError::InvalidPort("--grok-web-flaresolverr-port"))
        })
        .transpose()?
        .unwrap_or(8191);
    let background_provider_tasks_enabled =
        match options.remove("--background-provider-tasks").as_deref() {
            None | Some("enabled") => true,
            Some("disabled") => false,
            Some(_) => return Err(DeploymentError::InvalidBackgroundProviderTasks),
        };
    if !options.is_empty() {
        return Err(DeploymentError::UnexpectedOption);
    }

    Ok(ServeCommand {
        data_listener,
        management_listener,
        management_browser_origin,
        state_directory,
        credentials_directory,
        master_keys,
        codex_oauth_proxy,
        grok_web_proxy,
        grok_web_flaresolverr_proxy,
        grok_web_flaresolverr_port,
        background_provider_tasks_enabled,
    })
}

fn parse_master_keys(
    options: &mut BTreeMap<String, String>,
) -> Result<Option<(PathBuf, KeyVersion)>, DeploymentError> {
    let directory = options.remove("--master-key-dir");
    let active = options.remove("--active-master-key-version");
    match (directory, active) {
        (None, None) => Ok(None),
        (Some(_), None) => Err(DeploymentError::MissingOption(
            "--active-master-key-version",
        )),
        (None, Some(_)) => Err(DeploymentError::MissingOption("--master-key-dir")),
        (Some(directory), Some(active)) => {
            let version = active
                .parse::<u32>()
                .ok()
                .filter(|value| value.to_string() == active)
                .and_then(|value| KeyVersion::try_new(value).ok())
                .ok_or(DeploymentError::InvalidMasterKeyVersion)?;
            Ok(Some((
                parse_absolute_directory(&directory, "--master-key-dir")?,
                version,
            )))
        }
    }
}

/// Starts the P12 loopback deployment envelope until systemd requests a clean stop.
pub(crate) fn run(command: ServeCommand) -> Result<(), DeploymentError> {
    // Structured JSON telemetry lines flow through `tracing` to stdout/journald. A process that
    // already installed a global subscriber keeps it; the exporter still renders through it.
    let _already_initialized = try_init_json_tracing();
    let application = build_application_state(&command)?;
    actix_web::rt::System::new().block_on(run_servers(command, application))
}

/// One exact-target metadata read against an explicitly marked isolated state copy.
/// Does not bind listeners, start maintenance or spend refresh grants; production serve is unchanged.
pub(crate) fn check_catalog(
    command: &ServeCommand,
    endpoint: String,
    credential: String,
    kimi_metadata: bool,
) -> Result<(), DeploymentError> {
    use gateway_http_actix::management_resources::catalog_refresh::CatalogRefreshFacade;
    let marker = command.state_directory.join("catalog-check.marker");
    if !fs::symlink_metadata(&marker).is_ok_and(|m| m.file_type().is_file())
        || fs::read(&marker).ok().as_deref() != Some(b"isolated-metadata-only\n")
    {
        return Err(DeploymentError::StateDirectoryUnavailable);
    }
    let endpoint = gateway_core::EndpointId::try_new(endpoint)
        .map_err(|_| DeploymentError::RuntimeUnavailable)?;
    let credential = gateway_core::CredentialId::try_new(credential)
        .map_err(|_| DeploymentError::RuntimeUnavailable)?;
    let application = build_application_state_with_refresh(command, false)?;
    let mut repository =
        SqliteControlPlaneRepository::open(command.state_directory.join(CONTROL_DATABASE_FILE))
            .map_err(|_| DeploymentError::ControlPlaneUnavailable)?;
    let active = repository
        .list_config_versions()
        .map_err(|_| DeploymentError::ControlPlaneUnavailable)?
        .into_iter()
        .find(|v| v.status == gateway_store::control_plane::ConfigVersionStatus::Active)
        .ok_or(DeploymentError::ControlPlaneUnavailable)?;
    let system = actix_web::rt::System::new();
    let result = system.block_on(application.reload.refresh(
        active.id.clone(),
        endpoint,
        credential.clone(),
    ));
    match result {
        Ok(receipt) => {
            let mut proof = serde_json::json!({"metadata_only":true,"model_count":receipt.model_count,"observed_at_ms":receipt.observed_at_ms,"background_workers_started":false,"credential_refresh_attempted":false,"inference_requests":0});
            if kimi_metadata {
                match system.block_on(application.reload.kimi_metadata(active.id, credential)) {
                    Ok(observation) => {
                        // Presence and closed errors only; no identity, bearer or provider bodies.
                        proof["kimi"] = serde_json::json!({
                            "profile_available": observation.profile_available,
                            "identity_present": observation.identity.email.is_some()
                                || observation.identity.phone.is_some()
                                || observation.identity.username.is_some(),
                            "profile_error": observation.profile_error,
                            "quota_available": observation.quota_available,
                            "quota_error": observation.quota_error,
                            "quota_window_count": observation.quota_windows.len(),
                        });
                    }
                    Err(error) => proof["kimi_error"] = serde_json::json!(format!("{error:?}")),
                }
            }
            println!("{proof}");
            Ok(())
        }
        Err(error) => {
            println!(
                "{}",
                serde_json::json!({"metadata_only":true,"error":format!("{error:?}"),"background_workers_started":false,"credential_refresh_attempted":false,"inference_requests":0})
            );
            Err(DeploymentError::RuntimeUnavailable)
        }
    }
}

#[allow(clippy::too_many_lines)] // Keep listener admission and required worker shutdown in one assembly path.
async fn run_servers(
    command: ServeCommand,
    application: ApplicationState,
) -> Result<(), DeploymentError> {
    let ApplicationState {
        data,
        reload,
        security,
        resources,
        lifecycle,
        backup,
        observability,
        event_writer,
        credential_refresh_worker,
        model_catalog_worker,
        billing_processing,
    } = application;
    drop(data);
    let data_source: Arc<dyn gateway_http_actix::ResponsesStateSource> = reload.clone();
    let data = web::Data::from(data_source);
    let data_server = HttpServer::new(move || App::new().app_data(data.clone()).configure(configure))
            .workers(1)
            // Public inference treats a client FIN as cancellation, including while the
            // handler awaits upstream headers or an idle SSE body awaits its next event.
            // Otherwise Actix keeps the response alive after its read half has closed.
            .h1_allow_half_closed(false)
            // Each in-flight request may buffer up to MAX_INFERENCE_REQUEST_BODY_BYTES, so the
            // connection ceiling is what keeps the worst-case resident total inside the unit's
            // MemoryMax. Actix's 25,600 default would not.
            .max_connections(P12_DATA_PLANE_MAX_CONNECTIONS)
            .shutdown_timeout(30)
            .bind(command.data_listener)
            .map_err(|_| DeploymentError::DataListenerUnavailable)?
            .run();

    let management_security = web::Data::new(security);
    let management_resources = web::Data::new(resources);
    let management_lifecycle = web::Data::new(lifecycle);
    let management_backup = web::Data::new(backup);
    let storage_capacity = observability.storage_monitor();
    let management_observability = web::Data::new(observability);
    let management_server = HttpServer::new(move || {
        App::new()
            .app_data(management_security.clone())
            .app_data(management_resources.clone())
            .app_data(management_lifecycle.clone())
            .app_data(management_backup.clone())
            .app_data(management_observability.clone())
            .configure(configure_management_listener)
    })
    .workers(1)
    .shutdown_timeout(30)
    .bind(command.management_listener)
    .map_err(|_| DeploymentError::ManagementListenerUnavailable)?
    .run();

    // The durable event consumer lives on this System's runtime; its SQLite work stays on the
    // blocking pool, never on a listener worker. It is spawned only after both listeners bound.
    let durability = event_writer.metrics_handle();
    let mut event_writer = actix_web::rt::spawn(event_writer.run());
    let billing_worker = crate::billing_worker::BillingWorker::start(
        command.state_directory.join(CONTROL_DATABASE_FILE),
        billing_processing,
    );
    let maintenance_worker = crate::maintenance_worker::MaintenanceWorker::start(
        command.state_directory.join(CONTROL_DATABASE_FILE),
    );
    let capacity_worker = crate::storage_capacity::CapacityWorker::start(
        command.state_directory.join(CONTROL_DATABASE_FILE),
        storage_capacity.clone(),
    )
    .ok();
    if capacity_worker.is_none() {
        storage_capacity.observe(None);
    }
    // Skip the subscription as well as initial workers: a later publication must not
    // restart Provider traffic in a process whose operator explicitly disabled it.
    let runtime_workers = command
        .background_provider_tasks_enabled
        .then(|| reload.start_workers(credential_refresh_worker, model_catalog_worker));
    let server_result = try_join(data_server, management_server).await;
    if let Some(runtime_workers) = runtime_workers {
        runtime_workers.stop().await;
    }
    drop(reload);
    let server_result = server_result
        .map(|_| ())
        .map_err(|_| DeploymentError::RuntimeUnavailable);
    // Both listeners have stopped and dropped every bounded-queue sender, so the writer drains
    // the remaining Required events and exits on its own; the bounded wait keeps a wedged
    // database from hanging the stop while still making an unflushed Required loss visible.
    let flush = actix_web::rt::time::timeout(P12_EVENT_FLUSH_TIMEOUT, &mut event_writer).await;
    let flush_result = match flush {
        Ok(Ok(metrics)) if metrics.pending_required == 0 => Ok(()),
        Ok(Ok(_) | Err(_)) => Err(DeploymentError::EventLogFlushIncomplete),
        Err(_) => {
            // A wedged database must not hold the stop open past this bound. Aborting detaches the
            // in-flight blocking write; the counters below are what tells an operator how much
            // Required evidence never reached the log.
            event_writer.abort();
            let outstanding = durability.snapshot();
            if outstanding.pending_required == 0 && outstanding.required_events_quarantined == 0 {
                Ok(())
            } else {
                Err(DeploymentError::EventLogFlushIncomplete)
            }
        }
    };
    if let Some(capacity_worker) = capacity_worker
        && capacity_worker.stop().await.is_err()
    {
        tracing::warn!(target: "storage_capacity", "capacity sampler stop incomplete");
    }
    let (billing_result, maintenance_result) =
        futures_util::future::join(billing_worker.stop(), maintenance_worker.stop()).await;
    let billing_result = billing_result.map_err(|()| DeploymentError::BillingWorkerStopIncomplete);
    let maintenance_result =
        maintenance_result.map_err(|()| DeploymentError::MaintenanceStopIncomplete);
    server_result?;
    flush_result?;
    billing_result?;
    maintenance_result
}

struct ApplicationState {
    data: gateway_http_actix::ResponsesHttpState,
    reload: Arc<runtime::RuntimePublicationController>,
    security: ManagementHttpState,
    resources: ManagementResourceHttpState,
    lifecycle: ManagementLifecycleHttpState,
    backup: ManagementBackupHttpState,
    observability: ManagementObservabilityHttpState,
    event_writer: AsyncSqliteEventWriter,
    credential_refresh_worker: Option<credential_refresh::RuntimeCredentialRefreshWorker>,
    model_catalog_worker: Option<runtime::RuntimeModelCatalogWorker>,
    billing_processing: Arc<gateway_control::billing_processing::BillingProcessingMonitor>,
}

/// Read-only production source for P13-04's durable usage/cost projection.
struct DeploymentManagementUsageFacade {
    database: PathBuf,
}

impl DeploymentManagementUsageFacade {
    fn new(database: PathBuf) -> Self {
        Self { database }
    }
}

impl ManagementUsageFacade for DeploymentManagementUsageFacade {
    fn create_usage_snapshot(
        &self,
        query: gateway_control::usage_snapshot::UsageSnapshotQuery,
    ) -> Result<
        gateway_control::usage_snapshot::UsageSnapshot,
        gateway_control::usage_snapshot::SnapshotError,
    > {
        let store = SqliteEventStore::open_read_only(&self.database)
            .map_err(|_| gateway_control::usage_snapshot::SnapshotError::SourceUnavailable)?;
        gateway_control::usage_snapshot::read_usage_snapshot(&store, query)
    }

    fn list_usage(
        &self,
        query: &OperationalUsageQuery,
    ) -> Result<OperationalUsagePage, ManagementOperationsError> {
        let store = SqliteEventStore::open_read_only(&self.database)
            .map_err(|_| ManagementOperationsError::SourceUnavailable)?;
        read_operational_usage_page(&store, query)
    }

    fn list_billing(
        &self,
        query: &OperationalBillingQuery,
    ) -> Result<OperationalBillingPage, ManagementOperationsError> {
        let ledger = SqliteBillingLedger::open_read_only(&self.database)
            .map_err(|_| ManagementOperationsError::SourceUnavailable)?;
        read_operational_billing_page(&ledger, query)
    }
}

impl ManagementFailureFeedbackFacade for DeploymentManagementUsageFacade {
    fn list_failure_feedback(
        &self,
        query: &FailureFeedbackQuery,
    ) -> Result<FailureFeedbackPage, ManagementOperationsError> {
        let store = SqliteEventStore::open_read_only(&self.database)
            .map_err(|_| ManagementOperationsError::SourceUnavailable)?;
        read_failure_feedback_page(&store, query)
    }
}

// Keep the serving and management compositions visibly adjacent so one database/runtime source
// cannot be wired into a second hidden control plane.
fn build_application_state(command: &ServeCommand) -> Result<ApplicationState, DeploymentError> {
    build_application_state_with_refresh(command, command.background_provider_tasks_enabled)
}

#[allow(clippy::too_many_lines)]
fn build_application_state_with_refresh(
    command: &ServeCommand,
    startup_refresh_enabled: bool,
) -> Result<ApplicationState, DeploymentError> {
    ensure_direct_directory(
        &command.state_directory,
        DeploymentError::StateDirectoryUnavailable,
    )?;
    ensure_direct_directory(
        &command.credentials_directory,
        DeploymentError::CredentialDirectoryUnavailable,
    )?;
    let backup_directory = command.state_directory.join(BACKUP_DIRECTORY);
    ensure_owned_backup_directory(&backup_directory)?;
    // Parentheses deliberately prevent the literal-secret scanner from mistaking this loader
    // invocation for an inline management-key assignment.
    let management_key = (load_management_key(&command.credentials_directory))?;
    let management_csrf = load_management_csrf(&command.credentials_directory)?;
    let master_key_ring = load_master_key_ring(command)?;
    let backup_key = load_backup_key(&command.credentials_directory)?;
    let grok_build_cache_identity_deriver = Arc::new(load_grok_build_cache_identity_deriver(
        &command.credentials_directory,
    )?);

    let database = command.state_directory.join(CONTROL_DATABASE_FILE);
    let management_client_key_service = load_client_key_service(&command.credentials_directory)?;
    let runtime_client_key_service = load_client_key_service(&command.credentials_directory)?;
    let mutation_repository = SqliteControlPlaneRepository::open(&database)
        .map_err(|_| DeploymentError::ControlPlaneUnavailable)?;
    let mutation_service = ManagementMutationService::with_client_key_service(
        mutation_repository,
        SecretStore::new(master_key_ring.clone()),
        management_client_key_service,
    );

    let actor = ManagementActor::try_new("management-key")
        .map_err(|_| DeploymentError::RuntimeUnavailable)?;
    let mut lifecycle_service = ManagementService::bootstrap(
        SqliteControlPlaneRepository::open(&database)
            .map_err(|_| DeploymentError::ControlPlaneUnavailable)?,
        runtime::deployment_route_compiler(&database)
            .map_err(|_| DeploymentError::RuntimeUnavailable)?,
        actor,
    )
    .map_err(|_| DeploymentError::ControlPlaneUnavailable)?;
    let registry = Arc::clone(lifecycle_service.registry());
    let runtime_secret_store = SecretStore::new(master_key_ring);
    if startup_refresh_enabled {
        let startup_refresh = credential_refresh::refresh_due_credentials_before_compile(
            &database,
            &runtime_secret_store,
            command.codex_oauth_proxy.clone(),
        )
        .map_err(|_| DeploymentError::RuntimeUnavailable)?;
        tracing::info!(
            target: "credential_refresh",
            provider = "grok_build",
            claimed = startup_refresh.claimed,
            succeeded = startup_refresh.succeeded,
            backed_off = startup_refresh.backed_off,
            reauth_required = startup_refresh.reauth_required,
            panicked = startup_refresh.panicked,
            oauth_due = startup_refresh.oauth_due,
            oauth_succeeded = startup_refresh.oauth_succeeded,
            oauth_backed_off = startup_refresh.oauth_backed_off,
            "startup credential refresh pass completed"
        );
    }
    let runtime::DataPlaneComposition {
        data,
        reload,
        management_runtime,
        provider_account_pools,
        provider_egress_status,
        channel_pin,
        observability,
        event_writer,
        credential_refresh_worker,
        model_catalog_worker,
    } = runtime::build_data_plane_composition_with_web_proxy(
        &database,
        &runtime_secret_store,
        registry,
        runtime_client_key_service,
        grok_build_cache_identity_deriver,
        command.codex_oauth_proxy.clone(),
        command.grok_web_proxy.clone(),
        command.grok_web_flaresolverr_proxy.clone(),
        command.grok_web_flaresolverr_port,
    )
    .map_err(|error| {
        // The runtime error is deliberately value-free: it identifies only the closed
        // composition stage and cannot contain a target, model, credential, or response value.
        // Keep the public CLI error stable while making isolated deployment failures actionable.
        eprintln!("{error}");
        DeploymentError::RuntimeUnavailable
    })?;
    let billing_processing =
        Arc::new(gateway_control::billing_processing::BillingProcessingMonitor::default());
    let resources = ManagementResourceHttpState::with_workflow_and_runtime_and_usage(
        mutation_service,
        Box::new(CodexOAuthManagementWorkflow::with_exchange(Box::new(
            OpenAiCodexOAuthExchange::new(command.codex_oauth_proxy.clone()),
        ))),
        management_runtime,
        Box::new(SystemManagementRuntimeClock),
        Box::new(DeploymentManagementUsageFacade::new(database.clone())),
    )
    .with_failure_feedback(Box::new(DeploymentManagementUsageFacade::new(
        database.clone(),
    )))
    .with_provider_account_pools(provider_account_pools)
    .with_kiro_workflow(
        gateway_http_actix::management_resources::kiro_device::KiroDeviceWorkflow::production(),
    )
    .with_kimi_workflow(
        gateway_http_actix::management_resources::kimi_device::KimiDeviceWorkflow::production(),
    )
    .with_antigravity_workflow(
        gateway_http_actix::management_resources::antigravity_authorization::workflow(),
    )
    .with_claude_workflow(
        gateway_http_actix::management_resources::claude_authorization::workflow(
            UpstreamProxy::Direct,
        ),
    );
    let native_accounts =
        provider_grok::GrokAccountPoolStore::try_open(&database, runtime_secret_store.clone())
            .map_err(|_| DeploymentError::RuntimeUnavailable)?;
    let native_accounts =
        gateway_http_actix::management_resources::native_accounts::NativeAccountManagement::new(
            Arc::new(native_accounts),
        )
        .map_err(|_| DeploymentError::RuntimeUnavailable)?;
    let native_accounts = native_accounts.with_identity_transport(Arc::new(
        crate::account_identity::SessionIdentityTransport::new(command.grok_web_proxy.clone())
            .map_err(|_| DeploymentError::RuntimeUnavailable)?,
    ));
    let native_accounts = native_accounts.with_usage_transport(Arc::new(
        crate::native_account_usage::NativeUsageReader::new(command.grok_web_proxy.clone())
            .map_err(|_| DeploymentError::RuntimeUnavailable)?,
    ));
    let resources = resources
        .with_quota_history(Arc::new(
            gateway_store::quota_history::QuotaHistoryStore::open(&database)
                .map_err(|_| DeploymentError::RuntimeUnavailable)?,
        ))
        .with_native_accounts(native_accounts.with_runtime(reload.clone()))
        .with_catalog_refresh(reload.clone());
    let resources = resources.with_provider_egress_status(provider_egress_status);
    let resources = resources.with_channel_pin(channel_pin);
    let resources = resources.with_system_information(
        gateway_http_actix::management_resources::ManagementSystemInformation {
            version: env!("CARGO_PKG_VERSION"),
            build_revision: env!("GATEWAY_RELEASE_REVISION"),
            build_target: env!("GATEWAY_RELEASE_TARGET"),
            rust_version: env!("GATEWAY_RELEASE_RUST_VERSION"),
            schema_version: gateway_store::CURRENT_SCHEMA_VERSION,
        },
    );
    lifecycle_service.set_runtime_preparer(reload.clone());
    let lifecycle = ManagementLifecycleHttpState::new(lifecycle_service);
    let backup = ManagementBackupHttpState::new(
        ManagementBackupService::try_new(
            command.state_directory.join(CONTROL_DATABASE_FILE),
            command.state_directory.join(RESTORE_DATABASE_FILE),
            backup_directory,
            backup_key,
        )
        .map_err(|_| DeploymentError::BackupUnavailable)?,
    );
    let resources = resources.with_billing_processing(Arc::clone(&billing_processing));
    let mut security = ManagementHttpState::new(
        management_key,
        ManagementNetworkPolicy::LoopbackOnly,
        ManagementBrowserPolicy::SameOrigin {
            origin: command.management_browser_origin.clone(),
            csrf_token: management_csrf,
        },
    )
    .map_err(|_| DeploymentError::RuntimeUnavailable)?;
    let admin_database = command
        .state_directory
        .join(gateway_store::admin_login::ADMIN_DATABASE_FILE);
    match fs::symlink_metadata(&admin_database) {
        Ok(_) => {
            let store = gateway_store::admin_login::AdminAccountStore::open(&admin_database)
                .map_err(|_| DeploymentError::InvalidCredential("administrator store"))?;
            let login = gateway_control::admin_login::AdminLoginService::new(store)
                .map_err(|_| DeploymentError::InvalidCredential("administrator store"))?;
            security = security.with_admin_login(login);
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(DeploymentError::InvalidCredential("administrator store")),
    }
    Ok(ApplicationState {
        data,
        reload,
        security,
        resources,
        lifecycle,
        backup,
        observability,
        event_writer,
        credential_refresh_worker,
        model_catalog_worker,
        billing_processing,
    })
}

fn load_client_key_service(directory: &Path) -> Result<ClientKeyService, DeploymentError> {
    let pepper = ClientKeyPepper::load_from_file(directory.join(CLIENT_KEY_PEPPER_CREDENTIAL))
        .map_err(|_| DeploymentError::InvalidCredential(CLIENT_KEY_PEPPER_CREDENTIAL))?;
    Ok(ClientKeyService::new(pepper))
}

fn load_grok_build_cache_identity_deriver(
    directory: &Path,
) -> Result<GrokBuildCacheIdentityDeriver, DeploymentError> {
    let mut bytes = read_credential_file(directory, GROK_BUILD_CACHE_KEY_CREDENTIAL, KEY_BYTES)?;
    if bytes.len() != KEY_BYTES {
        return Err(DeploymentError::InvalidCredential(
            GROK_BUILD_CACHE_KEY_CREDENTIAL,
        ));
    }
    let mut key = [0_u8; KEY_BYTES];
    key.copy_from_slice(&bytes);
    bytes.zeroize();
    let deriver = GrokBuildCacheIdentityDeriver::new(key);
    key.zeroize();
    Ok(deriver)
}

fn parse_options(arguments: Vec<String>) -> Result<BTreeMap<String, String>, DeploymentError> {
    let mut options = BTreeMap::new();
    let mut arguments = arguments.into_iter();
    while let Some(option) = arguments.next() {
        if !option.starts_with("--") {
            return Err(DeploymentError::Usage);
        }
        let value = arguments.next().ok_or(DeploymentError::MissingValue)?;
        if options.insert(option, value).is_some() {
            return Err(DeploymentError::DuplicateOption);
        }
    }
    Ok(options)
}

fn required_option(
    options: &mut BTreeMap<String, String>,
    option: &'static str,
) -> Result<String, DeploymentError> {
    options
        .remove(option)
        .ok_or(DeploymentError::MissingOption(option))
}

fn parse_loopback_listener(
    value: &str,
    option: &'static str,
) -> Result<SocketAddr, DeploymentError> {
    let listener = value
        .parse::<SocketAddr>()
        .map_err(|_| DeploymentError::InvalidListener(option))?;
    if listener.port() == 0 || !listener.ip().is_loopback() {
        return Err(DeploymentError::InvalidListener(option));
    }
    Ok(listener)
}

fn parse_absolute_directory(value: &str, option: &'static str) -> Result<PathBuf, DeploymentError> {
    let path = PathBuf::from(value);
    if !is_clean_absolute_path(&path) {
        return Err(DeploymentError::InvalidPath(option));
    }
    Ok(path)
}

fn is_clean_absolute_path(path: &Path) -> bool {
    path.is_absolute()
        && path
            .components()
            .all(|component| matches!(component, Component::RootDir | Component::Normal(_)))
}

fn ensure_direct_directory(path: &Path, error: DeploymentError) -> Result<(), DeploymentError> {
    let metadata = fs::symlink_metadata(path).map_err(|_| error.clone())?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(error);
    }
    Ok(())
}

fn ensure_owned_backup_directory(path: &Path) -> Result<(), DeploymentError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            Err(DeploymentError::BackupUnavailable)
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir(path).map_err(|_| DeploymentError::BackupUnavailable)
        }
        Err(_) => Err(DeploymentError::BackupUnavailable),
    }
}

fn load_management_key(directory: &Path) -> Result<ManagementKey, DeploymentError> {
    let value = load_text_credential(directory, MANAGEMENT_KEY_CREDENTIAL)?;
    ManagementKey::try_new(value)
        .map_err(|_| DeploymentError::InvalidCredential(MANAGEMENT_KEY_CREDENTIAL))
}

fn load_management_csrf(directory: &Path) -> Result<ManagementCsrfToken, DeploymentError> {
    let value = load_text_credential(directory, MANAGEMENT_CSRF_CREDENTIAL)?;
    ManagementCsrfToken::try_new(value)
        .map_err(|_| DeploymentError::InvalidCredential(MANAGEMENT_CSRF_CREDENTIAL))
}

fn load_text_credential(directory: &Path, name: &'static str) -> Result<String, DeploymentError> {
    let mut bytes = read_credential_file(directory, name, MAX_TEXT_CREDENTIAL_BYTES)?;
    let value = match String::from_utf8(std::mem::take(&mut *bytes)) {
        Ok(value) => value,
        Err(error) => {
            let mut rejected = error.into_bytes();
            rejected.zeroize();
            return Err(DeploymentError::InvalidCredential(name));
        }
    };
    if value.is_empty() {
        let mut value = value;
        value.zeroize();
        return Err(DeploymentError::InvalidCredential(name));
    }
    Ok(value)
}

pub(crate) fn load_master_key(directory: &Path) -> Result<MasterKey, DeploymentError> {
    let mut bytes = read_credential_file(directory, MASTER_KEY_CREDENTIAL, KEY_BYTES)?;
    let key = MasterKey::try_from_bytes(&bytes)
        .map_err(|_| DeploymentError::InvalidCredential(MASTER_KEY_CREDENTIAL));
    bytes.zeroize();
    key
}

fn load_master_key_ring(command: &ServeCommand) -> Result<MasterKeyRing, DeploymentError> {
    if let Some((directory, active)) = &command.master_keys {
        return MasterKeyRing::load_from_directory(directory, *active)
            .map_err(|_| DeploymentError::InvalidCredential("master-key-ring"));
    }
    let version = KeyVersion::try_new(1).map_err(|_| DeploymentError::RuntimeUnavailable)?;
    MasterKeyRing::try_new(
        version,
        [(version, load_master_key(&command.credentials_directory)?)],
    )
    .map_err(|_| DeploymentError::InvalidCredential(MASTER_KEY_CREDENTIAL))
}

fn load_backup_key(directory: &Path) -> Result<BackupKey, DeploymentError> {
    let mut bytes = read_credential_file(directory, BACKUP_KEY_CREDENTIAL, KEY_BYTES)?;
    let key = BackupKey::try_from_bytes(&bytes)
        .map_err(|_| DeploymentError::InvalidCredential(BACKUP_KEY_CREDENTIAL));
    bytes.zeroize();
    key
}

fn read_credential_file(
    directory: &Path,
    name: &'static str,
    maximum_bytes: usize,
) -> Result<Zeroizing<Vec<u8>>, DeploymentError> {
    let path = directory.join(name);
    let metadata =
        fs::symlink_metadata(&path).map_err(|_| DeploymentError::InvalidCredential(name))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(DeploymentError::InvalidCredential(name));
    }
    let mut file =
        open_regular_file(&path).map_err(|_| DeploymentError::InvalidCredential(name))?;
    let mut bytes = Zeroizing::new(Vec::with_capacity(maximum_bytes.saturating_add(1)));
    file.by_ref()
        .take(u64::try_from(maximum_bytes.saturating_add(1)).unwrap_or(u64::MAX))
        .read_to_end(&mut bytes)
        .map_err(|_| DeploymentError::InvalidCredential(name))?;
    if bytes.is_empty() || bytes.len() > maximum_bytes {
        return Err(DeploymentError::InvalidCredential(name));
    }
    Ok(bytes)
}

fn open_regular_file(path: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    options.custom_flags(libc::O_NOFOLLOW);
    options.open(path)
}

fn management_origin(listener: SocketAddr) -> Result<ManagementOrigin, DeploymentError> {
    let value = match listener {
        SocketAddr::V4(address) => format!("http://{}:{}", address.ip(), address.port()),
        SocketAddr::V6(address) => format!("http://[{}]:{}", address.ip(), address.port()),
    };
    ManagementOrigin::try_new(value).map_err(|_| DeploymentError::RuntimeUnavailable)
}

/// Safe failures exposed by the deployment process without a path, address, or secret value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum DeploymentError {
    /// The command shape was not a supported `serve` invocation.
    Usage,
    /// A required named option was absent.
    MissingOption(&'static str),
    /// An option omitted its separate value.
    MissingValue,
    /// An option was supplied more than once.
    DuplicateOption,
    /// An unknown option remained after strict parsing.
    UnexpectedOption,
    /// A listener was malformed, unspecified, non-loopback, or used port zero.
    InvalidListener(&'static str),
    /// The explicit reverse-proxy browser origin was not a canonical HTTPS origin.
    InvalidManagementOrigin,
    /// A state or credential directory path was not a clean absolute path.
    InvalidPath(&'static str),
    /// The two listener values were identical.
    IdenticalListeners,
    /// The optional Web proxy was not an admitted local-DNS SOCKS5 endpoint.
    InvalidProxy(&'static str),
    /// The optional local `FlareSolverr` port was not a non-zero TCP port.
    InvalidPort(&'static str),
    /// Background Provider tasks were neither explicitly enabled nor disabled.
    InvalidBackgroundProviderTasks,
    /// The active Master Key version was not a canonical positive u32.
    InvalidMasterKeyVersion,
    /// The systemd-owned state directory could not be admitted.
    StateDirectoryUnavailable,
    /// The systemd credential directory could not be admitted.
    CredentialDirectoryUnavailable,
    /// One named credential could not be read or validated.
    InvalidCredential(&'static str),
    /// The control-plane database could not be opened safely.
    ControlPlaneUnavailable,
    /// The fixed backup staging or restore boundary was unavailable.
    BackupUnavailable,
    /// A listener or process-runtime dependency became unavailable.
    RuntimeUnavailable,
    /// The data loopback listener could not bind.
    DataListenerUnavailable,
    /// The management loopback listener could not bind.
    ManagementListenerUnavailable,
    /// The durable event log did not confirm its final flush inside the bounded stop window.
    EventLogFlushIncomplete,
    BillingWorkerStopIncomplete,
    MaintenanceStopIncomplete,
}

impl fmt::Display for DeploymentError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage => formatter.write_str("invalid serve command; pass --help for usage"),
            Self::MissingOption(option) => {
                write!(formatter, "required option is missing: {option}")
            }
            Self::MissingValue => formatter.write_str("an option requires a value"),
            Self::DuplicateOption => formatter.write_str("an option was supplied more than once"),
            Self::UnexpectedOption => formatter.write_str("an option is not valid for serve"),
            Self::InvalidListener(option) => {
                write!(formatter, "invalid loopback listener for {option}")
            }
            Self::InvalidManagementOrigin => {
                formatter.write_str("--management-origin requires one canonical HTTPS origin")
            }
            Self::InvalidPath(option) => {
                write!(formatter, "invalid absolute directory for {option}")
            }
            Self::IdenticalListeners => {
                formatter.write_str("data and management listeners must differ")
            }
            Self::InvalidProxy(option) => {
                write!(formatter, "invalid SOCKS5 proxy for {option}")
            }
            Self::InvalidPort(option) => write!(formatter, "invalid TCP port for {option}"),
            Self::InvalidBackgroundProviderTasks => {
                formatter.write_str("--background-provider-tasks requires enabled or disabled")
            }
            Self::InvalidMasterKeyVersion => {
                formatter.write_str("invalid active master key version")
            }
            Self::StateDirectoryUnavailable => {
                formatter.write_str("state directory is unavailable")
            }
            Self::CredentialDirectoryUnavailable => {
                formatter.write_str("credential directory is unavailable")
            }
            Self::InvalidCredential(name) => {
                write!(formatter, "credential is unavailable or invalid: {name}")
            }
            Self::ControlPlaneUnavailable => {
                formatter.write_str("control-plane state is unavailable")
            }
            Self::BackupUnavailable => formatter.write_str("backup boundary is unavailable"),
            Self::RuntimeUnavailable => formatter.write_str("gateway runtime is unavailable"),
            Self::DataListenerUnavailable => formatter.write_str("data listener is unavailable"),
            Self::ManagementListenerUnavailable => {
                formatter.write_str("management listener is unavailable")
            }
            Self::MaintenanceStopIncomplete => {
                formatter.write_str("stored data maintenance stop incomplete")
            }
            Self::BillingWorkerStopIncomplete => formatter
                .write_str("billing worker stop incomplete; durable source resumes on restart"),
            Self::EventLogFlushIncomplete => {
                formatter.write_str("gateway event log flush did not complete")
            }
        }
    }
}

impl std::error::Error for DeploymentError {}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::{Path, PathBuf},
        sync::atomic::{AtomicU64, Ordering},
        time::{SystemTime, UNIX_EPOCH},
    };

    use super::{
        BACKUP_DIRECTORY, DeploymentError, build_application_state, parse, read_credential_file,
    };
    use gateway_upstream::UpstreamProxy;

    struct TemporaryDirectory(PathBuf);

    static TEMPORARY_DIRECTORY_SEQUENCE: AtomicU64 = AtomicU64::new(0);

    impl TemporaryDirectory {
        fn new() -> Result<Self, Box<dyn std::error::Error>> {
            let suffix = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
            let sequence = TEMPORARY_DIRECTORY_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "cpa-rust-gateway-p12-02-{suffix}-{}-{sequence}",
                std::process::id(),
            ));
            fs::create_dir(&path)?;
            Ok(Self(path))
        }

        fn join(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TemporaryDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn kimi_check_rejects_unmarked_state_before_loading_credentials()
    -> Result<(), Box<dyn std::error::Error>> {
        let state = TemporaryDirectory::new()?;
        let credentials = TemporaryDirectory::new()?;
        let command = command(state.path(), credentials.path())?;
        for marker in [None, Some("not-an-isolated-copy\n")] {
            if let Some(contents) = marker {
                fs::write(state.join("catalog-check.marker"), contents)?;
            }
            assert!(matches!(
                super::check_catalog(
                    &command,
                    "kimi-endpoint".into(),
                    "kimi-account".into(),
                    true
                ),
                Err(DeploymentError::StateDirectoryUnavailable)
            ));
        }
        Ok(())
    }

    fn write_required_credentials(
        directory: &TemporaryDirectory,
    ) -> Result<(), Box<dyn std::error::Error>> {
        fs::write(
            directory.join("management-key"),
            b"mgmt_abcdefghijklmnopqrstuvwxyz0123456789",
        )?;
        fs::write(
            directory.join("management-csrf"),
            b"csrf_abcdefghijklmnopqrstuvwxyz0123456789",
        )?;
        fs::write(directory.join("master-key"), [0xA1; 32])?;
        fs::write(directory.join("backup-key"), [0xB2; 32])?;
        fs::write(directory.join("client-key-pepper"), [0xC3; 32])?;
        fs::write(directory.join("grok-build-cache-key"), [0xD4; 32])?;
        Ok(())
    }

    #[test]
    fn serve_master_key_configuration_is_explicit_and_legacy_compatible()
    -> Result<(), Box<dyn std::error::Error>> {
        let state = TemporaryDirectory::new()?;
        let credentials = TemporaryDirectory::new()?;
        let directory = TemporaryDirectory::new()?;
        write_required_credentials(&credentials)?;
        let legacy = command(state.path(), credentials.path())?;
        assert_eq!(
            super::load_master_key_ring(&legacy)?
                .active_key_version()
                .get(),
            1
        );
        fs::write(directory.join("1.key"), [0xA1; 32])?;
        fs::write(directory.join("2.key"), [0xE5; 32])?;
        fs::remove_file(credentials.join("master-key"))?;
        let mut options = std::collections::BTreeMap::from([
            (
                "--master-key-dir".to_owned(),
                directory.path().display().to_string(),
            ),
            ("--active-master-key-version".to_owned(), "2".to_owned()),
        ]);
        let mut versioned = legacy;
        versioned.master_keys = super::parse_master_keys(&mut options)?;
        assert!(options.is_empty());
        assert_eq!(
            super::load_master_key_ring(&versioned)?
                .active_key_version()
                .get(),
            2
        );
        fs::remove_file(directory.join("2.key"))?;
        assert!(super::load_master_key_ring(&versioned).is_err());
        for active in ["0", "-1", "01", "+1", "4294967296", "invalid"] {
            let mut options = std::collections::BTreeMap::from([
                (
                    "--master-key-dir".to_owned(),
                    directory.path().display().to_string(),
                ),
                ("--active-master-key-version".to_owned(), active.to_owned()),
            ]);
            assert_eq!(
                super::parse_master_keys(&mut options),
                Err(DeploymentError::InvalidMasterKeyVersion)
            );
        }
        for option in ["--master-key-dir", "--active-master-key-version"] {
            let mut options =
                std::collections::BTreeMap::from([(option.to_owned(), "2".to_owned())]);
            assert!(matches!(
                super::parse_master_keys(&mut options),
                Err(DeploymentError::MissingOption(_))
            ));
        }
        Ok(())
    }

    fn command(state: &Path, credentials: &Path) -> Result<super::ServeCommand, DeploymentError> {
        parse(vec![
            "--data-listen".to_owned(),
            "127.0.0.1:18180".to_owned(),
            "--management-listen".to_owned(),
            "127.0.0.1:18181".to_owned(),
            "--state-dir".to_owned(),
            state.display().to_string(),
            "--credential-dir".to_owned(),
            credentials.display().to_string(),
        ])
    }

    #[test]
    fn serve_parser_accepts_only_explicit_background_provider_task_modes()
    -> Result<(), Box<dyn std::error::Error>> {
        let state = TemporaryDirectory::new()?;
        let credentials = TemporaryDirectory::new()?;
        let arguments = |mode: &str| {
            vec![
                "--data-listen".to_owned(),
                "127.0.0.1:18180".to_owned(),
                "--management-listen".to_owned(),
                "127.0.0.1:18181".to_owned(),
                "--state-dir".to_owned(),
                state.path().display().to_string(),
                "--credential-dir".to_owned(),
                credentials.path().display().to_string(),
                "--background-provider-tasks".to_owned(),
                mode.to_owned(),
            ]
        };
        assert!(command(state.path(), credentials.path()).is_ok());
        for mode in ["enabled", "disabled"] {
            assert!(parse(arguments(mode)).is_ok(), "{mode}");
        }
        for mode in ["", "false", "Disabled", "unknown"] {
            assert!(parse(arguments(mode)).is_err(), "{mode}");
        }
        Ok(())
    }

    #[test]
    fn serve_parser_accepts_only_distinct_loopback_listeners_and_clean_directories()
    -> Result<(), Box<dyn std::error::Error>> {
        let state = TemporaryDirectory::new()?;
        let credentials = TemporaryDirectory::new()?;
        assert!(command(state.path(), credentials.path()).is_ok());

        let public = parse(vec![
            "--data-listen".to_owned(),
            "0.0.0.0:18180".to_owned(),
            "--management-listen".to_owned(),
            "127.0.0.1:18181".to_owned(),
            "--state-dir".to_owned(),
            state.path().display().to_string(),
            "--credential-dir".to_owned(),
            credentials.path().display().to_string(),
        ]);
        assert!(matches!(
            public,
            Err(DeploymentError::InvalidListener("--data-listen"))
        ));

        let duplicate = parse(vec![
            "--data-listen".to_owned(),
            "127.0.0.1:18180".to_owned(),
            "--management-listen".to_owned(),
            "127.0.0.1:18180".to_owned(),
            "--state-dir".to_owned(),
            state.path().display().to_string(),
            "--credential-dir".to_owned(),
            credentials.path().display().to_string(),
        ]);
        assert!(matches!(
            duplicate,
            Err(DeploymentError::IdenticalListeners)
        ));
        Ok(())
    }

    #[test]
    fn serve_parser_accepts_only_an_explicit_canonical_https_browser_origin()
    -> Result<(), Box<dyn std::error::Error>> {
        let arguments = || {
            vec![
                "--data-listen".to_owned(),
                "127.0.0.1:18180".to_owned(),
                "--management-listen".to_owned(),
                "127.0.0.1:18181".to_owned(),
                "--state-dir".to_owned(),
                "/tmp/prism-origin-state".to_owned(),
                "--credential-dir".to_owned(),
                "/tmp/prism-origin-credentials".to_owned(),
            ]
        };
        assert_eq!(
            parse(arguments())?.management_browser_origin.as_str(),
            "http://127.0.0.1:18181"
        );
        let mut https = arguments();
        https.extend([
            "--management-origin".to_owned(),
            "https://console.example.test".to_owned(),
        ]);
        assert_eq!(
            parse(https)?.management_browser_origin.as_str(),
            "https://console.example.test"
        );
        for value in [
            "http://console.example.test",
            "https://console.example.test/",
            "https://console.example.test/admin-ui/",
            "https://console.example.test?key=value",
            "https://console.example.test#fragment",
            "https://user:password@console.example.test",
            "https://console.example.test,https://other.example.test",
            "*",
        ] {
            let mut invalid = arguments();
            invalid.extend(["--management-origin".to_owned(), value.to_owned()]);
            assert!(matches!(
                parse(invalid),
                Err(DeploymentError::InvalidManagementOrigin)
            ));
        }
        Ok(())
    }

    #[actix_web::test]
    async fn configured_https_origin_keeps_key_csrf_and_actual_peer_admission()
    -> Result<(), Box<dyn std::error::Error>> {
        use gateway_http_actix::management_security::{ManagementOrigin, configure_management};

        let state = TemporaryDirectory::new()?;
        let credentials = TemporaryDirectory::new()?;
        write_required_credentials(&credentials)?;
        let mut command = command(state.path(), credentials.path())?;
        command.management_browser_origin =
            ManagementOrigin::try_new("https://console.example.test")?;
        let application = build_application_state(&command)?;
        let app = actix_web::test::init_service(
            actix_web::App::new()
                .app_data(actix_web::web::Data::new(application.security.clone()))
                .configure(|config| {
                    configure_management(config, |routes| {
                        routes.route(
                            "/origin-check",
                            actix_web::web::post()
                                .to(|| async { actix_web::HttpResponse::NoContent().finish() }),
                        );
                    });
                }),
        )
        .await;
        for (origin, csrf, valid_key, local_peer, expected) in [
            (Some("https://console.example.test"), true, true, true, 204),
            (Some("https://console.example.test"), false, true, true, 404),
            (
                Some("https://untrusted.example.test"),
                true,
                true,
                true,
                404,
            ),
            (Some("http://127.0.0.1:18181"), true, true, true, 404),
            (Some("https://console.example.test"), true, false, true, 404),
            (Some("https://console.example.test"), true, true, false, 404),
            (None, false, true, true, 204),
        ] {
            let peer = if local_peer {
                [127, 0, 0, 1]
            } else {
                [203, 0, 113, 1]
            };
            let mut request = actix_web::test::TestRequest::post()
                .uri("/admin/origin-check")
                .peer_addr(std::net::SocketAddr::from((peer, 12345)))
                .insert_header(("x-forwarded-for", "127.0.0.1"))
                .insert_header(("x-forwarded-host", "console.example.test"))
                .insert_header(("x-forwarded-proto", "https"))
                .insert_header((
                    "x-management-key",
                    if valid_key {
                        "mgmt_abcdefghijklmnopqrstuvwxyz0123456789"
                    } else {
                        "mgmt_wrong_abcdefghijklmnopqrstuvwxyz0123456789"
                    },
                ));
            if let Some(origin) = origin {
                request = request.insert_header(("origin", origin));
            }
            if csrf {
                request = request.insert_header((
                    "x-management-csrf-token",
                    "csrf_abcdefghijklmnopqrstuvwxyz0123456789",
                ));
            }
            let response = actix_web::test::call_service(&app, request.to_request()).await;
            assert_eq!(response.status().as_u16(), expected);
        }
        Ok(())
    }

    #[test]
    fn serve_parser_accepts_only_explicit_local_dns_socks5_for_grok_web()
    -> Result<(), Box<dyn std::error::Error>> {
        let state = TemporaryDirectory::new()?;
        let credentials = TemporaryDirectory::new()?;
        let base = || {
            vec![
                "--data-listen".to_owned(),
                "127.0.0.1:18180".to_owned(),
                "--management-listen".to_owned(),
                "127.0.0.1:18181".to_owned(),
                "--state-dir".to_owned(),
                state.path().display().to_string(),
                "--credential-dir".to_owned(),
                credentials.path().display().to_string(),
                "--grok-web-proxy".to_owned(),
            ]
        };

        let mut socks = base();
        socks.push("socks5://127.0.0.1:19081".to_owned());
        assert!(parse(socks)?.grok_web_proxy.is_some());

        for rejected in [
            "http://127.0.0.1:19081",
            "socks5h://127.0.0.1:19081",
            "socks5://user@127.0.0.1:19081",
        ] {
            let mut invalid = base();
            invalid.push(rejected.to_owned());
            assert!(matches!(
                parse(invalid),
                Err(DeploymentError::InvalidProxy("--grok-web-proxy"))
            ));
        }
        Ok(())
    }

    #[test]
    fn serve_parser_accepts_an_independent_codex_oauth_proxy()
    -> Result<(), Box<dyn std::error::Error>> {
        let state = TemporaryDirectory::new()?;
        let credentials = TemporaryDirectory::new()?;
        let arguments = vec![
            "--data-listen".to_owned(),
            "127.0.0.1:18180".to_owned(),
            "--management-listen".to_owned(),
            "127.0.0.1:18181".to_owned(),
            "--state-dir".to_owned(),
            state.path().display().to_string(),
            "--credential-dir".to_owned(),
            credentials.path().display().to_string(),
            "--codex-oauth-proxy".to_owned(),
            "socks5://127.0.0.1:19083".to_owned(),
        ];
        assert!(matches!(
            parse(arguments)?.codex_oauth_proxy,
            UpstreamProxy::Socks5(_)
        ));
        Ok(())
    }

    #[test]
    fn serve_parser_accepts_an_independent_flaresolverr_proxy()
    -> Result<(), Box<dyn std::error::Error>> {
        let state = TemporaryDirectory::new()?;
        let credentials = TemporaryDirectory::new()?;
        let arguments = vec![
            "--data-listen".to_owned(),
            "127.0.0.1:18180".to_owned(),
            "--management-listen".to_owned(),
            "127.0.0.1:18181".to_owned(),
            "--state-dir".to_owned(),
            state.path().display().to_string(),
            "--credential-dir".to_owned(),
            credentials.path().display().to_string(),
            "--grok-web-flaresolverr-proxy".to_owned(),
            "socks5://172.17.0.1:19082".to_owned(),
        ];
        assert!(parse(arguments)?.grok_web_flaresolverr_proxy.is_some());
        Ok(())
    }

    #[test]
    fn serve_parser_accepts_a_nonzero_flaresolverr_port() -> Result<(), Box<dyn std::error::Error>>
    {
        let state = TemporaryDirectory::new()?;
        let credentials = TemporaryDirectory::new()?;
        let arguments = vec![
            "--data-listen".to_owned(),
            "127.0.0.1:18180".to_owned(),
            "--management-listen".to_owned(),
            "127.0.0.1:18181".to_owned(),
            "--state-dir".to_owned(),
            state.path().display().to_string(),
            "--credential-dir".to_owned(),
            credentials.path().display().to_string(),
            "--grok-web-flaresolverr-port".to_owned(),
            "8192".to_owned(),
        ];
        assert_eq!(parse(arguments)?.grok_web_flaresolverr_port, 8192);
        Ok(())
    }

    #[test]
    fn service_composition_uses_only_required_direct_credentials()
    -> Result<(), Box<dyn std::error::Error>> {
        let state = TemporaryDirectory::new()?;
        let credentials = TemporaryDirectory::new()?;
        write_required_credentials(&credentials)?;
        let application = build_application_state(&command(state.path(), credentials.path())?)?;
        drop(application);

        assert!(state.join("control.sqlite3").is_file());
        assert!(state.join(BACKUP_DIRECTORY).is_dir());
        assert!(!state.join("restore-target.sqlite3").exists());
        Ok(())
    }

    #[test]
    fn serve_event_writer_flushes_and_exits_when_the_composition_drops()
    -> Result<(), Box<dyn std::error::Error>> {
        let state = TemporaryDirectory::new()?;
        let credentials = TemporaryDirectory::new()?;
        write_required_credentials(&credentials)?;
        let application = build_application_state(&command(state.path(), credentials.path())?)?;
        let super::ApplicationState {
            data,
            reload,
            security,
            resources,
            lifecycle,
            backup,
            observability,
            event_writer,
            credential_refresh_worker: _,
            model_catalog_worker: _,
            billing_processing: _,
        } = application;
        drop((
            data,
            reload,
            security,
            resources,
            lifecycle,
            backup,
            observability,
        ));

        let metrics = actix_web::rt::System::new().block_on(event_writer.run());
        assert_eq!(metrics.pending_required, 0);
        assert_eq!(metrics.required_events_committed, 0);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn credential_reader_rejects_symbolic_links() -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::fs::symlink;

        let directory = TemporaryDirectory::new()?;
        let outside = directory.join("outside");
        fs::write(&outside, b"not a credential")?;
        symlink(&outside, directory.join("management-key"))?;
        assert!(matches!(
            read_credential_file(directory.path(), "management-key", 512),
            Err(DeploymentError::InvalidCredential("management-key"))
        ));
        Ok(())
    }
}
