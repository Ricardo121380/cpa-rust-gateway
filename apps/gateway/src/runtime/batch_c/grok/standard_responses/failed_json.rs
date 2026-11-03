//! Failed JSON must preserve received Usage without granting metadata success qualification.
use super::*;

#[actix_web::test]
async fn public_build_failed_json_retains_received_usage_on_exact_attempt() -> TestResult {
    for messages in [false, true] {
        for raw in [
            r#"{"input_tokens":20,"output_tokens":7,"total_tokens":27}"#,
            usage_evidence::RAW_USAGE,
        ] {
            let terminal = format!(
                r#"{{"id":"response-61","model":"grok-4.5","status":"failed","output":[],"usage":{raw},"error":{{"code":"server_error","message":"SYNTHETIC_PRIVATE_61"}}}}"#
            );
            failed_json_case(&terminal, messages, Some(raw), true).await?;
        }
    }
    Ok(())
}

#[actix_web::test]
async fn public_build_failed_json_keeps_invalid_usage_and_identity_unavailable() -> TestResult {
    let base = json!({"id":"response-61","model":"grok-4.5","status":"failed","output":[],
        "usage":{"input_tokens":20,"output_tokens":7,"total_tokens":27},
        "error":{"code":"server_error","message":"SYNTHETIC_PRIVATE_61"}});
    for messages in [false, true] {
        for (field, value) in [
            ("model", json!("unproven-model")),
            ("model", Value::Null),
            ("id", json!("")),
            ("metadata", json!({"unreviewed":true})),
            ("output", json!({})),
            ("status", json!("completed")),
            (
                "usage",
                json!({"input_tokens":20,"output_tokens":7,"total_tokens":28}),
            ),
            ("usage", json!({"input_tokens":-1,"output_tokens":7})),
            ("usage", json!("invalid-container")),
            ("usage", Value::Null),
        ] {
            let mut response = base.clone();
            response[field] = value;
            failed_json_case(&response.to_string(), messages, None, true).await?;
        }
        let mut response = base.clone();
        response.as_object_mut().ok_or("object")?.remove("usage");
        failed_json_case(&response.to_string(), messages, None, true).await?;
    }
    Ok(())
}

#[actix_web::test]
async fn public_build_failed_json_missing_private_key_preserves_known_counters() -> TestResult {
    let terminal = format!(
        r#"{{"id":"response-61","model":"grok-4.5","status":"failed","output":[],"usage":{},"error":{{"code":"server_error","message":"SYNTHETIC_PRIVATE_61"}}}}"#,
        usage_evidence::RAW_USAGE
    );
    for messages in [false, true] {
        failed_json_case(&terminal, messages, Some(usage_evidence::RAW_USAGE), false).await?;
    }
    Ok(())
}

async fn failed_json_case(
    terminal: &str,
    messages: bool,
    expected_usage: Option<&str>,
    private_key: bool,
) -> TestResult {
    assert!(
        provider_grok::GrokBuildResponsesDecoder::decode_non_streaming(terminal.as_bytes())
            .is_err()
    );
    let peer = Arc::new(ModelPeer::start_wire(false, terminal.to_owned())?);
    let (channel, secret) = native_channels()[0];
    let fixture = fixture(channel, secret.as_bytes(), |endpoint| {
        let mut profiles = P12TransportProfiles::try_new()?;
        profiles.build = Some(peer.clone());
        endpoint.transports = Arc::new(profiles);
        Ok(())
    })?;
    let database = fixture.directory.path().join("batch-c.sqlite3");
    let (queue, receiver) = BoundedEventQueue::try_new(EventQueueConfig::try_new(64, 1)?)?;
    *fixture.events.1.lock().map_err(|_| "sink")? = Some(Arc::new(queue));
    let writer = AsyncSqliteEventWriter::new(
        &database,
        receiver,
        EventWriterConfig::try_new(4, Duration::from_millis(5))?,
    );
    let writer = if private_key {
        writer.with_native_usage_secret_store(test_secret_store()?)
    } else {
        writer
    };
    let writer = tokio::spawn(writer.run());
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(fixture.state.clone()))
            .configure(gateway_http_actix::configure),
    )
    .await;
    let (path, body) = if messages {
        (
            "/v1/messages",
            json!({"model":"p12-test-model","max_tokens":100,
                "messages":[{"role":"user","content":"synthetic failed JSON"}]}),
        )
    } else {
        (
            "/v1/responses",
            json!({"model":"p12-test-model","input":"synthetic failed JSON"}),
        )
    };
    let reply = test::call_service(
        &app,
        test::TestRequest::post()
            .uri(path)
            .insert_header(("authorization", format!("Bearer {}", fixture.key)))
            .set_json(body)
            .to_request(),
    )
    .await;
    assert_eq!(
        reply.status(),
        if private_key {
            StatusCode::BAD_GATEWAY
        } else {
            StatusCode::SERVICE_UNAVAILABLE
        }
    );
    let request_id = reply
        .headers()
        .get("x-request-id")
        .ok_or("request id")?
        .to_str()?
        .to_owned();
    let bytes = test::read_body(reply).await;
    let wire = std::str::from_utf8(&bytes)?;
    assert!(!wire.contains("SYNTHETIC_PRIVATE_61"));
    assert!(!wire.contains("PRIVATE_USAGE_59") && !wire.contains("response.completed"));
    if !private_key {
        assert!(wire.contains("recording"), "{wire}");
    }
    assert_eq!(peer.requests.lock().map_err(|_| "receiver")?.len(), 1);
    let usage = assert_failed_json_usage(&database, &request_id, expected_usage, private_key)?;
    drop(app);
    fixture.events.1.lock().map_err(|_| "sink")?.take();
    let metrics = tokio::time::timeout(Duration::from_secs(5), writer).await??;
    if private_key {
        assert_eq!(metrics.required_events_quarantined, 0);
    } else {
        assert!(metrics.required_events_quarantined > 0);
    }
    assert_failed_json_ledger(&database, usage.as_ref()).await?;
    let rows = SqliteEventStore::open_read_only(&database)?.list_events()?;
    assert_eq!(
        rows.iter()
            .filter(|row| matches!(row.event(), GatewayEvent::Attempt(_)))
            .count(),
        1
    );
    assert_eq!(rows.iter().filter(|row| matches!(row.event(), GatewayEvent::RequestFinished(v)
        if v.request_id.as_str() == request_id && v.outcome == gateway_core::RequestOutcome::Failed)).count(), 1);
    Ok(())
}

