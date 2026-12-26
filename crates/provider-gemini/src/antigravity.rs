//! Antigravity native Cloud Code envelope over the shared Gemini text/tool codec.
//! Wire reference: CLIProxyAPI 585f97deac9aa57c700301221fb1a7085e1827cc (MIT).
mod credential;
use crate::{invalid, protocol_error};
pub use credential::{
    AntigravityCredential, CLIENT_ID_ENV, CLIENT_SECRET_ENV, OAuthTokenResponse, REDIRECT,
    TOKEN_URL, exchange_form, exchange_form_with_client, oauth_client_id,
};
use gateway_core::{CanonicalRequest, GatewayError, MessageContent};
use gateway_upstream::EndpointUrl;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use url::Url;

/// Fixed consumer Cloud Code origin. No cross-tier fallback is attempted.
pub const BASE_URL: &str = "https://daily-cloudcode-pa.googleapis.com";
/// Pinned upstream Hub version; updates require compatibility evidence.
pub const USER_AGENT: &str =
    "antigravity/hub/2.29.0 (aidev_client; os_type=darwin; arch=arm64; cl=1013060670)";

/// Validated action prefix, separate from Gemini API's model-qualified URL.
#[derive(Clone, Debug)]
pub struct AntigravityEndpoint(EndpointUrl);
impl AntigravityEndpoint {
    /// Composes the explicitly configured Cloud Code prefix.
    /// # Errors
    /// Rejects invalid HTTP(S) origins/paths, including credentials and query strings.
    pub fn try_new(base: &str, path: &str) -> Result<Self, GatewayError> {
        if !path.ends_with("/v1internal") {
            return Err(invalid());
        }
        EndpointUrl::compose(base, path)
            .map(Self)
            .map_err(|_| invalid())
    }
    /// Resolves a native operation; model names never affect the authority/path.
    /// # Errors
    /// Rejects unsupported operations and malformed model identifiers.
    pub fn target(&self, model: &str, action: &str) -> Result<Url, GatewayError> {
        if !super::request::valid_model(model)
            || !matches!(
                action,
                "generateContent" | "streamGenerateContent" | "countTokens"
            )
        {
            return Err(invalid());
        }
        let mut url = self.0.as_url().clone();
        url.set_path(&format!("{}:{action}", url.path()));
        if action == "streamGenerateContent" {
            url.set_query(Some("alt=sse"));
        }
        Ok(url)
    }

    /// Resolves the fixed catalog action without relaxing generic endpoint path validation.
    #[must_use]
    pub fn catalog_target(&self) -> Url {
        let mut url = self.0.as_url().clone();
        url.set_path(&format!("{}:fetchAvailableModels", url.path()));
        url
    }
}

