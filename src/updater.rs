//! Shared GitHub Releases updater used by both the `sona` player (auto-update)
//! and the `sona-setup` native Windows installer.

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

/// Metadata about the latest published GitHub release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    /// Clean semver string without leading `v` (e.g. `"0.2.0"`).
    pub version: String,
    /// Original GitHub tag name (e.g. `"v0.2.0"`).
    pub tag_name: String,
    /// Direct browser download URL for the Windows player executable.
    pub download_url: String,
    /// Asset filename (e.g. `"sona.exe"`).
    pub asset_name: String,
    /// Asset size in bytes (0 if GitHub didn't report it).
    pub asset_size: u64,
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
    Downloading,
    Error(String),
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
        .context("Не удалось инициализировать HTTP-клиент")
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

/// Fetches the latest published release from GitHub (`kyleusdev/sona`).
pub async fn fetch_latest_release() -> Result<ReleaseInfo> {
    let client = build_http_client()?;
    let resp = client
        .get(LATEST_RELEASE_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .context("Не удалось подключиться к GitHub Releases")?;

    let status = resp.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Err(anyhow!(
            "На GitHub ({GITHUB_REPO}) пока нет опубликованных релизов"
        ));
    }
    if !status.is_success() {
        return Err(anyhow!("GitHub API вернул ошибку HTTP {status}"));
    }

    let body = resp
        .text()
        .await
        .context("Не удалось прочитать ответ GitHub API")?;
    let release: GitHubRelease =
        serde_json::from_str(&body).context("Не удалось разобрать JSON ответа GitHub")?;

    let asset = select_player_asset(&release.assets).ok_or_else(|| {
        anyhow!(
            "В релизе {} не найден файл sona.exe для Windows",
            release.tag_name
        )
    })?;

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
            .with_context(|| format!("Не удалось создать папку {}", parent.display()))?;
    }

    let client = build_http_client()?;
    let mut resp = client
        .get(url)
        .send()
        .await
        .context("Ошибка при скачивании файла обновления")?;

    if !resp.status().is_success() {
        return Err(anyhow!(
            "Сервер вернул HTTP {} при скачивании",
            resp.status()
        ));
    }

    let total = resp.content_length().unwrap_or(0);
    let tmp_path = PathBuf::from(format!("{}.part", dest.display()));

    let mut file = tokio::fs::File::create(&tmp_path)
        .await
        .with_context(|| format!("Не удалось создать временный файл {}", tmp_path.display()))?;

    let mut downloaded: u64 = 0;
    while let Some(chunk) = resp
        .chunk()
        .await
        .context("Соединение прервалось во время скачивания")?
    {
        file.write_all(&chunk)
            .await
            .context("Ошибка записи скачанного файла на диск")?;
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        on_progress(downloaded, total);
    }

    file.flush().await?;
    drop(file);

    if dest.exists() {
        let _ = tokio::fs::remove_file(dest).await;
    }
    tokio::fs::rename(&tmp_path, dest)
        .await
        .with_context(|| format!("Не удалось сохранить файл в {}", dest.display()))?;

    Ok(downloaded)
}

/// Downloads the update binary next to the current executable as `sona.exe.new`.
pub async fn download_self_update(release: &ReleaseInfo) -> Result<PathBuf> {
    let current_exe =
        std::env::current_exe().context("Не удалось определить путь к текущему sona.exe")?;
    let parent = current_exe
        .parent()
        .ok_or_else(|| anyhow!("Не удалось определить папку текущего sona.exe"))?;
    let staged_path = parent.join("sona.exe.new");

    download_file_with_progress(&release.download_url, &staged_path, |_, _| {}).await?;
    Ok(staged_path)
}

/// Atomically swaps the running `sona.exe` with `staged_new_exe` and restarts Sona.
///
/// On Windows, a running executable cannot be overwritten directly, but it *can* be
/// renamed to `sona.exe.old` while running; the new binary is then moved into place,
/// launched detached, and the current process exits. On next startup, `cleanup_old_binary()`
/// removes `sona.exe.old`.
pub fn apply_self_update_and_restart(staged_new_exe: &Path) -> Result<()> {
    let current_exe =
        std::env::current_exe().context("Не удалось определить путь к текущему sona.exe")?;
    let old_exe = PathBuf::from(format!("{}.old", current_exe.display()));

    if old_exe.exists() {
        let _ = std::fs::remove_file(&old_exe);
    }

    std::fs::rename(&current_exe, &old_exe)
        .context("Не удалось переместить текущий sona.exe (проверьте права доступа к папке)")?;

    if let Err(err) = std::fs::rename(staged_new_exe, &current_exe) {
        // Roll back so the user is never left without a binary.
        let _ = std::fs::rename(&old_exe, &current_exe);
        return Err(err).context("Не удалось установить новый sona.exe");
    }

    let mut cmd = std::process::Command::new(&current_exe);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        cmd.creation_flags(DETACHED_PROCESS);
    }

    cmd.spawn()
        .context("Обновление установлено, но не удалось перезапустить Sona")?;

    std::process::exit(0);
}

/// Removes leftover `sona.exe.old` / `sona.exe.new` files from a previous self-update.
pub fn cleanup_old_binary() {
    let Ok(current_exe) = std::env::current_exe() else {
        return;
    };
    let old_exe = PathBuf::from(format!("{}.old", current_exe.display()));
    if old_exe.exists() {
        let _ = std::fs::remove_file(&old_exe);
    }
    if let Some(parent) = current_exe.parent() {
        let leftover_new = parent.join("sona.exe.new");
        if leftover_new.exists() {
            let _ = std::fs::remove_file(&leftover_new);
        }
    }
}

/// Formats a byte count into a human-readable MB string (e.g. `"14.2 МБ"`).
pub fn format_bytes_mb(bytes: u64) -> String {
    if bytes == 0 {
        return "—".to_owned();
    }
    let mb = bytes as f64 / (1024.0 * 1024.0);
    format!("{mb:.1} МБ")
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
    fn selects_player_exe_over_setup_exe() {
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
        ];
        let picked = select_player_asset(&assets).unwrap();
        assert_eq!(picked.name, "sona.exe");
    }
}
