//! Shared GitHub Releases updater used by both the `sona` player (auto-update)
//! and the `sona-setup` native Windows installer.
//!
//! Includes PE executable validation (`MZ` header + minimum size), optional SHA-256
//! verification against release `SHA256SUMS.txt` assets, live download progress callbacks,
//! race-free `--wait-pid` single-instance relaunch, and Windows Uninstall registry sync.

use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use serde::Deserialize;
use tokio::io::AsyncWriteExt;

/// GitHub repository (`owner/name`) hosting Sona releases.
pub const GITHUB_REPO: &str = "kyleusdev/sona";

/// Current crate version compiled into the binary.
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// GitHub REST API endpoint for the latest published release.
const LATEST_RELEASE_API: &str = "https://api.github.com/repos/kyleusdev/sona/releases/latest";

/// Minimum plausible size for a compiled Windows `sona.exe` binary (512 KiB).
const MIN_PLAYER_EXE_BYTES: u64 = 512 * 1024;

/// Metadata about the latest published GitHub release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    /// Clean semver string without leading `v` (e.g. `"1.0.0"`).
    pub version: String,
    /// Original GitHub tag name (e.g. `"v1.0.0"`).
    pub tag_name: String,
    /// Direct browser download URL for the Windows player executable.
    pub download_url: String,
    /// Asset filename (e.g. `"sona.exe"`).
    pub asset_name: String,
    /// Asset size in bytes (0 if GitHub didn't report it).
    pub asset_size: u64,
    /// Optional direct URL to `SHA256SUMS.txt` / `.sha256` checksum manifest for verification.
    pub checksum_url: Option<String>,
    /// Release notes body (Markdown).
    pub release_notes: String,
    /// Release page URL on GitHub.
    pub html_url: String,
}

/// UI-facing auto-update state stored in `AppState`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(ReleaseInfo),
    Downloading {
        version: String,
        downloaded: u64,
        total: u64,
    },
    Error(String),
}

/// Streaming progress event emitted during self-update or installer download.
#[derive(Debug, Clone)]
pub enum UpdateDownloadEvent {
    Progress { downloaded: u64, total: u64 },
    Verifying,
    Finished(Result<PathBuf, String>),
}

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Debug, Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

/// Builds an HTTP client configured with Sona's User-Agent.
fn build_http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(format!("sona-updater/{CURRENT_VERSION}"))
        .timeout(std::time::Duration::from_secs(300))
        .connect_timeout(std::time::Duration::from_secs(15))
        .build()
        .context("Failed to initialize HTTP client")
}

/// Strips a leading `v`/`V` and parses `major.minor.patch` numeric components.
fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let clean = raw
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()?;
    let mut parts = clean.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

/// Returns `true` if `latest` is strictly newer than `current`.
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

/// Picks the best Windows player `.exe` asset from a GitHub release (skipping setup/uninstaller).
fn select_player_asset(assets: &[GitHubAsset]) -> Option<&GitHubAsset> {
    // 1. Exact match `sona.exe`
    if let Some(exact) = assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("sona.exe"))
    {
        return Some(exact);
    }

    // 2. Any `.exe` containing `sona` that is not a setup/uninstaller
    if let Some(matched) = assets.iter().find(|a| {
        let lower = a.name.to_ascii_lowercase();
        lower.ends_with(".exe")
            && lower.contains("sona")
            && !lower.contains("setup")
            && !lower.contains("install")
            && !lower.contains("uninstall")
    }) {
        return Some(matched);
    }

    // 3. Fallback: any `.exe` that is not setup/uninstall
    assets.iter().find(|a| {
        let lower = a.name.to_ascii_lowercase();
        lower.ends_with(".exe")
            && !lower.contains("setup")
            && !lower.contains("install")
            && !lower.contains("uninstall")
    })
}

