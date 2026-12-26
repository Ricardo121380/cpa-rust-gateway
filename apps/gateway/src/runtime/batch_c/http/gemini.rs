use super::*;

pub(super) fn reply(
    request: &HttpRequest,
    body: &Value,
    script: Option<&Value>,
) -> Result<HttpResponse, actix_web::Error> {
    if let Some(status) = script.and_then(|s| s["status"].as_u64()) {
        return Ok(HttpResponse::build(
            StatusCode::from_u16(
                u16::try_from(status)
                    .map_err(|_| actix_web::error::ErrorInternalServerError("status"))?,
            )
            .map_err(|_| actix_web::error::ErrorInternalServerError("status"))?,
        )
        .json(json!({"error":{"message":"synthetic failure"}})));
    }
    if let Some(wire) = script.and_then(|s| s["wire"].as_str()) {
        if script.is_some_and(|s| s["hold"] == true) {
            let stream = futures_util::stream::unfold(
                Some(web::Bytes::from(wire.to_owned())),
                |chunk| async move {
                    match chunk {
                        Some(chunk) => Some((Ok::<_, actix_web::Error>(chunk), None)),
                        None => std::future::pending().await,
                    }
                },
            );
            return Ok(HttpResponse::Ok()
                .content_type("text/event-stream")
                .streaming(stream));
        }
        return Ok(HttpResponse::Ok()
            .content_type("text/event-stream")
            .body(wire.to_owned()));
    }
    if request.path().ends_with(":countTokens") {
        let input = &body["generateContentRequest"];
        if body.as_object().is_none_or(|b| b.len() != 1)
            || input["model"] != "models/gemini-test"
            || !input["contents"].is_array()
            || input.get("generationConfig").is_some()
        {
            return Ok(HttpResponse::BadRequest().finish());
        }
        return Ok(HttpResponse::Ok().json(json!({"totalTokens":23})));
    }
    let parts = body["contents"]
        .as_array()
        .and_then(|a| a.last())
        .and_then(|v| v["parts"].as_array());
    let result = parts.is_some_and(|p| p.iter().any(|v| v.get("functionResponse").is_some()));
    let tool = body.get("tools").is_some() && !result;
    let part = if tool {
        json!({"functionCall":{"id":"native-lookup","name":"lookup","args":{"q":"x"}},"thoughtSignature":"synthetic-google-signature"})
    } else {
        json!({"text":"Complete."})
    };
    let answer = json!({"candidates":[{"index":0,"content":{"role":"model","parts":[part]},"finishReason":"STOP"}]});
    let usage = json!({"usageMetadata":{"promptTokenCount":10,"candidatesTokenCount":4,"thoughtsTokenCount":2,"totalTokenCount":16}});
    if request.path().ends_with(":streamGenerateContent") {
        if request.query_string() != "alt=sse" {
            return Ok(HttpResponse::BadRequest().finish());
        }
        Ok(HttpResponse::Ok()
            .content_type("text/event-stream")
            .body(format!("data: {answer}\n\ndata: {usage}\n\n")))
    } else {
        let mut answer = answer;
        answer["usageMetadata"] = usage["usageMetadata"].clone();
        Ok(HttpResponse::Ok().json(answer))
    }
}

