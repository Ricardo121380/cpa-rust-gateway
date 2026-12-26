//! Managed resources remain visible before any runtime binding exists.
#![deny(unsafe_code)]
use actix_web::{App, http::StatusCode, test, web};
use gateway_control::{
    control_plane_service::credential_associated_data,
    management_mutation_service::{
        ManagementMutationService, MasterKey, MasterKeyRing, SecretStore,
    },
};
use gateway_core::{CredentialId, EndpointId, UpstreamId};
use gateway_http_actix::{
    management_resources::{ManagementResourceHttpState, configure_management_resources},
    management_security::{
        MANAGEMENT_KEY_HEADER, ManagementBrowserPolicy, ManagementHttpState, ManagementKey,
        ManagementNetworkPolicy,
    },
};
use gateway_store::{
    control_plane::{
        ConfigVersion, ConfigVersionId, ConfigVersionStatus, ControlPlaneConfiguration,
        CredentialConfiguration, CredentialStatus, EndpointConfiguration, EndpointTransport,
        SqliteControlPlaneRepository, UpstreamConfiguration,
    },
    secret_store::KeyVersion,
};
use serde_json::Value;
use std::{
    error::Error,
    net::SocketAddr,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

type TestResult = Result<(), Box<dyn Error>>;

#[path = "managed_resource_inventory/antigravity.rs"]
mod antigravity;
#[path = "managed_resource_inventory/binding_lifecycle.rs"]
mod binding_lifecycle;
#[path = "managed_resource_inventory/channel_presets.rs"]
mod channel_presets;

#[path = "managed_resource_inventory/device_commit_loss.rs"]
mod device_commit_loss;
#[path = "managed_resource_inventory/native_deletion_impact.rs"]
mod native_deletion_impact;
#[path = "managed_resource_inventory/oauth_identity_matrix.rs"]
mod oauth_identity_matrix;

#[actix_web::test]
async fn saved_catalog_models_are_bounded_target_local_and_revision_guarded() -> TestResult {
    let (file, state) = fixture(false)?;
    let db = gateway_store::open(&file.0)?;
    for (endpoint, credential) in [
        ("endpoint-owner-a", "account-000"),
        ("endpoint-owner-b", "account-001"),
    ] {
        db.execute(
            "INSERT INTO model_catalog_targets VALUES (?1,?2,?3,1,1000,2000,3000,4000)",
            (VERSION, endpoint, credential),
        )?;
    }
    for i in 0..103 {
        db.execute("INSERT INTO model_catalog_models VALUES (?1,'endpoint-owner-a','account-000',?2,1,0,NULL,NULL)",(VERSION,format!("model-{i:03}")))?;
    }
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let path = "/admin/catalog/models?endpoint_id=endpoint-owner-a&credential_id=account-000";
    let denied = test::call_service(&app, test::TestRequest::get().uri(path).to_request()).await;
    assert_eq!(denied.status(), StatusCode::NOT_FOUND);
    let first = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri(path)).to_request(),
    )
    .await;
    assert_eq!(first.status(), StatusCode::OK);
    let first: Value = test::read_body_json(first).await;
    assert_eq!(first["items"].as_array().ok_or("items")?.len(), 100);
    assert_eq!(first["items"][0]["model"], "model-000");
    assert_eq!(first["current_model_count"], 103);
    assert_eq!(first["total_count"], 103);
    assert_eq!(first["target"]["expires_at_ms"], 4000); // expired evidence remains readable
    let cursor = first["next_cursor"].as_str().ok_or("cursor")?;
    let next_path = format!("{path}&cursor={cursor}");
    let next: Value = test::read_body_json(
        test::call_service(
            &app,
            authorized(test::TestRequest::get().uri(&next_path)).to_request(),
        )
        .await,
    )
    .await;
    assert_eq!(next["items"].as_array().ok_or("items")?.len(), 3);
    assert_eq!(next["items"][0]["model"], "model-100");
    assert!(next["next_cursor"].is_null());
    for bad in [
        format!("{path}&limit=101"),
        format!("{path}&limit=1&limit=2"),
    ] {
        assert_eq!(
            test::call_service(
                &app,
                authorized(test::TestRequest::get().uri(&bad)).to_request()
            )
            .await
            .status(),
            StatusCode::BAD_REQUEST
        );
    }
    let wrong_target = next_path.replace(
        "endpoint_id=endpoint-owner-a",
        "endpoint_id=endpoint-owner-b",
    );
    assert_eq!(
        test::call_service(
            &app,
            authorized(test::TestRequest::get().uri(&wrong_target)).to_request()
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    let absent = path.replace("credential_id=account-000", "credential_id=account-001");
    assert_eq!(
        test::call_service(
            &app,
            authorized(test::TestRequest::get().uri(&absent)).to_request()
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    let empty: Value = test::read_body_json(
        test::call_service(
            &app,
            authorized(test::TestRequest::get().uri(
                "/admin/catalog/models?endpoint_id=endpoint-owner-b&credential_id=account-001",
            ))
            .to_request(),
        )
        .await,
    )
    .await;
    assert_eq!(empty["items"], serde_json::json!([]));
    let searched: Value = test::read_body_json(
        test::call_service(
            &app,
            authorized(test::TestRequest::get().uri(&format!("{path}&q=model-102"))).to_request(),
        )
        .await,
    )
    .await;
    assert_eq!(searched["items"].as_array().ok_or("items")?.len(), 1);
    db.execute(
        "UPDATE model_catalog_targets SET snapshot_version=2 WHERE endpoint_id='endpoint-owner-a'",
        [],
    )?;
    assert_eq!(
        test::call_service(
            &app,
            authorized(test::TestRequest::get().uri(&next_path)).to_request()
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    db.execute(
        "UPDATE model_catalog_targets SET snapshot_version=1 WHERE endpoint_id='endpoint-owner-a'",
        [],
    )?;
    db.execute(
        "UPDATE config_versions SET revision=revision+1 WHERE id=?1",
        [VERSION],
    )?;
    assert_eq!(
        test::call_service(
            &app,
            authorized(test::TestRequest::get().uri(&next_path)).to_request()
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    Ok(())
}

#[actix_web::test]
async fn deleting_provider_clears_only_its_current_catalog_targets() -> TestResult {
    let (file, state) = fixture(false)?;
    let db = gateway_store::open(&file.0)?;
    for (owner, account) in [("owner-a", "account-000"), ("owner-b", "account-001")] {
        db.execute(
            "INSERT INTO model_catalog_targets VALUES (?1,?2,?3,1,1000,2000,3000,4000)",
            (VERSION, format!("endpoint-{owner}"), account),
        )?;
        db.execute(
            "INSERT INTO model_catalog_models VALUES (?1,?2,?3,'known-model',1,0,NULL,NULL)",
            (VERSION, format!("endpoint-{owner}"), account),
        )?;
    }
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::delete().uri("/admin/upstreams/owner-a"))
            .insert_header(("If-Match", "rev-0"))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let remaining: String =
        db.query_row("SELECT endpoint_id FROM model_catalog_targets", [], |row| {
            row.get(0)
        })?;
    assert_eq!(remaining, "endpoint-owner-b");
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM model_catalog_models", [], |row| row
            .get::<_, i64>(
            0
        ))?,
        1
    );
    Ok(())
}

#[actix_web::test]
async fn system_information_is_authenticated_and_contains_only_explicit_build_fields() -> TestResult
{
    use gateway_http_actix::management_resources::ManagementSystemInformation;
    let (_file, state) = fixture(false)?;
    let state = state.with_system_information(ManagementSystemInformation {
        version: "0.1.0",
        build_revision: "development",
        build_target: "development",
        rust_version: "development",
        schema_version: gateway_store::CURRENT_SCHEMA_VERSION,
    });
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let response = test::call_service(
        &app,
        test::TestRequest::get().uri("/admin/system").to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri("/admin/system")).to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = test::read_body_json(response).await;
    assert_eq!(body["configuration_application"], "live");
    assert_eq!(
        body["build"]["schema_version"],
        gateway_store::CURRENT_SCHEMA_VERSION
    );
    assert_eq!(body["build"].as_object().ok_or("build")?.len(), 5);
    assert!(body["uptime_seconds"].is_u64());
    assert!(
        body["accepting_requests"].is_null(),
        "a facade without a runtime observer must not claim readiness"
    );
    assert!(!body.to_string().contains("inventory-secret"));
    Ok(())
}
struct SessionIdentityFixture(std::sync::Arc<std::sync::atomic::AtomicUsize>);
struct RefusedSessionIdentity;
impl provider_grok::GrokSessionIdentityTransport for RefusedSessionIdentity {
    fn fetch(
        &self,
        _: provider_grok::GrokSessionIdentityRequest,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<
                    Output = Result<
                        gateway_store::account_identity::AccountIdentity,
                        provider_grok::GrokSessionIdentityError,
                    >,
                > + Send
                + '_,
        >,
    > {
        Box::pin(async { Err(provider_grok::GrokSessionIdentityError::Forbidden) })
    }
}
impl provider_grok::GrokSessionIdentityTransport for SessionIdentityFixture {
    fn fetch(
        &self,
        request: provider_grok::GrokSessionIdentityRequest,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<
                    Output = Result<
                        gateway_store::account_identity::AccountIdentity,
                        provider_grok::GrokSessionIdentityError,
                    >,
                > + Send
                + '_,
        >,
    > {
        assert!(request.cookie().contains("synthetic-"));
        self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let different = request.cookie().contains("another-user");
        Box::pin(async move {
            provider_grok::parse_grok_session_identity(if different {
                br#"{"status":"authenticated","session":{"email":"different@example.test"}}"#
            } else {
                br#"{"status":"authenticated","session":{"userId":"fixture-subject","email":"sso.member@example.test"}}"#
            })
        })
    }
}
const KEY: &str = "mgmt_0123456789abcdefghijklmnopqrstuvwxyz";
const VERSION: &str = "inventory-draft";
static NEXT_FILE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
struct Database(PathBuf);
impl Drop for Database {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        for suffix in ["-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", self.0.display()));
        }
    }
}

fn fixture(active: bool) -> Result<(Database, ManagementResourceHttpState), Box<dyn Error>> {
    fixture_with_workflow(
        active,
        Box::new(gateway_http_actix::management_resources::CodexOAuthManagementWorkflow::new()),
    )
}

fn fixture_with_valid_codex(
    active: bool,
) -> Result<(Database, ManagementResourceHttpState), Box<dyn Error>> {
    fixture_with_workflow_inner(
        active,
        Box::new(gateway_http_actix::management_resources::CodexOAuthManagementWorkflow::new()),
        true,
    )
}

fn fixture_with_workflow(
    active: bool,
    workflow: Box<dyn gateway_http_actix::management_resources::ManagementEndpointWorkflow>,
) -> Result<(Database, ManagementResourceHttpState), Box<dyn Error>> {
    fixture_with_workflow_inner(active, workflow, false)
}

fn fixture_with_workflow_inner(
    active: bool,
    workflow: Box<dyn gateway_http_actix::management_resources::ManagementEndpointWorkflow>,
    valid_first_codex: bool,
) -> Result<(Database, ManagementResourceHttpState), Box<dyn Error>> {
    let name = format!(
        "prism-inventory-{}-{}-{}.sqlite3",
        std::process::id(),
        NEXT_FILE.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    );
    let file = Database(std::env::temp_dir().join(name));
    let mut repository = SqliteControlPlaneRepository::open(&file.0)?;
    let key_version = KeyVersion::try_new(1)?;
    let store = SecretStore::new(MasterKeyRing::try_new(
        key_version,
        [(key_version, MasterKey::try_from_bytes([0x51; 32])?)],
    )?);
    let version = ConfigVersionId::try_new(VERSION)?;
    let mut configuration = ControlPlaneConfiguration::new(ConfigVersion {
        id: version.clone(),
        parent_id: None,
        status: ConfigVersionStatus::Draft,
        revision: 0,
        created_at_ms: 1,
        description: "inventory".to_owned(),
    });
    for owner in ["owner-a", "owner-b"] {
        configuration.upstreams.push(UpstreamConfiguration {
            id: UpstreamId::try_new(owner)?,
            name: owner.to_owned(),
            kind: "openai-compatible".to_owned(),
            enabled: true,
            tags_json: "[]".to_owned(),
            egress_policy_id: None,
        });
        configuration.endpoints.push(EndpointConfiguration {
            request_policy: gateway_core::request_policy::RequestPolicy::default(),
            id: EndpointId::try_new(format!("endpoint-{owner}"))?,
            upstream_id: UpstreamId::try_new(owner)?,
            adapter_id: "openai-compatible.responses".to_owned(),
            api_format: "openai/responses".to_owned(),
            base_url: "https://example.test".to_owned(),
            inference_path: "/v1/responses".to_owned(),
            models_path: None,
            transport: EndpointTransport::Http,
            enabled: true,
        });
    }
    for index in 0..250 {
        let id = CredentialId::try_new(format!("account-{index:03}"))?;
        let upstream_id = UpstreamId::try_new(if index % 2 == 0 { "owner-a" } else { "owner-b" })?;
        let aad = credential_associated_data(&version, &id, &upstream_id)?;
        let initial_secret: &[u8] = if valid_first_codex && index == 0 {
            br#"{"kind":"codex_oauth","access_token":"inventory-access","refresh_token":"inventory-refresh","expires_at_ms":4102444800000,"account_id":"inventory-account","email":"owner@example.test"}"#
        } else if index == 0 {
            br#"{"email":"owner@example.test","access_token":"inventory-secret-must-not-leak","sub":"opaque-subject"}"#
        } else {
            b"inventory-secret-must-not-leak"
        };
        configuration.credentials.push(CredentialConfiguration {
            id,
            upstream_id,
            kind: if valid_first_codex && index == 0 {
                "oauth_json"
            } else {
                "bearer"
            }
            .to_owned(),
            encrypted_secret: store.seal(initial_secret, &aad)?,
            status: if index % 2 == 0 {
                CredentialStatus::Active
            } else {
                CredentialStatus::Disabled
            },
            revision: 0,
        });
    }
    repository.write_configuration(&configuration)?;
    if active {
        repository.activate_version(&version)?;
    }
    let native =
        gateway_http_actix::management_resources::native_accounts::NativeAccountManagement::new(
            std::sync::Arc::new(provider_grok::GrokAccountPoolStore::try_open(
                &file.0,
                store.clone(),
            )?),
        )?;
    let history = std::sync::Arc::new(gateway_store::quota_history::QuotaHistoryStore::open(
        &file.0,
    )?);
    Ok((
        file,
        ManagementResourceHttpState::with_workflow(
            ManagementMutationService::new(repository, store),
            workflow,
        )
        .with_native_accounts(native)
        .with_quota_history(history),
    ))
}

fn security() -> Result<ManagementHttpState, Box<dyn Error>> {
    Ok(ManagementHttpState::new(
        ManagementKey::try_new(KEY)?,
        ManagementNetworkPolicy::LoopbackOnly,
        ManagementBrowserPolicy::DenyBrowserOrigins,
    )?)
}
fn authorized(request: test::TestRequest) -> test::TestRequest {
    request
        .peer_addr(SocketAddr::from(([127, 0, 0, 1], 41001)))
        .insert_header((MANAGEMENT_KEY_HEADER, KEY))
        .insert_header(("X-Config-Version", VERSION))
}

struct RuntimeApplyFixture(std::sync::Arc<std::sync::atomic::AtomicBool>);
impl gateway_http_actix::management_resources::native_accounts::NativeAccountRuntime
    for RuntimeApplyFixture
{
    fn apply(&self, _: Option<(&str, u64)>) -> bool {
        self.0.load(std::sync::atomic::Ordering::Acquire)
    }
}

struct NativeUsageFixture;
impl gateway_http_actix::management_resources::native_accounts::usage::NativeUsageTransport
    for NativeUsageFixture
{
    fn read(&self, _: provider_grok::GrokAccountIdentitySnapshot) -> std::pin::Pin<Box<dyn std::future::Future<Output=Result<gateway_http_actix::management_resources::account_quota::AccountQuotaObservation,gateway_http_actix::management_resources::native_accounts::usage::NativeUsageError>> + Send + '_>>{
        Box::pin(async {
            Ok(gateway_http_actix::management_resources::account_quota::AccountQuotaObservation::parse("claude", &serde_json::json!({"five_hour":{"utilization":25}}), 100))
        })
    }
}

#[actix_web::test]
#[allow(clippy::too_many_lines)]
async fn native_account_http_actions_are_guarded_audited_and_report_saved_vs_applied() -> TestResult
{
    let (file, resources) = fixture(false)?;
    let version = KeyVersion::try_new(1)?;
    let secrets = SecretStore::new(MasterKeyRing::try_new(
        version,
        [(version, MasterKey::try_from_bytes([0x51; 32])?)],
    )?);
    let ready = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let native =
        gateway_http_actix::management_resources::native_accounts::NativeAccountManagement::new(
            std::sync::Arc::new(provider_grok::GrokAccountPoolStore::try_open(
                &file.0, secrets,
            )?),
        )?
        .with_identity_transport(std::sync::Arc::new(SessionIdentityFixture(
            std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        )))
        .with_runtime(std::sync::Arc::new(RuntimeApplyFixture(ready.clone())))
        .with_usage_transport(std::sync::Arc::new(NativeUsageFixture));
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(resources.with_native_accounts(native)))
            .configure(configure_management_resources),
    )
    .await;
    let imported=test::call_service(&app,authorized(test::TestRequest::post().uri("/admin/native-accounts/import"))
        .set_json(serde_json::json!({"id":"account-actions","channel":"grok.console","secret":"synthetic-session"})).to_request()).await;
    assert_eq!(imported.status(), StatusCode::CREATED);
    let receipt: Value = test::read_body_json(imported).await;
    assert_eq!(receipt["runtime_applied"], false);
    let rows: Value = test::read_body_json(
        test::call_service(
            &app,
            authorized(test::TestRequest::get().uri("/admin/native-accounts")).to_request(),
        )
        .await,
    )
    .await;
    let id = rows["items"][0]["id"].as_str().ok_or("account")?;
    let path = format!("/admin/native-accounts/{id}");
    let quota_path = format!("{path}/usage?revision=0");
    let quota_denied =
        test::call_service(&app, test::TestRequest::get().uri(&quota_path).to_request()).await;
    assert_eq!(quota_denied.status(), StatusCode::NOT_FOUND);
    let quota = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri(&quota_path)).to_request(),
    )
    .await;
    assert_eq!(quota.status(), StatusCode::OK);
    assert_eq!(
        quota
            .headers()
            .get("cache-control")
            .and_then(|v| v.to_str().ok()),
        Some("no-store")
    );
    let observed: Value = test::read_body_json(quota).await;
    assert_eq!(observed["observation"]["windows"][0]["used_percent"], 25.0);
    assert_eq!(observed["error"], Value::Null);

    let denied = test::call_service(
        &app,
        test::TestRequest::patch()
            .uri(&path)
            .set_json(serde_json::json!({"revision":0,"enabled":false}))
            .to_request(),
    )
    .await;
    assert_eq!(denied.status(), StatusCode::NOT_FOUND);
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::patch().uri(&path))
            .set_json(serde_json::json!({"revision":0,"enabled":false}))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let changed: Value = test::read_body_json(response).await;
    assert_eq!(changed["revision"], 1);
    let stale_quota = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri(&quota_path)).to_request(),
    )
    .await;
    assert_eq!(stale_quota.status(), StatusCode::CONFLICT);
    assert_eq!(changed["runtime_applied"], false);
    let stale = test::call_service(
        &app,
        authorized(test::TestRequest::delete().uri(&format!("{path}?revision=0"))).to_request(),
    )
    .await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    ready.store(true, std::sync::atomic::Ordering::Release);
    let applied: Value = test::read_body_json(
        test::call_service(
            &app,
            authorized(test::TestRequest::post().uri("/admin/operations/runtime/apply"))
                .to_request(),
        )
        .await,
    )
    .await;
    assert_eq!(applied["runtime_applied"], true);
    let mismatch = test::call_service(
        &app,
        authorized(test::TestRequest::put().uri(&format!("{path}/credential")))
            .set_json(serde_json::json!({"revision":1,"secret":"synthetic-another-user"}))
            .to_request(),
    )
    .await;
    assert_eq!(mismatch.status(), StatusCode::CONFLICT);
    let update = test::call_service(
        &app,
        authorized(test::TestRequest::put().uri(&format!("{path}/credential")))
            .set_json(serde_json::json!({"revision":1,"secret":"synthetic-updated-session"}))
            .to_request(),
    )
    .await;
    assert_eq!(update.status(), StatusCode::OK);
    let updated: Value = test::read_body_json(update).await;
    assert_eq!(updated["revision"], 2);
    assert_eq!(updated["runtime_applied"], true);
    let remove = test::call_service(
        &app,
        authorized(test::TestRequest::delete().uri(&format!("{path}?revision=2"))).to_request(),
    )
    .await;
    assert_eq!(remove.status(), StatusCode::OK);
    let audit: Value = test::read_body_json(
        test::call_service(
            &app,
            authorized(test::TestRequest::get().uri(&format!("{path}/audit"))).to_request(),
        )
        .await,
    )
    .await;
    assert_eq!(audit.as_array().ok_or("audit")?.len(), 3);
    assert_eq!(audit[0]["action"], "removed");
    assert!(!audit.to_string().contains("synthetic-session"));
    let missing = test::call_service(
        &app,
        authorized(test::TestRequest::delete().uri(&format!("{path}?revision=3"))).to_request(),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    Ok(())
}