/// Picks a checksum manifest asset (`SHA256SUMS.txt`, `checksums.txt`, `sona.exe.sha256`) if published.
fn select_checksum_asset<'a>(
    assets: &'a [GitHubAsset],
    player_asset_name: &str,
) -> Option<&'a GitHubAsset> {
    let specific = format!("{}.sha256", player_asset_name.to_ascii_lowercase());
    assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(&specific))
        .or_else(|| {
            assets.iter().find(|a| {
                let lower = a.name.to_ascii_lowercase();
                lower == "sha256sums.txt"
                    || lower == "sha256sums"
                    || lower == "checksums.txt"
                    || lower.ends_with(".sha256")
                    || lower.ends_with("sha256.txt")
            })
        })
}

/// Fetches the latest published release from GitHub (`kyleusdev/sona`).
pub async fn fetch_latest_release() -> Result<ReleaseInfo> {
    let client = build_http_client()?;
    let resp = client
        .get(LATEST_RELEASE_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .context("Could not connect to GitHub Releases")?;

    let status = resp.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Err(anyhow!(
            "No published releases found on GitHub ({GITHUB_REPO})"
        ));
    }
    if !status.is_success() {
        return Err(anyhow!("GitHub API returned HTTP {status}"));
    }

    let body = resp
        .text()
        .await
        .context("Failed to read GitHub API response")?;
    let release: GitHubRelease =
        serde_json::from_str(&body).context("Failed to parse GitHub Releases JSON")?;

    let asset = select_player_asset(&release.assets).ok_or_else(|| {
        anyhow!(
            "Release {} does not contain a Windows sona.exe asset",
            release.tag_name
        )
    })?;

    let checksum_url =
        select_checksum_asset(&release.assets, &asset.name).map(|a| a.browser_download_url.clone());

    let version = release
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_owned();

    Ok(ReleaseInfo {
        version,
        tag_name: release.tag_name,
        download_url: asset.browser_download_url.clone(),
        asset_name: asset.name.clone(),
        asset_size: asset.size,
        checksum_url,
        release_notes: release.body,
        html_url: release.html_url,
    })
}

/// Checks GitHub for a newer version than `CURRENT_VERSION`.
/// Returns `Ok(Some(release))` if an update is available, `Ok(None)` if already up to date.
pub async fn check_for_update() -> Result<Option<ReleaseInfo>> {
    let latest = fetch_latest_release().await?;
    if is_newer_version(CURRENT_VERSION, &latest.version) {
        Ok(Some(latest))
    } else {
        Ok(None)
    }
}

/// Parses a `sha256sum` / PowerShell checksum file and returns the lowercase 64-hex SHA-256
/// digest matching `asset_name` (or the sole digest if the file contains only one hash).
pub fn parse_sha256_for_asset(manifest: &str, asset_name: &str) -> Option<String> {
    let wanted = asset_name.trim().to_ascii_lowercase();
    let mut single_unnamed_hash: Option<String> = None;
    let mut valid_line_count = 0usize;

    for raw_line in manifest.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(first) = parts.next() else {
            continue;
        };
        if first.len() != 64 || !first.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let hash = first.to_ascii_lowercase();
        valid_line_count += 1;

        if let Some(file_token) = parts.next() {
            let clean_name = file_token
                .trim_start_matches('*')
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(file_token)
                .to_ascii_lowercase();
            if clean_name == wanted {
                return Some(hash);
            }
        } else {
            single_unnamed_hash = Some(hash);
        }
    }

    if valid_line_count == 1 {
        single_unnamed_hash
    } else {
        None
    }
}

/// Verifies a Windows PE `.exe` file on disk (`MZ` header + minimum size).
pub fn validate_windows_pe_file(path: &Path, min_bytes: u64) -> Result<()> {
    let meta = std::fs::metadata(path)
        .with_context(|| format!("Downloaded file missing: {}", path.display()))?;
    if !meta.is_file() || meta.len() < min_bytes {
        return Err(anyhow!(
            "Downloaded binary is incomplete ({} bytes, expected >= {min_bytes})",
            meta.len()
        ));
    }
    let mut file = std::fs::File::open(path)?;
    let mut magic = [0u8; 2];
    file.read_exact(&mut magic)?;
    if &magic != b"MZ" {
        return Err(anyhow!("Downloaded file is not a valid Windows executable"));
    }
    Ok(())
}

