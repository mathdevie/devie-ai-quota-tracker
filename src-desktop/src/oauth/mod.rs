//! Provider sign-in flows.
//!
//! The flows follow the public clients used by the official CLIs, which is
//! also what 9router does:
//! - Claude: authorization code with PKCE, callback on `localhost:54545`.
//! - Codex: authorization code with PKCE, callback on `localhost:1455`.
//! - Antigravity: authorization code with a dynamic loopback callback, or
//!   no sign-in at all when the Antigravity CLI already holds the account.
//! - Gemini CLI: authorization code with a dynamic loopback callback.
//! - GitHub Copilot: device code flow.
//! - Cursor: PKCE deep link, polled on `api2.cursor.sh` (no callback port).

pub mod antigravity;
pub mod antigravity_cli;
pub mod callback;
pub mod claude;
pub mod codex;
pub mod copilot;
pub mod cursor;
mod error;
pub mod gemini;
mod sessions;
pub use error::{ErrorKind, ProviderError};
pub use sessions::LoginSessions;

use std::{sync::atomic::Ordering, time::Duration};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::Serialize;
use sha2::{Digest, Sha256};

use std::path::Path;

use crate::{
    credentials::{self, Credentials},
    model::{NewConnection, Provider, ProviderConnection, QuotaReading, RemoteIdentity},
};

pub const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);
pub const USER_AGENT: &str = "devie-quota/0.2";

/// Data the interface needs to guide the user through a sign-in.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginStart {
    pub session_id: String,
    pub provider: Provider,
    /// The page the browser opened.
    pub url: String,
    /// Device flow only: the code the user types on the provider page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_code: Option<String>,
    /// True when the user can paste an authorization code by hand.
    pub accepts_manual_code: bool,
    /// Claude only: the same sign-in on a page that shows a code to paste.
    /// Equal to `url` when the callback port was busy and no redirect can arrive.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manual_url: Option<String>,
}

/// The result of a completed sign-in, before the connection exists.
#[derive(Clone, Debug)]
pub struct LoginOutcome {
    pub credentials: Credentials,
    pub identity: RemoteIdentity,
    /// Stable per-account key, such as an account id or a login name.
    pub account_key: String,
}

/// A failed sign-in: a sentence for the user, plus a stage and a reason that
/// anonymous telemetry may carry. The message may name an account and stays local.
#[derive(Clone, Debug, PartialEq)]
pub struct LoginError {
    /// `start`, `authorize`, `exchange`, `profile`, or `save`.
    pub stage: &'static str,
    pub reason: &'static str,
    pub message: String,
}

impl LoginError {
    pub fn new(stage: &'static str, reason: &'static str, message: impl Into<String>) -> Self {
        Self {
            stage,
            reason,
            message: message.into(),
        }
    }

    pub fn state_mismatch() -> Self {
        Self::new(
            "authorize",
            "state_mismatch",
            "The sign-in response does not match this session. Start again.",
        )
    }

    pub fn cancelled() -> Self {
        Self::new("authorize", "cancelled", "The sign-in was cancelled.")
    }

    /// The account lookup right after the token exchange failed.
    pub fn profile(error: ProviderError) -> Self {
        Self {
            stage: "profile",
            ..error.into()
        }
    }
}

impl From<ProviderError> for LoginError {
    fn from(error: ProviderError) -> Self {
        let reason = match error.kind {
            ErrorKind::AccessExpired => "unauthorized",
            ErrorKind::NeedsLogin => "invalid_grant",
            ErrorKind::Forbidden => "forbidden",
            ErrorKind::RateLimited => "rate_limited",
            ErrorKind::Transport => "network",
            ErrorKind::InvalidResponse => "invalid_response",
            ErrorKind::Other => "other",
        };
        let message = match error.kind {
            // At sign-in, `invalid_grant` means the authorization code, not a saved login.
            ErrorKind::NeedsLogin => {
                "The sign-in code expired or was already used. Start the sign-in again.".into()
            }
            _ => error.message,
        };
        Self::new("exchange", reason, message)
    }
}

impl From<String> for LoginError {
    fn from(message: String) -> Self {
        Self::new("exchange", "other", message)
    }
}