#[actix_web::test]
async fn unbound_inventory_is_complete_filtered_bounded_and_secret_free() -> TestResult {
    let (_file, state) = fixture(false)?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let denied = test::call_service(
        &app,
        test::TestRequest::get()
            .uri("/admin/credentials")
            .to_request(),
    )
    .await;
    assert_eq!(denied.status(), StatusCode::NOT_FOUND);
    let mut seen = Vec::new();
    let mut uri = "/admin/credentials?limit=100".to_owned();
    loop {
        let response = test::call_service(
            &app,
            authorized(test::TestRequest::get().uri(&uri)).to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = test::read_body(response).await;
        let text = std::str::from_utf8(&body)?;
        assert!(!text.contains("inventory-secret-must-not-leak") && !text.contains("ciphertext"));
        let value: Value = serde_json::from_slice(&body)?;
        let rows = value["items"].as_array().ok_or("missing items")?;
        assert!(rows.len() <= 100);
        for row in rows {
            assert_eq!(row["binding_count"], 0);
            assert_eq!(row["credential"]["secret_present"], true);
            seen.push(row["credential"]["id"].as_str().ok_or("id")?.to_owned());
        }
        match value["next_cursor"].as_str() {
            Some(cursor) => uri = format!("/admin/credentials?limit=100&cursor={cursor}"),
            None => break,
        }
    }
    assert_eq!(seen.len(), 250);
    assert!(seen.windows(2).all(|items| items[0] < items[1]));
    let filtered = test::call_service(
        &app,
        authorized(
            test::TestRequest::get().uri("/admin/credentials?upstream_id=owner-b&q=account-00"),
        )
        .to_request(),
    )
    .await;
    assert_eq!(filtered.status(), StatusCode::OK);
    let value: Value = test::read_body_json(filtered).await;
    assert_eq!(value["items"].as_array().ok_or("items")?.len(), 5);
    assert!(
        value["items"]
            .as_array()
            .ok_or("items")?
            .iter()
            .all(|row| row["credential"]["status"] == "disabled")
    );
    let endpoints = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri("/admin/endpoints")).to_request(),
    )
    .await;
    assert_eq!(endpoints.status(), StatusCode::OK);
    let value: Value = test::read_body_json(endpoints).await;
    assert_eq!(value["items"].as_array().ok_or("endpoints")?.len(), 2);
    Ok(())
}

#[actix_web::test]
async fn inventory_cursor_rejects_filter_changes_and_same_revision_audit_changes() -> TestResult {
    let (_file, state) = fixture_with_valid_codex(false)?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri("/admin/credentials?limit=1")).to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let first: Value = test::read_body_json(response).await;
    let cursor = first["next_cursor"].as_str().ok_or("cursor")?;
    for uri in [
        format!("/admin/endpoints?cursor={cursor}"),
        format!("/admin/credentials?q=changed&cursor={cursor}"),
    ] {
        let response = test::call_service(
            &app,
            authorized(test::TestRequest::get().uri(&uri)).to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::CONFLICT);
    }
    for uri in [
        "/admin/credentials?limit=101",
        "/admin/credentials?limit=0",
        "/admin/credentials?limit=1&limit=2",
        "/admin/credentials?cursor=!",
    ] {
        let response = test::call_service(
            &app,
            authorized(test::TestRequest::get().uri(uri)).to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
    // Cancellation records resource audit without advancing the graph revision, like active OAuth rotation.
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri("/admin/credentials/account-000/oauth/cancel"))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri(&format!("/admin/credentials?cursor={cursor}")))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri("/admin/credentials?limit=1")).to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let second: Value = test::read_body_json(response).await;
    assert_eq!(first["revision"], second["revision"]);
    assert_ne!(first["observation_version"], second["observation_version"]);
    Ok(())
}

#[actix_web::test]
async fn active_fork_returns_a_complete_draft_without_secret_material() -> TestResult {
    let (file, state) = fixture(true)?;
    let db = gateway_store::open(&file.0)?;
    db.execute("INSERT INTO model_catalog_targets VALUES (?1,'endpoint-owner-a','account-000',7,1000,2000,3000,4000)",[VERSION])?;
    db.execute("INSERT INTO model_catalog_models VALUES (?1,'endpoint-owner-a','account-000','known-model',1,0,NULL,NULL)",[VERSION])?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let path = format!("/admin/config-versions/{VERSION}/fork");
    let response = test::call_service(
        &app,
        authorized(
            test::TestRequest::post()
                .uri(&path)
                .insert_header(("If-Match", "rev-0"))
                .set_json(serde_json::json!({"id":"editable-copy", "description":"edit accounts"})),
        )
        .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let version: Value = test::read_body_json(response).await;
    assert_eq!(version["id"], "editable-copy");
    assert_eq!(version["parent_id"], VERSION);
    assert_eq!(version["status"], "draft");
    assert_eq!(version["revision"], "rev-0");
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri("/admin/credentials?limit=100"))
            .insert_header(("X-Config-Version", "editable-copy"))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = test::read_body(response).await;
    assert!(!std::str::from_utf8(&body)?.contains("inventory-secret-must-not-leak"));
    let copied: Value = serde_json::from_slice(&body)?;
    assert_eq!(copied["items"].as_array().ok_or("items")?.len(), 100);
    assert!(copied["next_cursor"].is_string());
    let copied_deadline: i64 = db.query_row(
        "SELECT expires_at_ms FROM model_catalog_targets WHERE config_version_id='editable-copy'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(
        copied_deadline, 4000,
        "forking must not renew expired evidence"
    );
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::patch().uri("/admin/credentials/account-000/status"))
            .insert_header(("X-Config-Version", "editable-copy"))
            .insert_header(("If-Match", "rev-0"))
            .set_json(serde_json::json!({"status":"disabled","credential_revision":0}))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        db.query_row(
            "SELECT COUNT(*) FROM model_catalog_targets WHERE config_version_id='editable-copy'",
            [],
            |row| row.get::<_, i64>(0)
        )?,
        1
    );
    let response=test::call_service(&app,authorized(test::TestRequest::patch().uri("/admin/credentials/account-000"))
        .insert_header(("X-Config-Version","editable-copy")).insert_header(("If-Match","rev-1"))
        .set_json(serde_json::json!({"id":"account-000","kind":"bearer","status":"disabled","secret":"replacement-synthetic-key"})).to_request()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        db.query_row(
            "SELECT COUNT(*) FROM model_catalog_targets WHERE config_version_id='editable-copy'",
            [],
            |row| row.get::<_, i64>(0)
        )?,
        0,
        "new authorization cannot retain old identity evidence"
    );
    assert_eq!(
        db.query_row(
            "SELECT COUNT(*) FROM model_catalog_targets WHERE config_version_id=?1",
            [VERSION],
            |row| row.get::<_, i64>(0)
        )?,
        1,
        "original observation remains intact"
    );
    let stale = test::call_service(
        &app,
        authorized(
            test::TestRequest::post()
                .uri(&path)
                .insert_header(("If-Match", "rev-99"))
                .set_json(serde_json::json!({"id":"stale-copy", "description":""})),
        )
        .to_request(),
    )
    .await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    Ok(())
}

#[actix_web::test]
async fn forked_credentials_have_independent_oauth_sessions() -> TestResult {
    let (_file, state) = fixture_with_valid_codex(true)?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let fork = test::call_service(
        &app,
        authorized(
            test::TestRequest::post()
                .uri(&format!("/admin/config-versions/{VERSION}/fork"))
                .insert_header(("If-Match", "rev-0"))
                .set_json(serde_json::json!({"id":"oauth-edit", "description":""})),
        )
        .to_request(),
    )
    .await;
    assert_eq!(fork.status(), StatusCode::CREATED);
    let path = "/admin/credentials/account-000/oauth/start";
    let first = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri(path)).to_request(),
    )
    .await;
    assert_eq!(first.status(), StatusCode::ACCEPTED);
    let first: Value = test::read_body_json(first).await;
    let second = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri(path))
            .insert_header(("X-Config-Version", "oauth-edit"))
            .to_request(),
    )
    .await;
    assert_eq!(second.status(), StatusCode::ACCEPTED);
    let second: Value = test::read_body_json(second).await;
    assert_eq!(first["credential_id"], second["credential_id"]);
    assert_ne!(first["authorization_url"], second["authorization_url"]);
    let cancel = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri("/admin/credentials/account-000/oauth/cancel"))
            .insert_header(("X-Config-Version", "oauth-edit"))
            .to_request(),
    )
    .await;
    assert_eq!(cancel.status(), StatusCode::NO_CONTENT);
    let status = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri("/admin/credentials/account-000/oauth/status"))
            .to_request(),
    )
    .await;
    let status: Value = test::read_body_json(status).await;
    assert_eq!(status["state"], "pending");
    Ok(())
}

#[actix_web::test]
async fn status_update_keeps_ciphertext_and_rejects_stale_account_revision() -> TestResult {
    let (file, state) = fixture(false)?;
    let version = ConfigVersionId::try_new(VERSION)?;
    let mut repository = SqliteControlPlaneRepository::open(&file.0)?;
    let before = repository
        .load_configuration(&version)?
        .ok_or("configuration")?
        .credentials
        .remove(0);
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let uri = format!("/admin/credentials/{}/status", before.id.as_str());
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::patch().uri(&uri))
            .insert_header(("If-Match", "rev-0"))
            .set_json(serde_json::json!({"status":"disabled", "credential_revision":0}))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let result: Value = test::read_body_json(response).await;
    assert_eq!(result["status"], "disabled");
    assert_eq!(result["revision"], 1);
    assert!(result.get("secret").is_none());
    let after = repository
        .load_configuration(&version)?
        .ok_or("configuration")?
        .credentials
        .remove(0);
    assert_eq!(
        before.encrypted_secret.ciphertext(),
        after.encrypted_secret.ciphertext()
    );
    assert_eq!(before.kind, after.kind);
    assert_eq!(before.upstream_id, after.upstream_id);
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::patch().uri(&uri))
            .insert_header(("If-Match", "rev-1"))
            .set_json(serde_json::json!({"status":"active", "credential_revision":0}))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let after = repository
        .load_configuration(&version)?
        .ok_or("configuration")?
        .credentials
        .remove(0);
    assert_eq!(after.status, CredentialStatus::Disabled);
    assert_eq!(after.revision, 1);
    Ok(())
}

#[actix_web::test]
async fn channel_import_is_scoped_validated_and_visible_before_binding() -> TestResult {
    let (file, state) = fixture(false)?;
    let db = gateway_store::open(&file.0)?;
    db.execute(
        "UPDATE upstreams SET kind='codex' WHERE config_version_id=?1 AND id='owner-a'",
        [VERSION],
    )?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri("/admin/account-channels")).to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let channels: Value = test::read_body_json(response).await;
    assert_eq!(channels.as_array().ok_or("channels")?.len(), 12);
    let google = channels
        .as_array()
        .ok_or("channels")?
        .iter()
        .find(|channel| channel["id"] == "antigravity")
        .ok_or("Antigravity channel")?;
    assert_eq!(google["import_available"], true);
    assert_eq!(google["authorization_available"], false);
    let kimi = channels
        .as_array()
        .ok_or("channels")?
        .iter()
        .find(|channel| channel["id"] == "kimi-coding")
        .ok_or("Kimi Coding channel")?;
    assert_eq!(kimi["import_available"], true);
    let response = test::call_service(&app, authorized(test::TestRequest::post().uri("/admin/upstreams/owner-a/account-import"))
        .insert_header(("If-Match", "rev-0"))
        .set_json(serde_json::json!({"id":"imported-codex", "channel":"codex", "secret":r#"{"kind":"codex_oauth","access_token":"synthetic-import-access","refresh_token":"synthetic-import-refresh","expires_at_ms":4102444800000,"account_id":"synthetic-account"}"#})).to_request()).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let result: Value = test::read_body_json(response).await;
    assert_eq!(result["kind"], "oauth_json");
    assert!(result.get("secret").is_none());
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri("/admin/credentials?q=imported-codex"))
            .to_request(),
    )
    .await;
    let result: Value = test::read_body_json(response).await;
    assert_eq!(result["items"][0]["binding_count"], 0);
    assert_eq!(result["items"][0]["credential"]["id"], "imported-codex");
    for (channel, material) in [
        ("codex", "bad-json"),
        ("grok.build", "native-account-material"),
        ("kiro", "ksk_wrong-owner"),
    ] {
        let response = test::call_service(&app, authorized(test::TestRequest::post().uri("/admin/upstreams/owner-a/account-import"))
            .insert_header(("If-Match", "rev-1"))
            .set_json(serde_json::json!({"id":"must-not-exist", "channel":channel, "secret":material})).to_request()).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
    Ok(())
}

#[actix_web::test]
async fn account_entry_type_filters_counts_and_cursors_by_actual_material() -> TestResult {
    let (file, state) = fixture(false)?;
    let db = gateway_store::open(&file.0)?;
    db.execute(
        "UPDATE upstreams SET kind='codex' WHERE config_version_id=?1 AND id='owner-a'",
        [VERSION],
    )?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let imported = test::call_service(&app, authorized(test::TestRequest::post().uri("/admin/upstreams/owner-a/account-import")).insert_header(("If-Match", "rev-0")).set_json(serde_json::json!({"id":"entry-oauth","channel":"codex","secret":"{\"kind\":\"codex_oauth\",\"access_token\":\"synthetic-access\",\"refresh_token\":\"synthetic-refresh\",\"expires_at_ms\":4102444800000,\"account_id\":\"synthetic-account\"}"})).to_request()).await;
    assert_eq!(imported.status(), StatusCode::CREATED);
    let accounts = test::call_service(
        &app,
        authorized(
            test::TestRequest::get().uri("/admin/accounts/inventory?entry_type=account&limit=100"),
        )
        .to_request(),
    )
    .await;
    assert_eq!(accounts.status(), StatusCode::OK);
    let accounts: Value = test::read_body_json(accounts).await;
    assert_eq!(accounts["total"], 2);
    let account_ids = accounts["items"]
        .as_array()
        .ok_or("accounts")?
        .iter()
        .filter_map(|row| row["id"].as_str())
        .collect::<Vec<_>>();
    assert!(account_ids.contains(&"entry-oauth"));
    assert!(account_ids.contains(&"account-000")); // Old JSON bearer material is an account, not an API key.
    let apis = test::call_service(
        &app,
        authorized(
            test::TestRequest::get().uri("/admin/accounts/inventory?entry_type=api&limit=1"),
        )
        .to_request(),
    )
    .await;
    assert_eq!(apis.status(), StatusCode::OK);
    let apis: Value = test::read_body_json(apis).await;
    assert_eq!(apis["total"], 249);
    assert_ne!(apis["items"][0]["id"], "entry-oauth");
    assert_eq!(apis["items"][0]["managed"]["authentication"], "api_key");
    let cursor = apis["next_cursor"].as_str().ok_or("API cursor")?;
    let changed = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri(&format!(
            "/admin/accounts/inventory?entry_type=account&limit=1&cursor={cursor}"
        )))
        .to_request(),
    )
    .await;
    assert_eq!(changed.status(), StatusCode::CONFLICT);
    Ok(())
}

