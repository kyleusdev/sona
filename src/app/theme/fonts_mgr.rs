use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use iced::font;

/// Embedded free SIL OFL Cyrillic rounded grotesque (`Nunito`, closest open-source visual twin
/// to Apple SF Pro Rounded with full Cyrillic coverage across Regular / Medium / SemiBold / Bold).
pub const NUNITO_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Nunito-Regular.ttf");
pub const NUNITO_MEDIUM: &[u8] = include_bytes!("../../../assets/fonts/Nunito-Medium.ttf");
pub const NUNITO_SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Nunito-SemiBold.ttf");
pub const NUNITO_BOLD: &[u8] = include_bytes!("../../../assets/fonts/Nunito-Bold.ttf");

/// Embedded free SIL OFL Cyrillic pixel font (`Pixelify Sans`).
pub const PIXELIFY_REGULAR: &[u8] =
    include_bytes!("../../../assets/fonts/PixelifySans-Regular.ttf");

/// Maximum allowed custom font file size (20 MB).
pub const MAX_FONT_BYTES: usize = 20 * 1024 * 1024;

static INTERNED_FAMILIES: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
static LOADED_CUSTOM_FONTS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

/// Interns a dynamic font family name into a `&'static str` for `iced::font::Family::Name`.
pub fn intern_family_name(name: &str) -> font::Family {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("Inter") {
        return font::Family::Name("Inter");
    }
    if trimmed.eq_ignore_ascii_case("Nunito") {
        return font::Family::Name("Nunito");
    }
    if trimmed.eq_ignore_ascii_case("Pixelify Sans") {
        return font::Family::Name("Pixelify Sans");
    }
    let set = INTERNED_FAMILIES.get_or_init(|| Mutex::new(HashSet::new()));
    if let Ok(mut guard) = set.lock() {
        if let Some(&existing) = guard.get(trimmed) {
            return font::Family::Name(existing);
        }
        let leaked: &'static str = Box::leak(trimmed.to_owned().into_boxed_str());
        guard.insert(leaked);
        return font::Family::Name(leaked);
    }
    font::Family::Name("Inter")
}

/// Enumerates installed OS font families directly from Iced's internal `fontdb` database
/// (zero extra dependencies, zero Windows registry mismatches).
pub fn enumerate_system_font_families() -> Vec<String> {
    let mut families = std::collections::BTreeSet::new();
    if let Ok(mut fs) = iced::advanced::graphics::text::font_system().write() {
        for face in fs.raw().db().faces() {
            if let Some((name, _lang)) = face.families.first()
                && !name.is_empty()
                && name != "Iced-Icons"
            {
                families.insert(name.clone());
            }
        }
    }
    families.into_iter().collect()
}

/// Extracts the exact TrueType/OpenType family name from raw `.ttf`/`.otf` bytes using `fontdb`.
pub fn extract_font_family_name(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() || bytes.len() > MAX_FONT_BYTES {
        return None;
    }
    let mut tmp = iced::advanced::graphics::text::cosmic_text::fontdb::Database::new();
    let ids = tmp.load_font_source(
        iced::advanced::graphics::text::cosmic_text::fontdb::Source::Binary(Arc::new(
            bytes.to_vec(),
        )),
    );
    ids.iter()
        .filter_map(|&id| tmp.face(id))
        .find_map(|f| f.families.first().map(|(n, _)| n.clone()))
}

/// Copies a user `.ttf`/`.otf` font safely into `%APPDATA%\Sona\fonts\` and returns
/// `(stored_filename, extracted_family_name, font_bytes_to_load)`.
pub fn import_custom_font_file(
    source_path: &Path,
    fonts_dir: &Path,
) -> Result<(String, String, Vec<u8>), String> {
    let ext = source_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(ext.as_str(), "ttf" | "otf" | "ttc") {
        return Err("Only .ttf, .otf, and .ttc fonts are supported.".to_owned());
    }
    let meta = std::fs::metadata(source_path).map_err(|e| format!("Cannot read font: {e}"))?;
    if meta.len() as usize > MAX_FONT_BYTES {
        return Err("Font file exceeds 20 MB limit.".to_owned());
    }
    let bytes = std::fs::read(source_path).map_err(|e| format!("Read failed: {e}"))?;
    let family = extract_font_family_name(&bytes)
        .ok_or_else(|| "Invalid or unreadable font file.".to_owned())?;

    let stem: String = source_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("custom_font")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(40)
        .collect();
    let safe_stem = if stem.is_empty() {
        "custom_font".to_owned()
    } else {
        stem
    };
    let filename = format!("{safe_stem}.{ext}");
    let _ = std::fs::create_dir_all(fonts_dir);
    let dest = fonts_dir.join(&filename);
    std::fs::write(&dest, &bytes).map_err(|e| format!("Failed to save font: {e}"))?;
    Ok((filename, family, bytes))
}

/// Returns `true` if `key` has not yet been loaded into Iced's runtime `FontSystem`, marking it loaded.
pub fn mark_font_loaded_once(key: &str) -> bool {
    let set = LOADED_CUSTOM_FONTS.get_or_init(|| Mutex::new(HashSet::new()));
    if let Ok(mut guard) = set.lock() {
        return guard.insert(key.to_owned());
    }
    true
}

/// Resolves a stored single-segment font filename strictly inside `fonts_dir` (blocks traversal).
pub fn safe_font_path(fonts_dir: &Path, filename: &str) -> Option<PathBuf> {
    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
        || filename.contains(':')
    {
        return None;
    }
    let p = fonts_dir.join(filename);
    p.is_file().then_some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_pixel_font_extracts_valid_family_name() {
        let fam = extract_font_family_name(PIXELIFY_REGULAR)
            .expect("bundled Pixelify Sans should parse cleanly");
        assert!(
            fam.to_lowercase().contains("pixelify") || fam.to_lowercase().contains("press"),
            "unexpected pixel font family: {fam}"
        );
    }

    #[test]
    fn bundled_nunito_bold_extracts_valid_family_name() {
        let fam = extract_font_family_name(NUNITO_BOLD)
            .expect("bundled Nunito Bold should parse cleanly");
        assert_eq!(fam, "Nunito");
    }

    #[test]
    fn safe_font_path_rejects_traversal() {
        let dir = std::env::temp_dir();
        assert!(safe_font_path(&dir, "../evil.ttf").is_none());
        assert!(safe_font_path(&dir, "C:\\Windows\\Fonts\\arial.ttf").is_none());
        assert!(safe_font_path(&dir, "sub/font.ttf").is_none());
    }
}
