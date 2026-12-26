//! Display-only identity evidence. It never grants access or interprets opaque subjects as names.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Serialize;
use serde_json::Value;
use zeroize::Zeroize;

/// Allowlisted human identity, available only to authenticated management callers.
#[derive(Clone, Default, Serialize, PartialEq, Eq)]
pub struct AccountIdentity {
    /// Account email, when explicitly observed.
    pub email: Option<String>,
    /// Account phone, when explicitly observed.
    pub phone: Option<String>,
    /// Account username, excluding opaque IDs and machine-generated labels.
    pub username: Option<String>,
}

/// Safe display evidence from one credential; none of these fields grant access.
#[derive(Clone, Default)]
pub struct CredentialDisplay {
    /// Human identity, independently observed from the credential encoding.
    pub identity: AccountIdentity,
    /// Observed credential mechanism; an opaque JSON envelope remains unknown.
    pub authentication: Option<&'static str>,
    /// Explicit plan label. Missing is not a free plan.
    pub plan: Option<String>,
    /// Whether the plan was declared by an import or decoded from a token claim.
    pub plan_source: Option<&'static str>,
}
impl std::fmt::Debug for CredentialDisplay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CredentialDisplay(<redacted>)")
    }
}
impl CredentialDisplay {
    /// Projects only bounded, allowlisted display fields; token claims are not verified here.
    #[must_use]
    pub fn from_credential(bytes: &[u8]) -> Self {
        if bytes.is_empty() || bytes.len() > 65_536 {
            return Self::default();
        }
        let Ok(mut value) = serde_json::from_slice::<Value>(bytes) else {
            return Self {
                authentication: bytes.iter().all(u8::is_ascii_graphic).then_some("api_key"),
                ..Self::default()
            };
        };
        let mut result = Self::default();
        result.identity.visit(&value, 0);
        let kind = value
            .get("kind")
            .or_else(|| value.get("type"))
            .and_then(Value::as_str);
        let refresh = |v: &Value| {
            ["refresh_token", "refreshToken"].iter().any(|k| {
                v.get(k)
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.is_empty())
            })
        };
        if matches!(kind, Some("codex" | "codex_oauth" | "claude_oauth"))
            || refresh(&value)
            || value.get("credentials").is_some_and(refresh)
            || value.get("tokens").is_some_and(refresh)
        {
            result.authentication = Some("oauth");
        }
        for node in [&value, &value["metadata"], &value["extra"]] {
            for key in ["plan", "plan_type", "subscription_tier"] {
                if let Some(plan) = node.get(key).and_then(Value::as_str).and_then(plan_label) {
                    result.plan = Some(plan);
                    result.plan_source = Some("imported_metadata");
                    break;
                }
            }
            if result.plan.is_some() {
                break;
            }
        }
        for node in [&value, &value["tokens"], &value["credentials"]] {
            for key in ["id_token", "access_token"] {
                let Some(token) = node.get(key).and_then(Value::as_str) else {
                    continue;
                };
                let parts = token.split('.').collect::<Vec<_>>();
                if parts.len() != 3 || parts[1].len() > 16_384 {
                    continue;
                }
                let Some(mut claims) = URL_SAFE_NO_PAD.decode(parts[1]).ok().and_then(|bytes| {
                    serde_json::from_slice::<Value>(&zeroize::Zeroizing::new(bytes)).ok()
                }) else {
                    continue;
                };
                if let Some(plan) = claims["https://api.openai.com/auth"]["chatgpt_plan_type"]
                    .as_str()
                    .or_else(|| claims["chatgpt_plan_type"].as_str())
                    .and_then(plan_label)
                {
                    result.plan = Some(plan);
                    result.plan_source = Some("token_claim");
                }
                wipe_json(&mut claims);
            }
        }
        wipe_json(&mut value);
        result
    }
}
fn plan_label(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty() && text.len() <= 128 && !text.chars().any(char::is_control))
        .then(|| text.to_owned())
}
impl std::fmt::Debug for AccountIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AccountIdentity(<redacted>)")
    }
}
impl AccountIdentity {
    /// Projects only human identity fields from bounded stored credential JSON and JWT claims.
    /// JWT fields are display evidence, not verified authentication or entitlement claims.
    #[must_use]
    pub fn from_credential(bytes: &[u8]) -> Self {
        let mut result = Self::default();
        if bytes.len() > 65_536 {
            return result;
        }
        if let Ok(mut value) = serde_json::from_slice::<Value>(bytes) {
            result.visit(&value, 0);
            wipe_json(&mut value);
        }
        result
    }
    /// Matches normalized OAuth account binding AND observed email for operator imports.
    /// This is deduplication evidence only; it never grants authentication or model access.
    #[must_use]
    pub fn same_oauth_account(left: &[u8], right: &[u8]) -> bool {
        let first = oauth_match_key(left);
        first.is_some() && first == oauth_match_key(right)
    }

