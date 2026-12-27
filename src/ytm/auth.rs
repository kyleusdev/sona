use std::sync::Arc;

use rustypipe::client::OauthDeviceCode;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::storage::config::SonaPaths;
use crate::ytm::client::YtmClient;

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("Cookie input is empty")]
    EmptyCookies,
    #[error("Authentication failed: {0}")]
    Failed(String),
}

/// Current YouTube Music account authentication state.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AuthStatus {
    #[default]
    SignedOut,
    PendingDeviceCode {
        verification_url: String,
        user_code: String,
    },
    Authenticated {
        account_label: String,
        has_cookies: bool,
    },
}

impl AuthStatus {
    pub fn is_authenticated(&self) -> bool {
        matches!(self, Self::Authenticated { .. })
    }

    pub fn has_library_cookies(&self) -> bool {
        matches!(
            self,
            Self::Authenticated {
                has_cookies: true,
                ..
            }
        )
    }

    pub fn summary(&self) -> String {
        match self {
            Self::SignedOut => "Not signed in".to_owned(),
            Self::PendingDeviceCode { user_code, .. } => {
                format!("Waiting for verification ({user_code})")
            }
            Self::Authenticated {
                account_label,
                has_cookies,
            } => {
                if *has_cookies {
                    format!("Signed in ({account_label})")
                } else {
                    format!("Signed in via OAuth ({account_label})")
                }
            }
        }
    }
}

/// Opaque wrapper around RustyPipe's device code for polling OAuth completion.
#[derive(Clone)]
pub struct PendingOAuthDevice {
    inner: Arc<OauthDeviceCode>,
}

impl std::fmt::Debug for PendingOAuthDevice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PendingOAuthDevice")
            .field("user_code", &self.inner.user_code)
            .field("verification_url", &self.inner.verification_url)
            .finish()
    }
}

impl PendingOAuthDevice {
    pub fn user_code(&self) -> &str {
        &self.inner.user_code
    }

    pub fn verification_url(&self) -> &str {
        &self.inner.verification_url
    }
}

/// Checks whether RustyPipe's persistent storage already holds valid cookies or an OAuth token.
pub async fn restore_session(client: &YtmClient) -> AuthStatus {
    let rp = client.inner();

    if rp.user_auth_check_cookie().await.is_ok() {
        return AuthStatus::Authenticated {
            account_label: "Google Account".to_owned(),
            has_cookies: true,
        };
    }

    if rp.user_auth_check_login().await.is_ok() {
        return AuthStatus::Authenticated {
            account_label: "Google OAuth".to_owned(),
            has_cookies: false,
        };
    }

    AuthStatus::SignedOut
}

/// Imports either a raw browser `Cookie:` header string OR Netscape `cookies.txt` text (or a path
/// to a local `cookies.txt` file) and validates it against YouTube Music.
pub async fn import_cookies(client: &YtmClient, input: &str) -> Result<AuthStatus, AuthError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(AuthError::EmptyCookies);
    }

    let rp = client.inner();

    // If the user pasted a filesystem path to an exported Netscape cookies.txt file, read it off-thread.
    let content = if !trimmed.contains('\n') && std::path::Path::new(trimmed).is_file() {
        tokio::fs::read_to_string(trimmed)
            .await
            .map_err(|err| AuthError::Failed(format!("Could not read cookies file: {err}")))?
    } else {
        trimmed.to_owned()
    };

    let res = if content.contains('\t') || content.starts_with("# Netscape") {
        rp.user_auth_set_cookie_txt(&content).await
    } else {
        // Strip leading "Cookie:" prefix if copied directly from browser DevTools.
        let header = content
            .strip_prefix("Cookie:")
            .or_else(|| content.strip_prefix("cookie:"))
            .unwrap_or(&content)
            .trim();
        rp.user_auth_set_cookie(header).await
    };

    res.map_err(|err| AuthError::Failed(err.to_string()))?;

    // Persist Netscape-format cookies alongside RustyPipe so `yt-dlp` can optionally unlock
    // 256 kbps AAC/Opus streams for YouTube Music Premium accounts.
    persist_ytm_cookies_for_resolver(&content).await;

    Ok(AuthStatus::Authenticated {
        account_label: "Google Account".to_owned(),
        has_cookies: true,
    })
}

