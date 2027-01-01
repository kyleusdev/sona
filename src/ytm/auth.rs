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
    let looks_netscape = trimmed.starts_with("# Netscape")
        || trimmed
            .lines()
            .any(|l| !l.trim_start().starts_with('#') && l.split('\t').count() >= 7);
    if looks_netscape {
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
        let name: String = name
            .trim()
            .chars()
            .filter(|c| !matches!(c, '\r' | '\n' | '\t'))
            .collect();
        let value: String = value
            .trim()
            .chars()
            .filter(|c| !matches!(c, '\r' | '\n' | '\t'))
            .collect();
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
    let _ = tokio::task::spawn_blocking(move || {
        let _ = crate::storage::atomic::write_atomic_with_backup(&dest, netscape.as_bytes());
    })
    .await;
}

/// Persisted YouTube Music cookie session metadata loaded from RustyPipe's cache or `ytm_cookies.txt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YtmCookieSession {
    pub cookie: String,
    pub session_index: Option<String>,
    pub channel_syncid: Option<String>,
    pub desktop_music_version: Option<String>,
}

/// Loads the active YouTube Music browser cookie session from RustyPipe's cache JSON
/// (falling back to Sona's persisted Netscape `ytm_cookies.txt` if needed).
pub fn load_ytm_cookie_session() -> Option<YtmCookieSession> {
    let paths = SonaPaths::default_root()?;
    let rp_cache = paths.rustypipe_dir().join("rustypipe_cache.json");
    if let Ok(raw) = std::fs::read_to_string(&rp_cache)
        && let Some(session) = parse_rustypipe_cache_cookie(&raw)
    {
        return Some(session);
    }

    let cookies_txt = paths.ytm_cookies_file();
    if let Ok(raw) = std::fs::read_to_string(&cookies_txt) {
        let cookie = netscape_to_cookie_header(&raw);
        if !cookie.is_empty() {
            return Some(YtmCookieSession {
                cookie,
                session_index: Some("0".to_owned()),
                channel_syncid: None,
                desktop_music_version: None,
            });
        }
    }

    None
}

/// Extracts `auth_cookie` and cached `desktop_music` client version from RustyPipe's JSON cache.
pub fn parse_rustypipe_cache_cookie(raw_json: &str) -> Option<YtmCookieSession> {
    #[derive(Deserialize)]
    struct RpCacheRoot {
        #[serde(default)]
        auth_cookie: Option<RpAuthCookie>,
        #[serde(default)]
        clients: std::collections::HashMap<String, RpClientEntry>,
    }
    #[derive(Deserialize)]
    struct RpAuthCookie {
        cookie: String,
        #[serde(default, alias = "account_syncid")]
        channel_syncid: Option<String>,
        #[serde(default)]
        session_index: Option<String>,
    }
    #[derive(Deserialize)]
    struct RpClientEntry {
        #[serde(default)]
        data: Option<RpClientData>,
    }
    #[derive(Deserialize)]
    struct RpClientData {
        #[serde(default)]
        version: Option<String>,
    }

    let parsed: RpCacheRoot = serde_json::from_str(raw_json).ok()?;
    let auth = parsed.auth_cookie?;
    let cookie = auth.cookie.trim().to_owned();
    if cookie.is_empty() {
        return None;
    }
    let desktop_music_version = parsed
        .clients
        .get("desktop_music")
        .and_then(|c| c.data.as_ref())
        .and_then(|d| d.version.clone())
        .filter(|v| !v.trim().is_empty());

    Some(YtmCookieSession {
        cookie,
        session_index: auth.session_index,
        channel_syncid: auth.channel_syncid,
        desktop_music_version,
    })
}

/// Converts Netscape `cookies.txt` lines for `.youtube.com` back into a `Cookie:` HTTP header.
pub fn netscape_to_cookie_header(raw: &str) -> String {
    let mut pairs = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || (trimmed.starts_with('#') && !trimmed.starts_with("#HttpOnly_")) {
            continue;
        }
        let cleaned = trimmed.strip_prefix("#HttpOnly_").unwrap_or(trimmed);
        let cols: Vec<&str> = cleaned.split('\t').collect();
        if cols.len() >= 7 {
            let domain = cols[0].trim();
            if domain.ends_with("youtube.com") {
                let name = cols[5].trim();
                let value = cols[6].trim();
                if !name.is_empty() && !value.is_empty() {
                    pairs.push(format!("{name}={value}"));
                }
            }
        }
    }
    pairs.join("; ")
}

/// Builds a YouTube InnerTube `Authorization: SAPISIDHASH <ts>_<sha1>` header from browser cookies.
pub fn sapisidhash_header(cookie: &str, origin: &str, unix_secs: u64) -> Option<String> {
    let sapisid = extract_cookie_value(cookie, "SAPISID")
        .or_else(|| extract_cookie_value(cookie, "__Secure-3PAPISID"))
        .or_else(|| extract_cookie_value(cookie, "__Secure-1PAPISID"))?;
    let payload = format!("{unix_secs} {sapisid} {origin}");
    let digest = sha1_hex(payload.as_bytes());
    Some(format!("SAPISIDHASH {unix_secs}_{digest}"))
}

fn extract_cookie_value<'a>(cookie: &'a str, key: &str) -> Option<&'a str> {
    cookie.split(';').find_map(|part| {
        let (k, v) = part.trim().split_once('=')?;
        if k.trim() == key {
            let val = v.trim();
            (!val.is_empty()).then_some(val)
        } else {
            None
        }
    })
}

/// Minimal pure-Rust FIPS 180-4 SHA-1 implementation used exclusively for YouTube's `SAPISIDHASH`
/// authentication header (no additional crate dependency needed).
pub fn sha1_hex(data: &[u8]) -> String {
    let mut h0: u32 = 0x6745_2301;
    let mut h1: u32 = 0xEFCD_AB89;
    let mut h2: u32 = 0x98BA_DCFE;
    let mut h3: u32 = 0x1032_5476;
    let mut h4: u32 = 0xC3D2_E1F0;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &word) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }

        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    format!("{h0:08x}{h1:08x}{h2:08x}{h3:08x}{h4:08x}")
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