/// Verifies `path` against the release's `checksum_url` (`SHA256SUMS.txt`), failing closed
/// whenever a checksum manifest is published or required but missing/mismatched.
pub async fn verify_release_checksum(release: &ReleaseInfo, path: &Path) -> Result<()> {
    let Some(ref checksum_url) = release.checksum_url else {
        return Err(anyhow!(
            "Release {} is missing SHA256SUMS.txt; refusing unverified binary update",
            release.tag_name
        ));
    };

    let client = build_http_client()?;
    let resp = client
        .get(checksum_url)
        .send()
        .await
        .context("Failed to download SHA-256 checksum manifest")?;
    if !resp.status().is_success() {
        return Err(anyhow!(
            "Checksum manifest request failed with HTTP {}",
            resp.status()
        ));
    }
    let manifest = resp.text().await?;
    let Some(expected) = parse_sha256_for_asset(&manifest, &release.asset_name) else {
        return Err(anyhow!(
            "SHA-256 manifest did not contain an entry for {}",
            release.asset_name
        ));
    };

    let path_owned = path.to_path_buf();
    let actual = tokio::task::spawn_blocking(move || sha256_file(&path_owned))
        .await
        .context("Checksum verification worker failed")??;

    if actual != expected {
        return Err(anyhow!(
            "SHA-256 checksum mismatch for {} (expected {expected}, got {actual})",
            release.asset_name
        ));
    }

    tracing::info!(
        asset = %release.asset_name,
        sha256 = %actual,
        "Verified release binary SHA-256 checksum"
    );
    Ok(())
}

/// Downloads `url` to `dest` atomically (via a temporary `.part` file), invoking `on_progress(downloaded, total)`.
pub async fn download_file_with_progress<F>(
    url: &str,
    dest: &Path,
    mut on_progress: F,
) -> Result<u64>
where
    F: FnMut(u64, u64),
{
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .with_context(|| format!("Failed to create directory {}", parent.display()))?;
    }

    let client = build_http_client()?;
    let mut resp = client
        .get(url)
        .send()
        .await
        .context("Failed to download update file")?;

    if !resp.status().is_success() {
        return Err(anyhow!(
            "Server returned HTTP {} while downloading",
            resp.status()
        ));
    }

    let total = resp.content_length().unwrap_or(0);
    let tmp_path = PathBuf::from(format!("{}.part", dest.display()));

    let mut file = tokio::fs::File::create(&tmp_path)
        .await
        .with_context(|| format!("Failed to create temporary file {}", tmp_path.display()))?;

    let mut downloaded: u64 = 0;
    let mut last_reported: u64 = 0;
    let write_res: Result<()> = async {
        while let Some(chunk) = resp
            .chunk()
            .await
            .context("Connection interrupted while downloading")?
        {
            file.write_all(&chunk)
                .await
                .context("Failed writing downloaded file to disk")?;
            downloaded = downloaded.saturating_add(chunk.len() as u64);
            // Throttle UI progress callbacks to ~64 KiB increments so UI stays smooth.
            if downloaded.saturating_sub(last_reported) >= 64 * 1024 || downloaded == total {
                last_reported = downloaded;
                on_progress(downloaded, total);
            }
        }
        file.flush().await?;
        Ok(())
    }
    .await;

    drop(file);
    if let Err(err) = write_res {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(err);
    }
    if total > 0 && downloaded != total {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(anyhow!(
            "Truncated download ({downloaded} of {total} bytes received)"
        ));
    }
    on_progress(downloaded, total.max(downloaded));

    if dest.exists() {
        let _ = tokio::fs::remove_file(dest).await;
    }
    tokio::fs::rename(&tmp_path, dest)
        .await
        .with_context(|| format!("Failed to save downloaded file to {}", dest.display()))?;

    Ok(downloaded)
}

/// Downloads and validates a release binary to `dest` (PE magic + min size + optional SHA-256).
pub async fn download_verified_release_binary<F>(
    release: &ReleaseInfo,
    dest: &Path,
    on_progress: F,
) -> Result<u64>
where
    F: FnMut(u64, u64),
{
    let bytes = download_file_with_progress(&release.download_url, dest, on_progress).await?;

    if let Err(err) = validate_windows_pe_file(dest, MIN_PLAYER_EXE_BYTES) {
        let _ = tokio::fs::remove_file(dest).await;
        return Err(err);
    }

    if let Err(err) = verify_release_checksum(release, dest).await {
        let _ = tokio::fs::remove_file(dest).await;
        return Err(err);
    }

    Ok(bytes)
}

