//! Ordinary Responses consumes client diagnostics locally, before any upstream attempt.
use super::*;
use gateway_store::{event_store::SqliteEventStore, request_metadata::SqliteRequestMetadataReader};

fn ordinary_fixture(peer: &Arc<Peer>, mode: TransformMode) -> Result<Fixture, Box<dyn Error>> {
    fixture_with_configuration(
        Channel {
            adapter: "openai-compatible.responses",
            format: "openai/responses",
            base: "https://ordinary.example.test/v1",
            path: "/responses",
            model: "ordinary-model",
        },
        b"synthetic-key",
        false,
        |configuration| {
            configuration.route_candidates[0].transform_mode = mode;
            Ok(())
        },
        |endpoints| {
            for endpoint in endpoints.values_mut() {
                let mut profiles = P12TransportProfiles::try_new()?;
                profiles.http = Some(peer.clone());
                endpoint.transports = Arc::new(profiles);
                endpoint.resolver = Arc::new(PublicResolver);
            }
            Ok(())
        },
    )
}

fn recording(fixture: &Fixture) -> Result<tokio::task::JoinHandle<()>, Box<dyn Error>> {
    use gateway_observability::{BoundedEventQueue, EventQueueConfig};
    use gateway_store::event_store::{AsyncSqliteEventWriter, EventWriterConfig};
    let (queue, receiver) = BoundedEventQueue::try_new(EventQueueConfig::try_new(64, 1)?)?;
    *fixture.events.1.lock().map_err(|_| "sink")? = Some(Arc::new(queue));
    let writer = AsyncSqliteEventWriter::new(
        fixture.directory.path().join("batch-c.sqlite3"),
        receiver,
        EventWriterConfig::try_new(4, Duration::from_millis(5))?,
    )
    .with_native_usage_secret_store(test_secret_store()?);
    Ok(tokio::spawn(async move {
        let metrics = writer.run().await;
        assert_eq!(metrics.required_events_quarantined, 0);
        assert_eq!(metrics.pending_required, 0);
    }))
}

fn body(messages: bool, streaming: bool) -> Value {
    if messages {
        json!({"model":"p12-test-model","stream":streaming,"max_tokens":512,
            "metadata":{"user_id":"ordinary-private-owner"},
            "messages":[{"role":"user","content":"question"}]})
    } else {
        json!({"model":"p12-test-model","stream":streaming,
            "client_metadata":{"session_id":"ordinary-private-session"},
            "parallel_tool_calls":true,
            "tools":[{"type":"function","name":"lookup","parameters":{"type":"object"}}],
            "input":[{"type":"message","id":"user-id","role":"user","content":[{"type":"input_text","text":"question"}]},
                {"type":"reasoning","summary":[{"type":"summary_text","text":"prior summary"}],"content":null},
                {"type":"function_call","id":"function-id","call_id":"call-prior","name":"lookup","arguments":"{}"},
                {"type":"function_call_output","id":"result-id","call_id":"call-prior","output":"result-c"}]})
    }
}

