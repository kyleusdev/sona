use std::path::{Path, PathBuf};

use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{MetadataOptions, StandardTag};

use crate::storage::image_cache::fnv1a_64;
use crate::ytm::lyrics::{extract_artist_credits, verify_lyrics_match};
use crate::ytm::models::{AlbumRef, ArtistRef, LikeStatus, Track, TrackSource};

/// Audio file extensions supported natively by Sona's Symphonia pipeline (including Lossless
/// FLAC, WAV, ALAC, and AIFF up to 24-bit / 192 kHz).
pub const SUPPORTED_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "wav", "alac", "aiff", "aif", "ogg", "opus", "m4a", "aac", "webm", "mkv", "mp4",
];

/// Returns `true` when `path` uses a natively lossless container/extension.
pub fn is_lossless_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "flac" | "wav" | "alac" | "aiff" | "aif"
            )
        })
}

/// Searches the user's scanned local library for a verified **Lossless** (FLAC/WAV/ALAC/AIFF)
/// file matching `target` by strict artist, normalized title, and duration verification.
///
/// Only returns existing lossless files that pass exact match checks — never substitutes lossy
/// MP3/OGG copies or unrelated songs with similar titles.
pub fn find_matching_local_lossless(target: &Track, local_tracks: &[Track]) -> Option<PathBuf> {
    if local_tracks.is_empty() || matches!(target.source, TrackSource::LocalFile { .. }) {
        return None;
    }

    let allowed_artists = extract_artist_credits(&target.artist_display());
    if allowed_artists.is_empty() {
        return None;
    }

    let mut best: Option<(i64, PathBuf)> = None;

    for candidate in local_tracks {
        let TrackSource::LocalFile { path } = &candidate.source else {
            continue;
        };
        let path_ref = Path::new(path);
        if !is_lossless_extension(path_ref) || !path_ref.is_file() {
            continue;
        }
        let cand_artist = candidate.artist_display();
        if let Some(score) = verify_lyrics_match(
            &allowed_artists,
            &target.title,
            target.duration_secs,
            &cand_artist,
            &candidate.title,
            candidate.duration_secs,
        ) {
            // Prefer higher match confidence; break ties by preferring FLAC/ALAC/WAV cleanly.
            let is_better = best
                .as_ref()
                .is_none_or(|(best_score, _)| score > *best_score);
            if is_better {
                best = Some((score, path_ref.to_path_buf()));
            }
        }
    }

    best.map(|(_, p)| p)
}

const MAX_SCAN_DEPTH: usize = 4;
const MAX_SCAN_TRACKS: usize = 500;

/// Returns `true` when `path` has a supported audio file extension.
pub fn is_supported_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| {
            let lower = ext.to_ascii_lowercase();
            SUPPORTED_EXTENSIONS.contains(&lower.as_str())
        })
        .unwrap_or(false)
}

/// Computes a stable, collision-resistant local track ID (`local:<16-hex-fnv1a>`).
pub fn stable_local_id(path: &Path) -> String {
    let normalized = path
        .canonicalize()
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .to_ascii_lowercase();
    format!("local:{:016x}", fnv1a_64(normalized.as_bytes()))
}

/// Scans either a single audio file or a directory tree (up to depth 4, capped at 500 tracks)
/// and extracts native metadata & duration via Symphonia.
///
/// Must be called from `tokio::task::spawn_blocking` so filesystem & probe I/O never touch the UI thread.
pub fn scan_local_path(raw_path: &str) -> Result<Vec<Track>, String> {
    let trimmed = raw_path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return Err("Enter a local audio file or folder path.".to_owned());
    }

    let path = PathBuf::from(trimmed);
    if !path.exists() {
        return Err(format!("Path does not exist: {}", path.display()));
    }

    if path.is_file() {
        if !is_supported_audio_file(&path) {
            return Err(format!(
                "Unsupported audio format for {}",
                path.file_name().and_then(|n| n.to_str()).unwrap_or("file")
            ));
        }
        return Ok(vec![probe_local_file(&path)?]);
    }

    let mut files = Vec::new();
    collect_audio_files(&path, 0, &mut files);
    files.sort();

    if files.is_empty() {
        return Err(format!(
            "No supported audio files found in {}",
            path.display()
        ));
    }

    let mut tracks = Vec::with_capacity(files.len());
    for file in files {
        match probe_local_file(&file) {
            Ok(track) => tracks.push(track),
            Err(err) => {
                tracing::debug!(path = %file.display(), error = %err, "Skipped unreadable local audio file");
            }
        }
    }

    if tracks.is_empty() {
        return Err(format!(
            "Found audio files in {}, but none could be decoded.",
            path.display()
        ));
    }

    Ok(tracks)
}