/// Wraps canonical input in Google's project/model/session envelope.
/// # Errors
/// Rejects unsupported input instead of silently dropping user controls.
pub fn build_request(
    request: &CanonicalRequest,
    signed: &BTreeMap<String, Value>,
    model: &str,
    project: &str,
    session_scope: &str,
    request_id: &str,
) -> Result<Value, GatewayError> {
    let mut body = crate::build_request(request, signed, model)?;
    adapt_contents(&mut body, model)?;
    let first = request
        .messages
        .iter()
        .find(|m| m.role.0 == "user")
        .map(|m| {
            m.content
                .iter()
                .filter_map(|c| match c {
                    MessageContent::Text(t) => Some(t.text.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    let mut hash = Sha256::new();
    hash.update(session_scope.as_bytes());
    hash.update([0]);
    hash.update(first.as_bytes());
    let digest = hash.finalize();
    let mut prefix = [0; 8];
    prefix.copy_from_slice(&digest[..8]);
    body["sessionId"] = json!(format!(
        "-{}",
        u64::from_be_bytes(prefix) & i64::MAX.cast_unsigned()
    ));
    Ok(
        json!({"project":project,"model":model,"userAgent":"antigravity","requestType":"agent",
        "requestId":format!("agent-{request_id}"),"request":body}),
    )
}

/// Native count has no routing/session envelope fields and no generation controls.
/// # Errors
/// Rejects unsupported or malformed history.
pub fn build_count_request(request: &CanonicalRequest, model: &str) -> Result<Value, GatewayError> {
    let mut body = crate::build_count_request(request, model)?["generateContentRequest"].take();
    adapt_contents(&mut body, model)?;
    let object = body.as_object_mut().ok_or_else(invalid)?;
    for name in [
        "model",
        "toolConfig",
        "sessionId",
        "labels",
        "safetySettings",
    ] {
        object.remove(name);
    }
    Ok(json!({"request":body}))
}

fn adapt_contents(body: &mut Value, model: &str) -> Result<(), GatewayError> {
    let claude = model.to_ascii_lowercase().contains("claude");
    let contents = body["contents"].as_array_mut().ok_or_else(invalid)?;
    for content in contents.iter_mut() {
        let parts = content["parts"].as_array_mut().ok_or_else(invalid)?;
        if claude {
            // Claude's Cloud Code adapter rejects Gemini's bypass marker and synthetic empty text.
            parts.retain(|p| p.get("text").and_then(Value::as_str) != Some(""));
            for part in parts.iter_mut() {
                if part["thoughtSignature"] == "skip_thought_signature_validator" {
                    part.as_object_mut()
                        .ok_or_else(invalid)?
                        .remove("thoughtSignature");
                }
            }
        } else if !parts.is_empty() && parts.iter().all(|p| p.get("functionResponse").is_some()) {
            content["role"] = json!("model");
        }
    }
    contents.retain(|c| c["parts"].as_array().is_some_and(|p| !p.is_empty()));
    if !claude && contents.last().is_some_and(|c| c["role"] == "model") {
        contents.push(json!({"role":"user","parts":[{"text":""}]}));
    }
    if let Some(tools) = body.get_mut("tools").and_then(Value::as_array_mut) {
        for tool in tools {
            if let Some(declarations) = tool["functionDeclarations"].as_array_mut() {
                for declaration in declarations {
                    let fields = declaration.as_object_mut().ok_or_else(invalid)?;
                    if let Some(mut schema) = fields.remove("parametersJsonSchema") {
                        schema_to_native(&mut schema);
                        fields.insert("parameters".into(), schema);
                    }
                }
            }
        }
    }
    if claude && body.get("tools").is_some() && body.get("toolConfig").is_none() {
        body["toolConfig"] = json!({"functionCallingConfig":{"mode":"VALIDATED"}});
    }
    Ok(())
}
fn schema_to_native(value: &mut Value) {
    if let Some(fields) = value.as_object_mut() {
        for field in ["$schema", "title", "default", "examples"] {
            fields.remove(field);
        }
        if let Some(constant) = fields.remove("const") {
            fields.insert("enum".into(), json!([constant]));
        }
        if let Some(kind) = fields.get_mut("type")
            && let Some(name) = kind.as_str()
        {
            *kind = json!(name.to_ascii_uppercase());
        }
        if let Some(properties) = fields.get_mut("properties").and_then(Value::as_object_mut) {
            for property in properties.values_mut() {
                schema_to_native(property);
            }
        }
        if let Some(items) = fields.get_mut("items") {
            schema_to_native(items);
        }
        for key in ["anyOf", "oneOf", "allOf"] {
            if let Some(variants) = fields.get_mut(key).and_then(Value::as_array_mut) {
                for variant in variants {
                    schema_to_native(variant);
                }
            }
        }
    }
}

/// Reads the provider's model map. Missing/null is unknown, an empty map is authoritative.
/// # Errors
/// Rejects oversized/malformed catalogs; no static fallback claims account availability.
pub fn parse_catalog(bytes: &[u8]) -> Result<Vec<String>, GatewayError> {
    let body: Value = serde_json::from_slice(bytes).map_err(|_| protocol_error())?;
    let models = body["models"].as_object().ok_or_else(protocol_error)?;
    if models.len() > 10_000 {
        return Err(protocol_error());
    }
    models
        .iter()
        .map(|(id, metadata)| {
            if !super::request::valid_model(id) || !metadata.is_object() {
                return Err(protocol_error());
            }
            Ok(id.clone())
        })
        .collect()
}

/// Extracts only an observed project identifier from Google's control-plane response.
#[must_use]
pub fn observed_project(body: &Value) -> Option<&str> {
    ["cloudaicompanionProject", "projectId", "project"]
        .into_iter()
        .filter_map(|key| body.get(key))
        .find_map(|v| v.as_str().or_else(|| v["id"].as_str()))
        .filter(|v| !v.trim().is_empty())
}
