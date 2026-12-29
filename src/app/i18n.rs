//! Lightweight zero-allocation bilingual localization (`Language::Ru` / `Language::En`).

use crate::playlists::store;
use crate::storage::config::Language;
use crate::updater;
use crate::ytm::auth::AuthStatus;

/// Selects the Russian or English string at zero runtime allocation cost.
#[inline]
pub const fn t(lang: Language, ru: &'static str, en: &'static str) -> &'static str {
    match lang {
        Language::Ru => ru,
        Language::En => en,
    }
}

/// Russian plural form selector (`1 трек`, `2 трека`, `5 треков`).
fn ru_plural<'a>(n: usize, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    let mod100 = n % 100;
    let mod10 = n % 10;
    if (11..=14).contains(&mod100) {
        many
    } else if mod10 == 1 {
        one
    } else if (2..=4).contains(&mod10) {
        few
    } else {
        many
    }
}

pub fn tracks_count(lang: Language, n: usize) -> String {
    match lang {
        Language::Ru => format!("{n} {}", ru_plural(n, "трек", "трека", "треков")),
        Language::En => {
            if n == 1 {
                "1 track".to_owned()
            } else {
                format!("{n} tracks")
            }
        }
    }
}

pub fn files_count(lang: Language, n: usize) -> String {
    match lang {
        Language::Ru => format!("{n} {}", ru_plural(n, "файл", "файла", "файлов")),
        Language::En => {
            if n == 1 {
                "1 file".to_owned()
            } else {
                format!("{n} files")
            }
        }
    }
}

pub fn lines_count(lang: Language, n: usize) -> String {
    match lang {
        Language::Ru => format!("{n} {}", ru_plural(n, "строка", "строки", "строк")),
        Language::En => {
            if n == 1 {
                "1 line".to_owned()
            } else {
                format!("{n} lines")
            }
        }
    }
}

pub fn format_bytes_human(lang: Language, bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb >= 1024.0 {
        let gb = mb / 1024.0;
        match lang {
            Language::Ru => format!("{gb:.2} ГБ"),
            Language::En => format!("{gb:.2} GB"),
        }
    } else {
        match lang {
            Language::Ru => format!("{mb:.1} МБ"),
            Language::En => format!("{mb:.1} MB"),
        }
    }
}

pub fn format_limit_mb(lang: Language, mb: u64) -> String {
    if mb.is_multiple_of(1024) {
        let gb = mb / 1024;
        match lang {
            Language::Ru => format!("{gb} ГБ"),
            Language::En => format!("{gb} GB"),
        }
    } else {
        match lang {
            Language::Ru => format!("{mb} МБ"),
            Language::En => format!("{mb} MB"),
        }
    }
}

pub fn format_mb_or_dash(lang: Language, bytes: u64) -> String {
    updater::format_bytes_mb_localized(bytes, lang.is_en())
}

pub fn relative_time(lang: Language, ts: u64, now: u64) -> String {
    match lang {
        Language::Ru => store::relative_time_ru(ts, now),
        Language::En => store::relative_time(ts, now),
    }
}

pub fn auth_summary(lang: Language, status: &AuthStatus) -> String {
    match (lang, status) {
        (Language::En, _) => status.summary(),
        (Language::Ru, AuthStatus::SignedOut) => "Не авторизован".to_owned(),
        (Language::Ru, AuthStatus::PendingDeviceCode { user_code, .. }) => {
            format!("Ожидание кода ({user_code})")
        }
        (
            Language::Ru,
            AuthStatus::Authenticated {
                account_label,
                has_cookies,
            },
        ) => {
            if *has_cookies {
                format!("Выполнен вход ({account_label})")
            } else {
                format!("Вход через OAuth ({account_label})")
            }
        }
    }
}

pub fn format_playback_error(lang: Language, err: &str) -> String {
    if err.contains("Local audio file is unavailable") {
        t(
            lang,
            "Локальный аудиофайл недоступен или был перемещён.",
            "Local audio file is unavailable or was moved.",
        )
        .to_owned()
    } else if err.contains("was not found") && err.contains("yt-dlp") {
        t(
            lang,
            "yt-dlp не найден. Установите его в Настройках → Воспроизведение.",
            "yt-dlp was not found. Install it in Settings → Playback.",
        )
        .to_owned()
    } else if err.contains("timed out") {
        t(
            lang,
            "Превышено время ожидания загрузки аудиопотока. Попробуйте ещё раз.",
            "Timed out while fetching audio stream. Please try again.",
        )
        .to_owned()
    } else {
        err.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pluralization_handles_ru_and_en() {
        assert_eq!(tracks_count(Language::Ru, 1), "1 трек");
        assert_eq!(tracks_count(Language::Ru, 2), "2 трека");
        assert_eq!(tracks_count(Language::Ru, 5), "5 треков");
        assert_eq!(tracks_count(Language::Ru, 11), "11 треков");
        assert_eq!(tracks_count(Language::Ru, 21), "21 трек");
        assert_eq!(tracks_count(Language::En, 1), "1 track");
        assert_eq!(tracks_count(Language::En, 5), "5 tracks");
    }

    #[test]
    fn formats_cache_limits_and_bytes_in_both_languages() {
        assert_eq!(format_limit_mb(Language::Ru, 1024), "1 ГБ");
        assert_eq!(format_limit_mb(Language::En, 1024), "1 GB");
        assert_eq!(format_limit_mb(Language::Ru, 512), "512 МБ");
        assert_eq!(format_limit_mb(Language::En, 512), "512 MB");
    }
}