/// Downloads and verifies the update binary next to the current executable as `sona.exe.new`,
/// streaming progress updates via `on_progress(downloaded, total)`.
pub async fn download_self_update_with_progress<F>(
    release: &ReleaseInfo,
    on_progress: F,
) -> Result<PathBuf>
where
    F: FnMut(u64, u64),
{
    let current_exe =
        std::env::current_exe().context("Could not determine path to current sona.exe")?;
    let parent = current_exe
        .parent()
        .ok_or_else(|| anyhow!("Could not determine directory of current sona.exe"))?;
    let staged_path = parent.join("sona.exe.new");

    download_verified_release_binary(release, &staged_path, on_progress).await?;
    Ok(staged_path)
}

/// Downloads and verifies the update binary next to the current executable as `sona.exe.new`.
pub async fn download_self_update(release: &ReleaseInfo) -> Result<PathBuf> {
    download_self_update_with_progress(release, |_, _| {}).await
}

/// Atomically swaps the running `sona.exe` with `staged_new_exe` and restarts Sona.
///
/// Passes `--wait-pid <pid>` so the newly spawned process waits deterministically for this
/// process to exit and release its single-instance lock before acquiring ownership.
pub fn apply_self_update_and_restart(
    staged_new_exe: &Path,
    new_version: Option<&str>,
) -> Result<()> {
    validate_windows_pe_file(staged_new_exe, MIN_PLAYER_EXE_BYTES)?;

    let current_exe =
        std::env::current_exe().context("Could not determine path to current sona.exe")?;
    let old_exe = PathBuf::from(format!("{}.old", current_exe.display()));

    if old_exe.exists() {
        let _ = std::fs::remove_file(&old_exe);
    }

    std::fs::rename(&current_exe, &old_exe).context(
        "Failed to move running sona.exe (check write permissions for the installation folder)",
    )?;

    if let Err(err) = std::fs::rename(staged_new_exe, &current_exe) {
        // Roll back so the user is never left without a binary.
        let _ = std::fs::rename(&old_exe, &current_exe);
        return Err(err).context("Failed to install new sona.exe");
    }

    if let Some(ver) = new_version {
        sync_uninstall_registry_version(ver);
    }

    let mut cmd = std::process::Command::new(&current_exe);
    cmd.args(["--wait-pid", &std::process::id().to_string()]);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        cmd.creation_flags(DETACHED_PROCESS);
    }

    cmd.spawn()
        .context("Update installed, but failed to relaunch Sona")?;

    std::process::exit(0);
}