pub(super) fn request(protocol: usize, stream: bool, history: &[Value], tools: bool) -> Value {
    let mut body = match protocol {
        1 => {
            json!({"model":"p12-test-model","input":history,"stream":stream,"max_output_tokens":64})
        }
        _ => json!({"model":"p12-test-model","messages":history,"stream":stream,"max_tokens":64}),
    };
    if tools {
        body["tools"] = match protocol {
            0 => {
                json!([{"type":"function","function":{"name":"lookup","parameters":{"type":"object","properties":{"q":{"type":"string"}}}}}])
            }
            1 => {
                json!([{"type":"function","name":"lookup","parameters":{"type":"object","properties":{"q":{"type":"string"}}}}])
            }
            _ => {
                json!([{"name":"lookup","input_schema":{"type":"object","properties":{"q":{"type":"string"}}}}])
            }
        };
    }
    body
}
pub(super) fn tool_id(
    protocol: usize,
    stream: bool,
    bytes: &[u8],
) -> Result<String, Box<dyn Error>> {
    let values: Vec<Value> = if stream {
        std::str::from_utf8(bytes)?
            .lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .filter_map(|data| serde_json::from_str(data.trim()).ok())
            .collect()
    } else {
        vec![serde_json::from_slice(bytes)?]
    };
    for value in values {
        let id = match (protocol, stream) {
            (0, false) => value["choices"][0]["message"]["tool_calls"][0]["id"].as_str(),
            (0, true) => value["choices"][0]["delta"]["tool_calls"][0]["id"].as_str(),
            (1, false) => value["output"]
                .as_array()
                .and_then(|a| a.iter().find(|v| v["type"] == "function_call"))
                .and_then(|v| v["call_id"].as_str()),
            (1, true) => value["item"]["call_id"].as_str(),
            (_, false) => value["content"]
                .as_array()
                .and_then(|a| a.iter().find(|v| v["type"] == "tool_use"))
                .and_then(|v| v["id"].as_str()),
            (_, true) => value["content_block"]["id"].as_str(),
        };
        if let Some(id) = id {
            return Ok(id.into());
        }
    }
    Err(format!("missing call: {}", String::from_utf8_lossy(bytes)).into())
}
pub(super) fn append_tool(history: &mut Vec<Value>, protocol: usize, id: &str) {
    let pair = match protocol {
        0 => [
            json!({"role":"assistant","tool_calls":[{"id":id,"type":"function","function":{"name":"lookup","arguments":"{\"q\":\"x\"}"}}]}),
            json!({"role":"tool","tool_call_id":id,"content":"result"}),
        ],
        1 => [
            json!({"type":"function_call","call_id":id,"name":"lookup","arguments":"{\"q\":\"x\"}"}),
            json!({"type":"function_call_output","call_id":id,"output":"result"}),
        ],
        _ => [
            json!({"role":"assistant","content":[{"type":"tool_use","id":id,"name":"lookup","input":{"q":"x"}}]}),
            json!({"role":"user","content":[{"type":"tool_result","tool_use_id":id,"content":"result"}]}),
        ],
    };
    history.extend(pair);
}

#[actix_web::test]
async fn gemini_native_three_public_protocols_json_sse_two_tool_rounds() -> TestResult {
    for stream in [false, true] {
        let peer = Peer::start(false, None)?;
        let fixture = fixture(
            Channel {
                adapter: "gemini.generate-content",
                format: "google/generate-content",
                base: "https://generativelanguage.googleapis.com",
                path: "/v1beta/models",
                model: "gemini-test",
            },
            b"synthetic-google-key",
            |runtime| {
                let mut profiles = P12TransportProfiles::try_new()?;
                profiles.http = Some(peer.clone());
                runtime.transports = Arc::new(profiles);
                runtime.resolver = Arc::new(PublicResolver);
                Ok(())
            },
        )?;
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
                        .set_json(request(protocol, stream, &history, true))
                        .to_request(),
                )
                .await;
                let status = response.status();
                let bytes = test::read_body(response).await;
                assert_eq!(
                    status,
                    StatusCode::OK,
                    "{uri}: {}",
                    String::from_utf8_lossy(&bytes)
                );
                let id = tool_id(protocol, stream, &bytes)?;
                append_tool(&mut history, protocol, &id);
                let response = test::call_service(
                    &app,
                    test::TestRequest::post()
                        .uri(uri)
                        .insert_header(("authorization", format!("Bearer {}", fixture.key)))
                        .set_json(request(protocol, stream, &history, true))
                        .to_request(),
                )
                .await;
                let status = response.status();
                let bytes = test::read_body(response).await;
                assert_eq!(
                    status,
                    StatusCode::OK,
                    "{uri}: {}",
                    String::from_utf8_lossy(&bytes)
                );
                assert!(String::from_utf8_lossy(&bytes).contains("Complete."));
                history.push(json!({"role":"assistant","content":"Complete."}));
                history.push(json!({"role":"user","content":"next-question"}));
            }
        }
        let requests = peer.requests.lock().map_err(|_| "requests")?;
        assert_eq!(requests.len(), 12);
        for (index, request) in requests.iter().enumerate() {
            assert_eq!(
                request.headers.get("x-goog-api-key").map(String::as_str),
                Some("synthetic-google-key")
            );
            assert!(!request.headers.contains_key("authorization"));
            assert!(request.url.contains("gemini-test:"));
            if index % 2 == 1 {
                let part = &request.body["contents"][1]["parts"][0];
                assert_eq!(part["thoughtSignature"], "synthetic-google-signature");
                assert_eq!(part["functionCall"]["id"], "native-lookup");
            }
        }
    }
    Ok(())
}