fn assert_failed_json_usage(
    database: &std::path::Path,
    request_id: &str,
    expected_usage: Option<&str>,
    private_key: bool,
) -> Result<Option<gateway_core::UsageSummary>, Box<dyn Error>> {
    let rows = SqliteEventStore::open_read_only(database)?.list_events()?;
    let usages: Vec<_> = rows
        .iter()
        .filter_map(|row| match row.event() {
            GatewayEvent::Usage(usage) => Some(usage),
            _ => None,
        })
        .collect();
    assert_eq!(
        usages.len(),
        usize::from(expected_usage.is_some()),
        "a failed JSON response must retain already received valid counters"
    );
    if let Some(raw) = expected_usage {
        let admitted = rows
            .iter()
            .find_map(|row| match row.event() {
                GatewayEvent::Request(request) => Some(request),
                _ => None,
            })
            .ok_or("admitted request")?;
        assert_eq!(usages[0].request_id().as_str(), request_id);
        assert_eq!(usages[0].usage().input_tokens, Some(20));
        assert_eq!(usages[0].usage().output_tokens, Some(7));
        let attempt = usages[0].attempt_id().ok_or("exact Attempt")?;
        let reader = SqliteNativeUsageReader::open(database, test_secret_store()?)?;
        let evidence = reader.get_owned(
            admitted.client_key_id(),
            admitted.request_id(),
            attempt,
            system_now_ms_runtime()?,
        )?;
        if raw == usage_evidence::RAW_USAGE && private_key {
            let evidence = evidence.ok_or("confirmed encrypted failed JSON evidence")?;
            assert_eq!(evidence.evidence.raw_json(), raw);
            assert_eq!(
                evidence.evidence.source(),
                gateway_core::NativeUsageSource::BuildJson
            );
            assert_eq!(evidence.completeness, "complete_usage_object");
            assert!(
                reader
                    .get_owned(
                        &ClientKeyId::try_new("foreign-owner")?,
                        admitted.request_id(),
                        attempt,
                        system_now_ms_runtime()?,
                    )?
                    .is_none()
            );
        } else {
            assert!(evidence.is_none());
        }
    }
    Ok(usages.first().map(|usage| usage.usage().clone()))
}

async fn assert_failed_json_ledger(
    database: &std::path::Path,
    usage: Option<&gateway_core::UsageSummary>,
) -> TestResult {
    let worker = crate::billing_worker::BillingWorker::start(
        database.to_owned(),
        Arc::new(gateway_control::billing_processing::BillingProcessingMonitor::default()),
    );
    worker.stop().await.map_err(|()| "billing worker")?;
    let ledger = SqliteBillingLedger::open_read_only(database)?.list_bounded(10)?;
    assert_eq!(ledger.len(), usize::from(usage.is_some()));
    if let Some(usage) = usage {
        assert_eq!(&ledger[0].usage, usage);
        assert_eq!(ledger[0].cost_microunits, None);
    }
    Ok(())
}
