//! Capacity errors must remain distinct from storage errors and retain blocking-job ownership.
use super::*;
use actix_web::{App, test};
use gateway_store::{
    control_plane::{
        ConfigVersion, ConfigVersionStatus, ControlPlaneConfiguration, SqliteControlPlaneRepository,
    },
    secret_store::{KeyVersion, MasterKey, MasterKeyRing, SecretStore},
};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
};

type TestResult = Result<(), Box<dyn std::error::Error>>;
const VERSION: &str = "read-capacity";
const KEY: &str = "mgmt_read_capacity_synthetic_fixture_0001";
static NEXT: AtomicU64 = AtomicU64::new(0);

struct Database(PathBuf);
impl Drop for Database {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", self.0.display()));
        }
    }
}

fn fixture()
-> Result<(Database, web::Data<ManagementResourceHttpState>), Box<dyn std::error::Error>> {
    let path = std::env::temp_dir().join(format!(
        "cpar-read-capacity-{}-{}.sqlite3",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    let database = Database(path);
    let mut repository = SqliteControlPlaneRepository::open(&database.0)?;
    repository.write_configuration(&ControlPlaneConfiguration::new(ConfigVersion {
        id: ConfigVersionId::try_new(VERSION)?,
        parent_id: None,
        status: ConfigVersionStatus::Draft,
        revision: 0,
        created_at_ms: 1,
        description: "synthetic read capacity".into(),
    }))?;
    let version = KeyVersion::try_new(1)?;
    let secrets = SecretStore::new(MasterKeyRing::try_new(
        version,
        [(version, MasterKey::try_from_bytes([0x51; 32])?)],
    )?);
    Ok((
        database,
        web::Data::new(ManagementResourceHttpState::new(
            ManagementMutationService::new(repository, secrets),
        )),
    ))
}

fn authorized(path: &str) -> test::TestRequest {
    test::TestRequest::get()
        .uri(path)
        .peer_addr(std::net::SocketAddr::from(([127, 0, 0, 1], 41001)))
        .insert_header((crate::management_security::MANAGEMENT_KEY_HEADER, KEY))
        .insert_header((CONFIG_VERSION_HEADER, VERSION))
}

#[actix_web::test]
async fn management_read_capacity_http_is_retryable_and_recovers() -> TestResult {
    use crate::management_security::{
        ManagementBrowserPolicy, ManagementHttpState, ManagementKey, ManagementNetworkPolicy,
    };
    let (_database, state) = fixture()?;
    let held = Arc::clone(&state.operational_reads)
        .acquire_many_owned(4)
        .await?;
    let called = Arc::new(AtomicBool::new(false));
    let observed = Arc::clone(&called);
    let result = read_operations(&state, move || {
        observed.store(true, Ordering::SeqCst);
        Ok(())
    })
    .await;
    assert_eq!(result, Err(ManagementOperationsError::ReadCapacityExceeded));
    assert!(
        !called.load(Ordering::SeqCst),
        "capacity rejection must precede the store closure"
    );
    let security = ManagementHttpState::new(
        ManagementKey::try_new(KEY)?,
        ManagementNetworkPolicy::LoopbackOnly,
        ManagementBrowserPolicy::DenyBrowserOrigins,
    )?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security))
            .app_data(state.clone())
            .configure(configure_management_resources),
    )
    .await;
    let paths = [
        "/admin/requests",
        "/admin/requests/summary",
        "/admin/accounts/inventory",
        "/admin/client-keys",
    ];
    let denied =
        test::call_service(&app, test::TestRequest::get().uri(paths[0]).to_request()).await;
    assert_eq!(denied.status(), StatusCode::NOT_FOUND);
    let mut failures = Vec::new();
    for path in paths {
        let response = test::call_service(&app, authorized(path).to_request()).await;
        let status = response.status().as_u16();
        let retry = response
            .headers()
            .get(header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .ok_or("cache control")?,
            "no-store"
        );
        let body: serde_json::Value = test::read_body_json(response).await;
        failures.push((
            status,
            body["error"]["code"]
                .as_str()
                .ok_or("error code")?
                .to_owned(),
            retry,
        ));
    }
    eprintln!("held four permits; store closure called=false; HTTP results={failures:?}");
    drop(held);
    for path in paths {
        let response = test::call_service(&app, authorized(path).to_request()).await;
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "released capacity: {path}"
        );
    }
    assert_eq!(state.operational_reads.available_permits(), 4);
    assert_eq!(
        failures,
        vec![
            (
                503,
                "management_operations_busy".to_owned(),
                Some("1".to_owned())
            );
            4
        ]
    );
    Ok(())
}

#[actix_web::test]
async fn management_read_capacity_survives_http_future_cancellation() -> TestResult {
    let (_database, state) = fixture()?;
    let held = Arc::clone(&state.operational_reads)
        .acquire_many_owned(3)
        .await?;
    let (started, ready) = tokio::sync::oneshot::channel();
    let (release, blocked) = mpsc::channel();
    let task_state = state.clone();
    let task = actix_web::rt::spawn(async move {
        read_operations(&task_state, move || {
            let _ = started.send(());
            blocked
                .recv()
                .map_err(|_| ManagementOperationsError::SourceUnavailable)
        })
        .await
    });
    tokio::time::timeout(Duration::from_secs(5), ready).await??;
    task.abort();
    assert!(task.await.is_err());
    assert_eq!(state.operational_reads.available_permits(), 0);
    assert_eq!(
        read_operations(&state, || Ok(())).await,
        Err(ManagementOperationsError::ReadCapacityExceeded)
    );
    release.send(())?;
    let returned = tokio::time::timeout(
        Duration::from_secs(5),
        Arc::clone(&state.operational_reads).acquire_owned(),
    )
    .await??;
    drop(returned);
    drop(held);
    assert_eq!(state.operational_reads.available_permits(), 4);
    Ok(())
}
