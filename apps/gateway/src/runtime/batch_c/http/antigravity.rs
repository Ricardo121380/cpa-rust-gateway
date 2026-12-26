use super::*;
pub(super) const MATERIAL: &[u8] = br#"{"kind":"antigravity_oauth","access_token":"synthetic-google","refresh_token":"synthetic-refresh","expires_at_ms":4102444800000,"account_id":"subject","email":"google@example.test","project_id":"observed-project"}"#;
fn channel() -> Channel {
    Channel {
        adapter: "antigravity.generate-content",
        format: "google/generate-content",
        base: provider_gemini::antigravity::BASE_URL,
        path: "/v1internal",
        model: "gemini-test",
    }
}
fn prepared(peer: &Arc<Peer>) -> Result<Fixture, Box<dyn Error>> {
    fixture(channel(), MATERIAL, |runtime| {
        let mut profiles = P12TransportProfiles::try_new()?;
        profiles.http = Some(peer.clone());
        runtime.transports = Arc::new(profiles);
        runtime.resolver = Arc::new(PublicResolver);
        Ok(())
    })
}
pub(super) fn reply(
    request: &HttpRequest,
    body: &Value,
    script: Option<&Value>,
) -> Result<HttpResponse, actix_web::Error> {
    if script.is_some() {
        return gemini::reply(request, body, script);
    }
    if request
        .headers()
        .get("authorization")
        .is_none_or(|v| v != "Bearer synthetic-google")
        || request.headers().contains_key("x-goog-api-key")
    {
        return Ok(HttpResponse::Unauthorized().finish());
    }
    if request.path().ends_with(":countTokens") {
        if body.as_object().is_none_or(|v| v.len() != 1)
            || !body["request"]["contents"].is_array()
            || body["request"].get("model").is_some()
        {
            return Ok(HttpResponse::BadRequest().finish());
        }
        return Ok(HttpResponse::Ok().json(json!({"totalTokens":23})));
    }
    if request.path().ends_with(":fetchAvailableModels") {
        if body != &json!({"project":"observed-project"}) {
            return Ok(HttpResponse::BadRequest().finish());
        }
        return Ok(HttpResponse::Ok()
            .json(json!({"models":{"gemini-test":{"displayName":"Synthetic Gemini"}}})));
    }
    if body["project"] != "observed-project"
        || body["model"] != "gemini-test"
        || body["requestType"] != "agent"
        || !request.path().ends_with(":streamGenerateContent")
        || request.query_string() != "alt=sse"
    {
        return Ok(HttpResponse::BadRequest().finish());
    }
    let meaningful = body["request"]["contents"]
        .as_array()
        .and_then(|c| c.iter().rev().find(|c| c["parts"] != json!([{"text":""}])));
    let is_result = meaningful
        .and_then(|c| c["parts"].as_array())
        .is_some_and(|p| p.iter().any(|p| p.get("functionResponse").is_some()));
    let tool = body["request"].get("tools").is_some() && !is_result;
    let part = if tool {
        json!({"functionCall":{"id":"native-lookup","name":"lookup","args":{"q":"x"}},"thoughtSignature":"synthetic-google-signature"})
    } else {
        json!({"text":"Complete."})
    };
    let mut answer =
        json!({"response":{"candidates":[{"content":{"role":"model","parts":[part]}}]}});
    if !tool {
        answer["response"]["candidates"][0]["finishReason"] = json!("STOP");
    }
    let usage = json!({"response":{"candidates":[{"content":{"role":"model","parts":[{"text":""}]}}],"usageMetadata":{"promptTokenCount":10,"candidatesTokenCount":4,"thoughtsTokenCount":2,"totalTokenCount":16}}});
    Ok(HttpResponse::Ok()
        .content_type("text/event-stream")
        .body(format!("data: {answer}\n\ndata: {usage}\n\n")))
}