/// Probes a single local audio file using Symphonia to extract title, artist, album, and duration,
/// falling back gracefully to filename parsing (`"Artist - Title"`) when container tags are absent.
pub fn probe_local_file(path: &Path) -> Result<Track, String> {
    if !path.is_file() {
        return Err(format!("Local file not found: {}", path.display()));
    }

    let file =
        std::fs::File::open(path).map_err(|e| format!("Could not open {}: {e}", path.display()))?;

    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut probed_title: Option<String> = None;
    let mut probed_artist: Option<String> = None;
    let mut probed_album: Option<String> = None;
    let mut genres = Vec::new();
    let mut duration_secs: Option<u64> = None;

    if let Ok(mut format) = symphonia::default::get_probe().probe(
        &hint,
        mss,
        FormatOptions::default(),
        MetadataOptions::default(),
    ) {
        if let Some(track) = format.default_track(TrackType::Audio)
            && let (Some(tb), Some(dur)) = (track.time_base, track.duration)
            && let Some(time) = tb.calc_duration(dur)
        {
            let (secs, _) = time.parts();
            if secs >= 0 {
                duration_secs = Some(secs as u64);
            }
        }

        if let Some(rev) = format.metadata().current() {
            for tag in &rev.media.tags {
                match &tag.std {
                    Some(StandardTag::Genre(v)) => {
                        for label in v.split(';').map(str::trim).filter(|s| !s.is_empty()) {
                            let label = label.to_lowercase();
                            if genres.len() < 12 && !genres.contains(&label) {
                                genres.push(label);
                            }
                        }
                    }
                    Some(StandardTag::TrackTitle(v)) if probed_title.is_none() => {
                        if !v.trim().is_empty() {
                            probed_title = Some(v.trim().to_owned());
                        }
                    }
                    Some(StandardTag::Artist(v) | StandardTag::AlbumArtist(v))
                        if probed_artist.is_none() =>
                    {
                        if !v.trim().is_empty() {
                            probed_artist = Some(v.trim().to_owned());
                        }
                    }
                    Some(StandardTag::Album(v))
                        if probed_album.is_none() && !v.trim().is_empty() =>
                    {
                        probed_album = Some(v.trim().to_owned());
                    }
                    _ => {}
                }
            }
        }
    }

    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Unknown Track");
    let (fallback_artist, fallback_title) = parse_filename_stem(stem);

    let title = probed_title.unwrap_or(fallback_title);
    let artist_name = probed_artist
        .or(fallback_artist)
        .unwrap_or_else(|| "Local File".to_owned());
    let id = stable_local_id(path);
    let path_str = path.to_string_lossy().into_owned();

    Ok(Track {
        id,
        title,
        artists: vec![ArtistRef {
            id: None,
            name: artist_name,
        }],
        album: probed_album.map(|name| AlbumRef {
            id: String::new(),
            name,
        }),
        duration_secs,
        thumbnails: Vec::new(),
        like_status: LikeStatus::Unknown,
        is_explicit: false,
        genres,
        source: TrackSource::LocalFile { path: path_str },
    })
}

fn collect_audio_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_SCAN_DEPTH || out.len() >= MAX_SCAN_TRACKS {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= MAX_SCAN_TRACKS {
            break;
        }
        let path = entry.path();
        if path.is_dir() {
            collect_audio_files(&path, depth + 1, out);
        } else if path.is_file() && is_supported_audio_file(&path) {
            out.push(path);
        }
    }
}

fn parse_filename_stem(stem: &str) -> (Option<String>, String) {
    if let Some((left, right)) = stem.split_once(" - ") {
        let a = left.trim();
        let t = right.trim();
        if !a.is_empty() && !t.is_empty() {
            return (Some(a.to_owned()), t.to_owned());
        }
    }
    (None, stem.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn write_tiny_wav(path: &Path) {
        let sample_rate: u32 = 44_100;
        let channels: u16 = 2;
        let num_frames: u32 = 44_100; // 1.0s
        let bits: u16 = 16;
        let byte_rate = sample_rate * u32::from(channels) * u32::from(bits / 8);
        let block_align = channels * (bits / 8);
        let data_bytes = num_frames * u32::from(block_align);

        let mut wav = Vec::with_capacity(44 + data_bytes as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&channels.to_le_bytes());
        wav.extend_from_slice(&sample_rate.to_le_bytes());
        wav.extend_from_slice(&byte_rate.to_le_bytes());
        wav.extend_from_slice(&block_align.to_le_bytes());
        wav.extend_from_slice(&bits.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_bytes.to_le_bytes());
        wav.resize(44 + data_bytes as usize, 0);
        std::fs::write(path, wav).expect("write wav");
    }

    #[test]
    fn scans_local_wav_with_stable_id_duration_and_filename_fallback() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("sona_local_{}_{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let wav_path = dir.join("Kavinsky - Nightcall.wav");
        write_tiny_wav(&wav_path);

        let tracks = scan_local_path(&dir.to_string_lossy()).expect("scan should succeed");
        assert_eq!(tracks.len(), 1);
        assert!(tracks[0].id.starts_with("local:"));
        assert_eq!(tracks[0].title, "Nightcall");
        assert_eq!(tracks[0].artist_display(), "Kavinsky");
        assert_eq!(tracks[0].duration_secs, Some(1));
        assert!(matches!(tracks[0].source, TrackSource::LocalFile { .. }));

        // Deterministic ID across re-probes
        assert_eq!(tracks[0].id, stable_local_id(&wav_path));

        // Missing path reports clean error
        assert!(scan_local_path(&dir.join("missing.flac").to_string_lossy()).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
