use super::*;
use serde_json::json;

fn connection() -> Value {
    json!({"id":"preset-example","name":"API example","endpoint":"chat","api_key":"synthetic-key-only",
        "upstream_model":"example-model","public_model_name":"example-model"})
}

#[actix_web::test]
async fn preset_http_requires_auth_and_revision_and_never_returns_the_key() -> TestResult {
    let (file, state) = fixture(false)?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let unauthenticated = test::call_service(
        &app,
        test::TestRequest::get()
            .uri("/admin/channel-presets")
            .peer_addr(SocketAddr::from(([127, 0, 0, 1], 41001)))
            .to_request(),
    )
    .await;
    assert_eq!(unauthenticated.status(), StatusCode::NOT_FOUND);
    let catalog: Value = test::call_and_read_body_json(
        &app,
        authorized(test::TestRequest::get().uri("/admin/channel-presets")).to_request(),
    )
    .await;
    assert!(
        catalog
            .as_array()
            .ok_or("catalog")?
            .iter()
            .any(|p| p["id"] == "kimi-coding-key")
    );
    let path = "/admin/channel-presets/deepseek/connections";
    let missing = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri(path))
            .set_json(connection())
            .to_request(),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::BAD_REQUEST);
    let created = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri(path))
            .insert_header(("If-Match", "rev-0"))
            .set_json(connection())
            .to_request(),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    assert_eq!(created.headers().get("ETag").ok_or("etag")?, "\"rev-1\"");
    let body = test::read_body(created).await;
    assert!(!String::from_utf8_lossy(&body).contains("synthetic-key-only"));
    let receipt: Value = serde_json::from_slice(&body)?;
    assert_eq!(receipt["upstream_id"], "up-preset-example");
    let duplicate = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri(path))
            .insert_header(("If-Match", "rev-1"))
            .set_json(connection())
            .to_request(),
    )
    .await;
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);
    let stale = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri(path))
            .insert_header(("If-Match", "rev-0"))
            .set_json(connection())
            .to_request(),
    )
    .await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    let mut repository = SqliteControlPlaneRepository::open(&file.0)?;
    let graph = repository
        .load_configuration(&ConfigVersionId::try_new(VERSION)?)?
        .ok_or("graph")?;
    assert_eq!(graph.version.revision, 1);
    assert_eq!(graph.route_candidates.len(), 1);
    Ok(())
}

#[actix_web::test]
async fn preset_late_database_failure_rolls_back_resources_revision_and_audit() -> TestResult {
    let (file, state) = fixture(false)?;
    let db = gateway_store::open(&file.0)?;
    db.execute_batch("CREATE TRIGGER reject_preset_grant BEFORE INSERT ON access_group_routes BEGIN SELECT RAISE(ABORT, 'test late failure'); END;")?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(security()?))
            .app_data(web::Data::new(state))
            .configure(configure_management_resources),
    )
    .await;
    let response = test::call_service(
        &app,
        authorized(test::TestRequest::post().uri("/admin/channel-presets/deepseek/connections"))
            .insert_header(("If-Match", "rev-0"))
            .set_json(connection())
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let mut repository = SqliteControlPlaneRepository::open(&file.0)?;
    let graph = repository
        .load_configuration(&ConfigVersionId::try_new(VERSION)?)?
        .ok_or("graph")?;
    assert_eq!(graph.version.revision, 0);
    assert!(
        !graph
            .upstreams
            .iter()
            .any(|u| u.id.as_str() == "up-preset-example")
    );
    assert!(graph.route_candidates.is_empty());
    assert!(graph.public_models.is_empty());
    assert!(graph.egress_policies.is_empty());
    assert!(
        repository
            .list_management_resource_audit_events()?
            .is_empty()
    );
    Ok(())
}