#[actix_web::test]
async fn repeated_channel_import_retains_disabled_account_and_connections() -> TestResult {
    let (file, state) = fixture(false)?;
    let db = gateway_store::open(&file.0)?;
    db.execute(
        "UPDATE upstreams SET kind='kimi' WHERE config_version_id=?1 AND id='owner-a'",
        [VERSION],
    )?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let material = "synthetic-kimi-api-key";
    for (id, revision, expected) in [
        ("first-kimi", 0, StatusCode::CREATED),
        ("second-label", 3, StatusCode::OK),
    ] {
        let response = test::call_service(
            &app,
            authorized(test::TestRequest::post().uri("/admin/upstreams/owner-a/account-import"))
                .insert_header(("If-Match", format!("rev-{revision}")))
                .set_json(serde_json::json!({"id":id,"channel":"kimi-api","secret":material}))
                .to_request(),
        )
        .await;
        assert_eq!(response.status(), expected);
        let body: Value = test::read_body_json(response).await;
        assert_eq!(body["id"], "first-kimi");
        assert!(body.get("secret").is_none());
        if revision == 0 {
            let response = test::call_service(
                &app,
                authorized(test::TestRequest::patch().uri("/admin/credentials/first-kimi/status"))
                    .insert_header(("If-Match", "rev-1"))
                    .set_json(serde_json::json!({"status":"disabled","credential_revision":0}))
                    .to_request(),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK);
            let response = test::call_service(&app, authorized(test::TestRequest::post().uri("/admin/endpoints/endpoint-owner-a/credential-bindings"))
                .insert_header(("If-Match","rev-2"))
                .set_json(serde_json::json!({"credential_id":"first-kimi","enabled":true,"priority":2,"weight":3,"concurrency":4})).to_request()).await;
            assert_eq!(response.status(), StatusCode::CREATED);
        } else {
            assert_eq!(body["status"], "disabled");
            assert_eq!(body["revision"], 1);
        }
    }
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri("/admin/credentials?q=first-kimi")).to_request(),
    )
    .await;
    let body: Value = test::read_body_json(response).await;
    assert_eq!(body["items"][0]["binding_count"], 1);
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri("/admin/credentials?q=second-label")).to_request(),
    )
    .await;
    let body: Value = test::read_body_json(response).await;
    assert!(body["items"].as_array().ok_or("items")?.is_empty());
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri("/admin/credentials/first-kimi/deletion-impact"))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let impact: Value = test::read_body_json(response).await;
    assert_eq!(impact["credential_revision"], 1);
    assert_eq!(
        impact["removed_bindings"]
            .as_array()
            .ok_or("bindings")?
            .len(),
        1
    );
    assert_eq!(impact["retained_endpoints"][0]["id"], "endpoint-owner-a");
    assert_eq!(impact["history_retained"], true);
    assert_eq!(impact["upstream_account_revoked"], false);
    let stale = test::call_service(
        &app,
        authorized(test::TestRequest::delete().uri("/admin/credentials/first-kimi"))
            .insert_header(("If-Match", "rev-4"))
            .insert_header(("X-Deletion-Impact-Review", "a".repeat(64)))
            .to_request(),
    )
    .await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    let deleted = test::call_service(
        &app,
        authorized(test::TestRequest::delete().uri("/admin/credentials/first-kimi"))
            .insert_header(("If-Match", "rev-4"))
            .insert_header((
                "X-Deletion-Impact-Review",
                impact["review_token"].as_str().ok_or("review")?,
            ))
            .to_request(),
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    let endpoint = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri("/admin/endpoints/endpoint-owner-a")).to_request(),
    )
    .await;
    assert_eq!(endpoint.status(), StatusCode::OK);
    let missing = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri("/admin/credentials/first-kimi")).to_request(),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    let bindings: test::TestRequest =
        test::TestRequest::get().uri("/admin/endpoints/endpoint-owner-a/credential-bindings");
    let bindings: Value =
        test::read_body_json(test::call_service(&app, authorized(bindings).to_request()).await)
            .await;
    assert!(
        !bindings
            .as_array()
            .ok_or("remaining bindings")?
            .iter()
            .any(|row| row["credential_id"] == "first-kimi")
    );
    Ok(())
}

#[actix_web::test]
async fn native_import_is_encrypted_global_and_pagination_ignores_unrelated_writes() -> TestResult {
    let (_file, state) = fixture(false)?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let now = i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis())?;
    let materials = [
        (
            "grok.build",
            serde_json::json!({"access_token":"synthetic-build-access","refresh_token":"synthetic-refresh","expires_at":time::OffsetDateTime::from_unix_timestamp((now+600_000)/1000)?.format(&time::format_description::well_known::Rfc3339)?}),
        ),
        (
            "grok.console",
            serde_json::json!({"sso_token":"synthetic-console-sso","probe_model":"grok-4.6"}),
        ),
        (
            "grok.web",
            serde_json::json!({"kind":"grok_web_sso","account_ref":"synthetic-web","lineage_ref":"test-lineage","revision":1,"expires_at_ms":now+600_000,"cookies":[{"name":"sso","value":"synthetic-web-cookie","domain":"grok.com","path":"/","secure":true,"http_only":true}]}),
        ),
    ];
    for (channel, material) in materials {
        let response=test::call_service(&app,authorized(test::TestRequest::post().uri("/admin/native-accounts/import")).set_json(serde_json::json!({"id":channel,"channel":channel,"secret":material.to_string()})).to_request()).await;
        assert_eq!(response.status(), StatusCode::CREATED, "{channel}");
    }
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri("/admin/native-accounts?limit=1")).to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let first: Value = test::read_body_json(response).await;
    let cursor = first["next_cursor"].as_str().ok_or("cursor")?;
    let response=test::call_service(&app,authorized(test::TestRequest::post().uri("/admin/upstreams/owner-a/credentials"))
        .insert_header(("If-Match","rev-0")).set_json(serde_json::json!({"id":"unrelated","kind":"bearer","secret":"synthetic-unrelated","status":"active"})).to_request()).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let response = test::call_service(
        &app,
        authorized(
            test::TestRequest::get()
                .uri(&format!("/admin/native-accounts?limit=1&cursor={cursor}")),
        )
        .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = first.to_string();
    assert!(!body.contains("synthetic-build-access"));
    assert!(!body.contains("synthetic-console-sso"));
    let response=test::call_service(&app,authorized(test::TestRequest::post().uri("/admin/native-accounts/import")).set_json(serde_json::json!({"id":"another","channel":"grok.console","secret":"{\"sso_token\":\"synthetic-another\",\"probe_model\":\"grok-4.6\"}"})).to_request()).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let response = test::call_service(
        &app,
        authorized(
            test::TestRequest::get()
                .uri(&format!("/admin/native-accounts?limit=1&cursor={cursor}")),
        )
        .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    Ok(())
}

#[actix_web::test]
async fn identity_projection_exposes_email_but_not_token_subject_or_random_labels() -> TestResult {
    let (_file, resources) = fixture(false)?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(resources))
            .configure(configure_management_resources),
    )
    .await;
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri("/admin/credentials?limit=1")).to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = test::read_body(response).await;
    let body: Value = serde_json::from_slice(&bytes)?;
    assert_eq!(body["items"][0]["identity"]["email"], "owner@example.test");
    assert_eq!(body["items"][0]["category"], "api");
    assert!(body["items"][0]["identity"]["username"].is_null());
    assert!(!std::str::from_utf8(&bytes)?.contains("inventory-secret-must-not-leak"));
    assert!(!std::str::from_utf8(&bytes)?.contains("opaque-subject"));
    Ok(())
}

#[actix_web::test]
async fn native_build_import_captures_id_token_identity_and_lists_compact_credentials() -> TestResult
{
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    let (file, resources) = fixture(false)?;
    let db = gateway_store::open(&file.0)?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(resources))
            .configure(configure_management_resources),
    )
    .await;
    let now = i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis())?;
    let claims = URL_SAFE_NO_PAD
        .encode(br#"{"email":"imported.member@example.test","sub":"provider-user"}"#);
    let material = serde_json::json!({"access_token":"fixture-token","refresh_token":"fixture-refresh","id_token":format!("header.{claims}.signature"),"expires_at":time::OffsetDateTime::from_unix_timestamp((now+600_000)/1000)?.format(&time::format_description::well_known::Rfc3339)?});
    let response=test::call_service(&app,authorized(test::TestRequest::post().uri("/admin/native-accounts/import")).set_json(serde_json::json!({"id":"autoreg-import-marker","channel":"grok.build","secret":material.to_string()})).to_request()).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri("/admin/native-accounts")).to_request(),
    )
    .await;
    let bytes = test::read_body(response).await;
    let body: Value = serde_json::from_slice(&bytes)?;
    assert_eq!(
        body["items"][0]["identity"]["email"],
        "imported.member@example.test"
    );
    assert!(!std::str::from_utf8(&bytes)?.contains("fixture-refresh"));
    assert!(!std::str::from_utf8(&bytes)?.contains("header."));
    let ciphertext: Vec<u8> = db.query_row(
        "SELECT credential_ciphertext FROM grok_accounts",
        [],
        |row| row.get(0),
    )?;
    assert!(
        !ciphertext
            .windows(b"imported.member".len())
            .any(|w| w == b"imported.member")
    );
    Ok(())
}

#[actix_web::test]
async fn sso_import_observes_identity_and_existing_account_refresh_is_revision_guarded()
-> TestResult {
    let (file, resources) = fixture(false)?;
    let version = KeyVersion::try_new(1)?;
    let secrets = SecretStore::new(MasterKeyRing::try_new(
        version,
        [(version, MasterKey::try_from_bytes([0x51; 32])?)],
    )?);
    let pool = std::sync::Arc::new(provider_grok::GrokAccountPoolStore::try_open(
        &file.0,
        secrets.clone(),
    )?);
    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let native =
        gateway_http_actix::management_resources::native_accounts::NativeAccountManagement::new(
            pool,
        )?
        .with_identity_transport(std::sync::Arc::new(SessionIdentityFixture(
            std::sync::Arc::clone(&calls),
        )));
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(resources.with_native_accounts(native)))
            .configure(configure_management_resources),
    )
    .await;
    let now = i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis())?;
    let materials = [
        (
            "grok.console",
            serde_json::json!({"sso_token":"synthetic-console-session","probe_model":"grok-4.6"}),
        ),
        (
            "grok.web",
            serde_json::json!({"kind":"grok_web_sso","account_ref":"web-fixture","lineage_ref":"lineage-fixture","revision":1,"expires_at_ms":now+600_000,"cookies":[{"name":"sso","value":"synthetic-web-session","domain":"grok.com","path":"/","secure":true,"http_only":true}]}),
        ),
    ];
    for (channel, material) in materials {
        let response=test::call_service(&app,authorized(test::TestRequest::post().uri("/admin/native-accounts/import")).set_json(serde_json::json!({"id":channel,"channel":channel,"secret":material.to_string()})).to_request()).await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let body: Value = test::read_body_json(response).await;
        assert_eq!(body["identity_state"], "observed");
    }
    assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 2);
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri("/admin/native-accounts")).to_request(),
    )
    .await;
    let body: Value = test::read_body_json(response).await;
    let rows = body["items"].as_array().ok_or("items")?;
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter()
            .all(|r| r["identity"]["email"] == "sso.member@example.test")
    );
    assert!(!body.to_string().contains("synthetic-console-session"));
    assert_eq!(
        calls.load(std::sync::atomic::Ordering::Relaxed),
        2,
        "GET must not contact provider"
    );
    let id = rows[0]["id"].as_str().ok_or("id")?;
    let path = format!("/admin/native-accounts/{id}/identity");
    let response = test::call_service(
        &app,
        test::TestRequest::post()
            .uri(&path)
            .set_json(serde_json::json!({"revision":0}))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri(&path))
            .set_json(serde_json::json!({"revision":1}))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 2);
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri(&path))
            .set_json(serde_json::json!({"revision":0}))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 3);
    let reopened = provider_grok::GrokAccountPoolStore::try_open(&file.0, secrets)?;
    assert_eq!(
        reopened.observed_identity(id, now)?.email.as_deref(),
        Some("sso.member@example.test")
    );
    Ok(())
}

#[actix_web::test]
async fn refused_identity_read_preserves_import_and_reports_the_provider_refusal() -> TestResult {
    let (file, resources) = fixture(false)?;
    let version = KeyVersion::try_new(1)?;
    let secrets = SecretStore::new(MasterKeyRing::try_new(
        version,
        [(version, MasterKey::try_from_bytes([0x51; 32])?)],
    )?);
    let pool = std::sync::Arc::new(provider_grok::GrokAccountPoolStore::try_open(
        &file.0, secrets,
    )?);
    let native =
        gateway_http_actix::management_resources::native_accounts::NativeAccountManagement::new(
            pool,
        )?
        .with_identity_transport(std::sync::Arc::new(RefusedSessionIdentity));
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(resources.with_native_accounts(native)))
            .configure(configure_management_resources),
    )
    .await;
    let response=test::call_service(&app,authorized(test::TestRequest::post().uri("/admin/native-accounts/import")).set_json(serde_json::json!({"id":"refused-profile","channel":"grok.console","secret":"synthetic-sso"})).to_request()).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let imported: Value = test::read_body_json(response).await;
    assert_eq!(imported["identity_state"], "unavailable");
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri("/admin/native-accounts")).to_request(),
    )
    .await;
    let rows: Value = test::read_body_json(response).await;
    assert_eq!(rows["items"][0]["auth_status"], "active");
    assert!(rows["items"][0]["identity"]["email"].is_null());
    let id = rows["items"][0]["id"].as_str().ok_or("id")?;
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri(&format!("/admin/native-accounts/{id}/identity")))
            .set_json(serde_json::json!({"revision":0}))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
    let error: Value = test::read_body_json(response).await;
    assert_eq!(error["error"]["code"], "management_identity_rejected");
    assert!(
        error["error"]["message"]
            .as_str()
            .ok_or("message")?
            .contains("403")
    );
    Ok(())
}

struct CatalogRefreshFixture;
impl gateway_http_actix::management_resources::catalog_refresh::CatalogRefreshFacade
    for CatalogRefreshFixture
{
    fn refresh(
        &self,
        version: ConfigVersionId,
        endpoint: EndpointId,
        credential: CredentialId,
    ) -> gateway_http_actix::management_resources::catalog_refresh::CatalogRefreshFuture {
        Box::pin(async move {
            use gateway_http_actix::management_resources::catalog_refresh::*;
            if credential.as_str() == "failed" {
                return Err(CatalogRefreshError::Upstream);
            }
            Ok(CatalogRefreshReceipt {
                config_version: version.as_str().to_owned(),
                endpoint_id: endpoint.as_str().to_owned(),
                credential_id: credential.as_str().to_owned(),
                observed_at_ms: 1234,
                model_count: 7,
            })
        })
    }
}

#[actix_web::test]
async fn explicit_catalog_refresh_requires_auth_and_rejects_browser_secrets() -> TestResult {
    let (_file, state) = fixture(false)?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(
                state.with_catalog_refresh(std::sync::Arc::new(CatalogRefreshFixture)),
            ))
            .configure(configure_management_resources),
    )
    .await;
    let path = "/admin/catalog/refresh";
    let body = serde_json::json!({"endpoint_id":"endpoint-owner-a","credential_id":"account-000"});
    assert_eq!(
        test::call_service(
            &app,
            test::TestRequest::post()
                .uri(path)
                .set_json(&body)
                .to_request()
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri(path))
            .set_json(&body)
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get("cache-control")
            .ok_or("cache header")?,
        "no-store"
    );
    let result: Value = test::read_body_json(response).await;
    assert_eq!(result["model_count"], 7);
    assert_eq!(result["config_version"], VERSION);
    for (body, status) in [
        (
            serde_json::json!({"endpoint_id":"endpoint-owner-a","credential_id":"account-000","client_key":"forbidden"}),
            StatusCode::BAD_REQUEST,
        ),
        (
            serde_json::json!({"endpoint_id":"endpoint-owner-a","credential_id":"failed"}),
            StatusCode::BAD_GATEWAY,
        ),
    ] {
        assert_eq!(
            test::call_service(
                &app,
                authorized(test::TestRequest::post().uri(path))
                    .set_json(&body)
                    .to_request()
            )
            .await
            .status(),
            status
        );
    }
    Ok(())
}

#[actix_web::test]
async fn request_history_is_authenticated_and_cursor_bound_to_filters() -> TestResult {
    use gateway_core::{
        ClientKeyId, GatewayEvent, GatewayProtocol, RequestEvent, RequestFinishedEvent, RequestId,
        RequestOutcome,
    };
    let (file, state) = fixture(false)?;
    let mut store = gateway_store::event_store::SqliteEventStore::open(&file.0)?;
    for id in ["request-one", "request-two"] {
        let request_id = RequestId::try_new(id)?;
        store.append_batch(&[
            GatewayEvent::Request(RequestEvent::new(
                request_id.clone(),
                ClientKeyId::try_new("client")?,
                None,
                GatewayProtocol::OpenAiResponses,
                "exact".into(),
                "exact".into(),
                None,
                true,
            )),
            GatewayEvent::RequestFinished(RequestFinishedEvent {
                request_id,
                started_at_ms: 1000,
                finished_at_ms: 1100,
                duration_ms: 100,
                first_content_ms: Some(20),
                outcome: RequestOutcome::Succeeded,
                error_code: None,
            }),
        ])?;
    }
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let path = "/admin/requests?limit=1&from_ms=0&to_ms=2000";
    assert_eq!(
        test::call_service(&app, test::TestRequest::get().uri(path).to_request())
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    let first = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri(path)).to_request(),
    )
    .await;
    assert_eq!(first.status(), StatusCode::OK);
    let first: Value = test::read_body_json(first).await;
    assert_eq!(first["items"].as_array().ok_or("items")?.len(), 1);
    let cursor = first["next_cursor"].as_str().ok_or("cursor")?;
    let next: Value = test::read_body_json(
        test::call_service(
            &app,
            authorized(test::TestRequest::get().uri(&format!("{path}&cursor={cursor}")))
                .to_request(),
        )
        .await,
    )
    .await;
    assert_eq!(next["items"][0]["request_id"], "request-one");
    assert!(next["next_cursor"].is_null());
    assert_eq!(
        test::call_service(
            &app,
            authorized(
                test::TestRequest::get().uri(&format!("{path}&outcome=failed&cursor={cursor}"))
            )
            .to_request()
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        test::call_service(
            &app,
            authorized(test::TestRequest::get().uri("/admin/requests?client_key_secret=forbidden"))
                .to_request()
        )
        .await
        .status(),
        StatusCode::BAD_REQUEST
    );
    let summary: Value = test::read_body_json(
        test::call_service(
            &app,
            authorized(
                test::TestRequest::get().uri("/admin/requests/summary?from_ms=0&to_ms=2000"),
            )
            .to_request(),
        )
        .await,
    )
    .await;
    assert_eq!(summary["summary"]["requests"], 2);
    assert_eq!(summary["summary"]["succeeded"], 2);
    Ok(())
}

#[actix_web::test]
async fn unified_account_search_covers_later_pages_and_binds_filters() -> TestResult {
    let (file, state) = fixture(false)?;
    let key_version = KeyVersion::try_new(1)?;
    let secrets = SecretStore::new(MasterKeyRing::try_new(
        key_version,
        [(key_version, MasterKey::try_from_bytes([0x51; 32])?)],
    )?);
    let aad = credential_associated_data(
        &ConfigVersionId::try_new(VERSION)?,
        &CredentialId::try_new("account-249")?,
        &UpstreamId::try_new("owner-b")?,
    )?;
    let sealed = secrets.seal(
        br#"{"email":"last.page@example.test","access_token":"never-return-me"}"#,
        &aad,
    )?;
    let db = gateway_store::open(&file.0)?;
    db.execute("UPDATE upstream_credentials SET ciphertext=?1 WHERE config_version_id=?2 AND id='account-249'",(sealed.ciphertext(),VERSION))?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let path = "/admin/accounts/inventory";
    let denied = test::call_service(&app, test::TestRequest::get().uri(path).to_request()).await;
    assert_eq!(denied.status(), StatusCode::NOT_FOUND);
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri(&format!("{path}?q=LAST.PAGE&status=disabled")))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let found: Value = test::read_body_json(response).await;
    assert_eq!(found["total"], 1);
    assert_eq!(found["items"][0]["name"], "last.page@example.test");
    assert!(!found.to_string().contains("never-return-me"));
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri(&format!("{path}?limit=1&sort=name_desc")))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let first: Value = test::read_body_json(response).await;
    assert_eq!(first["total"], 250);
    assert_eq!(first["items"][0]["name"], "owner@example.test");
    let cursor = first["next_cursor"].as_str().ok_or("cursor")?;
    let response = test::call_service(
        &app,
        authorized(
            test::TestRequest::get().uri(&format!("{path}?limit=1&sort=name_desc&cursor={cursor}")),
        )
        .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let next: Value = test::read_body_json(response).await;
    assert_eq!(next["items"][0]["name"], "last.page@example.test");
    let changed = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri(&format!(
            "{path}?limit=1&sort=name_desc&status=disabled&cursor={cursor}"
        )))
        .to_request(),
    )
    .await;
    assert_eq!(changed.status(), StatusCode::CONFLICT);
    db.execute(
        "UPDATE config_versions SET revision=revision+1 WHERE id=?1",
        [VERSION],
    )?;
    let stale = test::call_service(
        &app,
        authorized(
            test::TestRequest::get().uri(&format!("{path}?limit=1&sort=name_desc&cursor={cursor}")),
        )
        .to_request(),
    )
    .await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    Ok(())
}