#[actix_web::test]
async fn ordinary_responses_client_metadata_is_confirmed_local_with_exact_history() -> TestResult {
    for (messages, mode) in [
        (false, TransformMode::Canonical),
        (false, TransformMode::CanonicalBridge),
        (true, TransformMode::CanonicalBridge),
    ] {
        for streaming in [false, true] {
            let peer = Peer::start(false, None)?;
            let fixture = ordinary_fixture(&peer, mode)?;
            let writer = recording(&fixture)?;
            let app = test::init_service(
                App::new()
                    .app_data(web::Data::new(fixture.state.clone()))
                    .configure(gateway_http_actix::configure),
            )
            .await;
            let source = body(messages, streaming);
            let response = test::call_service(
                &app,
                test::TestRequest::post()
                    .uri(if messages {
                        "/v1/messages"
                    } else {
                        "/v1/responses"
                    })
                    .insert_header(("authorization", format!("Bearer {}", fixture.key)))
                    .set_json(&source)
                    .to_request(),
            )
            .await;
            let status = response.status();
            let bytes = test::read_body(response).await;
            assert_eq!(
                status,
                StatusCode::OK,
                "{}",
                String::from_utf8_lossy(&bytes)
            );
            assert!(!String::from_utf8_lossy(&bytes).contains("ordinary-private"));
            {
                let received = peer.received.lock().map_err(|_| "received")?;
                assert_eq!(received.len(), 1);
                assert!(!received[0].to_string().contains("ordinary-private"));
                assert!(received[0].get("client_metadata").is_none());
                assert!(received[0].get("metadata").is_none());
                if !messages {
                    assert_eq!(received[0]["parallel_tool_calls"], true);
                    let history = received[0]["input"].as_array().ok_or("history")?;
                    assert_eq!(history, source["input"].as_array().ok_or("source")?);
                }
            }
            assert_eq!(fixture.events.attempts()?, 1);
            fixture.events.1.lock().map_err(|_| "sink")?.take();
            tokio::time::timeout(Duration::from_secs(5), writer).await??;
            let database = fixture.directory.path().join("batch-c.sqlite3");
            let events = SqliteEventStore::open_read_only(&database)?.list_events()?;
            let request = events
                .iter()
                .find_map(|row| match row.event() {
                    GatewayEvent::Request(request) => Some(request),
                    _ => None,
                })
                .ok_or("request")?;
            let reader = SqliteRequestMetadataReader::open(&database, test_secret_store()?)?;
            let captured = reader
                .get_owned(
                    request.client_key_id(),
                    request.request_id(),
                    None,
                    system_now_ms_runtime()?,
                )?
                .ok_or("confirmed local metadata")?;
            let expected = if messages {
                &source["metadata"]
            } else {
                &source["client_metadata"]
            };
            assert_eq!(
                serde_json::from_str::<Value>(captured.record.evidence.raw_json())?,
                *expected
            );
            assert_eq!(captured.attempts.len(), 1);
            assert!(
                reader
                    .get_owned(
                        &ClientKeyId::try_new("foreign-owner")?,
                        request.request_id(),
                        None,
                        system_now_ms_runtime()?
                    )?
                    .is_none()
            );
            assert!(events.iter().all(|row| {
                !serde_json::to_string(row.event())
                    .is_ok_and(|raw| raw.contains("ordinary-private"))
            }));
            peer.server.stop(false).await;
        }
    }
    Ok(())
}

#[actix_web::test]
async fn ordinary_responses_metadata_requires_local_confirmation_and_canonical_recipient()
-> TestResult {
    for (mode, with_writer) in [
        (TransformMode::CanonicalBridge, false),
        (TransformMode::Passthrough, true),
        (TransformMode::LosslessBridge, true),
    ] {
        for messages in [false, true] {
            let peer = Peer::start(false, None)?;
            let fixture = ordinary_fixture(&peer, mode)?;
            let writer = if with_writer {
                Some(recording(&fixture)?)
            } else {
                None
            };
            let app = test::init_service(
                App::new()
                    .app_data(web::Data::new(fixture.state.clone()))
                    .configure(gateway_http_actix::configure),
            )
            .await;
            let response = test::call_service(
                &app,
                test::TestRequest::post()
                    .uri(if messages {
                        "/v1/messages"
                    } else {
                        "/v1/responses"
                    })
                    .insert_header(("authorization", format!("Bearer {}", fixture.key)))
                    .set_json(body(messages, false))
                    .to_request(),
            )
            .await;
            assert!(response.status().is_client_error() || response.status().is_server_error());
            assert!(peer.received.lock().map_err(|_| "received")?.is_empty());
            assert_eq!(fixture.events.attempts()?, 0);
            fixture.events.1.lock().map_err(|_| "sink")?.take();
            if let Some(writer) = writer {
                tokio::time::timeout(Duration::from_secs(5), writer).await??;
            }
            peer.server.stop(false).await;
        }
    }
    Ok(())
}