/// Updates `DisplayVersion` in Windows Apps & Features if Sona was installed via `sona-setup.exe`.
#[cfg(target_os = "windows")]
fn sync_uninstall_registry_version(version: &str) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const UNINSTALL_REG_KEY: &str =
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Sona";

    let exists = std::process::Command::new("reg")
        .args(["query", UNINSTALL_REG_KEY])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());

    if exists {
        let _ = std::process::Command::new("reg")
            .args([
                "add",
                UNINSTALL_REG_KEY,
                "/v",
                "DisplayVersion",
                "/t",
                "REG_SZ",
                "/d",
                version,
                "/f",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

#[cfg(not(target_os = "windows"))]
fn sync_uninstall_registry_version(_version: &str) {}

/// Removes leftover `sona.exe.old` / `sona.exe.new` / `.part` files from a previous self-update.
pub fn cleanup_old_binary() {
    let Ok(current_exe) = std::env::current_exe() else {
        return;
    };
    let old_exe = PathBuf::from(format!("{}.old", current_exe.display()));
    if old_exe.exists() {
        let _ = std::fs::remove_file(&old_exe);
    }
    if let Some(parent) = current_exe.parent() {
        for name in ["sona.exe.new", "sona.exe.new.part"] {
            let p = parent.join(name);
            if p.exists() {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

/// Formats a byte count into a human-readable MB string (e.g. `"14.2 МБ"` / `"14.2 MB"`).
pub fn format_bytes_mb_localized(bytes: u64, english: bool) -> String {
    if bytes == 0 {
        return "—".to_owned();
    }
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if english {
        format!("{mb:.1} MB")
    } else {
        format!("{mb:.1} МБ")
    }
}

/// Formats a byte count into a human-readable MB string (`"14.2 МБ"`).
pub fn format_bytes_mb(bytes: u64) -> String {
    format_bytes_mb_localized(bytes, false)
}

// ============================================================================
// Pure-Rust FIPS 180-4 SHA-256 (zero external crate dependencies)
// ============================================================================

const SHA256_K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_len: u64,
}

impl Sha256 {
    fn new() -> Self {
        Self {
            state: [
                0x6a09_e667,
                0xbb67_ae85,
                0x3c6e_f372,
                0xa54f_f53a,
                0x510e_527f,
                0x9b05_688c,
                0x1f83_d9ab,
                0x5be0_cd19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total_len: 0,
        }
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }

        let next = [a, b, c, d, e, f, g, h];
        for (s, n) in self.state.iter_mut().zip(next) {
            *s = s.wrapping_add(n);
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_len = self.total_len.wrapping_add(data.len() as u64);
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    fn finalize_hex(mut self) -> String {
        let bit_len = self.total_len.wrapping_mul(8);
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            self.buf[self.buf_len..64].fill(0);
            let block = self.buf;
            self.compress(&block);
            self.buf_len = 0;
        }
        self.buf[self.buf_len..56].fill(0);
        self.buf[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let block = self.buf;
        self.compress(&block);

        let mut out = String::with_capacity(64);
        for word in self.state {
            out.push_str(&format!("{word:08x}"));
        }
        out
    }
}

/// Computes the lowercase hex SHA-256 digest of an in-memory byte slice.
pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher.finalize_hex()
}

/// Streams a file on disk through SHA-256 and returns the lowercase 64-char hex digest.
pub fn sha256_file(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path)
        .with_context(|| format!("Failed to open {} for SHA-256 verification", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize_hex())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_v_prefix_and_prerelease() {
        assert!(is_newer_version("0.1.0", "0.2.0"));
        assert!(is_newer_version("0.1.0", "v0.1.1"));
        assert!(is_newer_version("0.9.9", "1.0.0"));
        assert!(!is_newer_version("0.2.0", "0.2.0"));
        assert!(!is_newer_version("0.2.0", "0.1.9"));
        assert!(is_newer_version("0.1.0", "v0.2.0-beta.1"));
    }

    #[test]
    fn selects_player_exe_and_checksum_asset() {
        let assets = vec![
            GitHubAsset {
                name: "sona-setup.exe".into(),
                browser_download_url: "https://example.com/setup.exe".into(),
                size: 100,
            },
            GitHubAsset {
                name: "sona.exe".into(),
                browser_download_url: "https://example.com/sona.exe".into(),
                size: 200,
            },
            GitHubAsset {
                name: "SHA256SUMS.txt".into(),
                browser_download_url: "https://example.com/SHA256SUMS.txt".into(),
                size: 150,
            },
        ];
        let picked = select_player_asset(&assets).unwrap();
        assert_eq!(picked.name, "sona.exe");
        let checksum = select_checksum_asset(&assets, &picked.name).unwrap();
        assert_eq!(checksum.name, "SHA256SUMS.txt");
    }

    #[test]
    fn sha256_matches_nist_standard_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn parses_sha256sums_manifest_formats() {
        let h1 = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let h2 = "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1";
        let manifest = format!("{h1}  sona-setup.exe\n{h2} *target/release/sona.exe\n");
        assert_eq!(
            parse_sha256_for_asset(&manifest, "sona.exe").as_deref(),
            Some(h2)
        );
        assert_eq!(
            parse_sha256_for_asset(&manifest, "sona-setup.exe").as_deref(),
            Some(h1)
        );
        assert_eq!(parse_sha256_for_asset(h2, "sona.exe").as_deref(), Some(h2));
    }
}