#[actix_web::test]
async fn antigravity_three_public_protocols_json_sse_two_tool_rounds_and_usage() -> TestResult {
    for stream in [false, true] {
        let peer = Peer::start(false, None)?;
        let fixture = prepared(&peer)?;
        let app = test::init_service(
            App::new()
                .app_data(web::Data::new(fixture.state.clone()))
                .configure(gateway_http_actix::configure),
        )
        .await;
        for (protocol, uri) in ["/v1/chat/completions", "/v1/responses", "/v1/messages"]
            .into_iter()
            .enumerate()
        {
            let mut history = vec![json!({"role":"user","content":"Use lookup."})];
            for _ in 0..2 {
                let response = test::call_service(
                    &app,
                    test::TestRequest::post()
                        .uri(uri)
                        .insert_header(("authorization", format!("Bearer {}", fixture.key)))
                        .set_json(gemini::request(protocol, stream, &history, true))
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
                let id = gemini::tool_id(protocol, stream, &bytes)?;
                gemini::append_tool(&mut history, protocol, &id);
                let response = test::call_service(
                    &app,
                    test::TestRequest::post()
                        .uri(uri)
                        .insert_header(("authorization", format!("Bearer {}", fixture.key)))
                        .set_json(gemini::request(protocol, stream, &history, true))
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
                assert!(String::from_utf8_lossy(&bytes).contains("Complete."));
                history.push(json!({"role":"assistant","content":"Complete."}));
                history.push(json!({"role":"user","content":"next question"}));
            }
        }
        assert_eq!(
            fixture
                .events
                .0
                .lock()
                .map_err(|_| "events")?
                .iter()
                .filter(|v| matches!(v, GatewayEvent::Usage(_)))
                .count(),
            12
        );
        let requests = peer.requests.lock().map_err(|_| "requests")?;
        assert_eq!(requests.len(), 12);
        for (index, request) in requests[..12].iter().enumerate() {
            assert_eq!(
                request.headers.get("authorization").map(String::as_str),
                Some("Bearer synthetic-google")
            );
            assert!(!request.headers.contains_key("x-goog-api-key"));
            assert!(
                request
                    .url
                    .ends_with("/v1internal:streamGenerateContent?alt=sse")
            );
            assert_eq!(request.body["project"], "observed-project");
            if index % 2 == 1 {
                assert_eq!(
                    request.body["request"]["contents"][1]["parts"][0]["thoughtSignature"],
                    "synthetic-google-signature"
                );
                assert_eq!(request.body["request"]["contents"][2]["role"], "model");
            }
        }
        assert!(
            fixture
                .executor
                .scheduler
                .diagnostic_bindings()
                .all(|(_, b)| b.active_leases() == 0)
        );
    }
    Ok(())
}

#[actix_web::test]
async fn antigravity_http_failures_release_the_lease_and_never_echo_tokens() -> TestResult {
    for status in [401, 403, 429, 503] {
        let peer = Peer::start(false, Some(json!({"status":status})))?;
        let fixture = prepared(&peer)?;
        let app = test::init_service(
            App::new()
                .app_data(web::Data::new(fixture.state.clone()))
                .configure(gateway_http_actix::configure),
        )
        .await;
        let response = test::call_service(
            &app,
            test::TestRequest::post()
                .uri("/v1/responses")
                .insert_header(("authorization", format!("Bearer {}", fixture.key)))
                .set_json(json!({"model":"p12-test-model","input":"hello","stream":false}))
                .to_request(),
        )
        .await;
        assert!(!response.status().is_success());
        let bytes = test::read_body(response).await;
        assert!(!String::from_utf8_lossy(&bytes).contains("synthetic-google"));
        assert!(
            fixture
                .executor
                .scheduler
                .diagnostic_bindings()
                .all(|(_, b)| b.active_leases() == 0)
        );
        assert_eq!(peer.requests.lock().map_err(|_| "requests")?.len(), 1);
    }
    Ok(())
}

#[actix_web::test]
async fn antigravity_catalog_posts_observed_project_with_bearer() -> TestResult {
    let peer = Peer::start(false, None)?;
    let url =
        provider_gemini::antigravity::AntigravityEndpoint::try_new(&peer.origin, "/v1internal")?
            .catalog_target();
    let target = RuntimeCatalogTarget {
        endpoint_id: EndpointId::try_new("google-catalog")?,
        provider: RuntimeCatalogProvider::Antigravity(url.clone()),
        policy: peer.policy.clone(),
        resolver: Arc::new(SystemEgressDnsResolver),
        profile: P12TransportProfiles::try_new()?.non_streaming,
    };
    let client = UpstreamClientPool::new(NonZeroUsize::new(2).ok_or("pool")?);
    let credential = provider_gemini::antigravity::AntigravityCredential::import(MATERIAL)?;
    let models = crate::runtime::gemini::discover_antigravity_models(
        &client,
        &target,
        &url,
        &credential,
        "google-credential",
    )
    .await?;
    assert_eq!(models.len(), 1);
    assert_eq!(
        peer.received.lock().map_err(|_| "received")?[0],
        json!({"project":"observed-project"})
    );
    Ok(())
}

#[actix_web::test]
async fn antigravity_cancel_stalled_native_stream_releases_capacity_without_success_or_resend()
-> TestResult {
    use actix_web::body::MessageBody;
    let wire = "data: {\"response\":{\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"partial-google\"}]}}]}}\n\n";
    let peer = Peer::start(false, Some(json!({"wire":wire,"hold":true})))?;
    let fixture = prepared(&peer)?;
    let leases = || {
        fixture
            .executor
            .scheduler
            .diagnostic_bindings()
            .map(|(_, b)| b.active_leases())
            .sum::<usize>()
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
            .uri("/v1/responses")
            .insert_header(("authorization", format!("Bearer {}", fixture.key)))
            .set_json(json!({"model":"p12-test-model","input":"hello","stream":true}))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut body = Box::pin(response.into_body());
    let mut text = String::new();
    tokio::time::timeout(Duration::from_secs(3), async {
        while let Some(chunk) = std::future::poll_fn(|cx| body.as_mut().poll_next(cx)).await {
            text.push_str(std::str::from_utf8(&chunk?)?);
            if text.contains("partial-google") {
                break;
            }
        }
        Ok::<_, Box<dyn Error>>(())
    })
    .await??;
    assert!(!text.contains("response.completed"));
    assert_eq!(leases(), 1);
    drop(body);
    tokio::time::timeout(Duration::from_secs(3), async {
        while leases() != 0 {
            tokio::task::yield_now().await;
        }
    })
    .await?;
    assert_eq!(peer.requests.lock().map_err(|_| "requests")?.len(), 1);
    Ok(())
}
