use std::collections::HashMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::audio::commands::{ReverbPreset, SpatialMode, sanitize_playback_speed};
use crate::audio::eq::{EQ_BAND_COUNT, EqPreset, sanitize_eq_bands, sanitize_preamp_db};

/// Maximum number of per-track remembered sound profiles persisted on disk (LRU bounded).
pub const MAX_REMEMBERED_TRACK_PROFILES: usize = 2000;

/// Snapshot of Speed + 10-band EQ + Space (8D/16D + Reverb) remembered for one track.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackSoundProfile {
    pub speed: f32,
    pub eq_enabled: bool,
    pub eq_preset: EqPreset,
    pub eq_bands: [f32; EQ_BAND_COUNT],
    pub preamp_db: f32,
    pub spatial: SpatialMode,
    pub reverb: ReverbPreset,
    pub updated_at: u64,
}

impl Default for TrackSoundProfile {
    fn default() -> Self {
        Self {
            speed: 1.0,
            eq_enabled: false,
            eq_preset: EqPreset::Flat,
            eq_bands: [0.0; EQ_BAND_COUNT],
            preamp_db: 0.0,
            spatial: SpatialMode::Off,
            reverb: ReverbPreset::Off,
            updated_at: 0,
        }
    }
}

impl TrackSoundProfile {
    pub fn sanitized(mut self) -> Self {
        self.speed = sanitize_playback_speed(self.speed);
        sanitize_eq_bands(&mut self.eq_bands);
        self.preamp_db = sanitize_preamp_db(self.preamp_db);
        self
    }
}

/// Persistent bounded LRU store of per-track sound profiles (`%APPDATA%\Sona\data\track_sound.json`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackSoundStore {
    pub profiles: HashMap<String, TrackSoundProfile>,
}

impl TrackSoundStore {
    pub fn load_from(path: &Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        let mut parsed: Self = serde_json::from_str(&raw).unwrap_or_default();
        for profile in parsed.profiles.values_mut() {
            *profile = profile.clone().sanitized();
        }
        parsed.enforce_cap();
        parsed
    }

    pub fn load_or_default() -> Self {
        crate::storage::config::SonaPaths::default_root()
            .map(|p| Self::load_from(&p.track_sound_file()))
            .unwrap_or_default()
    }

    pub fn get(&self, track_id: &str) -> Option<&TrackSoundProfile> {
        self.profiles.get(track_id)
    }

    pub fn contains(&self, track_id: &str) -> bool {
        self.profiles.contains_key(track_id)
    }

    pub fn upsert(&mut self, track_id: String, mut profile: TrackSoundProfile) {
        if track_id.is_empty() {
            return;
        }
        profile.updated_at = now_unix_secs();
        self.profiles.insert(track_id, profile.sanitized());
        self.enforce_cap();
    }

    pub fn remove(&mut self, track_id: &str) -> bool {
        self.profiles.remove(track_id).is_some()
    }

    fn enforce_cap(&mut self) {
        if self.profiles.len() <= MAX_REMEMBERED_TRACK_PROFILES {
            return;
        }
        let mut entries: Vec<(String, u64)> = self
            .profiles
            .iter()
            .map(|(k, v)| (k.clone(), v.updated_at))
            .collect();
        entries.sort_by_key(|(_, ts)| *ts);
        let overflow = self.profiles.len() - MAX_REMEMBERED_TRACK_PROFILES;
        for (key, _) in entries.into_iter().take(overflow) {
            self.profiles.remove(&key);
        }
    }

    pub fn save_to(&self, path: &Path) {
        if let Ok(json) = serde_json::to_string_pretty(self)
            && let Err(err) =
                crate::storage::atomic::write_atomic_with_backup(path, json.as_bytes())
        {
            tracing::warn!(error = %err, path = %path.display(), "Failed to persist track_sound.json");
        }
    }

    pub fn save_in_background(&self) {
        use std::sync::Mutex;
        use std::sync::atomic::{AtomicU64, Ordering};

        static TRACK_SOUND_SAVE_LOCK: Mutex<()> = Mutex::new(());
        static TRACK_SOUND_SAVE_SEQ: AtomicU64 = AtomicU64::new(0);

        let cloned = self.clone();
        if let Some(path) =
            crate::storage::config::SonaPaths::default_root().map(|p| p.track_sound_file())
        {
            let sequence = TRACK_SOUND_SAVE_SEQ
                .fetch_add(1, Ordering::SeqCst)
                .wrapping_add(1);
            tokio::task::spawn_blocking(move || {
                let Ok(json) = serde_json::to_string_pretty(&cloned) else {
                    return;
                };
                if let Err(err) = crate::storage::atomic::write_atomic_serialized(
                    &TRACK_SOUND_SAVE_LOCK,
                    &TRACK_SOUND_SAVE_SEQ,
                    sequence,
                    &path,
                    json.as_bytes(),
                ) {
                    tracing::warn!(error = %err, "Failed to persist track_sound.json");
                }
            });
        }
    }
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_sound_store_roundtrips_and_sanitizes() {
        let tmp_dir = std::env::temp_dir().join("sona_track_sound_test");
        let path = tmp_dir.join("track_sound.json");
        let _ = std::fs::remove_file(&path);

        let mut store = TrackSoundStore::default();
        store.upsert(
            "trk_1".to_owned(),
            TrackSoundProfile {
                speed: 0.85,
                eq_enabled: true,
                eq_preset: EqPreset::BassBoost,
                eq_bands: [5.5, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 99.0],
                preamp_db: -2.0,
                spatial: SpatialMode::Audio8D,
                reverb: ReverbPreset::Hall,
                updated_at: 0,
            },
        );
        store.save_to(&path);

        let loaded = TrackSoundStore::load_from(&path);
        let p = loaded.get("trk_1").expect("saved profile should reload");
        assert!((p.speed - 0.85).abs() < 1e-4);
        assert_eq!(p.spatial, SpatialMode::Audio8D);
        assert_eq!(p.reverb, ReverbPreset::Hall);
        assert_eq!(p.eq_bands[9], 12.0); // sanitized max bound
        let _ = std::fs::remove_file(&path);
    }
}
