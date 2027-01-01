//! Shared serialized atomic persistence helpers and numeric sanitizers.

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result};

static TMP_NONCE: AtomicU64 = AtomicU64::new(1);

/// Clamps `v` into `[min, max]`, returning `default` if `v` is `NaN` or infinite.
#[inline]
pub fn sanitize_f32(v: f32, default: f32, min: f32, max: f32) -> f32 {
    if v.is_finite() {
        v.clamp(min, max)
    } else {
        default
    }
}

/// Deterministic 64-bit FNV-1a hash shared across cache keys.
#[inline]
pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// Atomically writes `bytes` to `path` using a unique per-write temp file and `.bak` safety copy.
///
/// Unlike `remove_file(path); rename(tmp, path)`, if `rename` fails on Windows (e.g., transient AV
/// lock), falls back to overwriting `path` directly while keeping `.bak` intact so user data is
/// never deleted.
pub fn write_atomic_with_backup(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed to create directory {}", parent.display()))?;
    }

    let nonce = TMP_NONCE.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("data.json");
    let tmp_path = path.with_file_name(format!("{file_name}.{}.{nonce}.tmp", std::process::id()));
    std::fs::write(&tmp_path, bytes)
        .with_context(|| format!("failed to write temp file {}", tmp_path.display()))?;

    if path.exists() {
        let bak_path = path.with_file_name(format!("{file_name}.bak"));
        let _ = std::fs::copy(path, &bak_path);
    }

    if let Err(rename_err) = std::fs::rename(&tmp_path, path) {
        let write_fallback = std::fs::write(path, bytes);
        let _ = std::fs::remove_file(&tmp_path);
        write_fallback.with_context(|| {
            format!(
                "failed to atomically replace {} (initial rename error: {rename_err})",
                path.display()
            )
        })?;
    }

    Ok(())
}

/// Serializes concurrent background saves with a per-store mutex and monotonic sequence counter
/// so stale older snapshots never overwrite newer state.
pub fn write_atomic_serialized(
    lock: &Mutex<()>,
    seq_counter: &AtomicU64,
    sequence: u64,
    path: &Path,
    bytes: &[u8],
) -> Result<()> {
    let _guard = lock.lock().unwrap_or_else(|p| p.into_inner());
    if seq_counter.load(Ordering::SeqCst) != sequence {
        return Ok(());
    }
    write_atomic_with_backup(path, bytes)
}