#[actix_web::test]
async fn unified_native_identity_and_generation_are_in_the_same_cursor() -> TestResult {
    let (file, resources) = fixture(false)?;
    let version = KeyVersion::try_new(1)?;
    let secrets = SecretStore::new(MasterKeyRing::try_new(
        version,
        [(version, MasterKey::try_from_bytes([0x51; 32])?)],
    )?);
    let pool = std::sync::Arc::new(provider_grok::GrokAccountPoolStore::try_open(
        &file.0, secrets,
    )?);
    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let native =
        gateway_http_actix::management_resources::native_accounts::NativeAccountManagement::new(
            pool,
        )?
        .with_identity_transport(std::sync::Arc::new(SessionIdentityFixture(
            std::sync::Arc::clone(&calls),
        )));
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(resources.with_native_accounts(native)))
            .configure(configure_management_resources),
    )
    .await;
    let first: Value = test::read_body_json(
        test::call_service(
            &app,
            authorized(test::TestRequest::get().uri("/admin/accounts/inventory?limit=1"))
                .to_request(),
        )
        .await,
    )
    .await;
    let cursor = first["next_cursor"].as_str().ok_or("cursor")?;
    let imported=test::call_service(&app,authorized(test::TestRequest::post().uri("/admin/native-accounts/import")).set_json(serde_json::json!({"id":"unified-identity","channel":"grok.console","secret":"synthetic-session"})).to_request()).await;
    assert_eq!(imported.status(), StatusCode::CREATED);
    let stale = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri(&format!(
            "/admin/accounts/inventory?limit=1&cursor={cursor}"
        )))
        .to_request(),
    )
    .await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    let response = test::call_service(
        &app,
        authorized(
            test::TestRequest::get().uri("/admin/accounts/inventory?q=sso.member&category=grok"),
        )
        .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let found: Value = test::read_body_json(response).await;
    assert_eq!(found["total"], 1);
    assert_eq!(
        found["items"][0]["identity"]["email"],
        "sso.member@example.test"
    );
    assert_eq!(found["items"][0]["provider"], "Grok Console");
    assert_eq!(found["items"][0]["native"], true);
    let before = calls.load(std::sync::atomic::Ordering::Relaxed);
    let _: Value = test::read_body_json(
        test::call_service(
            &app,
            authorized(test::TestRequest::get().uri("/admin/accounts/inventory?q=sso.member"))
                .to_request(),
        )
        .await,
    )
    .await;
    assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), before);
    assert!(!found.to_string().contains("synthetic-session"));
    Ok(())
}

#[actix_web::test]
async fn alias_delete_is_authenticated_revisioned_and_keeps_public_model() -> TestResult {
    let (_file, state) = fixture(false)?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let response=test::call_service(&app,authorized(test::TestRequest::post().uri("/admin/public-models")).insert_header(("If-Match","rev-0")).set_json(serde_json::json!({"id":"alias-owner","model_name":"Exact/Model","display_name":"Exact/Model","status":"active","capabilities":{}})).to_request()).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let path = "/admin/public-models/alias-owner/aliases";
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri(path))
            .insert_header(("If-Match", "rev-1"))
            .set_json(serde_json::json!({"alias":"legacy/name"}))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let denied = test::call_service(
        &app,
        test::TestRequest::delete()
            .uri(path)
            .set_json(serde_json::json!({"alias":"legacy/name"}))
            .to_request(),
    )
    .await;
    assert_eq!(denied.status(), StatusCode::NOT_FOUND);
    let stale = test::call_service(
        &app,
        authorized(test::TestRequest::delete().uri(path))
            .insert_header(("If-Match", "rev-1"))
            .set_json(serde_json::json!({"alias":"legacy/name"}))
            .to_request(),
    )
    .await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    let deleted = test::call_service(
        &app,
        authorized(test::TestRequest::delete().uri(path))
            .insert_header(("If-Match", "rev-2"))
            .set_json(serde_json::json!({"alias":"legacy/name"}))
            .to_request(),
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    assert_eq!(deleted.headers().get("ETag").ok_or("etag")?, "\"rev-3\"");
    let models: Value = test::read_body_json(
        test::call_service(
            &app,
            authorized(test::TestRequest::get().uri("/admin/public-models")).to_request(),
        )
        .await,
    )
    .await;
    assert_eq!(models[0]["model_name"], "Exact/Model");
    let aliases: Value = test::read_body_json(
        test::call_service(
            &app,
            authorized(test::TestRequest::get().uri("/admin/model-aliases")).to_request(),
        )
        .await,
    )
    .await;
    assert_eq!(aliases["items"], serde_json::json!([]));
    Ok(())
}

#[actix_web::test]
async fn credential_replacement_invalidates_old_browser_authorization() -> TestResult {
    let (_file, state) = fixture(false)?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let valid = test::call_service(
        &app,
        authorized(test::TestRequest::patch().uri("/admin/credentials/account-000"))
            .insert_header(("If-Match", "rev-0"))
            .set_json(serde_json::json!({"id":"account-000","kind":"oauth_json","status":"active","secret":"{\"kind\":\"codex_oauth\",\"access_token\":\"synthetic-access\",\"refresh_token\":\"synthetic-refresh\",\"expires_at_ms\":4102444800000,\"account_id\":\"legacy-account\"}"}))
            .to_request(),
    )
    .await;
    assert_eq!(valid.status(), StatusCode::OK);
    let start = "/admin/credentials/account-000/oauth/start";
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri(start)).to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let first: Value = test::read_body_json(response).await;
    let url = url::Url::parse(
        first["authorization_url"]
            .as_str()
            .ok_or("authorization URL")?,
    )?;
    let old_state = url
        .query_pairs()
        .find(|(key, _)| key == "state")
        .ok_or("state")?
        .1
        .into_owned();
    let response = test::call_service(&app, authorized(test::TestRequest::patch().uri("/admin/credentials/account-000"))
        .insert_header(("If-Match", "rev-1"))
        .set_json(serde_json::json!({"id":"account-000","kind":"oauth_json","status":"active","secret":"{\"kind\":\"codex_oauth\",\"access_token\":\"new-synthetic-access\",\"refresh_token\":\"new-synthetic-refresh\",\"expires_at_ms\":4102444800000,\"account_id\":\"legacy-account\"}"})).to_request()).await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri(start)).to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let second: Value = test::read_body_json(response).await;
    assert_ne!(first["authorization_url"], second["authorization_url"]);
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri("/admin/credentials/account-000/oauth/callback"))
            .set_json(serde_json::json!({"state":old_state,"code":"stale-synthetic-code"}))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri("/admin/credentials/account-000/oauth/status"))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let status: Value = test::read_body_json(response).await;
    assert_eq!(
        status["state"], "pending",
        "old callback must not consume the newer authorization"
    );
    Ok(())
}

struct SyntheticCodexExchange(std::sync::Arc<std::sync::atomic::AtomicUsize>);
impl gateway_http_actix::management_resources::ManagementCodexOAuthExchange
    for SyntheticCodexExchange
{
    fn exchange(
        &mut self,
        _: &CredentialId,
        _: zeroize::Zeroizing<String>,
        _: zeroize::Zeroizing<Vec<u8>>,
    ) -> Option<zeroize::Zeroizing<Vec<u8>>> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Some(zeroize::Zeroizing::new(br#"{"kind":"codex_oauth","access_token":"synthetic-first-access","refresh_token":"synthetic-first-refresh","expires_at_ms":4102444800000,"account_id":"synthetic-first-account","email":"enrollment@example.test"}"#.to_vec()))
    }
}

// A-01 / CPAR-05 (#14): spec #9 T02/T04/T12 and ADR-0099 at the registered callback.
#[derive(Clone)]
struct ConcurrentReauthorization {
    target: std::sync::Arc<std::sync::Mutex<Option<PathBuf>>>,
    winner: std::sync::Arc<std::sync::Mutex<Option<ControlPlaneConfiguration>>>,
    only_configuration: bool,
}

impl ConcurrentReauthorization {
    fn new(only_configuration: bool) -> Self {
        Self {
            target: std::sync::Arc::new(std::sync::Mutex::new(None)),
            winner: std::sync::Arc::new(std::sync::Mutex::new(None)),
            only_configuration,
        }
    }

    fn apply(&self) -> TestResult {
        use gateway_control::{
            management_mutation_service::CredentialUpsert, management_service::ManagementActor,
        };
        let path = self
            .target
            .lock()
            .map_err(|_| "target lock")?
            .clone()
            .ok_or("target")?;
        let mut repository = SqliteControlPlaneRepository::open(path)?;
        let version = ConfigVersionId::try_new(VERSION)?;
        let configuration = repository
            .load_configuration(&version)?
            .ok_or("configuration")?;
        let mut endpoint = configuration.endpoints[0].clone();
        let mut service = ManagementMutationService::new(repository, reauthorization_store()?);
        let actor = ManagementActor::try_new("controlled-concurrent-writer")?;
        let id = CredentialId::try_new("account-000")?;
        let current = service.get_credential(&version, &id)?;
        let mut revision = current.revision();
        if !self.only_configuration {
            revision = if configuration.version.status == ConfigVersionStatus::Active {
                service
                    .persist_oauth_credential_if_revision(
                        &actor,
                        &version,
                        revision,
                        id,
                        current.value().revision,
                        CALLBACK_WINNER,
                    )?
                    .revision()
            } else {
                service
                    .update_credential_if_revision(
                        &actor,
                        &version,
                        revision,
                        current.value().revision,
                        CredentialUpsert {
                            id,
                            kind: "oauth_json".to_owned(),
                            plaintext_secret: CALLBACK_WINNER,
                            status: CredentialStatus::Disabled,
                        },
                    )?
                    .revision()
            };
        }
        if configuration.version.status == ConfigVersionStatus::Draft {
            "https://concurrent.example.test".clone_into(&mut endpoint.base_url);
            service.update_endpoint(&actor, &version, revision, endpoint)?;
        }
        *self.winner.lock().map_err(|_| "winner lock")? =
            service.repository_mut().load_configuration(&version)?;
        Ok(())
    }
}

struct ReauthorizationExchange {
    envelope: zeroize::Zeroizing<Vec<u8>>,
    concurrent: Option<ConcurrentReauthorization>,
}
impl gateway_http_actix::management_resources::ManagementCodexOAuthExchange
    for ReauthorizationExchange
{
    fn exchange(
        &mut self,
        _: &CredentialId,
        _: zeroize::Zeroizing<String>,
        _: zeroize::Zeroizing<Vec<u8>>,
    ) -> Option<zeroize::Zeroizing<Vec<u8>>> {
        if let Some(concurrent) = &self.concurrent {
            concurrent.apply().ok()?;
        }
        Some(self.envelope.clone())
    }
}

fn reauthorization_store() -> Result<SecretStore, Box<dyn Error>> {
    let version = KeyVersion::try_new(1)?;
    Ok(SecretStore::new(MasterKeyRing::try_new(
        version,
        [(version, MasterKey::try_from_bytes([0x51; 32])?)],
    )?))
}

fn seed_reauthorization_relationships(file: &Database) -> TestResult {
    let db = gateway_store::open(&file.0)?;
    db.execute("INSERT INTO endpoint_credential_bindings VALUES (?1,'endpoint-owner-a','account-000','owner-a',0,7,3,5)", [VERSION])?;
    db.execute("INSERT INTO public_models VALUES (?1,'callback-model','callback-model','active','Callback model','{}')", [VERSION])?;
    db.execute("INSERT INTO model_routes (config_version_id,id,public_model_id,policy,max_attempts,bootstrap_timeout_ms) VALUES (?1,'callback-route','callback-model','round_robin',1,1000)", [VERSION])?;
    db.execute(
        "INSERT INTO access_groups VALUES (?1,'callback-group','Callback group','active','{}')",
        [VERSION],
    )?;
    db.execute(
        "INSERT INTO access_group_routes VALUES (?1,'callback-group','callback-route',1)",
        [VERSION],
    )?;
    db.execute("INSERT INTO client_keys VALUES (?1,'callback-key','callback-prefix',?2,'callback-group','active',NULL)", (VERSION, [0x61_u8;32].as_slice()))?;
    Ok(())
}

struct ReauthorizationOutcome {
    status: StatusCode,
    body: Value,
    credential: Value,
    oauth_status: Value,
    before: ControlPlaneConfiguration,
    after: ControlPlaneConfiguration,
}

async fn legacy_callback_reauthorization(
    active: bool,
    disabled: bool,
    old: &[u8],
    new: &[u8],
    concurrent: Option<ConcurrentReauthorization>,
) -> Result<ReauthorizationOutcome, Box<dyn Error>> {
    let (file, state) = fixture_with_workflow_inner(
        active,
        Box::new(
            gateway_http_actix::management_resources::CodexOAuthManagementWorkflow::with_exchange(
                Box::new(ReauthorizationExchange {
                    envelope: zeroize::Zeroizing::new(new.to_vec()),
                    concurrent: concurrent.clone(),
                }),
            ),
        ),
        true,
    )?;
    if let Some(concurrent) = concurrent {
        *concurrent.target.lock().map_err(|_| "target lock")? = Some(file.0.clone());
    }
    seed_reauthorization_relationships(&file)?;
    let version = ConfigVersionId::try_new(VERSION)?;
    let id = CredentialId::try_new("account-000")?;
    let owner = UpstreamId::try_new("owner-a")?;
    let sealed =
        reauthorization_store()?.seal(old, &credential_associated_data(&version, &id, &owner)?)?;
    let db = gateway_store::open(&file.0)?;
    db.execute("UPDATE upstream_credentials SET ciphertext=?1,status=?2 WHERE config_version_id=?3 AND id='account-000'", (sealed.ciphertext(), if disabled { "disabled" } else { "active" }, VERSION))?;
    let mut repository = SqliteControlPlaneRepository::open(&file.0)?;
    let before = repository
        .load_configuration(&version)?
        .ok_or("configuration")?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let start = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri("/admin/credentials/account-000/oauth/start"))
            .to_request(),
    )
    .await;
    assert_eq!(start.status(), StatusCode::ACCEPTED);
    let started: Value = test::read_body_json(start).await;
    let url = url::Url::parse(
        started["authorization_url"]
            .as_str()
            .ok_or("authorization URL")?,
    )?;
    let state = url
        .query_pairs()
        .find(|(key, _)| key == "state")
        .ok_or("state")?
        .1
        .into_owned();
    let callback = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri("/admin/credentials/account-000/oauth/callback"))
            .set_json(serde_json::json!({"state":state,"code":"controlled-callback-code"}))
            .to_request(),
    )
    .await;
    let status = callback.status();
    let body = test::read_body_json(callback).await;
    let credential = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri("/admin/credentials/account-000")).to_request(),
    )
    .await;
    assert_eq!(credential.status(), StatusCode::OK);
    let credential = test::read_body_json(credential).await;
    let oauth_status = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri("/admin/credentials/account-000/oauth/status"))
            .to_request(),
    )
    .await;
    assert_eq!(oauth_status.status(), StatusCode::OK);
    let oauth_status = test::read_body_json(oauth_status).await;
    let after = repository
        .load_configuration(&version)?
        .ok_or("configuration")?;
    Ok(ReauthorizationOutcome {
        status,
        body,
        credential,
        oauth_status,
        before,
        after,
    })
}

fn assert_reauthorization_relationships_preserved(
    before: &ControlPlaneConfiguration,
    after: &ControlPlaneConfiguration,
) {
    assert_eq!(before.upstreams, after.upstreams);
    assert_eq!(before.endpoints, after.endpoints);
    assert_eq!(
        before.endpoint_credential_bindings,
        after.endpoint_credential_bindings
    );
    assert_eq!(before.public_models, after.public_models);
    assert_eq!(before.model_routes, after.model_routes);
    assert_eq!(before.access_groups, after.access_groups);
    assert_eq!(before.access_group_routes, after.access_group_routes);
    assert!(
        before.client_keys == after.client_keys,
        "Client Key permissions must be preserved"
    );
}

fn assert_credentials_preserved(
    before: &[CredentialConfiguration],
    after: &[CredentialConfiguration],
) {
    assert_eq!(before.len(), after.len());
    for (before, after) in before.iter().zip(after) {
        assert_eq!(before.id, after.id);
        assert_eq!(before.upstream_id, after.upstream_id);
        assert_eq!(before.kind, after.kind);
        assert_eq!(before.status, after.status);
        assert_eq!(before.revision, after.revision);
        assert_eq!(
            before.encrypted_secret.key_version(),
            after.encrypted_secret.key_version()
        );
        assert!(
            before.encrypted_secret.ciphertext() == after.encrypted_secret.ciphertext(),
            "credential ciphertext changed"
        );
    }
}

const CALLBACK_OLD: &[u8] = br#"{"kind":"codex_oauth","access_token":"controlled-old-access","refresh_token":"controlled-old-refresh","expires_at_ms":4102444800000,"account_id":"inventory-account","email":"owner@example.test"}"#;
const CALLBACK_SAME: &[u8] = br#"{"kind":"codex_oauth","access_token":"controlled-new-access","refresh_token":"controlled-new-refresh","expires_at_ms":4102444800000,"account_id":"inventory-account","email":"owner@example.test"}"#;
const CALLBACK_WINNER: &[u8] = br#"{"kind":"codex_oauth","access_token":"controlled-winner-access","refresh_token":"controlled-winner-refresh","expires_at_ms":4102444800000,"account_id":"inventory-account","email":"owner@example.test"}"#;

#[actix_web::test]
async fn legacy_codex_callback_rejects_different_identity_without_changing_account() -> TestResult {
    let foreign = br#"{"kind":"codex_oauth","access_token":"controlled-foreign-access","refresh_token":"controlled-foreign-refresh","expires_at_ms":4102444800000,"account_id":"different-account","email":"owner@example.test"}"#;
    for active in [false, true] {
        for disabled in [false, true] {
            let outcome =
                legacy_callback_reauthorization(active, disabled, CALLBACK_OLD, foreign, None)
                    .await?;
            assert_eq!(outcome.status, StatusCode::CONFLICT);
            assert_eq!(
                outcome.body["error"]["code"],
                "management_credential_identity_unverified"
            );
            assert_eq!(outcome.credential["revision"], 0);
            assert_eq!(
                outcome.credential["status"],
                if disabled { "disabled" } else { "active" }
            );
            assert_eq!(outcome.oauth_status["state"], "failed");
            assert_eq!(
                outcome.before.version.revision,
                outcome.after.version.revision
            );
            // Boolean equality keeps even a failing assertion from printing sealed material.
            assert_credentials_preserved(&outcome.before.credentials, &outcome.after.credentials);
            assert_reauthorization_relationships_preserved(&outcome.before, &outcome.after);
        }
    }
    Ok(())
}