impl From<LoginError> for String {
    fn from(error: LoginError) -> Self {
        error.message
    }
}

#[derive(Clone, Debug)]
pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
    pub state: String,
}

pub fn pkce() -> Pkce {
    let verifier = random_token(32);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    Pkce {
        verifier,
        challenge,
        state: random_token(32),
    }
}

pub fn random_token(bytes: usize) -> String {
    let mut buffer = vec![0u8; bytes];
    rand::fill(&mut buffer[..]);
    URL_SAFE_NO_PAD.encode(buffer)
}

/// One in-progress sign-in.
pub struct PendingLogin {
    pub provider: Provider,
    pub pkce: Option<Pkce>,
    pub redirect_uri: String,
    pub callback: Option<callback::CallbackServer>,
    pub device: Option<copilot::DeviceCode>,
    pub cursor: Option<cursor::DeepLogin>,
}

/// Starts a sign-in: opens the browser and returns what the interface shows.
pub async fn start(
    client: &reqwest::Client,
    provider: Provider,
) -> Result<(LoginStart, PendingLogin), LoginError> {
    let session_id = random_token(16);
    match provider {
        Provider::Claude => {
            let pair = pkce();
            let redirect_uri = claude::redirect_uri();
            let manual_url = claude::authorize_url(&pair, claude::MANUAL_REDIRECT_URI);
            // Claude Code may hold the port for its own sign-in. The code page
            // still works without it.
            let server = callback::CallbackServer::start(
                claude::CALLBACK_PORT,
                claude::CALLBACK_PATH,
                &pair.state,
            )
            .ok();
            let url = match server {
                Some(_) => claude::authorize_url(&pair, &redirect_uri),
                None => manual_url.clone(),
            };
            open_browser(&url)?;
            Ok((
                LoginStart {
                    session_id,
                    provider: provider.clone(),
                    url,
                    user_code: None,
                    accepts_manual_code: true,
                    manual_url: Some(manual_url),
                },
                PendingLogin {
                    provider,
                    pkce: Some(pair),
                    redirect_uri,
                    callback: server,
                    device: None,
                    cursor: None,
                },
            ))
        }
        Provider::Codex => {
            let pair = pkce();
            let redirect_uri = codex::redirect_uri();
            let url = codex::authorize_url(&pair, &redirect_uri);
            let server = callback::CallbackServer::start(
                codex::CALLBACK_PORT,
                codex::CALLBACK_PATH,
                &pair.state,
            )?;
            open_browser(&url)?;
            Ok((
                LoginStart {
                    session_id,
                    provider: provider.clone(),
                    url,
                    user_code: None,
                    accepts_manual_code: false,
                    manual_url: None,
                },
                PendingLogin {
                    provider,
                    pkce: Some(pair),
                    redirect_uri,
                    callback: Some(server),
                    device: None,
                    cursor: None,
                },
            ))
        }
        Provider::Gemini | Provider::Antigravity => {
            let pair = pkce();
            let (path, redirect, authorize): (&str, fn(u16) -> String, fn(&Pkce, &str) -> String) =
                if provider == Provider::Antigravity {
                    (
                        antigravity::CALLBACK_PATH,
                        antigravity::redirect_uri,
                        antigravity::authorize_url,
                    )
                } else {
                    (
                        gemini::CALLBACK_PATH,
                        gemini::redirect_uri,
                        gemini::authorize_url,
                    )
                };
            let server = callback::CallbackServer::start(0, path, &pair.state)?;
            let redirect_uri = redirect(server.port());
            let url = authorize(&pair, &redirect_uri);
            open_browser(&url)?;
            Ok((
                LoginStart {
                    session_id,
                    provider: provider.clone(),
                    url,
                    user_code: None,
                    accepts_manual_code: false,
                    manual_url: None,
                },
                PendingLogin {
                    provider,
                    pkce: Some(pair),
                    redirect_uri,
                    callback: Some(server),
                    device: None,
                    cursor: None,
                },
            ))
        }
        Provider::Copilot => {
            let device = copilot::request_device_code(client)
                .await
                .map_err(|message| LoginError::new("start", "device_code", message))?;
            open_browser(&device.verification_uri)?;
            Ok((
                LoginStart {
                    session_id,
                    provider: provider.clone(),
                    url: device.verification_uri.clone(),
                    user_code: Some(device.user_code.clone()),
                    accepts_manual_code: false,
                    manual_url: None,
                },
                PendingLogin {
                    provider,
                    pkce: None,
                    redirect_uri: String::new(),
                    callback: None,
                    device: Some(device),
                    cursor: None,
                },
            ))
        }
        Provider::Cursor => {
            let login = cursor::deep_login(pkce());
            let url = cursor::authorize_url(&login);
            open_browser(&url)?;
            Ok((
                LoginStart {
                    session_id,
                    provider: provider.clone(),
                    url,
                    user_code: None,
                    accepts_manual_code: false,
                    manual_url: None,
                },
                PendingLogin {
                    provider,
                    pkce: None,
                    redirect_uri: String::new(),
                    callback: None,
                    device: None,
                    cursor: Some(login),
                },
            ))
        }
    }
}