    /// Requires earlier observed OAuth account binding and email to agree for reauthorization.
    ///
    /// An old stable account ID cannot be replaced by a matching display name or email alone.
    /// Missing old identity or missing/conflicting previously observed fields are not a match.
    #[must_use]
    pub fn same_observed_oauth_account(old: &[u8], new: &[u8]) -> bool {
        #[derive(serde::Deserialize)]
        struct Binding {
            account_id: Option<String>,
        }
        let binding = |bytes: &[u8]| {
            serde_json::from_slice::<Binding>(bytes)
                .ok()
                .and_then(|b| b.account_id)
                .filter(|id| !id.is_empty())
        };
        let old_binding = binding(old);
        if old_binding.is_some() && old_binding != binding(new) {
            return false;
        }
        let identity = Self::from_credential(old);
        (old_binding.is_some() || identity.email.is_some())
            && (identity.email.is_none() || identity.email == Self::from_credential(new).email)
    }

    /// Extracts display fields from a JWT payload without using its claims for authorization.
    #[must_use]
    pub fn from_token(token: &str) -> Self {
        let mut parts = token.split('.');
        if let (Some(_), Some(payload), Some(_), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
            && payload.len() <= 16_384
            && let Ok(bytes) = URL_SAFE_NO_PAD.decode(payload)
        {
            return Self::from_credential(&zeroize::Zeroizing::new(bytes));
        }
        Self::default()
    }
    /// Whether the provider supplied any human identity.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.email.is_none() && self.phone.is_none() && self.username.is_none()
    }
    /// Retains earlier provider observations when a refresh omits profile fields.
    pub fn retain_missing(&mut self, previous: &Self) {
        self.email = self.email.take().or_else(|| previous.email.clone());
        self.phone = self.phone.take().or_else(|| previous.phone.clone());
        self.username = self.username.take().or_else(|| previous.username.clone());
    }
    fn visit(&mut self, value: &Value, depth: usize) {
        if depth > 4 {
            return;
        }
        let text = |keys: &[&str]| keys.iter().find_map(|key| value.get(key)?.as_str());
        if self.email.is_none() {
            self.email = text(&["email", "email_address"]).and_then(email);
        }
        if self.phone.is_none() {
            self.phone = text(&["phone_number", "phone"]).and_then(phone);
        }
        if self.username.is_none() {
            self.username = text(&["preferred_username", "username", "display_name", "name"])
                .and_then(human_name);
        }
        for key in [
            "user",
            "profile",
            "session",
            "account",
            "metadata",
            "_meta",
            "extra",
            "credentials",
            "tokens",
            "https://api.openai.com/profile",
        ] {
            if let Some(nested) = value.get(key) {
                self.visit(nested, depth + 1);
            }
        }
        if depth < 2 {
            for key in ["id_token", "access_token", "accessToken"] {
                if let Some(token) = value.get(key).and_then(Value::as_str) {
                    let mut parts = token.split('.');
                    if let (Some(_), Some(payload), Some(_), None) =
                        (parts.next(), parts.next(), parts.next(), parts.next())
                        && payload.len() <= 16_384
                        && let Some(mut claims) = URL_SAFE_NO_PAD
                            .decode(payload)
                            .ok()
                            .and_then(|v| serde_json::from_slice::<Value>(&v).ok())
                    {
                        self.visit(&claims, depth + 2);
                        wipe_json(&mut claims);
                    }
                }
            }
        }
    }
}
fn oauth_match_key(bytes: &[u8]) -> Option<(String, String)> {
    if bytes.len() > 65_536 {
        return None;
    }
    let mut value: Value = serde_json::from_slice(bytes).ok()?;
    let normalized = value
        .get("kind")
        .and_then(Value::as_str)
        .is_some_and(|kind| ["codex_oauth", "claude_oauth", "antigravity_oauth"].contains(&kind))
        || value.get("type").and_then(Value::as_str) == Some("codex");
    let id = value
        .get("account_id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty() && id.len() <= 256 && !id.chars().any(char::is_control))
        .map(str::to_owned);
    let mut identity = AccountIdentity::default();
    identity.visit(&value, 0);
    wipe_json(&mut value);
    if normalized {
        id.zip(identity.email)
    } else {
        None
    }
}

fn wipe_json(value: &mut Value) {
    match value {
        Value::String(text) => text.zeroize(),
        Value::Array(items) => items.iter_mut().for_each(wipe_json),
        Value::Object(fields) => fields.values_mut().for_each(wipe_json),
        _ => (),
    }
}
fn bounded(value: &str) -> Option<&str> {
    let text = value.trim();
    (!text.is_empty() && text.len() <= 254 && !text.chars().any(char::is_control)).then_some(text)
}
fn email(value: &str) -> Option<String> {
    let value = bounded(value)?;
    let (local, domain) = value.split_once('@')?;
    (!local.is_empty()
        && domain.contains('.')
        && !value.chars().any(char::is_whitespace)
        && !domain.contains('@'))
    .then(|| value.to_owned())
}
fn phone(value: &str) -> Option<String> {
    let value = bounded(value)?;
    let digits = value.chars().filter(char::is_ascii_digit).count();
    ((7..=15).contains(&digits)
        && value
            .chars()
            .all(|c| c.is_ascii_digit() || "+- ()".contains(c)))
    .then(|| value.to_owned())
}
/// Accepts explicit operator usernames while rejecting phase IDs, hashes and import batch labels.
#[must_use]
pub fn human_name(value: &str) -> Option<String> {
    let value = bounded(value)?;
    let lower = value.to_ascii_lowercase();
    if value.len() > 80
        || lower.contains("test")
        || value.contains("测试")
        || value.contains("验收")
        || lower.contains("autoreg")
        || lower.starts_with("p12")
        || lower.starts_with("p13")
        || lower.starts_with("grok-")
        || ["sk-", "ksk_", "mgmt_", "csrf_", "bearer ", "eyj"]
            .iter()
            .any(|p| lower.starts_with(p))
        || value.split('.').count() == 3
        || value
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|p| p.len() >= 8 && p.chars().all(|c| c.is_ascii_hexdigit()))
    {
        return None;
    }
    Some(value.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn credential_display_distinguishes_free_unknown_and_token_claims()
    -> Result<(), Box<dyn std::error::Error>> {
        let free=CredentialDisplay::from_credential(br#"{"kind":"claude_oauth","access_token":"secret-a","refresh_token":"secret-r","email":"person@example.test","plan":"free"}"#);
        assert_eq!(free.authentication, Some("oauth"));
        assert_eq!(free.plan.as_deref(), Some("free"));
        assert_eq!(free.plan_source, Some("imported_metadata"));
        let unknown = CredentialDisplay::from_credential(b"opaque-api-key");
        assert_eq!(unknown.authentication, Some("api_key"));
        assert!(unknown.plan.is_none());
        let payload = URL_SAFE_NO_PAD
            .encode(br#"{"https://api.openai.com/auth":{"chatgpt_plan_type":"pro20x"}}"#);
        let bytes = serde_json::to_vec(
            &serde_json::json!({"type":"codex","id_token":format!("header.{payload}.signature")}),
        )?;
        let token = CredentialDisplay::from_credential(&bytes);
        assert_eq!(token.plan.as_deref(), Some("pro20x"));
        assert_eq!(token.plan_source, Some("token_claim"));
        assert!(!format!("{free:?}").contains("person@"));
        Ok(())
    }

    #[test]
    fn extracts_only_human_fields_and_never_opaque_subject_or_secret()
    -> Result<(), Box<dyn std::error::Error>> {
        let identity=AccountIdentity::from_credential(br#"{"email":"member@example.test","access_token":"fixture-token","refresh_token":"fixture-refresh","sub":"opaque-user","extra":{"plan":"pro"}}"#);
        assert_eq!(identity.email.as_deref(), Some("member@example.test"));
        let encoded = serde_json::to_string(&identity)?;
        assert!(!encoded.contains("fixture-token") && !encoded.contains("opaque-user"));
        assert_eq!(
            AccountIdentity::from_credential(br#"{"sub":"opaque-user","account_id":"opaque-id"}"#),
            AccountIdentity::default()
        );
        assert!(human_name("autoreg-production-batch").is_none());
        assert!(human_name("p12-06-codex-bridge-credential").is_none());
        assert!(human_name("A8CD43F1").is_none());
        assert!(!format!("{identity:?}").contains("member@"));
        Ok(())
    }
    #[test]
    fn projects_jwt_email_without_returning_tokens_or_auth_claims()
    -> Result<(), Box<dyn std::error::Error>> {
        let claims = URL_SAFE_NO_PAD
            .encode(br#"{"email":"person@example.test","sub":"id","scope":"admin"}"#);
        let value = serde_json::json!({"tokens":{"id_token":format!("header.{claims}.signature")}});
        let result = AccountIdentity::from_credential(&serde_json::to_vec(&value)?);
        assert_eq!(result.email.as_deref(), Some("person@example.test"));
        assert_eq!(result.username, None);
        Ok(())
    }
}