pub(super) async fn catalog_reply(
    request: HttpRequest,
    output: web::Data<Option<Value>>,
    paths: web::Data<Mutex<Vec<String>>>,
) -> HttpResponse {
    if request
        .headers()
        .get("x-goog-api-key")
        .is_none_or(|h| h != "synthetic-google-key")
    {
        return HttpResponse::Unauthorized().finish();
    }
    let Ok(mut paths) = paths.lock() else {
        return HttpResponse::InternalServerError().finish();
    };
    paths.push(request.uri().to_string());
    if output.as_ref().as_ref().is_some_and(|v| v["bad"] == true) {
        return HttpResponse::Ok().json(json!({"models":[{}]}));
    }
    if !request.query_string().contains("pageToken=")
        || output.as_ref().as_ref().is_some_and(|v| v["loop"] == true)
    {
        HttpResponse::Ok().json(json!({"models":[{"name":"models/gemini-a","supportedGenerationMethods":["generateContent"]}],"nextPageToken":"next+page"}))
    } else {
        HttpResponse::Ok().json(json!({"models":[{"name":"models/gemini-b","supportedGenerationMethods":["generateContent"]},{"name":"models/embedding","supportedGenerationMethods":["embedContent"]}]}))
    }
}

#[actix_web::test]
async fn gemini_native_catalog_paginates_and_rejects_loops_and_malformed_pages() -> TestResult {
    for (script, expected) in [
        (None, 2),
        (Some(json!({"loop":true})), 0),
        (Some(json!({"bad":true})), 0),
    ] {
        let peer = Peer::start(false, script)?;
        let url = gateway_upstream::EndpointUrl::compose(&peer.origin, "/v1beta/models")?;
        let target = RuntimeCatalogTarget {
            endpoint_id: EndpointId::try_new("catalog-gemini")?,
            provider: RuntimeCatalogProvider::Gemini(url.clone()),
            policy: peer.policy.clone(),
            resolver: Arc::new(SystemEgressDnsResolver),
            profile: P12TransportProfiles::try_new()?.non_streaming,
        };
        let client = UpstreamClientPool::new(NonZeroUsize::new(2).ok_or("pool capacity")?);
        let result =
            crate::runtime::gemini::discover_models(&client, &target, &url, "synthetic-google-key")
                .await;
        if expected == 0 {
            assert!(result.is_err());
        } else {
            assert_eq!(result?.len(), expected);
        }
        let paths = peer.received_paths.lock().map_err(|_| "paths")?;
        assert!(paths.len() <= 2);
        if paths.len() == 2 {
            assert!(paths[1].contains("pageToken=next%2Bpage"));
        }
    }
    Ok(())
}

#[actix_web::test]
async fn gemini_native_http_failures_are_safe_and_release_leases() -> TestResult {
    for (status, code) in [
        (401, "CredentialUnauthorized"),
        (403, "CredentialForbidden"),
        (429, "RateLimited"),
        (503, "ProviderTransient"),
    ] {
        let peer = Peer::start(false, Some(json!({"status":status})))?;
        let fixture = fixture(
            Channel {
                adapter: "gemini.generate-content",
                format: "google/generate-content",
                base: "https://generativelanguage.googleapis.com",
                path: "/v1beta/models",
                model: "gemini-test",
            },
            b"synthetic-google-key",
            |runtime| {
                let mut profiles = P12TransportProfiles::try_new()?;
                profiles.http = Some(peer.clone());
                runtime.transports = Arc::new(profiles);
                runtime.resolver = Arc::new(PublicResolver);
                Ok(())
            },
        )?;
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
        let text = std::str::from_utf8(&bytes)?;
        assert!(text.contains(code), "{status}: {text}");
        assert!(!text.contains("synthetic failure") && !text.contains("synthetic-google-key"));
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
async fn gemini_native_cancellation_releases_capacity_without_resend_or_success() -> TestResult {
    use actix_web::body::MessageBody;
    let wire =
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"partial-gemini\"}]}}]}\n\n";
    let peer = Peer::start(false, Some(json!({"wire":wire,"hold":true})))?;
    let fixture = fixture(
        Channel {
            adapter: "gemini.generate-content",
            format: "google/generate-content",
            base: "https://generativelanguage.googleapis.com",
            path: "/v1beta/models",
            model: "gemini-test",
        },
        b"synthetic-google-key",
        |runtime| {
            let mut profiles = P12TransportProfiles::try_new()?;
            profiles.http = Some(peer.clone());
            runtime.transports = Arc::new(profiles);
            runtime.resolver = Arc::new(PublicResolver);
            Ok(())
        },
    )?;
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
            if text.contains("partial-gemini") {
                break;
            }
        }
        Ok::<_, Box<dyn Error>>(())
    })
    .await??;
    assert!(text.contains("partial-gemini") && !text.contains("response.completed"));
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