#[actix_web::test]
async fn legacy_codex_callback_rejects_unverifiable_identity_without_changing_account() -> TestResult
{
    let unknown = br#"{"kind":"codex_oauth","access_token":"controlled-unknown-access","refresh_token":"controlled-unknown-refresh","expires_at_ms":4102444800000}"#;
    let missing_id = br#"{"kind":"codex_oauth","access_token":"controlled-missing-id","refresh_token":"controlled-refresh","expires_at_ms":4102444800000,"email":"owner@example.test"}"#;
    let missing_email = br#"{"kind":"codex_oauth","access_token":"controlled-missing-email","refresh_token":"controlled-refresh","expires_at_ms":4102444800000,"account_id":"inventory-account"}"#;
    let conflicting_email = br#"{"kind":"codex_oauth","access_token":"controlled-email-conflict","refresh_token":"controlled-refresh","expires_at_ms":4102444800000,"account_id":"inventory-account","email":"other@example.test"}"#;
    for (old, new) in [
        (CALLBACK_OLD, unknown.as_slice()),
        (unknown.as_slice(), CALLBACK_OLD),
        (unknown.as_slice(), unknown.as_slice()),
        (CALLBACK_OLD, missing_id.as_slice()),
        (CALLBACK_OLD, missing_email.as_slice()),
        (CALLBACK_OLD, conflicting_email.as_slice()),
    ] {
        for active in [false, true] {
            for disabled in [false, true] {
                let outcome =
                    legacy_callback_reauthorization(active, disabled, old, new, None).await?;
                assert_eq!(outcome.status, StatusCode::CONFLICT);
                assert_eq!(
                    outcome.body["error"]["code"],
                    "management_credential_identity_unverified"
                );
                assert_eq!(outcome.credential["revision"], 0);
                assert_eq!(
                    outcome.credential["status"],
                    if disabled { "disabled" } else { "active" }
                );
                assert_eq!(outcome.oauth_status["state"], "failed");
                assert_eq!(
                    outcome.before.version.revision,
                    outcome.after.version.revision
                );
                assert_credentials_preserved(
                    &outcome.before.credentials,
                    &outcome.after.credentials,
                );
                assert_reauthorization_relationships_preserved(&outcome.before, &outcome.after);
            }
        }
    }
    Ok(())
}

#[actix_web::test]
async fn legacy_codex_callback_updates_same_identity_and_preserves_disabled_intent() -> TestResult {
    for active in [false, true] {
        for disabled in [false, true] {
            let outcome = legacy_callback_reauthorization(
                active,
                disabled,
                CALLBACK_OLD,
                CALLBACK_SAME,
                None,
            )
            .await?;
            assert_eq!(outcome.status, StatusCode::ACCEPTED);
            assert_eq!(outcome.body["state"], "complete");
            assert_eq!(outcome.credential["revision"], 1);
            assert_eq!(
                outcome.credential["status"],
                if disabled { "disabled" } else { "active" }
            );
            assert_eq!(outcome.after.version.revision, i64::from(!active));
            assert_reauthorization_relationships_preserved(&outcome.before, &outcome.after);
            assert_eq!(
                outcome.before.credentials.len(),
                outcome.after.credentials.len()
            );
            assert_credentials_preserved(
                &outcome.before.credentials[1..],
                &outcome.after.credentials[1..],
            );
            let before = &outcome.before.credentials[0];
            let after = &outcome.after.credentials[0];
            assert_eq!(after.id.as_str(), "account-000");
            assert_eq!(before.upstream_id, after.upstream_id);
            assert_eq!(before.kind, after.kind);
            assert_eq!(before.status, after.status);
            assert_eq!(after.revision, 1);
            assert!(
                before.encrypted_secret.ciphertext() != after.encrypted_secret.ciphertext(),
                "same-identity callback must save new authorization"
            );
            let version = ConfigVersionId::try_new(VERSION)?;
            let plaintext = reauthorization_store()?.open(
                &after.encrypted_secret,
                &credential_associated_data(&version, &after.id, &after.upstream_id)?,
            )?;
            assert!(
                plaintext.as_bytes() == CALLBACK_SAME,
                "persisted authorization must equal the controlled exchange result"
            );
        }
    }
    Ok(())
}

#[actix_web::test]
async fn legacy_codex_callback_preserves_concurrent_winner_after_token_exchange() -> TestResult {
    for active in [false, true] {
        for disabled in [false, true] {
            let concurrent = ConcurrentReauthorization::new(false);
            let outcome = legacy_callback_reauthorization(
                active,
                disabled,
                CALLBACK_OLD,
                CALLBACK_SAME,
                Some(concurrent.clone()),
            )
            .await?;
            let guard = concurrent.winner.lock().map_err(|_| "winner lock")?;
            let winner = guard.as_ref().ok_or("concurrent update did not commit")?;
            assert_eq!(outcome.status, StatusCode::CONFLICT);
            assert_eq!(
                outcome.body["error"]["code"],
                "management_credential_revision_conflict"
            );
            assert_eq!(outcome.credential["revision"], 1);
            assert_eq!(
                outcome.credential["status"],
                if active && !disabled {
                    "active"
                } else {
                    "disabled"
                }
            );
            assert_eq!(winner.version.revision, if active { 0 } else { 2 });
            assert_eq!(outcome.after.version.revision, winner.version.revision);
            assert_credentials_preserved(&winner.credentials, &outcome.after.credentials);
            assert_reauthorization_relationships_preserved(winner, &outcome.after);
            let after = &outcome.after.credentials[0];
            let version = ConfigVersionId::try_new(VERSION)?;
            let plaintext = reauthorization_store()?.open(
                &after.encrypted_secret,
                &credential_associated_data(&version, &after.id, &after.upstream_id)?,
            )?;
            assert!(
                plaintext.as_bytes() == CALLBACK_WINNER,
                "late callback overwrote the concurrent winner"
            );
        }
    }
    Ok(())
}

#[actix_web::test]
async fn legacy_codex_callback_rejects_changed_draft_without_partial_credential_write() -> TestResult
{
    for disabled in [false, true] {
        let concurrent = ConcurrentReauthorization::new(true);
        let outcome = legacy_callback_reauthorization(
            false,
            disabled,
            CALLBACK_OLD,
            CALLBACK_SAME,
            Some(concurrent.clone()),
        )
        .await?;
        let guard = concurrent.winner.lock().map_err(|_| "winner lock")?;
        let winner = guard
            .as_ref()
            .ok_or("concurrent configuration update did not commit")?;
        assert_eq!(outcome.status, StatusCode::CONFLICT);
        assert_eq!(
            outcome.body["error"]["code"],
            "management_revision_conflict"
        );
        assert_eq!(outcome.credential["revision"], 0);
        assert_eq!(
            outcome.credential["status"],
            if disabled { "disabled" } else { "active" }
        );
        assert_eq!(outcome.oauth_status["state"], "failed");
        assert_eq!(winner.version.revision, 1);
        assert_eq!(outcome.after.version.revision, winner.version.revision);
        assert_credentials_preserved(&winner.credentials, &outcome.after.credentials);
        assert_reauthorization_relationships_preserved(winner, &outcome.after);
    }
    Ok(())
}

#[actix_web::test]
async fn first_codex_authorization_creates_only_after_callback_and_rejects_replay() -> TestResult {
    let exchanges = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (file, state) = fixture_with_workflow(
        false,
        Box::new(
            gateway_http_actix::management_resources::CodexOAuthManagementWorkflow::with_exchange(
                Box::new(SyntheticCodexExchange(exchanges.clone())),
            ),
        ),
    )?;
    let db = gateway_store::open(&file.0)?;
    db.execute(
        "UPDATE upstreams SET kind='codex' WHERE config_version_id=?1 AND id='owner-a'",
        [VERSION],
    )?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let path = "/admin/upstreams/owner-a/codex-authorization/start";
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri(path))
            .insert_header(("If-Match", "rev-0"))
            .set_json(serde_json::json!({"id":"new-codex"}))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let started: Value = test::read_body_json(response).await;
    let receipt_path = format!(
        "/admin/account-authorization/{}",
        started["session_id"]
            .as_str()
            .ok_or("reconciliation handle")?
    );
    let url = url::Url::parse(started["authorization_url"].as_str().ok_or("URL")?)?;
    let state = url
        .query_pairs()
        .find(|(k, _)| k == "state")
        .ok_or("state")?
        .1
        .into_owned();
    let count = || {
        db.query_row(
            "SELECT COUNT(*) FROM upstream_credentials WHERE config_version_id=?1",
            [VERSION],
            |row| row.get::<_, i64>(0),
        )
    };
    assert_eq!(
        count()?,
        250,
        "starting must not create a placeholder account"
    );
    let callback =
        serde_json::json!({"id":"new-codex","callback":{"state":state,"code":"synthetic-code"}});
    let response = test::call_service(
        &app,
        authorized(
            test::TestRequest::post().uri("/admin/upstreams/owner-b/codex-authorization/callback"),
        )
        .insert_header(("If-Match", "rev-0"))
        .set_json(&callback)
        .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(count()?, 250);
    let callback_path = "/admin/upstreams/owner-a/codex-authorization/callback";
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri(callback_path))
            .insert_header(("If-Match", "rev-0"))
            .set_json(&callback)
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(response.headers().get("ETag").ok_or("etag")?, "\"rev-1\"");
    let credential: Value = test::read_body_json(response).await;
    assert_eq!(credential["id"], "new-codex");
    assert_eq!(credential["kind"], "oauth_json");
    assert!(!credential.to_string().contains("synthetic-first-access"));
    assert_eq!(count()?, 251);
    for _ in 0..2 {
        let response = test::call_service(
            &app,
            authorized(test::TestRequest::get().uri(&receipt_path)).to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let receipt: Value = test::read_body_json(response).await;
        assert_eq!(receipt["state"], "completed");
        assert_eq!(receipt["credential_id"], "new-codex");
        assert_eq!(receipt["revision"], "rev-1");
        assert_eq!(receipt["started_revision"], "rev-0");
        assert!(receipt.get("authorization_url").is_none());
        assert!(!receipt.to_string().contains("synthetic-first-access"));
    }
    assert_eq!(
        exchanges.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "readback never exchanges Provider material"
    );
    let wrong_version = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri(&receipt_path))
            .insert_header(("X-Config-Version", "different-version"))
            .to_request(),
    )
    .await;
    assert_eq!(wrong_version.status(), StatusCode::NOT_FOUND);
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri(callback_path))
            .insert_header(("If-Match", "rev-1"))
            .set_json(&callback)
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(count()?, 251);
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri(path))
            .insert_header(("If-Match", "rev-1"))
            .set_json(serde_json::json!({"id":"cancelled-codex"}))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let response = test::call_service(
        &app,
        authorized(
            test::TestRequest::post().uri("/admin/upstreams/owner-a/codex-authorization/cancel"),
        )
        .insert_header(("If-Match", "rev-1"))
        .set_json(serde_json::json!({"id":"cancelled-codex"}))
        .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(count()?, 251);
    Ok(())
}

struct SyntheticClaudeExchange(usize);
impl gateway_http_actix::management_resources::ManagementCodexOAuthExchange
    for SyntheticClaudeExchange
{
    fn exchange(
        &mut self,
        _: &CredentialId,
        _: zeroize::Zeroizing<String>,
        _: zeroize::Zeroizing<Vec<u8>>,
    ) -> Option<zeroize::Zeroizing<Vec<u8>>> {
        self.0 += 1;
        Some(zeroize::Zeroizing::new(serde_json::to_vec(&serde_json::json!({"kind":"claude_oauth","access_token":format!("synthetic-claude-{}",self.0),"refresh_token":"synthetic-refresh","expires_at_ms":4_102_444_800_000_i64,"account_id":if self.0<3{"claude-account"}else{"wrong-account"},"email":"claude@example.test"})).ok()?))
    }
}

#[actix_web::test]
async fn claude_enrollment_and_reauthorization_keep_one_identity_and_reject_wrong_account()
-> TestResult {
    use gateway_http_actix::management_resources::CodexOAuthManagementWorkflow;
    let (file, state) = fixture(false)?;
    let state = state.with_claude_workflow(Box::new(CodexOAuthManagementWorkflow::with_exchange(
        Box::new(SyntheticClaudeExchange(0)),
    )));
    let db = gateway_store::open(&file.0)?;
    db.execute(
        "UPDATE upstreams SET kind='claude' WHERE config_version_id=?1 AND id='owner-a'",
        [VERSION],
    )?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    for (round, revision, replace, expected) in [
        (0, "rev-0", false, StatusCode::CREATED),
        (1, "rev-1", true, StatusCode::OK),
        (2, "rev-2", true, StatusCode::CONFLICT),
    ] {
        let response = test::call_service(
            &app,
            authorized(
                test::TestRequest::post()
                    .uri("/admin/upstreams/owner-a/claude-authorization/start"),
            )
            .insert_header(("If-Match", revision))
            .set_json(serde_json::json!({"id":"claude-enrolled","replace_existing":replace}))
            .to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        let started: Value = test::read_body_json(response).await;
        let url = url::Url::parse(started["authorization_url"].as_str().ok_or("URL")?)?;
        let state = url
            .query_pairs()
            .find(|(k, _)| k == "state")
            .ok_or("state")?
            .1
            .into_owned();
        let response=test::call_service(&app,authorized(test::TestRequest::post().uri("/admin/upstreams/owner-a/claude-authorization/callback")).insert_header(("If-Match",revision)).set_json(serde_json::json!({"id":"claude-enrolled","replace_existing":replace,"callback":{"state":state,"code":"synthetic-code"}})).to_request()).await;
        assert_eq!(response.status(), expected, "round {round}");
        if round < 2 {
            let body: Value = test::read_body_json(response).await;
            assert_eq!(body["id"], "claude-enrolled");
            assert_eq!(body["revision"], round);
            assert!(!body.to_string().contains("synthetic-refresh"));
        } else {
            let body: Value = test::read_body_json(response).await;
            assert_eq!(
                body["error"]["code"],
                "management_credential_identity_unverified"
            );
        }
        let count: i64 = db.query_row(
            "SELECT COUNT(*) FROM upstream_credentials WHERE config_version_id=?1",
            [VERSION],
            |row| row.get(0),
        )?;
        assert_eq!(count, 251);
    }
    let revision:i64=db.query_row("SELECT revision FROM upstream_credentials WHERE config_version_id=?1 AND id='claude-enrolled'",[VERSION],|row|row.get(0))?;
    assert_eq!(
        revision, 1,
        "wrong account must not replace the stored authorization"
    );
    let response = test::call_service(
        &app,
        authorized(
            test::TestRequest::get().uri("/admin/accounts/inventory?q=claude%40example.test"),
        )
        .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = test::read_body_json(response).await;
    assert_eq!(body["total"], 1);
    assert_eq!(body["items"][0]["identity"]["email"], "claude@example.test");
    assert!(
        body["items"][0]["operations"]
            .as_array()
            .ok_or("operations")?
            .contains(&serde_json::json!("reauthorize"))
    );
    Ok(())
}

#[actix_web::test]
async fn legacy_claude_oauth_reauthorization_keeps_its_compatible_owner() -> TestResult {
    use gateway_http_actix::management_resources::CodexOAuthManagementWorkflow;
    let (file, state) = fixture(false)?;
    let db = gateway_store::open(&file.0)?;
    db.execute(
        "UPDATE upstreams SET kind='anthropic-compatible' WHERE config_version_id=?1 AND id='owner-b'",
        [VERSION],
    )?;
    let state = state.with_claude_workflow(Box::new(CodexOAuthManagementWorkflow::with_exchange(
        Box::new(SyntheticClaudeExchange(0)),
    )));
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let stored = test::call_service(
        &app,
        authorized(test::TestRequest::patch().uri("/admin/credentials/account-001"))
            .insert_header(("If-Match", "rev-0"))
            .set_json(serde_json::json!({"id":"account-001","kind":"bearer","status":"active","secret":"{\"kind\":\"claude_oauth\",\"access_token\":\"legacy-access\",\"refresh_token\":\"legacy-refresh\",\"expires_at_ms\":4102444800000,\"account_id\":\"claude-account\"}"}))
            .to_request(),
    )
    .await;
    assert_eq!(stored.status(), StatusCode::OK);
    let stored_kind: String = db.query_row(
        "SELECT kind FROM upstream_credentials WHERE config_version_id=?1 AND id='account-001'",
        [VERSION],
        |row| row.get(0),
    )?;
    assert_eq!(stored_kind, "bearer");
    assert!(matches!(
        provider_anthropic_compatible::ClaudeRuntimeCredential::import_at(
            br#"{"kind":"claude_oauth","access_token":"legacy-access","refresh_token":"legacy-refresh","expires_at_ms":4102444800000,"account_id":"claude-account"}"#,
            0,
        ),
        Ok(provider_anthropic_compatible::ClaudeRuntimeCredential::OAuth(_))
    ));
    let start = test::call_service(
        &app,
        authorized(
            test::TestRequest::post().uri("/admin/upstreams/owner-b/claude-authorization/start"),
        )
        .insert_header(("If-Match", "rev-1"))
        .set_json(serde_json::json!({"id":"account-001","replace_existing":true}))
        .to_request(),
    )
    .await;
    assert_eq!(start.status(), StatusCode::ACCEPTED);
    let start: Value = test::read_body_json(start).await;
    let authorization_url = url::Url::parse(start["authorization_url"].as_str().ok_or("URL")?)?;
    let state = authorization_url
        .query_pairs()
        .find(|(key, _)| key == "state")
        .ok_or("state")?
        .1
        .into_owned();
    let completed = test::call_service(
        &app,
        authorized(
            test::TestRequest::post().uri("/admin/upstreams/owner-b/claude-authorization/callback"),
        )
        .insert_header(("If-Match", "rev-1"))
        .set_json(serde_json::json!({"id":"account-001","replace_existing":true,"callback":{"state":state,"code":"synthetic-code"}}))
        .to_request(),
    )
    .await;
    assert_eq!(completed.status(), StatusCode::OK);
    let retained: (String, String, i64) = db.query_row(
        "SELECT upstream_id,status,revision FROM upstream_credentials WHERE config_version_id=?1 AND id='account-001'",
        [VERSION],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(retained, ("owner-b".to_owned(), "active".to_owned(), 2));
    Ok(())
}

#[actix_web::test]
async fn repeated_oauth_import_rotates_one_account_but_keeps_other_members_separate() -> TestResult
{
    let (file, state) = fixture(false)?;
    let db = gateway_store::open(&file.0)?;
    db.execute(
        "UPDATE upstreams SET kind='codex' WHERE config_version_id=?1 AND id='owner-a'",
        [VERSION],
    )?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    for (index, id, email, expected, retained) in [
        (
            0,
            "first-import",
            "first@example.test",
            StatusCode::CREATED,
            "first-import",
        ),
        (
            1,
            "repeat-import",
            "first@example.test",
            StatusCode::OK,
            "first-import",
        ),
        (
            2,
            "other-member",
            "second@example.test",
            StatusCode::CREATED,
            "other-member",
        ),
    ] {
        let secret=serde_json::json!({"kind":"codex_oauth","access_token":format!("synthetic-token-{index}"),"refresh_token":format!("synthetic-refresh-{index}"),"expires_at_ms":4_102_444_800_000_i64,"account_id":"shared-workspace","email":email}).to_string();
        let response = test::call_service(
            &app,
            authorized(test::TestRequest::post().uri("/admin/upstreams/owner-a/account-import"))
                .insert_header(("If-Match", format!("rev-{index}")))
                .set_json(serde_json::json!({"id":id,"channel":"codex","secret":secret}))
                .to_request(),
        )
        .await;
        assert_eq!(response.status(), expected);
        let body: Value = test::read_body_json(response).await;
        assert_eq!(body["id"], retained);
    }
    let count: i64 = db.query_row(
        "SELECT COUNT(*) FROM upstream_credentials WHERE config_version_id=?1",
        [VERSION],
        |row| row.get(0),
    )?;
    assert_eq!(count, 252);
    let revision:i64=db.query_row("SELECT revision FROM upstream_credentials WHERE config_version_id=?1 AND id='first-import'",[VERSION],|row|row.get(0))?;
    assert_eq!(revision, 1);
    Ok(())
}

#[actix_web::test]
async fn account_plan_filter_keeps_unknown_separate_from_free_and_preserves_auth_state()
-> TestResult {
    let (file, state) = fixture(false)?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let response=test::call_service(&app,authorized(test::TestRequest::patch().uri("/admin/credentials/account-000")).insert_header(("If-Match","rev-0")).set_json(serde_json::json!({"id":"account-000","kind":"bearer","status":"active","secret":r#"{"kind":"claude_oauth","access_token":"a","refresh_token":"r","expires_at_ms":4102444800000,"email":"plan@example.test","plan":"free"}"#})).to_request()).await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri("/admin/accounts/inventory?plan=free"))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let page: Value = test::read_body_json(response).await;
    assert_eq!(page["total"], 1);
    assert_eq!(page["plan_totals"]["free"], 1);
    assert_eq!(page["unobserved_plan_total"], 249);
    assert_eq!(page["items"][0]["managed"]["authentication"], "oauth");
    assert_eq!(page["items"][0]["plan_source"], "imported_metadata");
    let response = test::call_service(
        &app,
        authorized(
            test::TestRequest::get().uri("/admin/accounts/inventory?without_plan=true&limit=1"),
        )
        .to_request(),
    )
    .await;
    let page: Value = test::read_body_json(response).await;
    assert_eq!(page["total"], 249);
    assert!(page["items"][0]["plan"].is_null());
    let response = test::call_service(
        &app,
        authorized(
            test::TestRequest::get().uri("/admin/accounts/inventory?without_plan=true&plan=free"),
        )
        .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let db = gateway_store::open(&file.0)?;
    for status in ["unauthorized", "cooling"] {
        db.execute("UPDATE upstream_credentials SET status=?1 WHERE config_version_id=?2 AND id='account-000'",(status,VERSION))?;
        let response = test::call_service(
            &app,
            authorized(test::TestRequest::get().uri("/admin/accounts/inventory?plan=free"))
                .to_request(),
        )
        .await;
        let row: Value = test::read_body_json(response).await;
        assert_eq!(row["items"][0]["managed"]["credential"]["status"], status);
    }
    Ok(())
}

#[actix_web::test]
async fn native_plan_observations_are_filterable_and_invalidate_old_cursors() -> TestResult {
    use gateway_core::{
        ProviderAccountEntitlement, ProviderAccountEntitlementConfidence as Confidence,
        ProviderAccountEntitlementSource as Source, ProviderAccountEntitlementTier as Tier,
    };
    let (file, resources) = fixture(false)?;
    let key = KeyVersion::try_new(1)?;
    let secrets = SecretStore::new(MasterKeyRing::try_new(
        key,
        [(key, MasterKey::try_from_bytes([0x51; 32])?)],
    )?);
    let pool = std::sync::Arc::new(provider_grok::GrokAccountPoolStore::try_open(
        &file.0, secrets,
    )?);
    let native =
        gateway_http_actix::management_resources::native_accounts::NativeAccountManagement::new(
            pool.clone(),
        )?
        .with_identity_transport(std::sync::Arc::new(SessionIdentityFixture(
            std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        )));
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(resources.with_native_accounts(native)))
            .configure(configure_management_resources),
    )
    .await;
    let now = i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis())?;
    let secret=serde_json::json!({"kind":"grok_web_sso","account_ref":"plan-account","lineage_ref":"plan-lineage","revision":1,"expires_at_ms":now+600_000,"cookies":[{"name":"sso","value":"synthetic-plan-cookie","domain":"grok.com","path":"/","secure":true,"http_only":true}]}).to_string();
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri("/admin/native-accounts/import"))
            .set_json(serde_json::json!({"id":"native-plan","channel":"grok.web","secret":secret}))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let id = pool.managed_account_page(1, "", "", None)?.items[0]
        .id
        .clone();
    pool.set_account_entitlement(
        &id,
        ProviderAccountEntitlement::try_new(
            Tier::GrokWebBasic,
            Source::ImportedMetadata,
            Confidence::Declared,
            now + 1,
        )?,
    )?;
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri("/admin/accounts/inventory?plan=basic"))
            .to_request(),
    )
    .await;
    let page: Value = test::read_body_json(response).await;
    assert_eq!(page["total"], 1);
    assert_eq!(page["items"][0]["plan"], "basic");
    assert!(page["items"][0]["native"].as_bool().ok_or("native")?);
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri("/admin/accounts/inventory?limit=1")).to_request(),
    )
    .await;
    let page: Value = test::read_body_json(response).await;
    let cursor = page["next_cursor"].as_str().ok_or("cursor")?;
    pool.set_account_entitlement(
        &id,
        ProviderAccountEntitlement::try_new(
            Tier::GrokWebHeavy,
            Source::ImportedMetadata,
            Confidence::Declared,
            now + 2,
        )?,
    )?;
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri(&format!(
            "/admin/accounts/inventory?limit=1&cursor={cursor}"
        )))
        .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    Ok(())
}

