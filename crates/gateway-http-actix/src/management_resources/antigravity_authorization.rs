//! Fixed-origin Google installed-app OAuth and project discovery for Antigravity.
use super::*;
use provider_gemini::antigravity::{self, OAuthTokenResponse};
use std::io::Read;
use std::time::Instant;

const PROFILE_URL: &str = "https://www.googleapis.com/oauth2/v2/userinfo?alt=json";
const SCOPE: &str = "https://www.googleapis.com/auth/cloud-platform https://www.googleapis.com/auth/userinfo.email https://www.googleapis.com/auth/userinfo.profile https://www.googleapis.com/auth/aicode https://www.googleapis.com/auth/cclog https://www.googleapis.com/auth/experimentsandconfigs";
const DEADLINE: Duration = Duration::from_secs(40);

/// Installs the fixed Google exchange; no imported field can choose an OAuth destination.
#[must_use]
pub fn workflow() -> Box<dyn ManagementEndpointWorkflow> {
    Box::new(
        CodexOAuthManagementWorkflow::with_exchange(Box::new(Exchange))
            .with_url_builder(authorization_url),
    )
}
/// Composes the same Google challenge with a deployment-owned exchange transport.
/// This seam supports isolated integration fixtures; production uses [`workflow`].
#[must_use]
pub fn with_exchange(
    exchange: Box<dyn ManagementCodexOAuthExchange>,
) -> Box<dyn ManagementEndpointWorkflow> {
    Box::new(
        CodexOAuthManagementWorkflow::with_exchange(exchange)
            .with_url_builder(fixture_authorization_url),
    )
}
fn authorization_url(session: &CodexOAuthSession) -> String {
    let Ok(client_id) = antigravity::oauth_client_id() else {
        return String::new();
    };
    authorization_url_with_client(session, &client_id)
}
fn fixture_authorization_url(session: &CodexOAuthSession) -> String {
    let client_id =
        antigravity::oauth_client_id().unwrap_or_else(|_| "antigravity-fixture-client-id".into());
    authorization_url_with_client(session, &client_id)
}
fn authorization_url_with_client(session: &CodexOAuthSession, client_id: &str) -> String {
    let Ok((state, verifier)) = session.transient_challenge() else {
        return String::new();
    };
    let verifier = Zeroizing::new(URL_SAFE_NO_PAD.encode(verifier));
    let challenge = URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verifier.as_bytes()));
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", antigravity::REDIRECT)
        .append_pair("response_type", "code")
        .append_pair("scope", SCOPE)
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent")
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", &URL_SAFE_NO_PAD.encode(state))
        .finish();
    format!("https://accounts.google.com/o/oauth2/v2/auth?{query}")
}