/// Finishes a sign-in with a pasted `manual_code`, else waits for the browser
/// redirect or the device approval.
pub async fn finish(
    client: &reqwest::Client,
    login: PendingLogin,
    manual_code: tokio::sync::oneshot::Receiver<String>,
) -> Result<LoginOutcome, LoginError> {
    let authorize = |message: String| LoginError::new("authorize", "other", message);
    match login.provider {
        Provider::Copilot => {
            let device = login.device.ok_or_else(invalid_session)?;
            copilot::wait_for_approval(client, &device)
                .await
                .map_err(authorize)
        }
        Provider::Cursor => {
            let login = login.cursor.ok_or_else(invalid_session)?;
            cursor::wait_for_login(client, &login)
                .await
                .map_err(authorize)
        }
        Provider::Claude | Provider::Codex | Provider::Gemini | Provider::Antigravity => {
            let pair = login.pkce.ok_or_else(invalid_session)?;
            let accepts_manual = login.provider == Provider::Claude;
            let (code, state, redirect_uri) =
                match wait_for_code(login.callback, manual_code, accepts_manual).await? {
                    Received::Pasted(input) => claude::pasted_code(&input),
                    Received::Redirect(params) => {
                        if let Some(error) = params.error {
                            return Err(LoginError::new(
                                "authorize",
                                "refused",
                                format!("The provider refused the sign-in: {error}"),
                            ));
                        }
                        let code = params.code.ok_or_else(|| {
                            LoginError::new(
                                "authorize",
                                "no_code",
                                "The provider returned no code.",
                            )
                        })?;
                        let state = params.state.ok_or_else(LoginError::state_mismatch)?;
                        (code, Some(state), login.redirect_uri)
                    }
                };
            let state = state.as_deref();
            match login.provider {
                Provider::Claude => {
                    claude::exchange(client, &pair, &redirect_uri, &code, state).await
                }
                Provider::Codex => {
                    codex::exchange(client, &pair, &redirect_uri, &code, state).await
                }
                Provider::Gemini => {
                    gemini::exchange(client, &pair, &redirect_uri, &code, state).await
                }
                Provider::Antigravity => {
                    antigravity::exchange(client, &pair, &redirect_uri, &code, state).await
                }
                Provider::Copilot | Provider::Cursor => unreachable!(),
            }
        }
    }
}

fn invalid_session() -> LoginError {
    LoginError::new(
        "start",
        "invalid_session",
        "The sign-in session is invalid.",
    )
}

enum Received {
    Redirect(callback::CallbackParams),
    Pasted(String),
}

/// Waits for the browser redirect or, when accepted, a pasted code, whichever
/// comes first. Without a callback server only a pasted code can arrive.
async fn wait_for_code(
    server: Option<callback::CallbackServer>,
    mut manual_code: tokio::sync::oneshot::Receiver<String>,
    accepts_manual: bool,
) -> Result<Received, LoginError> {
    let ended = || LoginError::new("authorize", "cancelled", "The sign-in session ended.");
    let late = || {
        LoginError::new(
            "authorize",
            "timeout",
            "The sign-in did not finish in time. Start the sign-in again.",
        )
    };
    let Some(server) = server else {
        if !accepts_manual {
            return Err(invalid_session());
        }
        return match tokio::time::timeout(LOGIN_TIMEOUT, manual_code).await {
            Ok(code) => code.map(Received::Pasted).map_err(|_| ended()),
            Err(_) => Err(late()),
        };
    };
    let stop = server.stop_handle();
    let callback = tauri::async_runtime::spawn_blocking(move || server.wait(LOGIN_TIMEOUT));
    tokio::pin!(callback);
    tokio::select! {
        code = &mut manual_code, if accepts_manual => {
            stop.store(true, Ordering::Relaxed);
            code.map(Received::Pasted).map_err(|_| ended())
        }
        params = &mut callback => params
            .map_err(|_| LoginError::new("authorize", "other", "The sign-in stopped early."))?
            .map(Received::Redirect)
            .ok_or_else(late),
    }
}