#[actix_web::test]
#[allow(clippy::too_many_lines)] // One fixture verifies enrollment, replacement and stale-session rejection.
async fn kiro_device_enrollment_has_no_placeholder_and_persists_only_after_exchange() -> TestResult
{
    use gateway_http_actix::management_resources::kiro_device::KiroDeviceWorkflow;
    let (file, state) = fixture(false)?;
    let db = gateway_store::open(&file.0)?;
    db.execute(
        "UPDATE upstreams SET kind='kiro' WHERE id='owner-a' AND config_version_id=?1",
        [VERSION],
    )?;
    let workflow = KiroDeviceWorkflow::with_transport(Box::new(|url, body| {
        if url.ends_with("/client/register") {
            return Ok(
                serde_json::json!({"clientId":"synthetic-client","clientSecret":"synthetic-secret"}),
            );
        }
        if url.ends_with("/device_authorization") {
            return Ok(
                serde_json::json!({"deviceCode":"synthetic-device","userCode":"ABCD-EFGH","verificationUri":"https://view.awsapps.com/start/#/device","expiresIn":300,"interval":5}),
            );
        }
        if url.ends_with("/token") && body["deviceCode"] == "synthetic-device" {
            return Ok(
                serde_json::json!({"accessToken":"synthetic-access","refreshToken":"synthetic-refresh","expiresIn":3600}),
            );
        }
        Err(())
    }));
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state.with_kiro_workflow(workflow)))
            .configure(configure_management_resources),
    )
    .await;
    let start = test::call_service(
        &app,
        authorized(
            test::TestRequest::post().uri("/admin/upstreams/owner-a/kiro-authorization/start"),
        )
        .insert_header(("If-Match", "rev-0"))
        .set_json(serde_json::json!({"id":"new-kiro"}))
        .to_request(),
    )
    .await;
    assert_eq!(start.status(), StatusCode::OK);
    let body: Value = test::read_body_json(start).await;
    assert!(!body.to_string().contains("synthetic-secret"));
    let session = body["session_id"].as_str().ok_or("session")?;
    let count: i64 = db.query_row(
        "SELECT COUNT(*) FROM upstream_credentials WHERE id='new-kiro'",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(count, 0);
    let payload = serde_json::json!({"id":"new-kiro","session_id":session});
    let early = test::call_service(
        &app,
        authorized(
            test::TestRequest::post().uri("/admin/upstreams/owner-a/kiro-authorization/poll"),
        )
        .insert_header(("If-Match", "rev-0"))
        .set_json(&payload)
        .to_request(),
    )
    .await;
    let early: Value = test::read_body_json(early).await;
    assert_eq!(early["state"], "pending");
    tokio::time::sleep(std::time::Duration::from_millis(5100)).await;
    let done = test::call_service(
        &app,
        authorized(
            test::TestRequest::post().uri("/admin/upstreams/owner-a/kiro-authorization/poll"),
        )
        .insert_header(("If-Match", "rev-0"))
        .set_json(&payload)
        .to_request(),
    )
    .await;
    assert_eq!(done.status(), StatusCode::CREATED);
    let done: Value = test::read_body_json(done).await;
    assert_eq!(done["credential_id"], "new-kiro");
    let replay = test::call_service(
        &app,
        authorized(
            test::TestRequest::post().uri("/admin/upstreams/owner-a/kiro-authorization/poll"),
        )
        .insert_header(("If-Match", "rev-1"))
        .set_json(&payload)
        .to_request(),
    )
    .await;
    assert_eq!(replay.status(), StatusCode::CONFLICT);
    let count: i64 = db.query_row(
        "SELECT COUNT(*) FROM upstream_credentials WHERE id='new-kiro'",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(count, 1);
    let credential_revision: i64 = db.query_row(
        "SELECT revision FROM upstream_credentials WHERE config_version_id=?1 AND id='new-kiro'",
        [VERSION],
        |r| r.get(0),
    )?;
    let disabled = test::call_service(
        &app,
        authorized(test::TestRequest::patch().uri("/admin/credentials/new-kiro/status"))
            .insert_header(("If-Match", "rev-1"))
            .set_json(
                serde_json::json!({"status":"disabled","credential_revision":credential_revision}),
            )
            .to_request(),
    )
    .await;
    assert_eq!(disabled.status(), StatusCode::OK);
    let binding=test::call_service(&app,authorized(test::TestRequest::post().uri("/admin/endpoints/endpoint-owner-a/credential-bindings")).insert_header(("If-Match","rev-2")).set_json(serde_json::json!({"credential_id":"new-kiro","enabled":true,"priority":7,"weight":3,"concurrency":2})).to_request()).await;
    assert_eq!(binding.status(), StatusCode::CREATED);
    let before_reauthorization: i64 = db.query_row(
        "SELECT revision FROM upstream_credentials WHERE config_version_id=?1 AND id='new-kiro'",
        [VERSION],
        |row| row.get(0),
    )?;
    let repeated = test::call_service(
        &app,
        authorized(
            test::TestRequest::post().uri("/admin/upstreams/owner-a/kiro-authorization/start"),
        )
        .insert_header(("If-Match", "rev-3"))
        .set_json(serde_json::json!({"id":"new-kiro","replace_existing":true}))
        .to_request(),
    )
    .await;
    assert_eq!(repeated.status(), StatusCode::OK);
    let repeated: Value = test::read_body_json(repeated).await;
    tokio::time::sleep(std::time::Duration::from_millis(5100)).await;
    let replaced=test::call_service(&app,authorized(test::TestRequest::post().uri("/admin/upstreams/owner-a/kiro-authorization/poll")).insert_header(("If-Match","rev-3")).set_json(serde_json::json!({"id":"new-kiro","replace_existing":true,"session_id":repeated["session_id"]})).to_request()).await;
    assert_eq!(replaced.status(), StatusCode::CONFLICT);
    let replaced: Value = test::read_body_json(replaced).await;
    assert_eq!(
        replaced["error"]["code"],
        "management_credential_identity_unverified"
    );
    let retained_revision: i64 = db.query_row(
        "SELECT revision FROM upstream_credentials WHERE config_version_id=?1 AND id='new-kiro'",
        [VERSION],
        |row| row.get(0),
    )?;
    assert_eq!(
        retained_revision, before_reauthorization,
        "unverified device identity cannot replace the original material"
    );
    let account:(i64,String)=db.query_row("SELECT count(*),status FROM upstream_credentials WHERE config_version_id=?1 AND id='new-kiro'",[VERSION],|r|Ok((r.get(0)?,r.get(1)?)))?;
    assert_eq!(account, (1, "disabled".into()));
    let retained:i64=db.query_row("SELECT count(*) FROM endpoint_credential_bindings WHERE config_version_id=?1 AND credential_id='new-kiro' AND priority=7 AND weight=3 AND concurrency=2",[VERSION],|r|r.get(0))?;
    assert_eq!(retained, 1);
    let pending = test::call_service(
        &app,
        authorized(
            test::TestRequest::post().uri("/admin/upstreams/owner-a/kiro-authorization/start"),
        )
        .insert_header(("If-Match", "rev-3"))
        .set_json(serde_json::json!({"id":"new-kiro","replace_existing":true}))
        .to_request(),
    )
    .await;
    let pending: Value = test::read_body_json(pending).await;
    let credential_revision: i64 = db.query_row(
        "SELECT revision FROM upstream_credentials WHERE config_version_id=?1 AND id='new-kiro'",
        [VERSION],
        |r| r.get(0),
    )?;
    let changed = test::call_service(
        &app,
        authorized(test::TestRequest::patch().uri("/admin/credentials/new-kiro/status"))
            .insert_header(("If-Match", "rev-3"))
            .set_json(
                serde_json::json!({"status":"active","credential_revision":credential_revision}),
            )
            .to_request(),
    )
    .await;
    assert_eq!(changed.status(), StatusCode::OK);
    let stale=test::call_service(&app,authorized(test::TestRequest::post().uri("/admin/upstreams/owner-a/kiro-authorization/poll")).insert_header(("If-Match","rev-4")).set_json(serde_json::json!({"id":"new-kiro","replace_existing":true,"session_id":pending["session_id"]})).to_request()).await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);

    Ok(())
}

#[actix_web::test]
async fn kiro_device_denial_is_terminal_and_never_creates_an_account() -> TestResult {
    use gateway_http_actix::management_resources::kiro_device::KiroDeviceWorkflow;
    let (file, state) = fixture(false)?;
    let db = gateway_store::open(&file.0)?;
    db.execute(
        "UPDATE upstreams SET kind='kiro' WHERE id='owner-a' AND config_version_id=?1",
        [VERSION],
    )?;
    let workflow = KiroDeviceWorkflow::with_transport(Box::new(|url, _body| {
        if url.ends_with("/client/register") {
            return Ok(
                serde_json::json!({"clientId":"synthetic-client","clientSecret":"synthetic-secret"}),
            );
        }
        if url.ends_with("/device_authorization") {
            return Ok(
                serde_json::json!({"deviceCode":"synthetic-device","userCode":"ABCD-EFGH","verificationUri":"https://view.awsapps.com/start/#/device","expiresIn":300,"interval":5}),
            );
        }
        if url.ends_with("/token") {
            return Ok(serde_json::json!({"error":"access_denied"}));
        }
        Err(())
    }));
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state.with_kiro_workflow(workflow)))
            .configure(configure_management_resources),
    )
    .await;
    let start = test::call_service(
        &app,
        authorized(
            test::TestRequest::post().uri("/admin/upstreams/owner-a/kiro-authorization/start"),
        )
        .insert_header(("If-Match", "rev-0"))
        .set_json(serde_json::json!({"id":"denied-kiro"}))
        .to_request(),
    )
    .await;
    assert_eq!(start.status(), StatusCode::OK);
    let start: Value = test::read_body_json(start).await;
    tokio::time::sleep(std::time::Duration::from_millis(5100)).await;
    let denied = test::call_service(
        &app,
        authorized(
            test::TestRequest::post().uri("/admin/upstreams/owner-a/kiro-authorization/poll"),
        )
        .insert_header(("If-Match", "rev-0"))
        .set_json(serde_json::json!({"id":"denied-kiro","session_id":start["session_id"]}))
        .to_request(),
    )
    .await;
    assert_eq!(denied.status(), StatusCode::OK);
    let denied: Value = test::read_body_json(denied).await;
    assert_eq!(denied["state"], "denied");
    let count: i64 = db.query_row(
        "SELECT COUNT(*) FROM upstream_credentials WHERE config_version_id=?1 AND id='denied-kiro'",
        [VERSION],
        |row| row.get(0),
    )?;
    assert_eq!(count, 0);
    Ok(())
}

#[actix_web::test]
async fn kiro_target_preparation_is_region_owned_and_uses_the_fixed_runtime_shape() -> TestResult {
    let (file, state) = fixture(false)?;
    let db = gateway_store::open(&file.0)?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let prepared = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri("/admin/account-channels/kiro/prepare-target"))
            .insert_header(("If-Match", "rev-0"))
            .set_json(serde_json::json!({"region":"ap-southeast-1"}))
            .to_request(),
    )
    .await;
    assert_eq!(prepared.status(), StatusCode::OK);
    let prepared: Value = test::read_body_json(prepared).await;
    assert_eq!(prepared["upstream_id"], "kiro-ap-southeast-1");
    assert_eq!(prepared["endpoint_id"], "kiro-ap-southeast-1-messages");
    let endpoint: (String, String, String, String, Option<String>) = db.query_row(
        "SELECT adapter_id,api_format,base_url,inference_path,models_path FROM upstream_endpoints WHERE config_version_id=?1 AND id='kiro-ap-southeast-1-messages'",
        [VERSION],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
    )?;
    assert_eq!(
        endpoint,
        (
            "kiro.messages".to_owned(),
            "anthropic/messages".to_owned(),
            "https://runtime.ap-southeast-1.kiro.dev".to_owned(),
            "/".to_owned(),
            None,
        )
    );
    let repeat = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri("/admin/account-channels/kiro/prepare-target"))
            .insert_header(("If-Match", "rev-3"))
            .set_json(serde_json::json!({"region":"ap-southeast-1"}))
            .to_request(),
    )
    .await;
    assert_eq!(repeat.status(), StatusCode::OK);
    let repeat: Value = test::read_body_json(repeat).await;
    assert_eq!(repeat["prepared"], false);
    let hosts: String = db.query_row("SELECT allowed_hosts_json FROM egress_policies WHERE config_version_id=?1 AND id='kiro-ap-southeast-1-egress'",[VERSION],|r|r.get(0))?;
    assert_eq!(
        serde_json::from_str::<Value>(&hosts)?,
        serde_json::json!([
            "runtime.ap-southeast-1.kiro.dev",
            "q.ap-southeast-1.amazonaws.com",
            "management.ap-southeast-1.kiro.dev"
        ])
    );
    db.execute("UPDATE egress_policies SET allowed_hosts_json=?1 WHERE config_version_id=?2 AND id='kiro-ap-southeast-1-egress'", [r#"["runtime.ap-southeast-1.kiro.dev"]"#,VERSION])?;
    let repaired = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri("/admin/account-channels/kiro/prepare-target"))
            .insert_header(("If-Match", "rev-4"))
            .set_json(serde_json::json!({"region":"ap-southeast-1"}))
            .to_request(),
    )
    .await;
    assert_eq!(repaired.status(), StatusCode::OK);
    let repaired: Value = test::read_body_json(repaired).await;
    assert_eq!(repaired["prepared"], true);
    let hosts: String = db.query_row("SELECT allowed_hosts_json FROM egress_policies WHERE config_version_id=?1 AND id='kiro-ap-southeast-1-egress'",[VERSION],|r|r.get(0))?;
    assert!(hosts.contains("q.ap-southeast-1.amazonaws.com"));
    db.execute("UPDATE egress_policies SET allowed_hosts_json=?1 WHERE config_version_id=?2 AND id='kiro-ap-southeast-1-egress'", [r#"["operator.example"]"#,VERSION])?;
    let conflict = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri("/admin/account-channels/kiro/prepare-target"))
            .insert_header(("If-Match", "rev-5"))
            .set_json(serde_json::json!({"region":"ap-southeast-1"}))
            .to_request(),
    )
    .await;
    assert_eq!(conflict.status(), StatusCode::CONFLICT);
    Ok(())
}