fn bounded(
    request: reqwest::blocking::RequestBuilder,
    start: Instant,
) -> Option<Zeroizing<Vec<u8>>> {
    let remaining = DEADLINE.checked_sub(start.elapsed())?;
    if remaining.is_zero() {
        return None;
    }
    let response = request
        .timeout(remaining.min(Duration::from_secs(15)))
        .send()
        .ok()?;
    if !response.status().is_success() || response.content_length().is_some_and(|n| n > 65_536) {
        return None;
    }
    let mut bytes = Zeroizing::new(Vec::new());
    response.take(65_537).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= 65_536).then_some(bytes)
}
fn project(client: &reqwest::blocking::Client, token: &str, start: Instant) -> Option<String> {
    let post = |action: &str, body: serde_json::Value| {
        bounded(
            client
                .post(format!("{}/v1internal:{action}", antigravity::BASE_URL))
                .bearer_auth(token)
                .header("Content-Type", "application/json")
                .header(
                    "User-Agent",
                    if action == "onboardUser" {
                        format!(
                            "{} google-api-nodejs-client/10.3.0",
                            antigravity::USER_AGENT
                        )
                    } else {
                        antigravity::USER_AGENT.to_owned()
                    },
                )
                .header("X-Goog-Api-Client", "gl-node/22.21.1")
                .body(body.to_string()),
            start,
        )
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
    };
    let loaded = post(
        "loadCodeAssist",
        serde_json::json!({"metadata":{"ideType":"ANTIGRAVITY"}}),
    )?;
    if let Some(id) = antigravity::observed_project(&loaded) {
        return Some(id.into());
    }
    // Use only the provider's existing default entitlement, or its documented free tier.
    let tier = loaded["allowedTiers"]
        .as_array()
        .and_then(|tiers| tiers.iter().find(|t| t["isDefault"] == true))
        .and_then(|t| t["id"].as_str())
        .or_else(|| loaded["currentTier"]["id"].as_str())
        .unwrap_or("free-tier");
    if tier.is_empty() || tier.len() > 128 || !tier.bytes().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    for attempt in 0..5 {
        if attempt > 0 {
            if start.elapsed() + Duration::from_secs(2) >= DEADLINE {
                return None;
            }
            std::thread::sleep(Duration::from_secs(2));
        }
        let response = post(
            "onboardUser",
            serde_json::json!({"tier_id":tier,
            "metadata":{"ide_type":"ANTIGRAVITY","ide_version":"2.29.0","ide_name":"antigravity"}}),
        )?;
        if response["done"] == true {
            return antigravity::observed_project(&response["response"]).map(str::to_owned);
        }
    }
    None
}
struct Exchange;
impl ManagementCodexOAuthExchange for Exchange {
    fn exchange(
        &mut self,
        _: &CredentialId,
        code: Zeroizing<String>,
        verifier: Zeroizing<Vec<u8>>,
    ) -> Option<Zeroizing<Vec<u8>>> {
        let start = Instant::now();
        let verifier = std::str::from_utf8(&verifier).ok()?;
        let body = antigravity::exchange_form(&code, verifier).ok()?;
        let client = codex_oauth_http_client(&UpstreamProxy::Direct).ok()?;
        let bytes = bounded(
            client
                .post(antigravity::TOKEN_URL)
                .header("Content-Type", "application/x-www-form-urlencoded")
                .header("Accept", "application/json")
                .body(body.as_bytes().to_vec()),
            start,
        )?;
        let token = OAuthTokenResponse::parse(&bytes).ok()?;
        let profile = bounded(
            client
                .get(PROFILE_URL)
                .bearer_auth(token.access_token())
                .header("Accept", "application/json"),
            start,
        )?;
        let project = project(&client, token.access_token(), start)?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|t| i64::try_from(t.as_millis()).ok())?;
        token
            .credential(&profile, &project, now)
            .ok()?
            .export()
            .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn google_challenge_has_pkce_state_offline_access_and_fixed_redirect()
    -> Result<(), Box<dyn std::error::Error>> {
        let session = CodexOAuthSession::start(CredentialId::try_new("google-test")?, 1000)?;
        let test_client_id = "antigravity-test-client-id";
        let url = url::Url::parse(&authorization_url_with_client(&session, test_client_id))?;
        assert_eq!(url.host_str(), Some("accounts.google.com"));
        let fields: BTreeMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(fields["redirect_uri"], antigravity::REDIRECT);
        assert_eq!(fields["client_id"], test_client_id);
        assert_eq!(fields["access_type"], "offline");
        assert_eq!(fields["code_challenge_method"], "S256");
        assert!(!fields.contains_key("client_secret"));
        let (state, verifier) = session.transient_challenge()?;
        assert_eq!(fields["state"], URL_SAFE_NO_PAD.encode(state));
        assert_eq!(
            fields["code_challenge"],
            URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(
                URL_SAFE_NO_PAD.encode(verifier).as_bytes()
            ))
        );
        Ok(())
    }
    #[test]
    fn antigravity_claimed_callback_cannot_be_rejected_before_persistence()
    -> Result<(), Box<dyn std::error::Error>> {
        struct Success;
        impl ManagementCodexOAuthExchange for Success {
            fn exchange(
                &mut self,
                _: &CredentialId,
                _: Zeroizing<String>,
                _: Zeroizing<Vec<u8>>,
            ) -> Option<Zeroizing<Vec<u8>>> {
                Some(Zeroizing::new(b"synthetic-envelope".to_vec()))
            }
        }
        let id = CredentialId::try_new("google-claimed")?;
        let mut workflow = with_exchange(Box::new(Success));
        let op = workflow.start_oauth(&id);
        let url = url::Url::parse(op.authorization_url.as_deref().ok_or("url")?)?;
        let state = url
            .query_pairs()
            .find(|(k, _)| k == "state")
            .ok_or("state")?
            .1
            .into_owned();
        let decoded = decode_oauth_state(state.as_bytes()).ok_or("state")?;
        assert!(
            workflow
                .complete_oauth(&id, &decoded, Zeroizing::new("synthetic-code".into()))
                .is_some()
        );
        assert!(!workflow.reject_oauth(&id, &decoded));
        assert!(workflow.finalize_oauth(&id, true));
        assert_eq!(
            workflow.oauth_status(&id).state,
            ManagementCredentialOAuthState::Complete
        );
        Ok(())
    }
}
