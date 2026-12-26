//! Google installed-app OAuth material. User tokens never implement Debug.
use gateway_core::{ErrorScope, GatewayError, GatewayErrorCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::{Zeroize, Zeroizing};

/// Google's fixed token endpoint; never read from an imported credential.
pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
/// Environment variable supplying the Google installed-app OAuth client identifier.
pub const CLIENT_ID_ENV: &str = "CPAR_ANTIGRAVITY_OAUTH_CLIENT_ID";
/// Environment variable supplying the Google installed-app OAuth client secret.
pub const CLIENT_SECRET_ENV: &str = "CPAR_ANTIGRAVITY_OAUTH_CLIENT_SECRET";
/// Registered loopback redirect used by the upstream installed application.
pub const REDIRECT: &str = "http://localhost:51121/oauth-callback";

/// Reads the configured Google OAuth client identifier from [`CLIENT_ID_ENV`].
/// # Errors
/// Rejects missing, empty, or malformed client identifiers.
pub fn oauth_client_id() -> Result<String, GatewayError> {
    let value = std::env::var(CLIENT_ID_ENV).map_err(|_| invalid())?;
    if !valid_identity(&value, 512) {
        return Err(invalid());
    }
    Ok(value)
}

fn oauth_client_secret() -> Result<Zeroizing<String>, GatewayError> {
    let value = Zeroizing::new(std::env::var(CLIENT_SECRET_ENV).map_err(|_| invalid())?);
    if !valid_token(&value) {
        return Err(invalid());
    }
    Ok(value)
}

fn invalid() -> GatewayError {
    GatewayError::new(
        GatewayErrorCode::CredentialUnauthorized,
        ErrorScope::Credential,
    )
}
fn valid_token(value: &str) -> bool {
    !value.is_empty() && value.len() <= 32_768 && value.bytes().all(|b| b.is_ascii_graphic())
}
fn valid_identity(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value.trim() == value
        && !value.chars().any(char::is_control)
}

/// Strict encrypted-at-rest envelope; parsing also accepts expired material for refresh.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AntigravityCredential {
    kind: String,
    access_token: String,
    refresh_token: String,
    expires_at_ms: i64,
    account_id: String,
    email: String,
    project_id: String,
}
impl Drop for AntigravityCredential {
    fn drop(&mut self) {
        self.access_token.zeroize();
        self.refresh_token.zeroize();
    }
}
impl AntigravityCredential {
    /// Imports the normalized Google envelope without exposing parse diagnostics.
    /// # Errors
    /// Rejects incomplete, duplicate, unknown, oversized or malformed fields.
    pub fn import(bytes: &[u8]) -> Result<Self, GatewayError> {
        if bytes.len() > 65_536 {
            return Err(invalid());
        }
        let value: Self = serde_json::from_slice(bytes).map_err(|_| invalid())?;
        if value.kind != "antigravity_oauth"
            || !valid_token(&value.access_token)
            || !valid_token(&value.refresh_token)
            || value.expires_at_ms <= 0
            || !valid_identity(&value.account_id, 512)
            || !valid_identity(&value.email, 320)
            || !value.email.contains('@')
            || !valid_identity(&value.project_id, 256)
            || !value
                .project_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
        {
            return Err(invalid());
        }
        Ok(value)
    }
    /// Returns a live access token for the selected credential lease only.
    /// # Errors
    /// Expired material is never sent upstream.
    pub fn access_token_at(&self, now: i64) -> Result<&str, GatewayError> {
        if now < 0 || now >= self.expires_at_ms {
            return Err(invalid());
        }
        Ok(&self.access_token)
    }
    /// Project resolved during authorization, never fabricated during inference.
    #[must_use]
    pub fn project_id(&self) -> &str {
        &self.project_id
    }
    /// Opaque stable identity for account-isolated HTTP pools; token rotation retains it.
    #[must_use]
    pub fn transport_scope(&self, credential_id: &str) -> [u8; 32] {
        let mut hash = Sha256::new();
        for value in [
            credential_id,
            self.account_id.as_str(),
            self.project_id.as_str(),
        ] {
            hash.update((value.len() as u64).to_be_bytes());
            hash.update(value.as_bytes());
        }
        hash.finalize().into()
    }
    /// Absolute expiry used by the durable refresh worker.
    #[must_use]
    pub const fn expires_at_ms(&self) -> i64 {
        self.expires_at_ms
    }
    /// Builds a refresh request using environment-configured OAuth client parameters.
    /// This buffer must not be logged.
    /// # Errors
    /// Fails closed when [`CLIENT_ID_ENV`] or [`CLIENT_SECRET_ENV`] is unset or invalid.
    pub fn refresh_form(&self) -> Result<Zeroizing<String>, GatewayError> {
        let client_id = oauth_client_id()?;
        let client_secret = oauth_client_secret()?;
        self.refresh_form_with_client(&client_id, &client_secret)
    }
    /// Builds a refresh request using explicitly provided OAuth client parameters.
    /// This buffer must not be logged.
    /// # Errors
    /// Rejects empty or malformed OAuth client parameters.
    pub fn refresh_form_with_client(
        &self,
        client_id: &str,
        client_secret: &str,
    ) -> Result<Zeroizing<String>, GatewayError> {
        if !valid_identity(client_id, 512) || !valid_token(client_secret) {
            return Err(invalid());
        }
        Ok(Zeroizing::new(
            url::form_urlencoded::Serializer::new(String::new())
                .append_pair("client_id", client_id)
                .append_pair("client_secret", client_secret)
                .append_pair("grant_type", "refresh_token")
                .append_pair("refresh_token", &self.refresh_token)
                .finish(),
        ))
    }
    /// Applies rotation atomically, retaining refresh token when Google omits it and preserving identity/project.
    /// # Errors
    /// Rejects invalid tokens, expiry, or token type before mutating material.
    pub fn apply_refresh(&mut self, bytes: &[u8], now: i64) -> Result<(), GatewayError> {
        let token = OAuthTokenResponse::parse(bytes)?;
        let expiry = token.expiry(now)?;
        self.access_token.zeroize();
        self.access_token.clone_from(&token.access_token);
        if let Some(refresh) = &token.refresh_token {
            self.refresh_token.zeroize();
            self.refresh_token.clone_from(refresh);
        }
        self.expires_at_ms = expiry;
        Ok(())
    }
    /// Serializes only for encrypted persistence or a request-local handoff.
    /// # Errors
    /// Returns a value-free serialization error.
    pub fn export(&self) -> Result<Zeroizing<Vec<u8>>, GatewayError> {
        serde_json::to_vec(self)
            .map(Zeroizing::new)
            .map_err(|_| invalid())
    }
}

