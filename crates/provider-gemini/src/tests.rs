use super::*;
use gateway_core::{CanonicalEvent, CanonicalRequest, ResponseId};
use serde_json::{Value, json};
use std::collections::BTreeMap;
type TestResult = Result<(), Box<dyn std::error::Error>>;

fn input() -> Result<CanonicalRequest, serde_json::Error> {
    serde_json::from_value(json!({"requested_model":"alias","messages":[
        {"role":"system","content":[{"text":{"text":"Be precise."}}]},
        {"role":"user","content":[{"text":{"text":"hello"}}]}
    ],"tools":[{"name":"lookup","input_schema":{"type":"object","properties":{}}}]}))
}
fn frame(parts: &Value, stop: Option<&str>) -> Value {
    let mut body = json!({"responseId":"google-response","candidates":[{"index":0,"content":{"role":"model","parts":parts}}]});
    if let Some(stop) = stop {
        body["candidates"][0]["finishReason"] = json!(stop);
    }
    body
}
#[test]
fn gemini_targets_preserve_base_paths_and_never_accept_model_url_injection() -> TestResult {
    let endpoint = GeminiEndpoint::try_new("https://relay.test/prefix", "/v1beta/models")?;
    assert_eq!(
        endpoint
            .target("models/gemini-test", "streamGenerateContent")?
            .as_str(),
        "https://relay.test/prefix/v1beta/models/gemini-test:streamGenerateContent?alt=sse"
    );
    for bad in ["../other", "model?key=x", "%2f", "a/b", "", ":countTokens"] {
        assert!(endpoint.target(bad, "generateContent").is_err());
    }
    assert!(GeminiEndpoint::try_new("https://user:secret@relay.test", "/v1beta/models").is_err());
    Ok(())
}
#[test]
fn gemini_signed_tool_roundtrip_preserves_original_part_and_result_identity() -> TestResult {
    let mut decoder = GeminiDecoder::new(ResponseId::try_new("gateway-request")?);
    let part = json!({"functionCall":{"id":"native-call","name":"lookup","args":{"q":"x"}},"thoughtSignature":"provider-opaque-signature"});
    let events = decoder.decode(&serde_json::to_vec(&frame(&json!([part]), Some("STOP")))?)?;
    let id = events
        .iter()
        .find_map(|event| match event {
            CanonicalEvent::ToolCallStart(c) => Some(c.call_id.clone()),
            _ => None,
        })
        .ok_or("call")?;
    let signed = decoder.take_signed_calls().into_iter().collect();
    let request: CanonicalRequest = serde_json::from_value(
        json!({"requested_model":"alias","messages":[
            {"role":"user","content":[{"text":{"text":"lookup"}}]},
            {"role":"assistant","content":[{"tool_call":{"id":id,"name":"lookup","arguments":{"q":"x"}}}]},
            {"role":"tool","content":[{"tool_result":{"call_id":id,"output":"found","is_error":false}}]}
        ]}),
    )?;
    let encoded = build_request(&request, &signed, "gemini-test")?;
    assert_eq!(encoded["contents"][1]["parts"][0], part);
    assert_eq!(
        encoded["contents"][2]["parts"][0]["functionResponse"],
        json!({"id":"native-call","name":"lookup","response":{"result":"found"}})
    );
    let without_cache = build_request(&request, &BTreeMap::new(), "gemini-test")?;
    assert_eq!(
        without_cache["contents"][1]["parts"][0]["thoughtSignature"],
        "skip_thought_signature_validator"
    );
    assert_eq!(
        decoder.finish()?.last().ok_or("terminal")?,
        &CanonicalEvent::ResponseEnd(gateway_core::ResponseEnd {
            stop_reason: Some("tool_calls".into()),
            stop_sequence: None,
            extensions: gateway_core::RawExtensions::default()
        })
    );
    Ok(())
}
#[test]
fn gemini_sse_handles_every_byte_boundary_and_late_cumulative_usage() -> TestResult {
    let a = frame(
        &json!([{"text":"你好"},{"text":"think","thought":true}]),
        Some("STOP"),
    );
    let b = json!({"usageMetadata":{"promptTokenCount":10,"toolUsePromptTokenCount":2,"candidatesTokenCount":4,"thoughtsTokenCount":3,"cachedContentTokenCount":6,"totalTokenCount":19}});
    let bytes = format!(": comment\r\ndata: {a}\r\n\r\ndata: {b}\n\n").into_bytes();
    for split in 0..=bytes.len() {
        let mut decoder = GeminiDecoder::new(ResponseId::try_new("fallback")?);
        let mut events = decoder.push(&bytes[..split])?;
        events.extend(decoder.push(&bytes[split..])?);
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, CanonicalEvent::ResponseEnd(_)))
        );
        events.extend(decoder.finish()?);
        assert!(matches!(
            events.last(),
            Some(CanonicalEvent::ResponseEnd(_))
        ));
        let usage = decoder.decoded_usage().ok_or("usage")?;
        assert_eq!(usage.input_tokens, Some(12));
        assert_eq!(usage.output_tokens, Some(7));
        assert_eq!(usage.reasoning_tokens, Some(3));
        assert_eq!(usage.cached_tokens, Some(6));
    }
    Ok(())
}
#[test]
fn gemini_truncation_invalid_usage_and_blocked_prompts_do_not_finish_successfully() -> TestResult {
    let mut decoder = GeminiDecoder::new(ResponseId::try_new("fallback")?);
    decoder.decode(&serde_json::to_vec(&frame(
        &json!([{"text":"partial"}]),
        None,
    ))?)?;
    assert!(decoder.finish().is_err());
    for body in [
        json!({"promptFeedback":{"blockReason":"SAFETY"}}),
        json!({"usageMetadata":{"promptTokenCount":1,"candidatesTokenCount":2,"totalTokenCount":99}}),
        json!({"usageMetadata":{"promptTokenCount":-1}}),
        frame(
            &json!([{"inlineData":{"data":"not-supported"}}]),
            Some("STOP"),
        ),
    ] {
        assert!(
            GeminiDecoder::new(ResponseId::try_new("fallback")?)
                .decode(&serde_json::to_vec(&body)?)
                .is_err()
        );
    }
    Ok(())
}
#[test]
fn gemini_count_uses_native_content_and_provider_provenance_without_generation_fields() -> TestResult
{
    let envelope = build_count_request(&input()?, "gemini-test")?;
    let body = &envelope["generateContentRequest"];
    assert_eq!(body["model"], "models/gemini-test");
    assert_eq!(
        body["tools"][0]["functionDeclarations"][0]["name"],
        "lookup"
    );
    assert!(body.get("generationConfig").is_none());
    assert_eq!(body["systemInstruction"]["parts"][0]["text"], "Be precise.");
    assert_eq!(decode_count(br#"{"totalTokens":0}"#)?.input_tokens(), 0);
    assert_eq!(
        decode_count(br#"{"totalTokens":15}"#)?.method(),
        "provider-reported"
    );
    for bytes in [
        b"{}".as_slice(),
        br#"{"totalTokens":-1}"#,
        br#"{"totalTokens":null}"#,
        br#"{"totalTokens":1,"totalTokens":2}"#,
    ] {
        assert!(decode_count(bytes).is_err());
    }
    let (models,next)=parse_catalog(br#"{"models":[{"name":"models/gemini-test","supportedGenerationMethods":["generateContent","countTokens"]},{"name":"models/embed","supportedGenerationMethods":["embedContent"]}],"nextPageToken":"next"}"#)?;
    assert_eq!(models, vec!["gemini-test"]);
    assert_eq!(next.as_deref(), Some("next"));
    Ok(())
}

#[test]
fn gemini_partial_usage_frames_merge_native_counters_before_totals() -> TestResult {
    let mut decoder = GeminiDecoder::new(ResponseId::try_new("split-usage")?);
    for value in [
        json!({"promptTokenCount":10,"candidatesTokenCount":4}),
        json!({"thoughtsTokenCount":3,"totalTokenCount":17}),
        json!({"toolUsePromptTokenCount":2,"totalTokenCount":19}),
    ] {
        decoder.decode(&serde_json::to_vec(&json!({"usageMetadata":value}))?)?;
    }
    let usage = decoder.decoded_usage().ok_or("usage")?;
    assert_eq!(usage.input_tokens, Some(12));
    assert_eq!(usage.output_tokens, Some(7));
    assert_eq!(usage.reasoning_tokens, Some(3));
    assert!(
        decoder
            .decode(br#"{"usageMetadata":{"totalTokenCount":999}}"#)
            .is_err()
    );
    assert_eq!(decoder.decoded_usage(), Some(usage));
    Ok(())
}
#[test]
fn gemini_no_argument_signed_call_replays_without_mutating_the_native_part() -> TestResult {
    let part = json!({"functionCall":{"name":"ping"},"thoughtSignature":"opaque-signature"});
    let mut decoder = GeminiDecoder::new(ResponseId::try_new("no-args")?);
    decoder.decode(&serde_json::to_vec(&frame(&json!([part]), Some("STOP")))?)?;
    let (id, saved) = decoder.take_signed_calls().pop().ok_or("call")?;
    let request: CanonicalRequest = serde_json::from_value(
        json!({"requested_model":"alias","messages":[
            {"role":"user","content":[{"text":{"text":"ping"}}]},
            {"role":"assistant","content":[{"tool_call":{"id":id,"name":"ping","arguments":{}}}]},
            {"role":"tool","content":[{"tool_result":{"call_id":id,"output":"pong","is_error":false}}]}
        ]}),
    )?;
    let body = build_request(&request, &BTreeMap::from([(id, saved)]), "gemini-test")?;
    assert_eq!(body["contents"][1]["parts"][0], part);
    Ok(())
}
#[test]
fn gemini_preserves_mid_conversation_instructions_and_parallel_result_order() -> TestResult {
    let request: CanonicalRequest = serde_json::from_value(
        json!({"requested_model":"alias","messages":[
            {"role":"user","content":[{"text":{"text":"start"}}]},
            {"role":"assistant","content":[{"tool_call":{"id":"a","name":"lookup","arguments":{"q":"a"}}},{"tool_call":{"id":"b","name":"lookup","arguments":{"q":"b"}}}]},
            {"role":"tool","content":[{"tool_result":{"call_id":"b","output":"result-b","is_error":false}}]},
            {"role":"tool","content":[{"tool_result":{"call_id":"a","output":"result-a","is_error":false}}]},
            {"role":"system","content":[{"text":{"text":"new directive"}}]},
            {"role":"user","content":[{"text":{"text":"next"}}]}
        ]}),
    )?;
    let body = build_request(&request, &BTreeMap::new(), "gemini-test")?;
    assert!(body.get("systemInstruction").is_none());
    let parts = &body["contents"][2]["parts"];
    assert_eq!(
        parts[0]["functionResponse"]["response"]["result"],
        "result-a"
    );
    assert_eq!(
        parts[1]["functionResponse"]["response"]["result"],
        "result-b"
    );
    assert_eq!(
        parts[2]["text"],
        "<system-reminder>\nnew directive\n</system-reminder>"
    );
    assert_eq!(parts[3]["text"], "next");
    assert!(parse_catalog(br#"{"models":[{"name":"models/../other","supportedGenerationMethods":["generateContent"]}]}"#).is_err());
    Ok(())
}

#[test]
fn antigravity_google_rotation_preserves_identity_project_and_optional_refresh() -> TestResult {
    use antigravity::{AntigravityCredential, OAuthTokenResponse};
    let initial = OAuthTokenResponse::parse(br#"{"access_token":"first","refresh_token":"retained","expires_in":3600,"token_type":"Bearer","scope":"google"}"#)?;
    let mut credential = initial.credential(
        br#"{"id":"google-account","email":"google@example.test"}"#,
        "observed-project",
        1000,
    )?;
    credential.apply_refresh(br#"{"access_token":"rotated","expires_in":7200}"#, 2000)?;
    assert_eq!(credential.access_token_at(3000)?, "rotated");
    assert!(credential.access_token_at(7_202_000).is_err());
    let value: Value = serde_json::from_slice(&credential.export()?)?;
    assert_eq!(value["refresh_token"], "retained");
    assert_eq!(value["account_id"], "google-account");
    assert_eq!(value["project_id"], "observed-project");
    for bad in [
        br#"{"access_token":"bad\nheader","expires_in":3600}"#.as_slice(),
        br#"{"access_token":"new","expires_in":-1}"#,
        br#"{"access_token":"new","expires_in":3600,"token_type":"Basic"}"#,
    ] {
        assert!(credential.apply_refresh(bad, 3000).is_err());
        assert_eq!(credential.access_token_at(3000)?, "rotated");
    }
    let mut malformed = value;
    malformed["project_id"] = json!("https://untrusted");
    assert!(AntigravityCredential::import(&serde_json::to_vec(&malformed)?).is_err());
    assert!(initial.credential(b"{}", "observed-project", 1000).is_err());
    assert!(
        initial
            .credential(br#"{"id":"account","email":"a@b.test"}"#, "", 1000)
            .is_err()
    );
    Ok(())
}

#[test]
fn antigravity_envelope_count_and_catalog_do_not_invent_account_availability() -> TestResult {
    let request = input()?;
    let a = antigravity::build_request(
        &request,
        &BTreeMap::new(),
        "gemini-test",
        "project",
        "tenant:account",
        "request1",
    )?;
    let b = antigravity::build_request(
        &request,
        &BTreeMap::new(),
        "gemini-test",
        "project",
        "tenant:account",
        "request2",
    )?;
    let c = antigravity::build_request(
        &request,
        &BTreeMap::new(),
        "gemini-test",
        "project",
        "foreign:account",
        "request1",
    )?;
    assert_eq!(a["project"], "project");
    assert_eq!(a["model"], "gemini-test");
    assert_eq!(a["request"]["sessionId"], b["request"]["sessionId"]);
    assert_ne!(a["request"]["sessionId"], c["request"]["sessionId"]);
    assert_ne!(a["requestId"], b["requestId"]);
    assert_eq!(
        a["request"]["tools"][0]["functionDeclarations"][0]["parameters"]["type"],
        "OBJECT"
    );
    let count = antigravity::build_count_request(&request, "gemini-test")?;
    assert!(count["request"]["tools"].is_array());
    assert!(count.get("model").is_none() && count["request"].get("model").is_none());
    assert!(count["request"].get("sessionId").is_none());
    assert_eq!(
        antigravity::parse_catalog(br#"{"models":{"gemini-test":{},"claude-test":{}}}"#)?.len(),
        2
    );
    assert!(antigravity::parse_catalog(br#"{"models":{}}"#)?.is_empty());
    assert!(antigravity::parse_catalog(br#"{"models":null}"#).is_err());
    assert!(antigravity::parse_catalog(b"{}").is_err());
    let url = antigravity::AntigravityEndpoint::try_new(antigravity::BASE_URL, "/v1internal")?;
    assert_eq!(
        url.target("gemini-test", "streamGenerateContent")?.as_str(),
        "https://daily-cloudcode-pa.googleapis.com/v1internal:streamGenerateContent?alt=sse"
    );
    assert!(url.target("../injection", "countTokens").is_err());
    Ok(())
}

#[test]
fn antigravity_wrapped_tool_eof_reads_usage_but_errors_and_empty_streams_never_succeed()
-> TestResult {
    let answer = json!({"response":{"candidates":[{"content":{"parts":[{"functionCall":{"name":"lookup","args":{"q":"x"}},"thoughtSignature":"native-signature"}]}}]},"traceId":"trace"});
    let usage = json!({"response":{"usageMetadata":{"promptTokenCount":5,"candidatesTokenCount":2,"thoughtsTokenCount":1,"totalTokenCount":8}}});
    let wire = format!("data: {answer}\n\ndata: {usage}\n\n");
    for split in 0..=wire.len() {
        let mut decoder = GeminiDecoder::antigravity(ResponseId::try_new("antigravity")?);
        decoder.push(&wire.as_bytes()[..split])?;
        decoder.push(&wire.as_bytes()[split..])?;
        assert_eq!(
            decoder.decoded_usage().ok_or("usage")?.output_tokens,
            Some(3)
        );
        assert!(
            matches!(decoder.finish()?.last(), Some(CanonicalEvent::ResponseEnd(end)) if end.stop_reason.as_deref()==Some("tool_calls"))
        );
    }
    for wire in [
        ": keepalive\n\n".to_owned(),
        format!("data: {answer}\n\n"),
        format!("data: {answer}\n\ndata: {usage}\n\n{{\"error\":{{\"code\":503}}}}\n"),
    ] {
        let mut decoder = GeminiDecoder::antigravity(ResponseId::try_new("antigravity")?);
        assert!(
            decoder
                .push(wire.as_bytes())
                .and_then(|_| decoder.finish())
                .is_err()
        );
    }
    for body in [
        br#"{"response":{"error":{"code":403}}}"#.as_slice(),
        br#"{"error":{"code":429}}"#,
    ] {
        assert!(
            GeminiDecoder::antigravity(ResponseId::try_new("antigravity")?)
                .decode(body)
                .is_err()
        );
    }
    Ok(())
}

#[test]
fn antigravity_split_terminal_usage_accepts_empty_tails_but_rejects_fabricated_eof() -> TestResult {
    let terminal = json!({"response":{"candidates":[{"content":{"role":"model","parts":[{"text":"first"}]},"finishReason":"STOP"}]}});
    let tail = json!({"response":{"candidates":[{"content":{"role":"model","parts":[{"text":""}]}}],"usageMetadata":{"promptTokenCount":11,"candidatesTokenCount":22,"totalTokenCount":33}}});
    let mut decoder = GeminiDecoder::antigravity(ResponseId::try_new("split")?);
    decoder.decode(terminal.to_string().as_bytes())?;
    assert!(decoder.decode(tail.to_string().as_bytes())?.is_empty());
    assert_eq!(
        decoder.decoded_usage().ok_or("usage")?.output_tokens,
        Some(22)
    );
    assert!(matches!(
        decoder.finish()?.last(),
        Some(CanonicalEvent::ResponseEnd(_))
    ));
    for part in [
        json!({"text":"unexpected"}),
        json!({"functionCall":{"name":"lookup","args":{}}}),
        json!({"text":"","thoughtSignature":7}),
    ] {
        let mut decoder = GeminiDecoder::antigravity(ResponseId::try_new("split")?);
        decoder.decode(terminal.to_string().as_bytes())?;
        assert!(
            decoder
                .decode(
                    json!({"response":{"candidates":[{"content":{"parts":[part]}}]}})
                        .to_string()
                        .as_bytes()
                )
                .is_err()
        );
    }
    for part in [
        json!({"thoughtSignature":"signature"}),
        json!({"text":""}),
        json!({"text":"valid"}),
    ] {
        for usage in [json!({}), json!({"promptTokenCount":1})] {
            let mut decoder = GeminiDecoder::antigravity(ResponseId::try_new("empty")?);
            decoder.decode(json!({"response":{"candidates":[{"content":{"parts":[part]}}],"usageMetadata":usage}}).to_string().as_bytes())?;
            assert!(decoder.finish().is_err());
        }
    }
    for part in [json!({"thoughtSignature":"signature"}), json!({"text":""})] {
        let mut decoder = GeminiDecoder::antigravity(ResponseId::try_new("empty")?);
        decoder.decode(json!({"response":{"candidates":[{"content":{"parts":[part]}}],"usageMetadata":{"promptTokenCount":1,"candidatesTokenCount":0}}}).to_string().as_bytes())?;
        assert!(decoder.finish().is_err());
    }
    Ok(())
}