/// A stable id for one provider account, the same across sign-ins.
pub fn connection_id(provider: &str, locator: &str) -> String {
    uuid::Uuid::new_v5(
        &uuid::Uuid::NAMESPACE_URL,
        format!("com.devie.quota/{provider}/{locator}").as_bytes(),
    )
    .to_string()
}

/// Builds the connection record for a finished sign-in.
pub fn connection_for(provider: &Provider, outcome: &LoginOutcome) -> NewConnection {
    let provider_name = match provider {
        Provider::Claude => "Claude",
        Provider::Codex => "Codex",
        Provider::Gemini => "Gemini CLI",
        Provider::Antigravity => "Antigravity",
        Provider::Copilot => "Copilot",
        Provider::Cursor => "Cursor",
    };
    let locator = format!("oauth/{}/{}", provider.as_str(), outcome.account_key);
    let who = outcome
        .identity
        .display_name
        .clone()
        .unwrap_or_else(|| "Account".to_string());
    NewConnection {
        id: connection_id(provider.as_str(), &locator),
        provider: provider.clone(),
        label: format!("{provider_name} · {who}"),
        source_locator: locator,
        identity: Some(outcome.identity.clone()),
    }
}

/// Reads the quota for an OAuth connection, renewing tokens when needed.
pub async fn refresh_quota(
    connection: &ProviderConnection,
    app_data_dir: &Path,
    client: &reqwest::Client,
    force: bool,
) -> Result<QuotaReading, ProviderError> {
    // The CLI holds this login; the app has no credentials to load or renew.
    if antigravity_cli::is_cli(connection) {
        return antigravity_cli::usage(connection).await;
    }
    let current = credentials_for_request(connection, app_data_dir, client).await?;
    match read_quota(connection, app_data_dir, client, &current, force).await {
        Err(error)
            if error.kind == ErrorKind::AccessExpired
                && can_renew(&connection.provider, &current) =>
        {
            // The token may have been revoked early. Renew once, then retry.
            let renewed = renew_rejected(connection, app_data_dir, client, &current).await?;
            read_quota(connection, app_data_dir, client, &renewed, force).await
        }
        result => result,
    }
}

/// Loads credentials and renews them before a provider request when required.
pub async fn credentials_for_request(
    connection: &ProviderConnection,
    app_data_dir: &Path,
    client: &reqwest::Client,
) -> Result<Credentials, ProviderError> {
    let lead = match connection.provider {
        Provider::Claude => claude::REFRESH_LEAD,
        Provider::Codex => codex::REFRESH_LEAD,
        Provider::Gemini => gemini::REFRESH_LEAD,
        Provider::Antigravity => antigravity::REFRESH_LEAD,
        Provider::Copilot => chrono::Duration::minutes(5),
        Provider::Cursor => cursor::REFRESH_LEAD,
    };
    credentials::refresh_with(
        app_data_dir,
        &connection.id,
        None,
        |current| {
            can_renew(&connection.provider, current)
                && (current.expires_within(lead)
                    || (connection.provider == Provider::Codex
                        && current
                            .last_refresh_at
                            .is_none_or(|at| chrono::Utc::now() - at >= chrono::Duration::days(8))))
        },
        |current| async move { renew(connection, client, &current).await },
    )
    .await
}

fn can_renew(provider: &Provider, credentials: &Credentials) -> bool {
    *provider != Provider::Cursor
        && credentials
            .refresh_token
            .as_deref()
            .is_some_and(|token| !token.is_empty())
}