#[actix_web::test]
async fn kiro_import_uses_its_prepared_region_target_without_an_endpoint_binding() -> TestResult {
    let (file, state) = fixture(false)?;
    let db = gateway_store::open(&file.0)?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let prepared = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri("/admin/account-channels/kiro/prepare-target"))
            .insert_header(("If-Match", "rev-0"))
            .set_json(serde_json::json!({"region":"ap-southeast-1"}))
            .to_request(),
    )
    .await;
    assert_eq!(prepared.status(), StatusCode::OK);
    let imported = test::call_service(
        &app,
        authorized(
            test::TestRequest::post().uri("/admin/upstreams/kiro-ap-southeast-1/account-import"),
        )
        .insert_header(("If-Match", "rev-3"))
        .set_json(
            serde_json::json!({"id":"imported-kiro","channel":"kiro","secret":"ksk_synthetic-key"}),
        )
        .to_request(),
    )
    .await;
    assert_eq!(imported.status(), StatusCode::CREATED);
    let binding_count: i64 = db.query_row(
        "SELECT COUNT(*) FROM endpoint_credential_bindings WHERE config_version_id=?1 AND credential_id='imported-kiro'",
        [VERSION],
        |row| row.get(0),
    )?;
    assert_eq!(binding_count, 0);
    Ok(())
}

#[actix_web::test]
async fn codex_and_claude_targets_are_prepared_without_borrowing_compatible_upstreams() -> TestResult
{
    let (file, state) = fixture(false)?;
    let db = gateway_store::open(&file.0)?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    for (path, revision, upstream, endpoint) in [
        (
            "/admin/account-channels/codex/prepare-target",
            "rev-0",
            "codex",
            "codex-responses",
        ),
        (
            "/admin/account-channels/claude/prepare-target",
            "rev-3",
            "claude",
            "claude-messages",
        ),
    ] {
        let response = test::call_service(
            &app,
            authorized(test::TestRequest::post().uri(path))
                .insert_header(("If-Match", revision))
                .to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let response: Value = test::read_body_json(response).await;
        assert_eq!(response["upstream_id"], upstream);
        assert_eq!(response["endpoint_id"], endpoint);
        assert_eq!(response["prepared"], true);
    }
    let codex: (String, String, String) = db.query_row(
        "SELECT adapter_id,base_url,inference_path FROM upstream_endpoints WHERE config_version_id=?1 AND id='codex-responses'",
        [VERSION],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(
        codex,
        (
            "openai-compatible.responses".to_owned(),
            "https://chatgpt.com/backend-api/codex".to_owned(),
            "/responses".to_owned(),
        )
    );
    let claude: (String, String, String) = db.query_row(
        "SELECT adapter_id,base_url,inference_path FROM upstream_endpoints WHERE config_version_id=?1 AND id='claude-messages'",
        [VERSION],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(
        claude,
        (
            "anthropic-compatible.messages".to_owned(),
            "https://api.anthropic.com/v1".to_owned(),
            "/messages".to_owned(),
        )
    );
    let models: Option<String> = db.query_row(
        "SELECT models_path FROM upstream_endpoints WHERE config_version_id=?1 AND id='claude-messages'",
        [VERSION], |row| row.get(0),
    )?;
    assert_eq!(models.as_deref(), Some("/models"));
    // Simulate an older canonical target without changing any credential or route.
    db.execute("UPDATE upstream_endpoints SET models_path=NULL WHERE config_version_id=?1 AND id='claude-messages'", [VERSION])?;
    let repaired = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri("/admin/account-channels/claude/prepare-target"))
            .insert_header(("If-Match", "rev-6"))
            .to_request(),
    )
    .await;
    assert_eq!(repaired.status(), StatusCode::OK);
    let models: Option<String> = db.query_row(
        "SELECT models_path FROM upstream_endpoints WHERE config_version_id=?1 AND id='claude-messages'",
        [VERSION], |row| row.get(0),
    )?;
    assert_eq!(models.as_deref(), Some("/models"));

    Ok(())
}

#[actix_web::test]
async fn named_channel_imports_use_prepared_targets_without_bindings() -> TestResult {
    let (file, state) = fixture(false)?;
    let db = gateway_store::open(&file.0)?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let codex_target = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri("/admin/account-channels/codex/prepare-target"))
            .insert_header(("If-Match", "rev-0"))
            .to_request(),
    )
    .await;
    assert_eq!(codex_target.status(), StatusCode::OK);
    let codex = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri("/admin/upstreams/codex/account-import"))
            .insert_header(("If-Match", "rev-3"))
            .set_json(serde_json::json!({"id":"imported-codex","channel":"codex","secret":"{\"kind\":\"codex_oauth\",\"access_token\":\"synthetic-access\",\"refresh_token\":\"synthetic-refresh\",\"expires_at_ms\":4102444800000,\"account_id\":\"synthetic-account\"}"}))
            .to_request(),
    )
    .await;
    assert_eq!(codex.status(), StatusCode::CREATED);
    let claude_target = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri("/admin/account-channels/claude/prepare-target"))
            .insert_header(("If-Match", "rev-4"))
            .to_request(),
    )
    .await;
    assert_eq!(claude_target.status(), StatusCode::OK);
    let claude = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri("/admin/upstreams/claude/account-import"))
            .insert_header(("If-Match", "rev-7"))
            .set_json(serde_json::json!({"id":"imported-claude","channel":"claude","secret":"{\"kind\":\"claude_oauth\",\"access_token\":\"synthetic-access\",\"refresh_token\":\"synthetic-refresh\",\"expires_at_ms\":4102444800000,\"account_id\":\"synthetic-account\"}"}))
            .to_request(),
    )
    .await;
    assert_eq!(claude.status(), StatusCode::CREATED);
    let kimi_target = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri("/admin/account-channels/kimi/prepare-target"))
            .insert_header(("If-Match", "rev-8"))
            .to_request(),
    )
    .await;
    assert_eq!(kimi_target.status(), StatusCode::OK);
    let kimi = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri("/admin/upstreams/kimi-coding/account-import"))
            .insert_header(("If-Match", "rev-11"))
            .set_json(serde_json::json!({"id":"imported-kimi","channel":"kimi-coding","secret":"{\"kind\":\"kimi_oauth\",\"access_token\":\"synthetic-access\",\"refresh_token\":\"synthetic-refresh\",\"expires_at_ms\":4102444800000,\"device_id\":\"synthetic-device\"}"}))
            .to_request(),
    )
    .await;
    assert_eq!(kimi.status(), StatusCode::CREATED);
    for credential in ["imported-codex", "imported-claude", "imported-kimi"] {
        let bindings: i64 = db.query_row(
            "SELECT COUNT(*) FROM endpoint_credential_bindings WHERE config_version_id=?1 AND credential_id=?2",
            (VERSION, credential),
            |row| row.get(0),
        )?;
        assert_eq!(bindings, 0, "{credential}");
    }
    Ok(())
}

#[actix_web::test]
async fn kimi_device_malformed_token_is_terminal_and_never_creates_an_account() -> TestResult {
    use gateway_http_actix::management_resources::kimi_device::{
        KimiDeviceHttpResponse, KimiDeviceWorkflow,
    };
    let (file, state) = fixture(false)?;
    let db = gateway_store::open(&file.0)?;
    db.execute(
        "UPDATE upstreams SET kind='kimi-coding' WHERE id='owner-a' AND config_version_id=?1",
        [VERSION],
    )?;
    let workflow = KimiDeviceWorkflow::with_transport(Box::new(|url, _form, _device_id| {
        if url == "https://auth.kimi.com/api/oauth/device_authorization" {
            return Ok(KimiDeviceHttpResponse::new(
                200,
                serde_json::json!({
                    "device_code":"synthetic-kimi-device",
                    "user_code":"KIMI-1234",
                    "verification_uri":"https://auth.kimi.com/device",
                    "expires_in":300,
                    "interval":5,
                }),
            ));
        }
        if url == "https://auth.kimi.com/api/oauth/token" {
            return Ok(KimiDeviceHttpResponse::new(
                200,
                serde_json::json!({"access_token":"incomplete-response"}),
            ));
        }
        Err(())
    }));
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state.with_kimi_workflow(workflow)))
            .configure(configure_management_resources),
    )
    .await;
    let start = test::call_service(
        &app,
        authorized(
            test::TestRequest::post().uri("/admin/upstreams/owner-a/kimi-authorization/start"),
        )
        .insert_header(("If-Match", "rev-0"))
        .set_json(serde_json::json!({"id":"malformed-kimi"}))
        .to_request(),
    )
    .await;
    assert_eq!(start.status(), StatusCode::OK);
    let start: Value = test::read_body_json(start).await;
    tokio::time::sleep(std::time::Duration::from_millis(5100)).await;
    let failed = test::call_service(
        &app,
        authorized(
            test::TestRequest::post().uri("/admin/upstreams/owner-a/kimi-authorization/poll"),
        )
        .insert_header(("If-Match", "rev-1"))
        .set_json(serde_json::json!({"id":"malformed-kimi","session_id":start["session_id"]}))
        .to_request(),
    )
    .await;
    assert_eq!(failed.status(), StatusCode::OK);
    let failed: Value = test::read_body_json(failed).await;
    assert_eq!(failed["state"], "failed");
    let count: i64 = db.query_row(
        "SELECT COUNT(*) FROM upstream_credentials WHERE config_version_id=?1 AND id='malformed-kimi'",
        [VERSION],
        |row| row.get(0),
    )?;
    assert_eq!(count, 0);
    let replay = test::call_service(
        &app,
        authorized(
            test::TestRequest::post().uri("/admin/upstreams/owner-a/kimi-authorization/poll"),
        )
        .insert_header(("If-Match", "rev-1"))
        .set_json(serde_json::json!({"id":"malformed-kimi","session_id":start["session_id"]}))
        .to_request(),
    )
    .await;
    assert_eq!(replay.status(), StatusCode::CONFLICT);
    Ok(())
}

#[actix_web::test]
async fn kimi_device_enrollment_is_channel_bound_and_persists_only_after_success() -> TestResult {
    use gateway_http_actix::management_resources::kimi_device::{
        KimiDeviceHttpResponse, KimiDeviceWorkflow,
    };
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    let (file, state) = fixture(false)?;
    let db = gateway_store::open(&file.0)?;
    db.execute(
        "UPDATE upstreams SET kind='kimi-coding' WHERE id='owner-a' AND config_version_id=?1",
        [VERSION],
    )?;
    let polls = Arc::new(AtomicUsize::new(0));
    let workflow =
        KimiDeviceWorkflow::with_transport(Box::new({
            let polls = Arc::clone(&polls);
            move |url, form, _device_id| {
                if url == "https://auth.kimi.com/api/oauth/device_authorization" {
                    assert!(form.contains("client_id="));
                    return Ok(KimiDeviceHttpResponse::new(
                        200,
                        serde_json::json!({
                            "device_code":"synthetic-kimi-device",
                            "user_code":"KIMI-1234",
                            "verification_uri":"https://auth.kimi.com/device",
                            "expires_in":300,
                            "interval":5,
                        }),
                    ));
                }
                if url == "https://auth.kimi.com/api/oauth/token" {
                    assert!(form.contains(
                        "grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Adevice_code"
                    ));
                    return match polls.fetch_add(1, Ordering::SeqCst) {
                        0 => Ok(KimiDeviceHttpResponse::new(
                            400,
                            serde_json::json!({"error":"authorization_pending"}),
                        )),
                        _ => Ok(KimiDeviceHttpResponse::new(
                            200,
                            serde_json::json!({
                                "access_token":"synthetic-kimi-access",
                                "refresh_token":"synthetic-kimi-refresh",
                                "expires_in":3600,
                            }),
                        )),
                    };
                }
                Err(())
            }
        }));
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state.with_kimi_workflow(workflow)))
            .configure(configure_management_resources),
    )
    .await;
    let start = test::call_service(
        &app,
        authorized(
            test::TestRequest::post().uri("/admin/upstreams/owner-a/kimi-authorization/start"),
        )
        .insert_header(("If-Match", "rev-0"))
        .set_json(serde_json::json!({"id":"new-kimi"}))
        .to_request(),
    )
    .await;
    assert_eq!(start.status(), StatusCode::OK);
    let start: Value = test::read_body_json(start).await;
    assert_eq!(start["state"], "pending");
    assert!(!start.to_string().contains("synthetic-kimi-device"));
    let count: i64 = db.query_row(
        "SELECT COUNT(*) FROM upstream_credentials WHERE id='new-kimi'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(count, 0);
    let body = serde_json::json!({"id":"new-kimi","session_id":start["session_id"]});
    let early = test::call_service(
        &app,
        authorized(
            test::TestRequest::post().uri("/admin/upstreams/owner-a/kimi-authorization/poll"),
        )
        .insert_header(("If-Match", "rev-1"))
        .set_json(&body)
        .to_request(),
    )
    .await;
    let early: Value = test::read_body_json(early).await;
    assert_eq!(early["state"], "pending");
    assert_eq!(polls.load(Ordering::SeqCst), 0);
    tokio::time::sleep(std::time::Duration::from_millis(5100)).await;
    let pending = test::call_service(
        &app,
        authorized(
            test::TestRequest::post().uri("/admin/upstreams/owner-a/kimi-authorization/poll"),
        )
        .insert_header(("If-Match", "rev-1"))
        .set_json(&body)
        .to_request(),
    )
    .await;
    let pending: Value = test::read_body_json(pending).await;
    assert_eq!(pending["state"], "pending");
    tokio::time::sleep(std::time::Duration::from_millis(5100)).await;
    let complete = test::call_service(
        &app,
        authorized(
            test::TestRequest::post().uri("/admin/upstreams/owner-a/kimi-authorization/poll"),
        )
        .insert_header(("If-Match", "rev-1"))
        .set_json(&body)
        .to_request(),
    )
    .await;
    assert_eq!(complete.status(), StatusCode::CREATED);
    let complete: Value = test::read_body_json(complete).await;
    assert_eq!(complete["state"], "completed");
    assert_eq!(complete["credential_id"], "new-kimi");
    let mut inventory_path = "/admin/accounts/inventory?category=kimi&limit=100".to_owned();
    let mut inventory_items = Vec::new();
    loop {
        let inventory = test::call_service(
            &app,
            authorized(test::TestRequest::get().uri(&inventory_path)).to_request(),
        )
        .await;
        assert_eq!(inventory.status(), StatusCode::OK);
        let inventory: Value = test::read_body_json(inventory).await;
        inventory_items.extend(
            inventory["items"]
                .as_array()
                .ok_or("account inventory items")?
                .iter()
                .cloned(),
        );
        let Some(cursor) = inventory["next_cursor"].as_str() else {
            break;
        };
        inventory_path =
            format!("/admin/accounts/inventory?category=kimi&limit=100&cursor={cursor}");
    }
    let kimi = inventory_items
        .iter()
        .find(|item| item["id"] == "new-kimi")
        .ok_or("Kimi account inventory")?;
    assert_eq!(kimi["category"], "kimi");
    assert!(
        kimi["operations"]
            .as_array()
            .ok_or("operations")?
            .contains(&serde_json::json!("reauthorize"))
    );
    let replay = test::call_service(
        &app,
        authorized(
            test::TestRequest::post().uri("/admin/upstreams/owner-a/kimi-authorization/poll"),
        )
        .insert_header(("If-Match", "rev-2"))
        .set_json(&body)
        .to_request(),
    )
    .await;
    assert_eq!(replay.status(), StatusCode::CONFLICT);
    Ok(())
}

#[actix_web::test]
async fn kimi_target_preparation_keeps_existing_api_upstream_separate() -> TestResult {
    let (file, state) = fixture(false)?;
    let db = gateway_store::open(&file.0)?;
    db.execute(
        "UPDATE upstreams SET kind='kimi' WHERE id='owner-a' AND config_version_id=?1",
        [VERSION],
    )?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let prepared = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri("/admin/account-channels/kimi/prepare-target"))
            .insert_header(("If-Match", "rev-0"))
            .to_request(),
    )
    .await;
    assert_eq!(prepared.status(), StatusCode::OK);
    assert_eq!(
        prepared
            .headers()
            .get("ETag")
            .and_then(|value| value.to_str().ok()),
        Some("\"rev-3\"")
    );
    let prepared: Value = test::read_body_json(prepared).await;
    assert_eq!(prepared["upstream_id"], "kimi-coding");
    assert_eq!(prepared["endpoint_id"], "kimi-coding-responses");
    assert!(prepared["prepared"].as_bool().unwrap_or(false));
    let original_kind: String = db.query_row(
        "SELECT kind FROM upstreams WHERE config_version_id=?1 AND id='owner-a'",
        [VERSION],
        |row| row.get(0),
    )?;
    assert_eq!(original_kind, "kimi");
    let coding: (String, String, String) = db.query_row(
        "SELECT u.kind,e.base_url,e.models_path FROM upstreams u JOIN upstream_endpoints e ON e.config_version_id=u.config_version_id AND e.upstream_id=u.id WHERE u.config_version_id=?1 AND u.id='kimi-coding'",
        [VERSION],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(
        coding,
        (
            "kimi-coding".to_owned(),
            "https://api.kimi.com/coding".to_owned(),
            "/v1/models".to_owned()
        )
    );
    let resolved = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri("/admin/account-channels/kimi/prepare-target"))
            .insert_header(("If-Match", "rev-3"))
            .to_request(),
    )
    .await;
    assert_eq!(resolved.status(), StatusCode::OK);
    assert_eq!(
        resolved
            .headers()
            .get("ETag")
            .and_then(|value| value.to_str().ok()),
        Some("\"rev-4\"")
    );
    let resolved: Value = test::read_body_json(resolved).await;
    assert!(!resolved["prepared"].as_bool().unwrap_or(true));
    db.execute(
        "UPDATE upstreams SET kind='kimi-coding' WHERE id='owner-a' AND config_version_id=?1",
        [VERSION],
    )?;
    for suffix in ["", "?upstream_id=missing"] {
        let rejected = test::call_service(
            &app,
            authorized(test::TestRequest::post().uri(&format!(
                "/admin/account-channels/kimi/prepare-target{suffix}"
            )))
            .insert_header(("If-Match", "rev-4"))
            .to_request(),
        )
        .await;
        assert_eq!(rejected.status(), StatusCode::CONFLICT);
    }
    let selected = test::call_service(
        &app,
        authorized(
            test::TestRequest::post()
                .uri("/admin/account-channels/kimi/prepare-target?upstream_id=kimi-coding"),
        )
        .insert_header(("If-Match", "rev-4"))
        .to_request(),
    )
    .await;
    assert_eq!(selected.status(), StatusCode::OK);
    let selected: Value = test::read_body_json(selected).await;
    assert_eq!(selected["upstream_id"], "kimi-coding");
    Ok(())
}

