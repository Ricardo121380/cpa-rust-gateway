use super::*;
use gateway_http_actix::management_resources::{
    ManagementCodexOAuthExchange, antigravity_authorization,
};
use serde_json::json;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

struct Exchange(Arc<AtomicUsize>);
impl ManagementCodexOAuthExchange for Exchange {
    fn exchange(
        &mut self,
        _: &CredentialId,
        _: zeroize::Zeroizing<String>,
        _: zeroize::Zeroizing<Vec<u8>>,
    ) -> Option<zeroize::Zeroizing<Vec<u8>>> {
        let n = self.0.fetch_add(1, Ordering::SeqCst);
        Some(zeroize::Zeroizing::new(serde_json::to_vec(&json!({"kind":"antigravity_oauth","access_token":format!("synthetic-access-{n}"),
            "refresh_token":"synthetic-refresh","expires_at_ms":4_102_444_800_000_i64,"account_id":if n<2{"google-account"}else{"other-account"},
            "email":"google@example.test","project_id":"observed-project"})).ok()?))
    }
}

#[actix_web::test]
async fn antigravity_enrollment_receipts_replay_identity_and_atomic_model_connection() -> TestResult
{
    let (file, state) = fixture(false)?;
    let exchanges = Arc::new(AtomicUsize::new(0));
    let state = state.with_antigravity_workflow(antigravity_authorization::with_exchange(
        Box::new(Exchange(exchanges.clone())),
    ));
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let prepare = test::call_service(
        &app,
        authorized(
            test::TestRequest::post().uri("/admin/account-channels/antigravity/prepare-target"),
        )
        .insert_header(("If-Match", "rev-0"))
        .to_request(),
    )
    .await;
    assert_eq!(prepare.status(), StatusCode::OK);
    let mut revision = prepare
        .headers()
        .get("etag")
        .ok_or("etag")?
        .to_str()?
        .to_owned();
    let prepared: Value = test::read_body_json(prepare).await;
    assert_eq!(prepared["endpoint_id"], "antigravity-native");
    let mut repository = SqliteControlPlaneRepository::open(&file.0)?;
    let before = repository
        .load_configuration(&ConfigVersionId::try_new(VERSION)?)?
        .ok_or("config")?;
    assert_eq!(before.credentials.len(), 250);
    for round in 0..3 {
        let response = test::call_service(
            &app,
            authorized(
                test::TestRequest::post()
                    .uri("/admin/upstreams/antigravity/antigravity-authorization/start"),
            )
            .insert_header(("If-Match", revision.as_str()))
            .set_json(json!({"id":"google-test","replace_existing":round>0}))
            .to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        let op: Value = test::read_body_json(response).await;
        let url = url::Url::parse(op["authorization_url"].as_str().ok_or("url")?)?;
        assert_eq!(url.host_str(), Some("accounts.google.com"));
        let state = url
            .query_pairs()
            .find(|(k, _)| k == "state")
            .ok_or("state")?
            .1
            .to_string();
        let payload = json!({"id":"google-test","replace_existing":round>0,"callback":{"code":"synthetic-code","state":state}});
        let response = test::call_service(
            &app,
            authorized(
                test::TestRequest::post()
                    .uri("/admin/upstreams/antigravity/antigravity-authorization/callback"),
            )
            .insert_header(("If-Match", revision.as_str()))
            .set_json(&payload)
            .to_request(),
        )
        .await;
        let expected = match round {
            0 => StatusCode::CREATED,
            1 => StatusCode::OK,
            _ => StatusCode::CONFLICT,
        };
        assert_eq!(response.status(), expected);
        let next = response
            .headers()
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let bytes = test::read_body(response).await;
        assert!(!String::from_utf8_lossy(&bytes).contains("synthetic-refresh"));
        let replay = test::call_service(
            &app,
            authorized(
                test::TestRequest::post()
                    .uri("/admin/upstreams/antigravity/antigravity-authorization/callback"),
            )
            .insert_header(("If-Match", revision.as_str()))
            .set_json(&payload)
            .to_request(),
        )
        .await;
        assert_eq!(replay.status(), StatusCode::CONFLICT);
        assert_eq!(exchanges.load(Ordering::SeqCst), round + 1);
        let receipt: Value = test::call_and_read_body_json(
            &app,
            authorized(test::TestRequest::get().uri(&format!(
                "/admin/account-authorization/{}",
                op["session_id"].as_str().ok_or("session")?
            )))
            .to_request(),
        )
        .await;
        assert_eq!(
            receipt["state"],
            if round < 2 { "completed" } else { "failed" }
        );
        if let Some(next) = next {
            revision = next;
        }
    }
    let connect = json!({"id":"google-model","name":"Google model users","endpoint_id":"antigravity-native","credential_id":"google-test",
        "upstream_model":"gemini-test","public_model_name":"google-alias"});
    let missing = test::call_service(
        &app,
        authorized(
            test::TestRequest::post().uri("/admin/account-channels/antigravity/connections"),
        )
        .set_json(&connect)
        .to_request(),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::BAD_REQUEST);
    let created = test::call_service(
        &app,
        authorized(
            test::TestRequest::post().uri("/admin/account-channels/antigravity/connections"),
        )
        .insert_header(("If-Match", revision.as_str()))
        .set_json(&connect)
        .to_request(),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let new_revision = created
        .headers()
        .get("etag")
        .ok_or("etag")?
        .to_str()?
        .to_owned();
    let body: Value = test::read_body_json(created).await;
    assert_eq!(body["credential_id"], "google-test");
    let duplicate = test::call_service(
        &app,
        authorized(
            test::TestRequest::post().uri("/admin/account-channels/antigravity/connections"),
        )
        .insert_header(("If-Match", new_revision.as_str()))
        .set_json(&connect)
        .to_request(),
    )
    .await;
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);
    let graph = repository
        .load_configuration(&ConfigVersionId::try_new(VERSION)?)?
        .ok_or("graph")?;
    assert_eq!(graph.credentials.len(), 251);
    assert_eq!(graph.route_candidates.len(), 1);
    assert_eq!(
        graph.route_candidates[0].transform_mode,
        gateway_store::control_plane::TransformMode::CanonicalBridge
    );
    assert!(
        graph
            .endpoint_credential_bindings
            .iter()
            .any(|b| b.credential_id.as_str() == "google-test" && b.enabled)
    );
    let inventory: Value = test::call_and_read_body_json(
        &app,
        authorized(
            test::TestRequest::get().uri("/admin/accounts/inventory?q=google%40example.test"),
        )
        .to_request(),
    )
    .await;
    assert_eq!(inventory["items"][0]["category"], "antigravity");
    assert!(
        inventory["items"][0]["operations"]
            .as_array()
            .ok_or("operations")?
            .contains(&json!("reauthorize"))
    );
    Ok(())
}

#[actix_web::test]
async fn antigravity_wrong_state_cancel_and_stale_revision_never_exchange_or_create_credentials()
-> TestResult {
    let (file, state) = fixture(false)?;
    let count = Arc::new(AtomicUsize::new(0));
    let state = state.with_antigravity_workflow(antigravity_authorization::with_exchange(
        Box::new(Exchange(count.clone())),
    ));
    let db = gateway_store::open(&file.0)?;
    db.execute(
        "UPDATE upstreams SET kind='antigravity' WHERE config_version_id=?1 AND id='owner-a'",
        [VERSION],
    )?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let started: Value = test::call_and_read_body_json(
        &app,
        authorized(
            test::TestRequest::post()
                .uri("/admin/upstreams/owner-a/antigravity-authorization/start"),
        )
        .insert_header(("If-Match", "rev-0"))
        .set_json(json!({"id":"google-test"}))
        .to_request(),
    )
    .await;
    let url = url::Url::parse(started["authorization_url"].as_str().ok_or("url")?)?;
    let state = url
        .query_pairs()
        .find(|(k, _)| k == "state")
        .ok_or("state")?
        .1
        .to_string();
    let wrong = test::call_service(
        &app,
        authorized(
            test::TestRequest::post()
                .uri("/admin/upstreams/owner-a/antigravity-authorization/callback"),
        )
        .insert_header(("If-Match", "rev-0"))
        .set_json(json!({"id":"google-test","callback":{"code":"synthetic","state":"d3Jvbmc"}}))
        .to_request(),
    )
    .await;
    assert!(!wrong.status().is_success());
    let receipt: Value = test::call_and_read_body_json(
        &app,
        authorized(test::TestRequest::get().uri(&format!(
            "/admin/account-authorization/{}",
            started["session_id"].as_str().ok_or("receipt")?
        )))
        .to_request(),
    )
    .await;
    assert_eq!(receipt["state"], "pending");

    let cancelled = test::call_service(
        &app,
        authorized(
            test::TestRequest::post()
                .uri("/admin/upstreams/owner-a/antigravity-authorization/cancel"),
        )
        .insert_header(("If-Match", "rev-0"))
        .set_json(json!({"id":"google-test"}))
        .to_request(),
    )
    .await;
    assert_eq!(cancelled.status(), StatusCode::NO_CONTENT);
    for revision in ["rev-0", "rev-99"] {
        let response = test::call_service(
            &app,
            authorized(
                test::TestRequest::post()
                    .uri("/admin/upstreams/owner-a/antigravity-authorization/callback"),
            )
            .insert_header(("If-Match", revision))
            .set_json(json!({"id":"google-test","callback":{"code":"synthetic","state":state}}))
            .to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::CONFLICT);
    }
    assert_eq!(count.load(Ordering::SeqCst), 0);
    let rows: i64 = db.query_row(
        "SELECT COUNT(*) FROM upstream_credentials WHERE config_version_id=?1",
        [VERSION],
        |r| r.get(0),
    )?;
    assert_eq!(rows, 250);
    Ok(())
}

struct FailedExchange;
impl ManagementCodexOAuthExchange for FailedExchange {
    fn exchange(
        &mut self,
        _: &CredentialId,
        _: zeroize::Zeroizing<String>,
        _: zeroize::Zeroizing<Vec<u8>>,
    ) -> Option<zeroize::Zeroizing<Vec<u8>>> {
        None
    }
}
#[actix_web::test]
async fn antigravity_known_exchange_failure_has_failed_receipt_without_credential() -> TestResult {
    let (file, state) = fixture(false)?;
    let state = state.with_antigravity_workflow(antigravity_authorization::with_exchange(
        Box::new(FailedExchange),
    ));
    let db = gateway_store::open(&file.0)?;
    db.execute(
        "UPDATE upstreams SET kind='antigravity' WHERE config_version_id=?1 AND id='owner-a'",
        [VERSION],
    )?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let started: Value = test::call_and_read_body_json(
        &app,
        authorized(
            test::TestRequest::post()
                .uri("/admin/upstreams/owner-a/antigravity-authorization/start"),
        )
        .insert_header(("If-Match", "rev-0"))
        .set_json(json!({"id":"google-failed"}))
        .to_request(),
    )
    .await;
    let url = url::Url::parse(started["authorization_url"].as_str().ok_or("url")?)?;
    let state = url
        .query_pairs()
        .find(|(k, _)| k == "state")
        .ok_or("state")?
        .1
        .into_owned();
    let result = test::call_service(
        &app,
        authorized(
            test::TestRequest::post()
                .uri("/admin/upstreams/owner-a/antigravity-authorization/callback"),
        )
        .insert_header(("If-Match", "rev-0"))
        .set_json(json!({"id":"google-failed","callback":{"code":"synthetic","state":state}}))
        .to_request(),
    )
    .await;
    assert_eq!(result.status(), StatusCode::CONFLICT);
    let receipt: Value = test::call_and_read_body_json(
        &app,
        authorized(test::TestRequest::get().uri(&format!(
            "/admin/account-authorization/{}",
            started["session_id"].as_str().ok_or("receipt")?
        )))
        .to_request(),
    )
    .await;
    assert_eq!(receipt["state"], "failed");
    let config = SqliteControlPlaneRepository::open(&file.0)?
        .load_configuration(&ConfigVersionId::try_new(VERSION)?)?
        .ok_or("config")?;
    assert_eq!(config.credentials.len(), 250);
    Ok(())
}
