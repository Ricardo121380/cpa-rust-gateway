use std::{collections::VecDeque, error::Error, sync::Arc, time::Duration};

use actix_web::{
    App,
    http::{StatusCode, header},
    test as actix_test, web,
};
use gateway_auth::{ClientKeyAuthenticator, InMemoryClientKey, InMemoryClientKeyAuthenticator};
use gateway_core::{
    CanonicalEvent, CanonicalEventState, CanonicalResponse, ClientKeyId, ErrorScope,
    GatewayErrorCode, ProviderId, RawExtensions, ResponseEnd,
};
use gateway_http_actix::{ResponsesHttpState, configure, default_stream_capacity};
use gateway_router::{
    DeterministicMockEmission, DeterministicMockResponsesExecutor, ProtocolFormat,
};
use protocol_openai_responses::decode_upstream_response as decode_responses_production;
use serde_json::Value;

use super::{canonical_event_labels, sse_stream_body};
use crate::runtime::{
    MAX_SSE_IDENTIFIER_BYTES, MAX_SSE_TOOL_CALLS, decode_json_events, decode_sse_events,
    queue_event,
};

/// One realistic streamed Responses body whose only visible output item is a Function Call.
fn p12_streamed_tool_body() -> String {
    sse_stream_body(&[
        r#"{"type":"response.created","response":{"id":"response-p12-stream-tool","usage":{"input_tokens":3}}}"#,
        r#"{"type":"response.in_progress","response":{"id":"response-p12-stream-tool"}}"#,
        r#"{"type":"response.output_item.added","output_index":0,"item":{"id":"fc-p12-stream","type":"function_call","call_id":"call-p12-stream","name":"echo","arguments":""}}"#,
        r#"{"type":"response.function_call_arguments.delta","item_id":"fc-p12-stream","output_index":0,"delta":"{\"value\":"}"#,
        r#"{"type":"response.function_call_arguments.delta","item_id":"fc-p12-stream","output_index":0,"delta":"\"ok\"}"}"#,
        r#"{"type":"response.function_call_arguments.done","item_id":"fc-p12-stream","output_index":0,"arguments":"{\"value\":\"ok\"}"}"#,
        r#"{"type":"response.output_item.done","output_index":0,"item":{"id":"fc-p12-stream","type":"function_call","call_id":"call-p12-stream","name":"echo","arguments":"{\"value\":\"ok\"}","status":"completed"}}"#,
        r#"{"type":"response.completed","response":{"id":"response-p12-stream-tool","status":"completed","usage":{"input_tokens":3,"output_tokens":5,"output_tokens_details":{"reasoning_tokens":2}}}}"#,
    ])
}

fn p12_decoded_messages_http_state(
    events: Vec<CanonicalEvent>,
) -> Result<ResponsesHttpState, Box<dyn Error>> {
    let emissions = events
        .into_iter()
        .map(|event| DeterministicMockEmission::new(Duration::ZERO, event))
        .collect();
    let executor = DeterministicMockResponsesExecutor::try_new(
        ProviderId::try_new("p12-decoder-http-test-provider")?,
        emissions,
    )?;
    let client_key = InMemoryClientKey::try_new(
        "p12-decoder-http-test-key",
        ClientKeyId::try_new("p12-decoder-http-test-client")?,
        true,
    )?;
    let authenticator: Arc<dyn ClientKeyAuthenticator> =
        Arc::new(InMemoryClientKeyAuthenticator::try_new([client_key])?);

    Ok(ResponsesHttpState::new(
        Arc::new(executor),
        authenticator,
        default_stream_capacity()?,
    ))
}

#[test]
fn streamed_function_call_emits_a_complete_canonical_tool_lifecycle() -> Result<(), Box<dyn Error>>
{
    let body = p12_streamed_tool_body();
    let events = decode_sse_events(&body, body.len())?;

    assert_eq!(
        canonical_event_labels(&events),
        vec![
            "response_start",
            "usage_delta",
            "message_start",
            "tool_call_start",
            "tool_call_arguments_delta",
            "tool_call_arguments_delta",
            "tool_call_end",
            "message_end",
            "usage_delta",
            "response_end",
        ]
    );
    assert!(events.iter().any(|event| matches!(
        event,
        CanonicalEvent::ToolCallStart(start)
            if start.call_id == "call-p12-stream" && start.name == "echo"
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        CanonicalEvent::ToolCallEnd(end)
            if end.call_id == "call-p12-stream" && end.arguments.get() == r#"{"value":"ok"}"#
    )));
    assert!(matches!(
        events.last(),
        Some(CanonicalEvent::ResponseEnd(end)) if end.stop_reason.as_deref() == Some("tool_use")
    ));
    assert!(CanonicalResponse::try_new(events).is_ok());
    Ok(())
}

