//! Single-tenant Entra public desktop client. No app secret or password.
use crate::services::oauth_callback::Callback;
use anyhow::{anyhow, ensure, Result};
use oauth2::{
    basic::{BasicClient, BasicTokenResponse, BasicTokenType},
    AuthType, AuthUrl, ClientId, CsrfToken, EndpointNotSet, EndpointSet, PkceCodeChallenge,
    RefreshToken, Scope, SyncHttpClient, TokenResponse, TokenUrl,
};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use zeroize::Zeroizing;

const SCOPE: &str = "https://graph.microsoft.com/Calendars.ReadWrite";
type DesktopClient =
    BasicClient<EndpointSet, EndpointNotSet, EndpointNotSet, EndpointNotSet, EndpointSet>;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Registration {
    pub tenant: String,
    pub client: String,
}

impl Registration {
    pub fn new(tenant: &str, client: &str) -> Result<Self> {
        fn guid(value: &str) -> Result<String> {
            let value = value.trim();
            ensure!(
                value.len() == 36
                    && value.bytes().enumerate().all(|(i, b)| {
                        if matches!(i, 8 | 13 | 18 | 23) {
                            b == b'-'
                        } else {
                            b.is_ascii_hexdigit()
                        }
                    }),
                "Enter the directory and application IDs from Entra as GUIDs."
            );
            Ok(value.to_ascii_lowercase())
        }
        Ok(Self {
            tenant: guid(tenant)?,
            client: guid(client)?,
        })
    }

    fn desktop(&self) -> Result<DesktopClient> {
        // Validate again on refresh, including values restored from SQLite.
        let reg = Self::new(&self.tenant, &self.client)?;
        let base = format!(
            "https://login.microsoftonline.com/{}/oauth2/v2.0",
            reg.tenant
        );
        Ok(BasicClient::new(ClientId::new(reg.client))
            .set_auth_type(AuthType::RequestBody)
            .set_auth_uri(AuthUrl::new(format!("{base}/authorize"))?)
            .set_token_uri(TokenUrl::new(format!("{base}/token"))?))
    }

    pub fn authorise(
        &self,
        http: &impl SyncHttpClient,
        cancelled: &AtomicBool,
        open: impl FnOnce(&str) -> Result<()>,
    ) -> Result<Grant> {
        let callback = Callback::bind_localhost()?;
        let client = self.desktop()?.set_redirect_uri(callback.redirect()?);
        let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
        let (url, state) = client
            .authorize_url(CsrfToken::new_random)
            .add_scopes(scopes())
            .add_extra_param("prompt", "select_account")
            .set_pkce_challenge(challenge)
            .url();
        ensure!(!cancelled.load(Ordering::Relaxed), "Sign-in cancelled.");
        open(url.as_str())?;
        let code = callback.wait(&state, cancelled, Duration::from_secs(300))?;
        ensure!(!cancelled.load(Ordering::Relaxed), "Sign-in cancelled.");
        let tokens = client
            .exchange_code(code)
            .set_pkce_verifier(verifier)
            .request(http)
            .map_err(|_| {
                anyhow!("Microsoft sign-in failed. Check administrator approval and try again.")
            })?;
        Grant::parse(tokens, None)
    }

    pub fn refresh(&self, http: &impl SyncHttpClient, saved: &str) -> Result<Grant> {
        let tokens = self.desktop()?.exchange_refresh_token(&RefreshToken::new(saved.to_owned()))
            .add_scopes(scopes()).request(http)
            .map_err(|_| anyhow!("Microsoft access could not be refreshed. Check your connection or reconnect Outlook."))?;
        Grant::parse(tokens, Some(saved))
    }
}

fn scopes() -> impl Iterator<Item = Scope> {
    ["openid", "profile", "offline_access", SCOPE]
        .into_iter()
        .map(|s| Scope::new(s.into()))
}

// Access tokens are short-lived and never persisted. The refresh token lives
// only in the profile-specific credential store, including after rotation.
pub(super) struct Grant {
    pub access: Zeroizing<String>,
    pub refresh: Zeroizing<String>,
    pub write_granted: bool,
}

impl Grant {
    fn parse(tokens: BasicTokenResponse, previous: Option<&str>) -> Result<Self> {
        ensure!(
            tokens.token_type() == &BasicTokenType::Bearer
                && !tokens.access_token().secret().is_empty(),
            "Invalid Microsoft access token."
        );
        if let Some(scopes) = tokens.scopes() {
            ensure!(
                scopes
                    .iter()
                    .any(|s| matches!(s.as_str(), SCOPE | "Calendars.ReadWrite")),
                "Microsoft calendar access was declined. Check administrator approval."
            );
        }
        let refresh = tokens
            .refresh_token()
            .map(|t| t.secret().as_str())
            .or(previous)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| anyhow!("Microsoft did not grant offline access."))?;
        Ok(Self {
            write_granted: tokens.scopes().is_some(),
            access: Zeroizing::new(tokens.access_token().secret().clone()),
            refresh: Zeroizing::new(refresh.to_owned()),
        })
    }
}