/// A competing request may already have replaced the rejected token.
pub async fn renew_rejected(
    connection: &ProviderConnection,
    app_data_dir: &Path,
    client: &reqwest::Client,
    rejected: &Credentials,
) -> Result<Credentials, ProviderError> {
    credentials::refresh_with(
        app_data_dir,
        &connection.id,
        Some(&rejected.access_token),
        |_| true,
        |current| async move { renew(connection, client, &current).await },
    )
    .await
}

async fn renew(
    connection: &ProviderConnection,
    client: &reqwest::Client,
    current: &Credentials,
) -> Result<Credentials, ProviderError> {
    if !can_renew(&connection.provider, current) {
        return Err(ProviderError::needs_login(
            "This login cannot be renewed. Sign in again.",
        ));
    }
    match connection.provider {
        Provider::Claude => claude::refresh_tokens(client, current).await,
        Provider::Codex => codex::refresh_tokens(client, current).await,
        Provider::Gemini => gemini::refresh_tokens(client, current).await,
        Provider::Antigravity => antigravity::refresh_tokens(client, current).await,
        Provider::Copilot => copilot::refresh_tokens(client, current).await,
        Provider::Cursor => Err(ProviderError::needs_login(
            "Cursor tokens do not renew. Sign in again.",
        )),
    }
}

async fn read_quota(
    connection: &ProviderConnection,
    app_data_dir: &Path,
    client: &reqwest::Client,
    current: &Credentials,
    force: bool,
) -> Result<QuotaReading, ProviderError> {
    match connection.provider {
        Provider::Claude => claude::cached_usage(client, &current.access_token, force).await,
        Provider::Codex => codex::usage(client, current).await,
        Provider::Gemini => {
            // Project discovery is a provider request too: keep it inside the
            // same one-refresh retry boundary as the quota request.
            let current =
                credentials::project_with(app_data_dir, &connection.id, |current| async move {
                    gemini::resolve_project(client, &current.access_token).await
                })
                .await?;
            gemini::usage(client, &current).await
        }
        Provider::Antigravity => antigravity::usage(client, current).await,
        Provider::Copilot => {
            let login = connection
                .identity
                .as_ref()
                .and_then(|identity| identity.provider_user_id.as_deref())
                .unwrap_or("github");
            copilot::usage(client, current, login).await
        }
        Provider::Cursor => cursor::usage(client, current).await,
    }
}

fn open_browser(url: &str) -> Result<(), LoginError> {
    open::that_detached(url)
        .map_err(|_| LoginError::new("start", "browser", "The browser could not open."))
}

pub fn decode_jwt_claims(token: &str) -> Option<serde_json::Value> {
    let payload = token.split('.').nth(1)?;
    let bytes = URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Turns an HTTP error body into a short user-facing sentence.
pub fn describe_http_failure(provider: &str, status: reqwest::StatusCode, body: &str) -> String {
    let detail = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|json| {
            ["error_description", "message", "error"]
                .iter()
                .find_map(|key| {
                    json.get(*key).and_then(|value| {
                        value
                            .as_str()
                            .map(str::to_string)
                            .or_else(|| value.get("message")?.as_str().map(str::to_string))
                    })
                })
        })
        .unwrap_or_else(|| body.chars().take(120).collect());
    if detail.trim().is_empty() {
        format!("{provider} returned HTTP {}.", status.as_u16())
    } else {
        format!("{provider} returned HTTP {}: {detail}", status.as_u16())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenge_matches_rfc_7636() {
        let pair = pkce();
        assert_eq!(pair.verifier.len(), 43);
        let expected = URL_SAFE_NO_PAD.encode(Sha256::digest(pair.verifier.as_bytes()));
        assert_eq!(pair.challenge, expected);
        assert_ne!(pair.state, pair.verifier);
    }

    #[test]
    fn decodes_jwt_claims() {
        let claims = URL_SAFE_NO_PAD.encode(br#"{"email":"a@b.c"}"#);
        let token = format!("eyJhbGciOiJub25lIn0.{claims}.sig");
        assert_eq!(
            decode_jwt_claims(&token).and_then(|json| json["email"].as_str().map(str::to_string)),
            Some("a@b.c".into())
        );
    }
}