#[test]
fn streamed_text_then_function_call_stays_one_message_and_reports_tool_use()
-> Result<(), Box<dyn Error>> {
    let body = sse_stream_body(&[
        r#"{"type":"response.created","response":{"id":"response-p12-stream-mixed"}}"#,
        r#"{"type":"response.output_item.added","output_index":0,"item":{"id":"msg-p12","type":"message","role":"assistant","content":[]}}"#,
        r#"{"type":"response.content_part.added","item_id":"msg-p12","output_index":0}"#,
        r#"{"type":"response.output_text.delta","item_id":"msg-p12","output_index":0,"delta":"ok"}"#,
        r#"{"type":"response.output_text.done","item_id":"msg-p12","output_index":0}"#,
        r#"{"type":"response.content_part.done","item_id":"msg-p12","output_index":0}"#,
        r#"{"type":"response.output_item.done","output_index":0,"item":{"id":"msg-p12","type":"message","role":"assistant","status":"completed"}}"#,
        r#"{"type":"response.output_item.added","output_index":1,"item":{"id":"fc-p12","type":"function_call","call_id":"call-p12-mixed","name":"echo","arguments":""}}"#,
        r#"{"type":"response.function_call_arguments.delta","item_id":"fc-p12","output_index":1,"delta":"{\"value\":\"ok\"}"}"#,
        r#"{"type":"response.function_call_arguments.done","item_id":"fc-p12","output_index":1,"arguments":"{\"value\":\"ok\"}"}"#,
        r#"{"type":"response.output_item.done","output_index":1,"item":{"id":"fc-p12","type":"function_call","call_id":"call-p12-mixed","name":"echo","arguments":"{\"value\":\"ok\"}","status":"completed"}}"#,
        r#"{"type":"response.completed","response":{"id":"response-p12-stream-mixed","status":"completed","usage":{"input_tokens":3,"output_tokens":5}}}"#,
    ]);
    let events = decode_sse_events(&body, body.len())?;
    let labels = canonical_event_labels(&events);

    assert_eq!(
        labels
            .iter()
            .filter(|label| **label == "message_start")
            .count(),
        1
    );
    assert_eq!(
        labels
            .iter()
            .filter(|label| **label == "message_end")
            .count(),
        1
    );
    let text_index = labels
        .iter()
        .position(|label| *label == "text_delta")
        .ok_or("missing text delta")?;
    let tool_index = labels
        .iter()
        .position(|label| *label == "tool_call_start")
        .ok_or("missing tool call start")?;
    let message_end_index = labels
        .iter()
        .position(|label| *label == "message_end")
        .ok_or("missing message end")?;
    assert!(text_index < tool_index);
    assert!(tool_index < message_end_index);
    assert!(matches!(
        events.last(),
        Some(CanonicalEvent::ResponseEnd(end)) if end.stop_reason.as_deref() == Some("tool_use")
    ));
    assert!(CanonicalResponse::try_new(events).is_ok());
    Ok(())
}