/// Returns `true` when Sona has a persisted Netscape `ytm_cookies.txt` file ready for `yt-dlp`.
pub fn has_ytm_cookies_file() -> bool {
    SonaPaths::default_root()
        .map(|p| p.ytm_cookies_file())
        .is_some_and(|p| std::fs::metadata(&p).is_ok_and(|m| m.is_file() && m.len() > 32))
}

/// Converts raw browser `Cookie:` header text into Netscape HTTP Cookie File format for `.youtube.com`.
pub fn cookie_header_to_netscape(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.contains('\t') || trimmed.starts_with("# Netscape") {
        return trimmed.to_owned();
    }
    let header = trimmed
        .strip_prefix("Cookie:")
        .or_else(|| trimmed.strip_prefix("cookie:"))
        .unwrap_or(trimmed)
        .trim();

    let mut out = String::from("# Netscape HTTP Cookie File\n");
    for part in header.split(';') {
        let pair = part.trim();
        let Some((name, value)) = pair.split_once('=') else {
            continue;
        };
        let name = name.trim();
        let value = value.trim();
        if name.is_empty() || value.is_empty() {
            continue;
        }
        // Keep domain scoped to `.youtube.com` so `yt-dlp` sends auth cookies cleanly to music.youtube.com.
        out.push_str(&format!(
            ".youtube.com\tTRUE\t/\tTRUE\t2147483647\t{name}\t{value}\n"
        ));
    }
    out
}

async fn persist_ytm_cookies_for_resolver(content: &str) {
    let Some(paths) = SonaPaths::default_root() else {
        return;
    };
    let dest = paths.ytm_cookies_file();
    let netscape = cookie_header_to_netscape(content);
    if netscape.lines().count() <= 1 {
        return;
    }
    if let Some(parent) = dest.parent() {
        let _ = tokio::fs::create_dir_all(parent).await;
    }
    let tmp = dest.with_extension("txt.tmp");
    if tokio::fs::write(&tmp, netscape).await.is_ok() {
        if tokio::fs::rename(&tmp, &dest).await.is_err() {
            let _ = tokio::fs::remove_file(&dest).await;
            let _ = tokio::fs::rename(&tmp, &dest).await;
        }
    }
}

/// Step 1 of Google OAuth Device Flow: requests a user verification code and URL.
pub async fn begin_oauth_device_flow(client: &YtmClient) -> Result<PendingOAuthDevice, AuthError> {
    let code = client
        .inner()
        .user_auth_get_code()
        .await
        .map_err(|err| AuthError::Failed(err.to_string()))?;

    Ok(PendingOAuthDevice {
        inner: Arc::new(code),
    })
}

/// Step 2 of Google OAuth Device Flow: waits until the user completes verification in their browser.
pub async fn await_oauth_device_login(
    client: &YtmClient,
    device: PendingOAuthDevice,
) -> Result<AuthStatus, AuthError> {
    client
        .inner()
        .user_auth_wait_for_login(&device.inner)
        .await
        .map_err(|err| AuthError::Failed(err.to_string()))?;

    Ok(AuthStatus::Authenticated {
        account_label: "Google OAuth".to_owned(),
        has_cookies: false,
    })
}

/// Clears both saved browser cookies and OAuth tokens from RustyPipe storage.
pub async fn sign_out(client: &YtmClient) -> AuthStatus {
    let rp = client.inner();
    let _ = rp.user_auth_remove_cookie().await;
    let _ = rp.user_auth_logout().await;
    if let Some(paths) = SonaPaths::default_root() {
        let _ = tokio::fs::remove_file(paths.ytm_cookies_file()).await;
    }
    AuthStatus::SignedOut
}