/// Bounded Google response; no untrusted URLs or account claims are imported from token JSON.
#[derive(Deserialize)]
pub struct OAuthTokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: i64,
    token_type: Option<String>,
}
impl Drop for OAuthTokenResponse {
    fn drop(&mut self) {
        self.access_token.zeroize();
        self.refresh_token.zeroize();
    }
}
impl OAuthTokenResponse {
    /// Parses the token response, allowing Google's unrelated metadata.
    /// # Errors
    /// Rejects invalid or missing token/expiry values and known-field duplicates.
    pub fn parse(bytes: &[u8]) -> Result<Self, GatewayError> {
        if bytes.len() > 65_536 {
            return Err(invalid());
        }
        let value: Self = serde_json::from_slice(bytes).map_err(|_| invalid())?;
        value.expiry(0)?;
        Ok(value)
    }
    fn expiry(&self, now: i64) -> Result<i64, GatewayError> {
        if now < 0
            || !valid_token(&self.access_token)
            || self.refresh_token.as_ref().is_some_and(|v| !valid_token(v))
            || !(1..=31_536_000).contains(&self.expires_in)
            || self
                .token_type
                .as_deref()
                .is_some_and(|v| !v.eq_ignore_ascii_case("bearer"))
        {
            return Err(invalid());
        }
        now.checked_add(self.expires_in.checked_mul(1000).ok_or_else(invalid)?)
            .ok_or_else(invalid)
    }
    /// Access token for fixed user-info/project endpoints during enrollment only.
    #[must_use]
    pub fn access_token(&self) -> &str {
        &self.access_token
    }
    /// Normalizes authenticated user-info and the observed Google project into the persisted envelope.
    /// # Errors
    /// Initial enrollment requires a refresh token, stable account identity, email and project.
    pub fn credential(
        &self,
        profile: &[u8],
        project: &str,
        now: i64,
    ) -> Result<AntigravityCredential, GatewayError> {
        #[derive(Deserialize)]
        struct Profile {
            id: String,
            email: String,
        }
        let profile: Profile = serde_json::from_slice(profile).map_err(|_| invalid())?;
        let value = AntigravityCredential {
            kind: "antigravity_oauth".into(),
            access_token: self.access_token.clone(),
            refresh_token: self.refresh_token.clone().ok_or_else(invalid)?,
            expires_at_ms: self.expiry(now)?,
            account_id: profile.id,
            email: profile.email,
            project_id: project.into(),
        };
        AntigravityCredential::import(&value.export()?)
    }
}

/// Builds the installed-app code exchange with PKCE using environment-configured OAuth client
/// parameters. Output contains a one-use code.
/// # Errors
/// Fails closed when [`CLIENT_ID_ENV`] or [`CLIENT_SECRET_ENV`] is unset or invalid.
pub fn exchange_form(code: &str, verifier: &str) -> Result<Zeroizing<String>, GatewayError> {
    let client_id = oauth_client_id()?;
    let client_secret = oauth_client_secret()?;
    exchange_form_with_client(code, verifier, &client_id, &client_secret)
}

/// Builds the installed-app code exchange with PKCE using explicitly provided OAuth client
/// parameters. Output contains a one-use code.
/// # Errors
/// Rejects empty or malformed OAuth client parameters.
pub fn exchange_form_with_client(
    code: &str,
    verifier: &str,
    client_id: &str,
    client_secret: &str,
) -> Result<Zeroizing<String>, GatewayError> {
    if !valid_identity(client_id, 512) || !valid_token(client_secret) {
        return Err(invalid());
    }
    Ok(Zeroizing::new(
        url::form_urlencoded::Serializer::new(String::new())
            .append_pair("client_id", client_id)
            .append_pair("client_secret", client_secret)
            .append_pair("grant_type", "authorization_code")
            .append_pair("code", code)
            .append_pair("redirect_uri", REDIRECT)
            .append_pair("code_verifier", verifier)
            .finish(),
    ))
}