#[actix_web::test]
async fn legacy_codex_oauth_endpoints_reject_kimi_credentials_without_mutation() -> TestResult {
    let (file, state) = fixture(false)?;
    let db = gateway_store::open(&file.0)?;
    db.execute(
        "UPDATE upstreams SET kind='kimi-coding' WHERE id='owner-a' AND config_version_id=?1",
        [VERSION],
    )?;
    db.execute(
        "UPDATE upstream_credentials SET kind='oauth_json' WHERE id='account-000' AND config_version_id=?1",
        [VERSION],
    )?;
    let before: (i64, String) = db.query_row(
        "SELECT revision,status FROM upstream_credentials WHERE id='account-000' AND config_version_id=?1",
        [VERSION],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri("/admin/credentials/account-000/oauth/start"))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let after: (i64, String) = db.query_row(
        "SELECT revision,status FROM upstream_credentials WHERE id='account-000' AND config_version_id=?1",
        [VERSION],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    assert_eq!(after, before);
    Ok(())
}

struct KimiMetadataFixture(std::sync::Arc<std::sync::atomic::AtomicI64>);
impl gateway_http_actix::management_resources::catalog_refresh::CatalogRefreshFacade
    for KimiMetadataFixture
{
    fn refresh(
        &self,
        _: ConfigVersionId,
        _: EndpointId,
        _: CredentialId,
    ) -> gateway_http_actix::management_resources::catalog_refresh::CatalogRefreshFuture {
        Box::pin(async {
            Err(gateway_http_actix::management_resources::catalog_refresh::CatalogRefreshError::Unsupported)
        })
    }
    fn account_quota(
        &self,
        version: ConfigVersionId,
        credential: CredentialId,
    ) -> gateway_http_actix::management_resources::catalog_refresh::AccountQuotaFuture {
        Box::pin(async move {
            if version.as_str() != VERSION || credential.as_str() != "account-000" {
                return Err(gateway_http_actix::management_resources::catalog_refresh::CatalogRefreshError::Unsupported);
            }
            Ok(gateway_http_actix::management_resources::account_quota::AccountQuotaObservation::parse("claude", &serde_json::json!({"five_hour":{"utilization":25}}), 1234))
        })
    }
    fn account_quota_cached(
        &self,
        version: &ConfigVersionId,
        credential: &CredentialId,
    ) -> Option<gateway_http_actix::management_resources::account_quota::AccountQuotaObservation>
    {
        if version.as_str() != VERSION || credential.as_str() != "account-002" {
            return None;
        }
        Some(
            gateway_http_actix::management_resources::account_quota::AccountQuotaObservation::parse(
                "kiro",
                &serde_json::json!({"userInfo":{"email":"kiro@example.test"},"subscriptionInfo":{"subscriptionTitle":"KIRO PRO"}}),
                1234,
            ),
        )
    }
    fn kimi_metadata(
        &self,
        version: ConfigVersionId,
        credential: CredentialId,
    ) -> gateway_http_actix::management_resources::catalog_refresh::KimiMetadataFuture {
        let value = self.kimi_metadata_cached(&version, &credential);
        Box::pin(async {
            value.ok_or(gateway_http_actix::management_resources::catalog_refresh::CatalogRefreshError::Unsupported)
        })
    }
    fn kimi_metadata_cached(
        &self,
        version: &ConfigVersionId,
        credential: &CredentialId,
    ) -> Option<provider_openai_compatible::KimiAccountObservation> {
        if version.as_str() != VERSION || credential.as_str() != "account-000" {
            return None;
        }
        if self.0.load(std::sync::atomic::Ordering::Acquire) == 3 {
            return Some(
                provider_openai_compatible::KimiAccountObservation::from_results(
                    Ok(serde_json::json!({"user_id":"subject","email":"kimi@example.test"})),
                    Err(provider_openai_compatible::KimiMetadataFailure::Http { status: 403 }),
                    1234,
                ),
            );
        }
        Some(
            provider_openai_compatible::KimiAccountObservation::from_payloads(
                Some(
                    &serde_json::json!({"user_id":"subject","email":"kimi@example.test","phone":{"country_code":"86","number":"176****0000"},"user_level_name":"Vivace"}),
                ),
                Some(&serde_json::json!({"usages":{"limit_5h":{"used_ratio":0.4}}})),
                1234,
            ),
        )
    }
    fn metadata_revision(&self) -> i64 {
        self.0.load(std::sync::atomic::Ordering::Acquire)
    }
}

#[actix_web::test]
async fn kimi_metadata_is_protected_searchable_and_invalidates_inventory_cursors() -> TestResult {
    let (_file, state) = fixture(false)?;
    let revision = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(1));
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state.with_catalog_refresh(
                std::sync::Arc::new(KimiMetadataFixture(revision.clone())),
            )))
            .configure(configure_management_resources),
    )
    .await;
    let updated = test::call_service(&app, authorized(test::TestRequest::patch().uri("/admin/credentials/account-000"))
        .insert_header(("If-Match","rev-0"))
        .set_json(serde_json::json!({"id":"account-000","kind":"oauth_json","status":"active","secret":serde_json::json!({"kind":"kimi_oauth","access_token":"must-not-leak","refresh_token":"must-not-leak-refresh","expires_at_ms":4_102_444_800_000_i64,"device_id":"must-not-leak-device"}).to_string()})).to_request()).await;
    assert_eq!(updated.status(), StatusCode::OK);
    let path = "/admin/credentials/account-000/metadata";
    assert_eq!(
        test::call_service(&app, test::TestRequest::get().uri(path).to_request())
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri(path)).to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = test::read_body_json(response).await;
    assert_eq!(body["kimi"]["identity"]["email"], "kimi@example.test");
    assert_eq!(body["kimi"]["identity"]["phone"], "+86 176****0000");
    assert_eq!(body["kimi"]["quota_windows"][0]["used_ratio"], 0.4);
    assert_eq!(body["live_quota"]["source"], "kimi");
    assert_eq!(body["live_quota"]["windows"][0]["used_percent"], 40.0);
    assert_eq!(body["live_quota_error"], Value::Null);
    assert!(!body.to_string().contains("must-not-leak"));
    revision.store(3, std::sync::atomic::Ordering::Release);
    let failed_quota: Value = test::read_body_json(
        test::call_service(
            &app,
            authorized(test::TestRequest::get().uri(path)).to_request(),
        )
        .await,
    )
    .await;
    assert_eq!(failed_quota["kimi"]["profile_available"], true);
    assert_eq!(failed_quota["kimi"]["quota_available"], false);
    assert_eq!(failed_quota["live_quota"]["partial"], true);
    assert_eq!(failed_quota["live_quota"]["windows"], serde_json::json!([]));
    assert_eq!(
        failed_quota["kimi"]["quota_error"],
        serde_json::json!({"code":"http","status":403})
    );
    assert!(!failed_quota.to_string().contains("must-not-leak"));
    revision.store(1, std::sync::atomic::Ordering::Release);
    let found: Value = test::read_body_json(
        test::call_service(
            &app,
            authorized(
                test::TestRequest::get().uri("/admin/accounts/inventory?q=kimi%40example.test"),
            )
            .to_request(),
        )
        .await,
    )
    .await;
    assert_eq!(found["total"], 1);
    assert_eq!(found["items"][0]["plan"], "Vivace");
    let kiro: Value = test::read_body_json(
        test::call_service(
            &app,
            authorized(
                test::TestRequest::get().uri("/admin/accounts/inventory?q=kiro%40example.test"),
            )
            .to_request(),
        )
        .await,
    )
    .await;
    assert_eq!(kiro["total"], 1);
    assert_eq!(kiro["items"][0]["identity"]["email"], "kiro@example.test");
    assert_eq!(kiro["items"][0]["plan"], "KIRO PRO");
    assert_eq!(kiro["items"][0]["plan_source"], "provider_metadata");
    let first: Value = test::read_body_json(
        test::call_service(
            &app,
            authorized(test::TestRequest::get().uri("/admin/accounts/inventory?limit=1"))
                .to_request(),
        )
        .await,
    )
    .await;
    let cursor = first["next_cursor"].as_str().ok_or("cursor missing")?;
    revision.store(2, std::sync::atomic::Ordering::Release);
    let next = format!("/admin/accounts/inventory?limit=1&cursor={cursor}");
    assert_eq!(
        test::call_service(
            &app,
            authorized(test::TestRequest::get().uri(&next)).to_request()
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    Ok(())
}

#[actix_web::test]
async fn live_account_quota_requires_management_auth_and_keeps_unsupported_unknown() -> TestResult {
    let (_file, state) = fixture(false)?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state.with_catalog_refresh(
                std::sync::Arc::new(KimiMetadataFixture(std::sync::Arc::new(
                    std::sync::atomic::AtomicI64::new(0),
                ))),
            )))
            .configure(configure_management_resources),
    )
    .await;
    let path = "/admin/credentials/account-000/metadata";
    let denied = test::call_service(&app, test::TestRequest::get().uri(path).to_request()).await;
    assert_eq!(denied.status(), StatusCode::NOT_FOUND);
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri(path)).to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get("Cache-Control")
            .and_then(|v| v.to_str().ok()),
        Some("no-store")
    );
    let value: Value = test::read_body_json(response).await;
    assert_eq!(value["live_quota"]["windows"][0]["used_percent"], 25.0);
    assert_eq!(value["live_quota_error"], Value::Null);
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri("/admin/credentials/account-001/metadata"))
            .to_request(),
    )
    .await;
    let value: Value = test::read_body_json(response).await;
    assert_eq!(value["live_quota"], Value::Null);
    assert_eq!(
        value["live_quota_error"],
        "not_implemented_or_not_connected"
    );
    Ok(())
}

struct MovingNativeUsage(std::sync::Arc<provider_grok::GrokAccountPoolStore>);
impl gateway_http_actix::management_resources::native_accounts::usage::NativeUsageTransport
    for MovingNativeUsage
{
    fn read(&self, snapshot:provider_grok::GrokAccountIdentitySnapshot)->std::pin::Pin<Box<dyn std::future::Future<Output=Result<gateway_http_actix::management_resources::account_quota::AccountQuotaObservation,gateway_http_actix::management_resources::native_accounts::usage::NativeUsageError>>+Send+'_>>{
        Box::pin(async move {
            let now = i64::try_from(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis(),
            )
            .unwrap_or(i64::MAX);
            let changed = self.0.manage_account(
                &snapshot.account_id,
                snapshot.revision,
                provider_grok::GrokManagedAccountChange::SetEnabled(false),
                "test",
                now,
            );
            assert!(
                changed.is_ok(),
                "synthetic concurrent modification must succeed"
            );
            Ok(gateway_http_actix::management_resources::account_quota::AccountQuotaObservation::parse("claude",&serde_json::json!({"five_hour":{"utilization":25}}),100))
        })
    }
}
#[actix_web::test]
async fn native_quota_rejects_late_response_after_account_changed() -> TestResult {
    let (file, resources) = fixture(false)?;
    let version = KeyVersion::try_new(1)?;
    let secrets = SecretStore::new(MasterKeyRing::try_new(
        version,
        [(version, MasterKey::try_from_bytes([0x51; 32])?)],
    )?);
    let store = std::sync::Arc::new(provider_grok::GrokAccountPoolStore::try_open(
        &file.0, secrets,
    )?);
    let native =
        gateway_http_actix::management_resources::native_accounts::NativeAccountManagement::new(
            store.clone(),
        )?
        .with_usage_transport(std::sync::Arc::new(MovingNativeUsage(store)));
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(resources.with_native_accounts(native)))
            .configure(configure_management_resources),
    )
    .await;
    let imported=test::call_service(&app,authorized(test::TestRequest::post().uri("/admin/native-accounts/import")).set_json(serde_json::json!({"id":"late-quota","channel":"grok.console","secret":"synthetic-session"})).to_request()).await;
    assert_eq!(imported.status(), StatusCode::CREATED);
    let rows: Value = test::read_body_json(
        test::call_service(
            &app,
            authorized(test::TestRequest::get().uri("/admin/native-accounts")).to_request(),
        )
        .await,
    )
    .await;
    let id = rows["items"][0]["id"].as_str().ok_or("account")?;
    let response = test::call_service(
        &app,
        authorized(
            test::TestRequest::get().uri(&format!("/admin/native-accounts/{id}/usage?revision=0")),
        )
        .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body: Value = test::read_body_json(response).await;
    assert!(body.get("observation").is_none());
    Ok(())
}

#[actix_web::test]
#[allow(clippy::too_many_lines)] // One operator flow proves update, readback and intent preservation.
async fn native_reimport_updates_same_identity_and_reads_exact_committed_batch() -> TestResult {
    let (file, resources) = fixture(false)?;
    let version = KeyVersion::try_new(1)?;
    let secrets = SecretStore::new(MasterKeyRing::try_new(
        version,
        [(version, MasterKey::try_from_bytes([0x67; 32])?)],
    )?);
    let store = std::sync::Arc::new(provider_grok::GrokAccountPoolStore::try_open(
        &file.0, secrets,
    )?);
    let reads = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let native =
        gateway_http_actix::management_resources::native_accounts::NativeAccountManagement::new(
            store.clone(),
        )?
        .with_identity_transport(std::sync::Arc::new(SessionIdentityFixture(reads.clone())))
        .with_runtime(std::sync::Arc::new(RuntimeApplyFixture(
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
        )));
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(resources.with_native_accounts(native)))
            .configure(configure_management_resources),
    )
    .await;
    let first = test::call_service(&app, authorized(test::TestRequest::post().uri("/admin/native-accounts/import"))
        .set_json(serde_json::json!({"id":"first-batch","channel":"grok.console","secret":"synthetic-first"})).to_request()).await;
    assert_eq!(first.status(), StatusCode::CREATED);
    let id = store.single_import_account("first-batch")?;
    let now = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis(),
    )?;
    store.manage_account(
        &id,
        0,
        provider_grok::GrokManagedAccountChange::SetEnabled(false),
        "admin",
        now,
    )?;
    for (batch, material, updated) in [
        ("repeat-batch", "synthetic-first", 0),
        ("new-auth-batch", "synthetic-renewed", 1),
    ] {
        let response = test::call_service(
            &app,
            authorized(test::TestRequest::post().uri("/admin/native-accounts/import"))
                .set_json(
                    serde_json::json!({"id":batch,"channel":"grok.console","secret":material}),
                )
                .to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let receipt: Value = test::read_body_json(response).await;
        assert_eq!(receipt["updated"], updated);
        let calls = reads.load(std::sync::atomic::Ordering::Relaxed);
        let path = format!("/admin/native-account-imports/{batch}");
        let denied =
            test::call_service(&app, test::TestRequest::get().uri(&path).to_request()).await;
        assert_eq!(denied.status(), StatusCode::NOT_FOUND);
        let recovered = test::call_service(
            &app,
            authorized(test::TestRequest::get().uri(&path)).to_request(),
        )
        .await;
        assert_eq!(recovered.status(), StatusCode::OK);
        let readback: Value = test::read_body_json(recovered).await;
        assert_eq!(readback["account_id"], id);
        assert_eq!(readback["channel"], "grok.console");
        assert_eq!(readback["saved"], true);
        assert_eq!(
            reads.load(std::sync::atomic::Ordering::Relaxed),
            calls,
            "readback may not contact Provider"
        );
        assert!(!readback.to_string().contains(material));
    }
    let rows = store.list_accounts()?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, id);
    assert!(!rows[0].enabled);
    assert_eq!(rows[0].revision, 2);
    assert_eq!(
        rows[0].import_batch_id, "first-batch",
        "creation lineage must not be reassigned"
    );
    assert_eq!(store.open_credential(&id)?.as_bytes(), b"synthetic-renewed");
    let different = test::call_service(&app, authorized(test::TestRequest::post().uri("/admin/native-accounts/import"))
        .set_json(serde_json::json!({"id":"different-batch","channel":"grok.console","secret":"synthetic-another-user"})).to_request()).await;
    assert_eq!(different.status(), StatusCode::CREATED);
    assert_eq!(store.list_accounts()?.len(), 2);
    assert_eq!(
        store.open_credential(&id)?.as_bytes(),
        b"synthetic-renewed",
        "another identity must not overwrite the original"
    );
    Ok(())
}

#[actix_web::test]
async fn ordinary_duplicate_import_readback_resolves_actual_existing_account() -> TestResult {
    let (_file, resources) = fixture(false)?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(resources))
            .configure(configure_management_resources),
    )
    .await;
    let first=test::call_service(&app,authorized(test::TestRequest::post().uri("/admin/upstreams/owner-a/account-import"))
        .insert_header(("X-Config-Version",VERSION)).insert_header(("If-Match","rev-0"))
        .set_json(serde_json::json!({"id":"ordinary-first","channel":"openai-compatible","secret":"synthetic-ordinary"})).to_request()).await;
    assert_eq!(first.status(), StatusCode::CREATED);
    let revision = first
        .headers()
        .get("etag")
        .ok_or("revision")?
        .to_str()?
        .to_owned();
    let second=test::call_service(&app,authorized(test::TestRequest::post().uri("/admin/upstreams/owner-a/account-import"))
        .insert_header(("X-Config-Version",VERSION)).insert_header(("If-Match",revision.clone()))
        .set_json(serde_json::json!({"id":"ordinary-duplicate","channel":"openai-compatible","secret":"synthetic-ordinary"})).to_request()).await;
    assert_eq!(second.status(), StatusCode::OK);
    let account: Value = test::read_body_json(second).await;
    assert_eq!(account["id"], "ordinary-first");
    let path = format!(
        "/admin/upstreams/owner-a/account-imports/ordinary-duplicate?started_revision={}",
        revision.trim_matches('"')
    );
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri(&path))
            .insert_header(("X-Config-Version", VERSION))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let receipt: Value = test::read_body_json(response).await;
    assert_eq!(receipt["state"], "completed");
    assert_eq!(receipt["credential_id"], "ordinary-first");
    assert_eq!(receipt["upstream_id"], "owner-a");
    assert!(!receipt.to_string().contains("synthetic-ordinary"));
    let wrong_owner = path.replace("owner-a", "owner-b");
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::get().uri(&wrong_owner))
            .insert_header(("X-Config-Version", VERSION))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    Ok(())
}

#[path = "managed_resource_inventory/quota_history.rs"]
mod quota_history;