#[actix_web::test]
async fn gemini_native_bootstrap_timeout_retains_already_measured_usage() -> TestResult {
    let wire = "data: {\"usageMetadata\":{\"promptTokenCount\":10,\"candidatesTokenCount\":2,\"totalTokenCount\":12}}\n\n";
    let peer = Peer::start(false, Some(json!({"wire":wire,"hold":true})))?;
    let fixture = fixture_with_configuration(
        Channel {
            adapter: "gemini.generate-content",
            format: "google/generate-content",
            base: "https://generativelanguage.googleapis.com",
            path: "/v1beta/models",
            model: "gemini-test",
        },
        b"synthetic-google-key",
        false,
        |config| {
            config.model_routes[0].bootstrap_timeout_ms = 1000;
            config.model_routes[0].max_attempts = 1;
            Ok(())
        },
        |endpoints| {
            for runtime in endpoints.values_mut() {
                let mut profiles = P12TransportProfiles::try_new()?;
                profiles.http = Some(peer.clone());
                runtime.transports = Arc::new(profiles);
                runtime.resolver = Arc::new(PublicResolver);
            }
            Ok(())
        },
    )?;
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
    assert!(!response.status().is_success());
    let _body = test::read_body(response).await;
    let events = fixture.events.0.lock().map_err(|_| "events")?;
    let usage = events
        .iter()
        .filter_map(|e| {
            if let GatewayEvent::Usage(u) = e {
                Some(u)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(usage.len(), 1);
    assert_eq!(usage[0].usage().input_tokens, Some(10));
    assert_eq!(usage[0].usage().output_tokens, Some(2));
    assert!(
        fixture
            .executor
            .scheduler
            .diagnostic_bindings()
            .all(|(_, b)| b.active_leases() == 0)
    );
    assert_eq!(peer.requests.lock().map_err(|_| "requests")?.len(), 1);
    Ok(())
}

#[actix_web::test]
async fn gemini_native_shape_is_checked_before_selecting_a_credential() -> TestResult {
    let peer = Peer::start(false, None)?;
    let fixture = fixture_with_configuration(
        Channel {
            adapter: "gemini.generate-content",
            format: "google/generate-content",
            base: "https://generativelanguage.googleapis.com",
            path: "/v1beta/models",
            model: "gemini-3-pro-preview",
        },
        b"synthetic-google-key",
        false,
        |config| {
            let mut fallback = config.route_candidates[0].clone();
            fallback.id = gateway_core::RouteCandidateId::try_new("gemini-fallback")?;
            fallback.upstream_model = "gemini-2.5-flash".into();
            fallback.priority = 1;
            config.route_candidates.push(fallback);
            Ok(())
        },
        |endpoints| {
            for runtime in endpoints.values_mut() {
                let mut profiles = P12TransportProfiles::try_new()?;
                profiles.http = Some(peer.clone());
                runtime.transports = Arc::new(profiles);
                runtime.resolver = Arc::new(PublicResolver);
            }
            Ok(())
        },
    )?;
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(fixture.state.clone()))
            .configure(gateway_http_actix::configure),
    )
    .await;
    let response=test::call_service(&app,test::TestRequest::post().uri("/v1/chat/completions").insert_header(("authorization",format!("Bearer {}",fixture.key)))
        .set_json(json!({"model":"p12-test-model","messages":[{"role":"user","content":"hello"}],"reasoning_effort":"none","stream":false})).to_request()).await;
    let status = response.status();
    let bytes = test::read_body(response).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let requests = peer.requests.lock().map_err(|_| "requests")?;
    assert_eq!(requests.len(), 1);
    assert!(requests[0].url.contains("gemini-2.5-flash:generateContent"));
    Ok(())
}
