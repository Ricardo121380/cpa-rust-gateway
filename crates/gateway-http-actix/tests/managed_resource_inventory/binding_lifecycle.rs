use super::*;
use serde_json::json;

const ENDPOINT: &str = "ep-binding-test";
const CREDENTIAL: &str = "cr-binding-test";
const PAIR: &str = "/admin/endpoints/ep-binding-test/credential-bindings/cr-binding-test";

fn settings() -> Value {
    json!({"credential_id":CREDENTIAL,"enabled":false,"priority":7,"weight":3,"concurrency":2})
}

#[actix_web::test]
async fn binding_edits_and_unlink_are_revisioned_and_preserve_the_account() -> TestResult {
    let (file, state) = fixture(false)?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let created = test::call_service(&app, authorized(test::TestRequest::post()
        .uri("/admin/channel-presets/deepseek/connections"))
        .insert_header(("If-Match","rev-0"))
        .set_json(json!({"id":"binding-test","name":"Binding test","endpoint":"chat",
            "api_key":"synthetic-binding-secret","upstream_model":"model","public_model_name":"binding-model"}))
        .to_request()).await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let mut repository = SqliteControlPlaneRepository::open(&file.0)?;
    let version = ConfigVersionId::try_new(VERSION)?;
    let before = repository.load_configuration(&version)?.ok_or("graph")?;
    let account = before
        .credentials
        .iter()
        .find(|c| c.id.as_str() == CREDENTIAL)
        .ok_or("account")?;
    let db = gateway_store::open(&file.0)?;
    db.execute("INSERT INTO compatible_egress_binding_profiles
        (config_version_id,endpoint_id,credential_id,target_kind,target_id,failure_scope,stickiness,pre_submit_max_attempts)
        VALUES (?1,?2,?3,'direct',NULL,'credential','none',1)", [VERSION,ENDPOINT,CREDENTIAL])?;
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::patch().uri(PAIR))
            .insert_header(("If-Match", "rev-1"))
            .set_json(settings())
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers().get("ETag").ok_or("etag")?, "\"rev-2\"");
    assert_eq!(
        response.headers().get("Cache-Control").ok_or("cache")?,
        "no-store"
    );
    let body: Value = test::read_body_json(response).await;
    assert_eq!(body["priority"], 7);
    assert_eq!(body["weight"], 3);
    assert_eq!(body["concurrency"], 2);
    assert_eq!(body["enabled"], false);
    for (method, revision, body, status) in [
        (
            actix_web::http::Method::PATCH,
            "rev-1",
            settings(),
            StatusCode::CONFLICT,
        ),
        (
            actix_web::http::Method::PATCH,
            "rev-2",
            json!({"credential_id":CREDENTIAL,"enabled":true,"priority":0,"weight":0,"concurrency":1}),
            StatusCode::BAD_REQUEST,
        ),
        (
            actix_web::http::Method::PATCH,
            "rev-2",
            json!({"credential_id":"other","enabled":true,"priority":0,"weight":1,"concurrency":1}),
            StatusCode::BAD_REQUEST,
        ),
        (
            actix_web::http::Method::DELETE,
            "rev-1",
            Value::Null,
            StatusCode::CONFLICT,
        ),
    ] {
        let r = test::call_service(
            &app,
            authorized(test::TestRequest::default().method(method).uri(PAIR))
                .insert_header(("If-Match", revision))
                .set_json(body)
                .to_request(),
        )
        .await;
        assert_eq!(r.status(), status);
    }
    assert_eq!(
        repository
            .load_configuration(&version)?
            .ok_or("graph")?
            .version
            .revision,
        2
    );
    db.execute_batch("CREATE TRIGGER reject_binding_audit BEFORE INSERT ON management_resource_audit_events BEGIN SELECT RAISE(ABORT,'synthetic audit failure'); END;")?;
    let failed = test::call_service(
        &app,
        authorized(test::TestRequest::delete().uri(PAIR))
            .insert_header(("If-Match", "rev-2"))
            .to_request(),
    )
    .await;
    assert!(failed.status().is_server_error());
    let unchanged = repository.load_configuration(&version)?.ok_or("graph")?;
    assert_eq!(unchanged.version.revision, 2);
    assert!(
        unchanged
            .endpoint_credential_bindings
            .iter()
            .any(|b| b.endpoint_id.as_str() == ENDPOINT)
    );
    assert!(
        unchanged
            .compatible_egress_bindings
            .iter()
            .any(|b| b.endpoint_id.as_str() == ENDPOINT)
    );
    db.execute_batch("DROP TRIGGER reject_binding_audit;")?;
    let deleted = test::call_service(
        &app,
        authorized(test::TestRequest::delete().uri(PAIR))
            .insert_header(("If-Match", "rev-2"))
            .to_request(),
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    assert_eq!(deleted.headers().get("ETag").ok_or("etag")?, "\"rev-3\"");
    let after = repository.load_configuration(&version)?.ok_or("graph")?;
    assert!(
        !after
            .endpoint_credential_bindings
            .iter()
            .any(|b| b.endpoint_id.as_str() == ENDPOINT)
    );
    let remaining = after
        .credentials
        .iter()
        .find(|c| c.id.as_str() == CREDENTIAL)
        .ok_or("remaining account")?;
    assert_eq!(
        remaining.encrypted_secret.ciphertext(),
        account.encrypted_secret.ciphertext()
    );
    assert_eq!(remaining.status, account.status);
    assert_eq!(remaining.revision, account.revision);
    assert_eq!(before.endpoints, after.endpoints);
    assert_eq!(before.route_candidates, after.route_candidates);
    assert_eq!(before.access_group_routes, after.access_group_routes);
    assert!(
        !after
            .compatible_egress_bindings
            .iter()
            .any(|b| b.endpoint_id.as_str() == ENDPOINT)
    );
    let audits = repository.list_management_resource_audit_events()?;
    assert_eq!(audits.len(), 3);
    let missing = test::call_service(
        &app,
        authorized(test::TestRequest::delete().uri(PAIR))
            .insert_header(("If-Match", "rev-3"))
            .to_request(),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        repository
            .load_configuration(&version)?
            .ok_or("graph")?
            .version
            .revision,
        3
    );
    Ok(())
}

#[actix_web::test]
async fn binding_mutations_require_management_authentication() -> TestResult {
    let (_file, state) = fixture(false)?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    for method in [
        actix_web::http::Method::PATCH,
        actix_web::http::Method::DELETE,
    ] {
        let response = test::call_service(
            &app,
            test::TestRequest::default()
                .method(method)
                .uri(PAIR)
                .peer_addr(SocketAddr::from(([127, 0, 0, 1], 41001)))
                .insert_header(("X-Config-Version", VERSION))
                .insert_header(("If-Match", "rev-0"))
                .set_json(settings())
                .to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
    Ok(())
}
