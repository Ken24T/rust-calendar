//! Google Desktop OAuth. Requests use fixed HTTPS endpoints and the browser
//! only sees the public client ID, a random state and the PKCE challenge.
use super::callback::Callback;
use anyhow::{anyhow, bail, ensure, Context, Result};
use oauth2::{
    basic::{BasicClient, BasicErrorResponseType, BasicRequestTokenError, BasicTokenResponse},
    AuthType, AuthUrl, ClientId, ClientSecret, CsrfToken, EndpointNotSet, EndpointSet,
    PkceCodeChallenge, RefreshToken, RequestTokenError, Scope, SyncHttpClient, TokenUrl,
};
use reqwest::blocking::Client;
use serde::Deserialize;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

pub(super) const EVENTS: &str = "https://www.googleapis.com/auth/calendar.events";
const AUTH: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN: &str = "https://oauth2.googleapis.com/token";
const USERINFO: &str = "https://www.googleapis.com/oauth2/v3/userinfo";

type DesktopClient =
    BasicClient<EndpointSet, EndpointNotSet, EndpointNotSet, EndpointNotSet, EndpointSet>;

fn client(id: &str, secret: &str) -> Result<DesktopClient> {
    let prefix = id
        .strip_suffix(".apps.googleusercontent.com")
        .unwrap_or_default();
    ensure!(
        !prefix.is_empty()
            && prefix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-'),
        "Enter your Desktop app client ID ending in .apps.googleusercontent.com"
    );
    let mut client = BasicClient::new(ClientId::new(id.to_owned()))
        .set_auth_uri(AuthUrl::new(AUTH.into())?)
        .set_token_uri(TokenUrl::new(TOKEN.into())?)
        .set_auth_type(AuthType::RequestBody);
    if !secret.is_empty() {
        client = client.set_client_secret(ClientSecret::new(secret.to_owned()));
    }
    Ok(client)
}

pub(super) fn authorise(
    http: &impl SyncHttpClient,
    client_id: &str,
    secret: &str,
    cancelled: &AtomicBool,
    open: impl FnOnce(&str) -> Result<()>,
) -> Result<BasicTokenResponse> {
    let callback = Callback::bind()?;
    let client = client(client_id, secret)?.set_redirect_uri(callback.redirect()?);
    let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
    let (url, state) = client
        .authorize_url(CsrfToken::new_random)
        .add_scope(Scope::new("openid".into()))
        .add_scope(Scope::new("email".into()))
        .add_scope(Scope::new(EVENTS.into()))
        .add_extra_param("access_type", "offline")
        .add_extra_param("prompt", "consent")
        .set_pkce_challenge(challenge)
        .url();
    ensure!(
        !cancelled.load(Ordering::Relaxed),
        "Google sign-in cancelled"
    );
    open(url.as_str())?;
    let code = callback.wait(&state, cancelled, Duration::from_secs(300))?;
    ensure!(
        !cancelled.load(Ordering::Relaxed),
        "Google sign-in cancelled"
    );
    client
        .exchange_code(code)
        .set_pkce_verifier(verifier)
        .request(http)
        .map_err(safe_error)
}

pub(super) fn refresh(
    http: &impl SyncHttpClient,
    id: &str,
    secret: &str,
    token: &str,
) -> Result<BasicTokenResponse> {
    client(id, secret)?
        .exchange_refresh_token(&RefreshToken::new(token.into()))
        .request(http)
        .map_err(safe_error)
}

#[derive(Debug, thiserror::Error)]
#[error("Google authorisation expired or was revoked. Reconnect your account.")]
pub(super) struct InvalidGrant;

// Provider descriptions, redirect URLs and raw response bodies can contain
// secrets. Only fixed local messages may reach UI, sync history or logs.
fn safe_error<E: std::error::Error + 'static>(error: BasicRequestTokenError<E>) -> anyhow::Error {
    match error {
        RequestTokenError::ServerResponse(response) => match response.error() {
            BasicErrorResponseType::InvalidGrant => InvalidGrant.into(),
            BasicErrorResponseType::InvalidClient | BasicErrorResponseType::InvalidRequest =>
                anyhow!("Check the Desktop app client ID and client secret in Google Cloud, then reconnect."),
            _ => anyhow!("Google rejected the request. Check Calendar access and reconnect."),
        },
        _ => anyhow!("Could not complete the Google token request. Check your connection and retry."),
    }
}

pub(super) fn email(http: &Client, token: &str) -> Result<String> {
    #[derive(Deserialize)]
    struct UserInfo {
        email: String,
        email_verified: bool,
    }
    let response = http
        .get(USERINFO)
        .bearer_auth(token)
        .send()
        .map_err(|_| anyhow!("Could not contact Google to confirm your account"))?;
    if !response.status().is_success() {
        bail!("Google could not confirm the account. Allow access to your email address.");
    }
    let info: UserInfo = response
        .json()
        .ok()
        .context("Google did not return account details")?;
    ensure!(
        info.email_verified && !info.email.trim().is_empty(),
        "Google did not confirm your email address"
    );
    Ok(info.email)
}