#[test]
fn streamed_parallel_function_calls_emit_two_independent_tool_lifecycles()
-> Result<(), Box<dyn Error>> {
    let body = sse_stream_body(&[
        r#"{"type":"response.created","response":{"id":"response-p12-stream-parallel"}}"#,
        r#"{"type":"response.output_item.added","output_index":0,"item":{"id":"fc-alpha","type":"function_call","call_id":"call-alpha","name":"first","arguments":""}}"#,
        r#"{"type":"response.output_item.added","output_index":1,"item":{"id":"fc-beta","type":"function_call","call_id":"call-beta","name":"second","arguments":""}}"#,
        r#"{"type":"response.function_call_arguments.delta","item_id":"fc-alpha","delta":"{\"x\":"}"#,
        r#"{"type":"response.function_call_arguments.delta","item_id":"fc-beta","delta":"{\"y\":"}"#,
        r#"{"type":"response.function_call_arguments.delta","item_id":"fc-alpha","delta":"1}"}"#,
        r#"{"type":"response.function_call_arguments.delta","item_id":"fc-beta","delta":"2}"}"#,
        r#"{"type":"response.function_call_arguments.done","item_id":"fc-alpha","arguments":"{\"x\":1}"}"#,
        r#"{"type":"response.function_call_arguments.done","item_id":"fc-beta","arguments":"{\"y\":2}"}"#,
        r#"{"type":"response.completed","response":{"id":"response-p12-stream-parallel","status":"completed","usage":{"input_tokens":3,"output_tokens":5}}}"#,
    ]);
    let events = decode_sse_events(&body, body.len())?;

    assert_eq!(
        events
            .iter()
            .filter_map(|event| match event {
                CanonicalEvent::ToolCallArgumentsDelta(delta) => Some(delta.call_id.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>(),
        vec!["call-alpha", "call-beta", "call-alpha", "call-beta"]
    );
    assert_eq!(
        events
            .iter()
            .filter_map(|event| match event {
                CanonicalEvent::ToolCallEnd(end) =>
                    Some((end.call_id.as_str(), end.arguments.get())),
                _ => None,
            })
            .collect::<Vec<_>>(),
        vec![("call-alpha", r#"{"x":1}"#), ("call-beta", r#"{"y":2}"#)]
    );
    assert_eq!(
        canonical_event_labels(&events)
            .iter()
            .filter(|label| **label == "message_start")
            .count(),
        1
    );
    assert!(matches!(
        events.last(),
        Some(CanonicalEvent::ResponseEnd(end)) if end.stop_reason.as_deref() == Some("tool_use")
    ));
    assert!(CanonicalResponse::try_new(events).is_ok());
    Ok(())
}

#[test]
fn streamed_tool_arguments_are_independent_of_transport_chunk_boundaries()
-> Result<(), Box<dyn Error>> {
    use std::fmt::Write as _;

    // Mixed frame delimiters and interleaved comment frames force every resume path of the
    // scan cursor: a CRLF delimiter split across appends, several frames inside one chunk,
    // and no-event frames between event-bearing ones.
    let frames = [
        r#"{"type":"response.created","response":{"id":"response-p12-stream-chunks"}}"#,
        r#"{"type":"response.output_item.added","output_index":0,"item":{"id":"fc-chunks","type":"function_call","call_id":"call-chunks","name":"echo","arguments":""}}"#,
        r#"{"type":"response.function_call_arguments.delta","item_id":"fc-chunks","delta":"{\"value\":\"caf"}"#,
        r#"{"type":"response.function_call_arguments.delta","item_id":"fc-chunks","delta":"é\"}"}"#,
        r#"{"type":"response.function_call_arguments.done","item_id":"fc-chunks","arguments":"{\"value\":\"café\"}"}"#,
        r#"{"type":"response.completed","response":{"id":"response-p12-stream-chunks","status":"completed","usage":{"input_tokens":3,"output_tokens":5}}}"#,
    ];
    let body = frames
        .iter()
        .enumerate()
        .fold(String::new(), |mut body, (index, frame)| {
            let delimiter = if index % 2 == 0 { "\r\n\r\n" } else { "\n\n" };
            let _ = write!(body, "data: {frame}{delimiter}: keep-alive{delimiter}");
            body
        });
    let reference = decode_sse_events(&body, body.len())?;

    for chunk_size in [1, 3, 29] {
        assert_eq!(decode_sse_events(&body, chunk_size)?, reference);
    }
    assert!(reference.iter().any(|event| matches!(
        event,
        CanonicalEvent::ToolCallEnd(end) if end.arguments.get() == "{\"value\":\"café\"}"
    )));
    assert!(CanonicalResponse::try_new(reference).is_ok());
    Ok(())
}

#[test]
fn streamed_tool_arguments_reported_only_by_the_item_completion_are_preserved()
-> Result<(), Box<dyn Error>> {
    // The dedicated arguments frame reports nothing; the item's own completion carries the
    // real string. Closing on the earlier frame would deliver a fabricated empty input.
    let body = sse_stream_body(&[
        r#"{"type":"response.created","response":{"id":"response-p12-late-args"}}"#,
        r#"{"type":"response.output_item.added","output_index":0,"item":{"id":"fc-late","type":"function_call","call_id":"call-late","name":"echo","arguments":""}}"#,
        r#"{"type":"response.function_call_arguments.done","item_id":"fc-late"}"#,
        r#"{"type":"response.output_item.done","output_index":0,"item":{"id":"fc-late","type":"function_call","call_id":"call-late","name":"echo","arguments":"{\"value\":\"ok\"}","status":"completed"}}"#,
        r#"{"type":"response.completed","response":{"id":"response-p12-late-args","status":"completed","usage":{"input_tokens":3,"output_tokens":5}}}"#,
    ]);
    let events = decode_sse_events(&body, 7)?;

    assert!(events.iter().any(|event| matches!(
        event,
        CanonicalEvent::ToolCallEnd(end)
            if end.call_id == "call-late" && end.arguments.get() == r#"{"value":"ok"}"#
    )));
    assert!(CanonicalResponse::try_new(events).is_ok());
    Ok(())
}

#[test]
fn the_decoder_refuses_to_emit_an_illegal_canonical_sequence() {
    // A text delta before any output item opened would put a TextDelta ahead of MessageStart.
    // The frame-level guards already reject this shape, so the value of the state machine is
    // that it holds even if a future frame handler forgets its own guard: no path can queue an
    // event the canonical grammar forbids.
    let body = sse_stream_body(&[
        r#"{"type":"response.created","response":{"id":"response-p12-illegal"}}"#,
        r#"{"type":"response.output_text.delta","item_id":"msg-1","delta":"early"}"#,
    ]);
    assert_eq!(
        decode_sse_events(&body, body.len())
            .err()
            .map(|error| (error.code(), error.scope())),
        Some((GatewayErrorCode::UpstreamProtocolError, ErrorScope::Stream))
    );

    // Proving the guard is the state machine and not just the lifecycle check: queueing a
    // terminal ResponseEnd with no open response is refused by the same validator.
    let mut state = CanonicalEventState::default();
    let mut pending = VecDeque::new();
    assert!(
        queue_event(
            &mut state,
            &mut pending,
            CanonicalEvent::ResponseEnd(ResponseEnd {
                stop_reason: Some("end_turn".to_owned()),
                stop_sequence: None,
                extensions: RawExtensions::default(),
            }),
        )
        .is_err()
    );
    assert!(pending.is_empty());
}

#[test]
fn streamed_response_incomplete_terminates_with_the_reported_stop_reason()
-> Result<(), Box<dyn Error>> {
    // Every /v1/messages request carries an output limit, so a max_output_tokens cutoff is an
    // ordinary terminal frame rather than a protocol failure.
    let body = sse_stream_body(&[
        r#"{"type":"response.created","response":{"id":"response-p12-incomplete"}}"#,
        r#"{"type":"response.output_item.added","output_index":0,"item":{"id":"msg-1","type":"message","role":"assistant"}}"#,
        r#"{"type":"response.output_text.delta","item_id":"msg-1","delta":"partial"}"#,
        r#"{"type":"response.incomplete","response":{"id":"response-p12-incomplete","status":"incomplete","incomplete_details":{"reason":"max_output_tokens"},"usage":{"input_tokens":3,"output_tokens":5}}}"#,
    ]);
    let events = decode_sse_events(&body, 11)?;

    let labels = canonical_event_labels(&events);
    assert_eq!(labels.first(), Some(&"response_start"));
    assert_eq!(labels.get(1), Some(&"message_start"));
    assert!(labels.ends_with(&["text_delta", "message_end", "usage_delta", "response_end",]));
    assert!(events.iter().any(|event| matches!(
        event,
        CanonicalEvent::ResponseEnd(end) if end.stop_reason.as_deref() == Some("max_tokens")
    )));
    assert!(CanonicalResponse::try_new(events).is_ok());
    Ok(())
}

#[test]
fn streamed_informational_reasoning_frames_never_abort_a_healthy_stream()
-> Result<(), Box<dyn Error>> {
    let body = sse_stream_body(&[
        r#"{"type":"response.created","response":{"id":"response-p12-reasoning"}}"#,
        r#"{"type":"response.output_item.added","output_index":0,"item":{"id":"rs-1","type":"reasoning"}}"#,
        r#"{"type":"response.reasoning_summary_part.added","item_id":"rs-1","summary_index":0}"#,
        r#"{"type":"response.reasoning_summary_text.delta","item_id":"rs-1","delta":"thinking"}"#,
        r#"{"type":"response.reasoning_summary_text.done","item_id":"rs-1","text":"thinking"}"#,
        r#"{"type":"response.output_item.added","output_index":1,"item":{"id":"msg-1","type":"message","role":"assistant"}}"#,
        r#"{"type":"response.output_text.delta","item_id":"msg-1","delta":"visible"}"#,
        r#"{"type":"response.completed","response":{"id":"response-p12-reasoning","status":"completed","usage":{"input_tokens":3,"output_tokens":5}}}"#,
    ]);
    let events = decode_sse_events(&body, 13)?;

    assert_eq!(
        canonical_event_labels(&events),
        vec![
            "response_start",
            "message_start",
            "text_delta",
            "message_end",
            "usage_delta",
            "response_end",
        ]
    );
    assert!(CanonicalResponse::try_new(events).is_ok());
    Ok(())
}

#[test]
fn streamed_function_call_without_arguments_normalizes_the_empty_input()
-> Result<(), Box<dyn Error>> {
    let body = sse_stream_body(&[
        r#"{"type":"response.created","response":{"id":"response-p12-stream-empty"}}"#,
        r#"{"type":"response.output_item.added","output_index":0,"item":{"id":"fc-empty","type":"function_call","call_id":"call-empty","name":"enter_plan_mode","arguments":""}}"#,
        r#"{"type":"response.function_call_arguments.done","item_id":"fc-empty","arguments":""}"#,
        r#"{"type":"response.output_item.done","output_index":0,"item":{"id":"fc-empty","type":"function_call","call_id":"call-empty","name":"enter_plan_mode","arguments":"","status":"completed"}}"#,
        r#"{"type":"response.completed","response":{"id":"response-p12-stream-empty","status":"completed","usage":{"input_tokens":3,"output_tokens":5}}}"#,
    ]);
    let events = decode_sse_events(&body, 5)?;

    assert_eq!(
        canonical_event_labels(&events),
        vec![
            "response_start",
            "message_start",
            "tool_call_start",
            "tool_call_end",
            "message_end",
            "usage_delta",
            "response_end",
        ]
    );
    assert!(events.iter().any(|event| matches!(
        event,
        CanonicalEvent::ToolCallEnd(end)
            if end.call_id == "call-empty" && end.arguments.get() == "{}"
    )));
    assert!(CanonicalResponse::try_new(events).is_ok());
    Ok(())
}

#[test]
fn streamed_text_only_response_ignores_reasoning_items_and_reports_end_turn()
-> Result<(), Box<dyn Error>> {
    let body = sse_stream_body(&[
        r#"{"type":"response.created","response":{"id":"response-p12-stream-text"}}"#,
        r#"{"type":"response.output_item.added","output_index":0,"item":{"id":"rsn-p12","type":"reasoning","summary":[]}}"#,
        r#"{"type":"response.output_item.added","output_index":1,"item":{"id":"msg-p12","type":"message","role":"assistant","content":[]}}"#,
        r#"{"type":"response.output_text.delta","item_id":"msg-p12","output_index":1,"delta":"ok"}"#,
        r#"{"type":"response.completed","response":{"id":"response-p12-stream-text","status":"completed","usage":{"input_tokens":3,"output_tokens":5}}}"#,
    ]);
    let events = decode_sse_events(&body, 11)?;

    assert_eq!(
        canonical_event_labels(&events),
        vec![
            "response_start",
            "message_start",
            "text_delta",
            "message_end",
            "usage_delta",
            "response_end",
        ]
    );
    assert!(matches!(
        events.last(),
        Some(CanonicalEvent::ResponseEnd(end)) if end.stop_reason.as_deref() == Some("end_turn")
    ));
    assert!(CanonicalResponse::try_new(events).is_ok());
    Ok(())
}

#[test]
fn streamed_tool_frames_reject_unknown_items_duplicate_calls_and_open_completion() {
    let created = r#"{"type":"response.created","response":{"id":"response-p12-stream-guard"}}"#;
    let added = r#"{"type":"response.output_item.added","output_index":0,"item":{"id":"fc-guard","type":"function_call","call_id":"call-guard","name":"echo","arguments":""}}"#;
    let unknown_item = sse_stream_body(&[
        created,
        added,
        r#"{"type":"response.function_call_arguments.delta","item_id":"fc-missing","delta":"{}"}"#,
    ]);
    let duplicate_call = sse_stream_body(&[
        created,
        added,
        r#"{"type":"response.output_item.added","output_index":1,"item":{"id":"fc-other","type":"function_call","call_id":"call-guard","name":"echo","arguments":""}}"#,
    ]);
    let open_completion = sse_stream_body(&[
        created,
        added,
        r#"{"type":"response.completed","response":{"id":"response-p12-stream-guard","status":"completed"}}"#,
    ]);
    let mut overflow = vec![created.to_owned()];
    for index in 0..=MAX_SSE_TOOL_CALLS {
        overflow.push(format!(
                r#"{{"type":"response.output_item.added","item":{{"id":"fc-{index}","type":"function_call","call_id":"call-{index}","name":"echo","arguments":""}}}}"#
            ));
    }
    let overflow = sse_stream_body(&overflow);

    for body in [unknown_item, duplicate_call, open_completion, overflow] {
        assert_eq!(
            decode_sse_events(&body, body.len())
                .err()
                .map(|error| (error.code(), error.scope())),
            Some((GatewayErrorCode::UpstreamProtocolError, ErrorScope::Stream))
        );
    }
}

#[test]
fn streamed_tool_identifiers_at_the_bound_decode_and_longer_ones_fail_closed()
-> Result<(), Box<dyn Error>> {
    let bounded_item_id = "i".repeat(MAX_SSE_IDENTIFIER_BYTES);
    let bounded_call_id = "c".repeat(MAX_SSE_IDENTIFIER_BYTES);
    let accepted = sse_stream_body(&[
            r#"{"type":"response.created","response":{"id":"response-p12-id-bound"}}"#.to_owned(),
            format!(
                r#"{{"type":"response.output_item.added","output_index":0,"item":{{"id":"{bounded_item_id}","type":"function_call","call_id":"{bounded_call_id}","name":"echo","arguments":""}}}}"#
            ),
            format!(
                r#"{{"type":"response.function_call_arguments.done","item_id":"{bounded_item_id}","arguments":"{{}}"}}"#
            ),
            r#"{"type":"response.completed","response":{"id":"response-p12-id-bound","status":"completed","usage":{"input_tokens":3,"output_tokens":5}}}"#.to_owned(),
        ]);
    let events = decode_sse_events(&accepted, 17)?;
    assert!(events.iter().any(|event| matches!(
        event,
        CanonicalEvent::ToolCallEnd(end) if end.call_id == bounded_call_id
    )));

    let long_item_id = "i".repeat(MAX_SSE_IDENTIFIER_BYTES + 1);
    let long_call_id = "c".repeat(MAX_SSE_IDENTIFIER_BYTES + 1);
    let oversized_item = sse_stream_body(&[
        r#"{"type":"response.created","response":{"id":"response-p12-id-guard"}}"#.to_owned(),
        format!(
            r#"{{"type":"response.output_item.added","output_index":0,"item":{{"id":"{long_item_id}","type":"function_call","call_id":"call-short","name":"echo","arguments":""}}}}"#
        ),
    ]);
    let oversized_call = sse_stream_body(&[
        r#"{"type":"response.created","response":{"id":"response-p12-id-guard"}}"#.to_owned(),
        format!(
            r#"{{"type":"response.output_item.added","output_index":0,"item":{{"id":"fc-short","type":"function_call","call_id":"{long_call_id}","name":"echo","arguments":""}}}}"#
        ),
    ]);
    for body in [oversized_item, oversized_call] {
        assert_eq!(
            decode_sse_events(&body, body.len())
                .err()
                .map(|error| (error.code(), error.scope())),
            Some((GatewayErrorCode::UpstreamProtocolError, ErrorScope::Stream))
        );
    }
    Ok(())
}

#[actix_web::test]
async fn p12_streamed_tool_lifecycle_is_encodable_by_the_openai_responses_boundary()
-> Result<(), Box<dyn Error>> {
    let body = p12_streamed_tool_body();
    let events = decode_sse_events(&body, 9)?;
    let app = actix_test::init_service(
        App::new()
            .app_data(web::Data::new(p12_decoded_messages_http_state(events)?))
            .configure(configure),
    )
    .await;
    let request = actix_test::TestRequest::post()
        .uri("/v1/responses")
        .insert_header((header::AUTHORIZATION, "Bearer p12-decoder-http-test-key"))
        .set_payload(r#"{"model":"p12-decoder-http-model","input":"ok"}"#)
        .to_request();

    let response = actix_test::call_service(&app, request).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = serde_json::from_slice(&actix_test::read_body(response).await)?;
    assert_eq!(
        body.pointer("/status").and_then(Value::as_str),
        Some("completed")
    );
    assert_eq!(
        body.pointer("/output/0/type").and_then(Value::as_str),
        Some("function_call")
    );
    assert_eq!(
        body.pointer("/output/0/call_id").and_then(Value::as_str),
        Some("call-p12-stream")
    );
    assert_eq!(
        body.pointer("/output/0/arguments").and_then(Value::as_str),
        Some(r#"{"value":"ok"}"#)
    );
    assert_eq!(
        body.pointer("/usage/output_tokens_details/reasoning_tokens")
            .and_then(Value::as_u64),
        Some(2)
    );
    Ok(())
}

#[actix_web::test]
async fn p12_streamed_tool_lifecycle_is_encodable_by_the_anthropic_messages_boundary()
-> Result<(), Box<dyn Error>> {
    let body = p12_streamed_tool_body();
    let events = decode_sse_events(&body, 9)?;
    let app = actix_test::init_service(
        App::new()
            .app_data(web::Data::new(p12_decoded_messages_http_state(events)?))
            .configure(configure),
    )
    .await;
    let request = actix_test::TestRequest::post()
        .uri("/v1/messages")
        .insert_header((header::AUTHORIZATION, "Bearer p12-decoder-http-test-key"))
        .set_payload(
            r#"{
                  "model":"p12-decoder-http-model",
                  "max_tokens":1,
                  "messages":[{"role":"user","content":"ok"}],
                  "tools":[{"name":"echo","input_schema":{"type":"object"}}]
                }"#,
        )
        .to_request();

    let response = actix_test::call_service(&app, request).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = serde_json::from_slice(&actix_test::read_body(response).await)?;
    assert_eq!(
        body.pointer("/stop_reason").and_then(Value::as_str),
        Some("tool_use")
    );
    assert_eq!(
        body.pointer("/content/0/type").and_then(Value::as_str),
        Some("tool_use")
    );
    assert_eq!(
        body.pointer("/content/0/id").and_then(Value::as_str),
        Some("call-p12-stream")
    );
    assert_eq!(
        body.pointer("/content/0/input/value")
            .and_then(Value::as_str),
        Some("ok")
    );
    assert_eq!(
        body.pointer("/usage/input_tokens").and_then(Value::as_u64),
        Some(3)
    );
    assert_eq!(
        body.pointer("/usage/output_tokens").and_then(Value::as_u64),
        Some(5)
    );
    Ok(())
}

#[test]
fn completed_non_streaming_function_call_is_a_valid_canonical_tool_lifecycle()
-> Result<(), Box<dyn Error>> {
    let events = decode_json_events(
        br#"{
              "id":"response-p12-tool",
              "status":"completed",
              "output":[{
                "type":"function_call",
                "call_id":"call-p12-tool",
                "name":"echo",
                "arguments":"{\"value\":\"ok\"}"
              }]
            }"#,
    )?;
    assert!(events.iter().any(|event| matches!(
        event,
        CanonicalEvent::ToolCallEnd(end)
            if end.call_id == "call-p12-tool" && end.arguments.get() == r#"{"value":"ok"}"#
    )));
    assert!(matches!(
        events.last(),
        Some(CanonicalEvent::ResponseEnd(end)) if end.stop_reason.as_deref() == Some("tool_use")
    ));
    Ok(())
}

#[test]
fn completed_non_streaming_response_seeds_anthropic_initial_usage_and_end_turn()
-> Result<(), Box<dyn Error>> {
    let events = decode_json_events(
        br#"{
              "id":"response-p12-anthropic-lifecycle",
              "status":"completed",
              "output":[{
                "id":"message-p12-anthropic-http",
                "type":"message",
                "role":"assistant",
                "status":"completed",
                "content":[{"type":"output_text","text":"ok"}]
              }],
              "usage":{
                "input_tokens":3,
                "output_tokens":5,
                "output_tokens_details":{"reasoning_tokens":2}
              }
            }"#,
    )?;
    let initial_usage_index = events
        .iter()
        .position(|event| {
            matches!(
                event,
                CanonicalEvent::UsageDelta(delta)
                    if !delta.is_final
                        && delta.usage.input_tokens == Some(3)
                        && delta.usage.output_tokens.is_none()
                        && delta.usage.reasoning_tokens.is_none()
            )
        })
        .ok_or("missing input-only initial usage")?;
    let message_start_index = events
        .iter()
        .position(|event| matches!(event, CanonicalEvent::MessageStart(_)))
        .ok_or("missing message start")?;
    let message_end_index = events
        .iter()
        .position(|event| matches!(event, CanonicalEvent::MessageEnd(_)))
        .ok_or("missing message end")?;
    let final_usage_index = events
        .iter()
        .position(|event| {
            matches!(
                event,
                CanonicalEvent::UsageDelta(delta)
                    if delta.is_final
                        && delta.usage.input_tokens == Some(3)
                        && delta.usage.output_tokens == Some(5)
                        && delta.usage.reasoning_tokens == Some(2)
            )
        })
        .ok_or("missing final usage")?;
    assert!(initial_usage_index < message_start_index);
    assert!(message_end_index < final_usage_index);
    assert!(matches!(
        events.last(),
        Some(CanonicalEvent::ResponseEnd(end)) if end.stop_reason.as_deref() == Some("end_turn")
    ));
    Ok(())
}

#[actix_web::test]
async fn p12_decoded_completed_response_is_encodable_by_the_anthropic_messages_boundary()
-> Result<(), Box<dyn Error>> {
    let events = decode_json_events(
        br#"{
              "id":"response-p12-anthropic-http",
              "status":"completed",
              "output":[{
                "type":"message",
                "role":"assistant",
                "content":[{"type":"output_text","text":"ok"}]
              }],
              "usage":{
                "input_tokens":3,
                "output_tokens":5,
                "output_tokens_details":{"reasoning_tokens":2}
              }
            }"#,
    )?;
    let app = actix_test::init_service(
        App::new()
            .app_data(web::Data::new(p12_decoded_messages_http_state(events)?))
            .configure(configure),
    )
    .await;
    let request = actix_test::TestRequest::post()
            .uri("/v1/messages")
            .insert_header((header::AUTHORIZATION, "Bearer p12-decoder-http-test-key"))
            .set_payload(
                r#"{"model":"p12-decoder-http-model","max_tokens":1,"messages":[{"role":"user","content":"ok"}]}"#,
            )
            .to_request();

    let response = actix_test::call_service(&app, request).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = serde_json::from_slice(&actix_test::read_body(response).await)?;
    assert_eq!(
        body.pointer("/stop_reason").and_then(Value::as_str),
        Some("end_turn")
    );
    assert_eq!(
        body.pointer("/usage/input_tokens").and_then(Value::as_u64),
        Some(3)
    );
    assert_eq!(
        body.pointer("/usage/output_tokens").and_then(Value::as_u64),
        Some(5)
    );
    Ok(())
}

#[actix_web::test]
async fn p12_decoded_completed_response_remains_encodable_by_the_openai_responses_boundary()
-> Result<(), Box<dyn Error>> {
    let events = decode_json_events(
        br#"{
              "id":"response-p12-openai-http",
              "status":"completed",
              "output":[{
                "type":"message",
                "role":"assistant",
                "content":[{"type":"output_text","text":"ok"}]
              }],
              "usage":{
                "input_tokens":3,
                "output_tokens":5,
                "output_tokens_details":{"reasoning_tokens":2}
              }
            }"#,
    )?;
    let app = actix_test::init_service(
        App::new()
            .app_data(web::Data::new(p12_decoded_messages_http_state(events)?))
            .configure(configure),
    )
    .await;
    let request = actix_test::TestRequest::post()
        .uri("/v1/responses")
        .insert_header((header::AUTHORIZATION, "Bearer p12-decoder-http-test-key"))
        .set_payload(r#"{"model":"p12-decoder-http-model","input":"ok"}"#)
        .to_request();

    let response = actix_test::call_service(&app, request).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = serde_json::from_slice(&actix_test::read_body(response).await)?;
    assert_eq!(
        body.pointer("/status").and_then(Value::as_str),
        Some("completed")
    );
    assert_eq!(
        body.pointer("/usage/input_tokens").and_then(Value::as_u64),
        Some(3)
    );
    assert_eq!(
        body.pointer("/usage/output_tokens").and_then(Value::as_u64),
        Some(5)
    );
    assert_eq!(
        body.pointer("/usage/output_tokens_details/reasoning_tokens")
            .and_then(Value::as_u64),
        Some(2)
    );
    Ok(())
}

#[actix_web::test]
async fn p12_decoded_tool_completion_is_encodable_by_the_anthropic_messages_boundary()
-> Result<(), Box<dyn Error>> {
    let events = decode_responses_production(
        r#"{
              "id":"response-p12-tool-http",
              "object":"response",
              "status":"completed",
              "created_at":10,
              "completed_at":11,
              "error":null,
              "frequency_penalty":0.0,
              "presence_penalty":0.0,
              "moderation":null,
              "prompt_cache_retention":"in-memory",
              "tool_usage":{
                "image_gen":{
                  "input_tokens":0,
                  "input_tokens_details":{"image_tokens":0,"text_tokens":0},
                  "output_tokens":0,
                  "output_tokens_details":{"image_tokens":0,"text_tokens":0},
                  "total_tokens":0
                },
                "web_search":{"num_requests":0}
              },
              "output":[{
                "id":"item-p12-tool-http",
                "type":"function_call",
                "call_id":"call-p12-tool-http",
                "name":"echo",
                "status":"completed",
                "arguments":"{\"value\":\"ok\"}",
                "metadata":{"turn_id":"turn-p12-tool-http"},
                "internal_chat_message_metadata_passthrough":{"turn_id":"turn-p12-tool-http"}
              }],
              "usage":{
                "input_tokens":3,
                "input_tokens_details":{"cached_tokens":0,"cache_write_tokens":0},
                "output_tokens":5,
                "output_tokens_details":{"reasoning_tokens":0},
                "total_tokens":8
              }
            }"#,
    )
    .map_err(|_| std::io::Error::other("production Responses Tool decode failed"))?;
    let events = gateway_router::project_protocol_response(
        &CanonicalResponse::try_new(events)?,
        ProtocolFormat::AnthropicMessages,
    )?
    .into_events();
    let app = actix_test::init_service(
        App::new()
            .app_data(web::Data::new(p12_decoded_messages_http_state(events)?))
            .configure(configure),
    )
    .await;
    let request = actix_test::TestRequest::post()
        .uri("/v1/messages")
        .insert_header((header::AUTHORIZATION, "Bearer p12-decoder-http-test-key"))
        .set_payload(
            r#"{
                  "model":"p12-decoder-http-model",
                  "max_tokens":1,
                  "messages":[{"role":"user","content":"ok"}],
                  "tools":[{"name":"echo","input_schema":{"type":"object"}}]
                }"#,
        )
        .to_request();

    let response = actix_test::call_service(&app, request).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = serde_json::from_slice(&actix_test::read_body(response).await)?;
    assert_eq!(
        body.pointer("/stop_reason").and_then(Value::as_str),
        Some("tool_use")
    );
    assert_eq!(
        body.pointer("/content/0/type").and_then(Value::as_str),
        Some("tool_use")
    );
    Ok(())
}

#[test]
fn completed_non_streaming_response_ignores_internal_reasoning() -> Result<(), Box<dyn Error>> {
    let events = decode_json_events(
        br#"{
              "id":"response-p12-reasoning",
              "status":"completed",
              "output":[
                {"type":"reasoning","summary":[]},
                {"type":"message","role":"assistant","content":[{"type":"output_text","text":"ok"}]}
              ]
            }"#,
    )?;
    assert!(events.iter().any(|event| matches!(
        event,
        CanonicalEvent::TextDelta(delta) if delta.text == "ok"
    )));
    Ok(())
}
