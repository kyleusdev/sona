use std::time::Duration;

use serde::{Deserialize, Serialize};

/// A single word-level timed segment inside an Enhanced LRC line.
///
/// Only populated when genuine inline timestamps (e.g. `<00:12.34>word`) exist in the source LRC.
/// Sona never fabricates word timestamps for standard line-level lyrics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricWord {
    /// Start timestamp in track milliseconds (before dynamic `[offset]` / user offset shift).
    pub start_ms: u64,
    /// Optional explicit end timestamp in track milliseconds (from next word or trailing tag).
    #[serde(default)]
    pub end_ms: Option<u64>,
    /// Exact text segment including attached punctuation and trailing whitespace as authored.
    pub text: String,
}

impl LyricWord {
    pub fn start_duration(&self) -> Duration {
        Duration::from_millis(self.start_ms)
    }
}

/// A single timestamped lyric line parsed from standard or enhanced LRC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricLine {
    /// Start timestamp in track milliseconds (raw LRC timestamp; offset is applied at sync time,
    /// except in the legacy `parse_lrc` helper which preserves backwards-compatible shifted output).
    pub timestamp_ms: u64,
    /// Optional explicit end timestamp (derived from an empty LRC interlude line or trailing word tag).
    #[serde(default)]
    pub end_ms: Option<u64>,
    /// Clean display text of the line with all inline `<mm:ss.xx>` tags stripped.
    pub text: String,
    /// Word-level timing tokens when Enhanced LRC tags are present; empty for line-level LRC.
    #[serde(default)]
    pub words: Vec<LyricWord>,
}

impl LyricLine {
    pub fn as_duration(&self) -> Duration {
        Duration::from_millis(self.timestamp_ms)
    }

    pub fn has_word_sync(&self) -> bool {
        !self.words.is_empty()
    }
}

/// Header metadata extracted from LRC ID tags (`[ar:]`, `[ti:]`, `[al:]`, `[by:]`, `[offset:]`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricsMetadata {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    /// LRC `[offset:ms]` tag value. Per LRC specification, positive values shift lyrics *earlier*.
    #[serde(default)]
    pub lrc_offset_ms: i64,
}

/// Origin of a loaded lyrics payload.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "detail", rename_all = "snake_case")]
pub enum LyricsSource {
    #[default]
    LrcLib,
    Musixmatch,
    LocalSidecar(String),
    UserFile(String),
}

impl LyricsSource {
    pub fn label(&self) -> &str {
        self.label_localized(false)
    }

    pub fn label_localized(&self, english: bool) -> &str {
        match (self, english) {
            (Self::LrcLib, _) => "LRCLIB",
            (Self::Musixmatch, _) => "Musixmatch",
            (Self::LocalSidecar(_), false) => "Локальный .lrc",
            (Self::LocalSidecar(_), true) => "Local .lrc",
            (Self::UserFile(_), false) => "Загруженный .lrc",
            (Self::UserFile(_), true) => "Loaded .lrc",
        }
    }
}

/// Result of parsing a raw LRC or plain-text lyrics file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedLrc {
    pub metadata: LyricsMetadata,
    pub lines: Vec<LyricLine>,
    /// Unsynchronized fallback lines preserved if the input contained no valid timestamps.
    pub plain_lines: Vec<String>,
}

impl ParsedLrc {
    pub fn has_word_timestamps(&self) -> bool {
        self.lines.iter().any(LyricLine::has_word_sync)
    }

    pub fn is_synced(&self) -> bool {
        !self.lines.is_empty()
    }
}

/// Parses standard and Enhanced LRC text into structured lines, word segments, and metadata.
///
/// Supported syntax:
/// - `[mm:ss.xx]`, `[mm:ss.xxx]`, `[mm:ss.x]`, `[mm:ss]`, `[mm:ss:xx]`
/// - `[hh:mm:ss.xx]` / `[hh:mm:ss.xxx]`
/// - Multiple timestamps per line (`[00:12.00][01:04.50]Chorus`)
/// - Enhanced LRC word tags (`<00:12.34>word` and trailing end-time `<00:15.10>`)
/// - Header metadata tags (`[ar:]`, `[ti:]`, `[al:]`, `[by:]`, `[offset:]`)
/// - Empty timestamped lines (`[00:42.00]`) recorded as explicit `end_ms` bounds on preceding lines
/// - Graceful handling of UTF-8 BOM, CRLF endings, invalid tags, and untimed continuation lines
pub fn parse_lrc_document(input: &str) -> ParsedLrc {
    let cleaned_input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut metadata = LyricsMetadata::default();
    let mut plain_lines: Vec<String> = Vec::new();

    // Intermediate events: either a timed lyric line or an empty end-marker timestamp.
    enum RawEvent {
        Line {
            timestamp_ms: u64,
            text: String,
            words: Vec<LyricWord>,
            explicit_end_ms: Option<u64>,
        },
        Break {
            timestamp_ms: u64,
        },
    }

    let mut events: Vec<RawEvent> = Vec::new();
    let mut last_timed_line_indices: Vec<usize> = Vec::new();

    for raw_line in cleaned_input.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            plain_lines.push(String::new());
            last_timed_line_indices.clear();
            continue;
        }

        let mut rest = trimmed;
        let mut timestamps: Vec<u64> = Vec::new();
        let mut saw_bracket_tag = false;
        let mut saw_invalid_bracket_prefix = false;

        while rest.starts_with('[') {
            let Some(end_bracket) = rest.find(']') else {
                break;
            };
            let tag = &rest[1..end_bracket];
            if let Some(ms) = parse_timestamp_ms(tag) {
                timestamps.push(ms);
                saw_bracket_tag = true;
                rest = &rest[end_bracket + 1..];
            } else if parse_metadata_tag(tag, &mut metadata) {
                saw_bracket_tag = true;
                rest = &rest[end_bracket + 1..];
            } else {
                // Unknown or malformed bracket tag (e.g. `[invalid:tag]` or `[99:99.00]`).
                if timestamps.is_empty() {
                    saw_invalid_bracket_prefix = true;
                    rest = "";
                }
                break;
            }
        }

        if timestamps.is_empty() {
            if !saw_bracket_tag && !saw_invalid_bracket_prefix {
                plain_lines.push(trimmed.to_owned());
                // Smooth handling of missing timestamps: if an untimed plain text line directly
                // follows a timed line inside a synced LRC file, append it as a wrapped continuation
                // rather than silently dropping the text or inventing fake timestamps.
                if !last_timed_line_indices.is_empty() {
                    for &event_idx in &last_timed_line_indices {
                        if let Some(RawEvent::Line { text, words, .. }) = events.get_mut(event_idx)
                        {
                            text.push('\n');
                            text.push_str(trimmed);
                            // If the line had word sync, clear it rather than fabricating timings for
                            // untimed continuation text.
                            if !words.is_empty() {
                                words.clear();
                            }
                        }
                    }
                }
            }
            continue;
        }

        let content = rest.trim();
        if content.is_empty() {
            last_timed_line_indices.clear();
            for ts in timestamps {
                events.push(RawEvent::Break { timestamp_ms: ts });
            }
            continue;
        }

        // Parse Enhanced LRC inline word timestamps if present (`<mm:ss.xx>word`).
        let (clean_text, parsed_words, trailing_end_ms) = parse_inline_word_tags(content);
        if clean_text.is_empty() {
            last_timed_line_indices.clear();
            for ts in timestamps {
                events.push(RawEvent::Break { timestamp_ms: ts });
            }
            continue;
        }

        last_timed_line_indices.clear();
        let multi_ts = timestamps.len() > 1;
        let base_ts = timestamps[0];

        for ts in timestamps {
            // When a multi-timestamp chorus line also contains inline word tags, rebase the word
            // timestamps by the delta between this occurrence's timestamp and the first timestamp
            // (preserving exact relative word cadence without inventing timings).
            let words = if parsed_words.is_empty() {
                Vec::new()
            } else if !multi_ts || ts == base_ts {
                parsed_words.clone()
            } else {
                let delta = ts as i64 - base_ts as i64;
                parsed_words
                    .iter()
                    .map(|w| LyricWord {
                        start_ms: (w.start_ms as i64 + delta).max(0) as u64,
                        end_ms: w.end_ms.map(|e| (e as i64 + delta).max(0) as u64),
                        text: w.text.clone(),
                    })
                    .collect()
            };

            let explicit_end_ms = trailing_end_ms.map(|end| {
                if !multi_ts || ts == base_ts {
                    end
                } else {
                    let delta = ts as i64 - base_ts as i64;
                    (end as i64 + delta).max(0) as u64
                }
            });

            // Ensure leading inline text (if any) before the first `<tag>` uses the line timestamp.
            let words = finalize_line_words(ts, words, explicit_end_ms);

            last_timed_line_indices.push(events.len());
            events.push(RawEvent::Line {
                timestamp_ms: ts,
                text: clean_text.clone(),
                words,
                explicit_end_ms,
            });
        }
    }

    // Sort all events chronologically (breaks sort *after* same-ms lines? Actually breaks with
    // `ts > prev_line.ts` terminate preceding lines; equal-ms break before line shouldn't cancel it).
    events.sort_by_key(|ev| match ev {
        RawEvent::Line { timestamp_ms, .. } => (*timestamp_ms, 1u8),
        RawEvent::Break { timestamp_ms } => (*timestamp_ms, 0u8),
    });

    // Build chronological `Vec<LyricLine>`, applying explicit `Break` timestamps as `end_ms`
    // bounds on the preceding lyric line without polluting the line list with empty rows.
    let mut lines: Vec<LyricLine> = Vec::new();
    for ev in events {
        match ev {
            RawEvent::Line {
                timestamp_ms,
                text,
                words,
                explicit_end_ms,
            } => {
                // Deduplicate exact same timestamp + text lines, preferring the one with word sync.
                if let Some(last) = lines.last_mut()
                    && last.timestamp_ms == timestamp_ms
                    && last.text == text
                {
                    if last.words.is_empty() && !words.is_empty() {
                        last.words = words;
                    }
                    if last.end_ms.is_none() {
                        last.end_ms = explicit_end_ms;
                    }
                    continue;
                }
                lines.push(LyricLine {
                    timestamp_ms,
                    end_ms: explicit_end_ms,
                    text,
                    words,
                });
            }
            RawEvent::Break { timestamp_ms } => {
                if let Some(last) = lines.last_mut()
                    && timestamp_ms > last.timestamp_ms
                    && last.end_ms.is_none()
                {
                    last.end_ms = Some(timestamp_ms);
                    // Also close out the last word's end_ms if word-synced and open-ended.
                    if let Some(last_word) = last.words.last_mut()
                        && last_word.end_ms.is_none()
                        && timestamp_ms >= last_word.start_ms
                    {
                        last_word.end_ms = Some(timestamp_ms);
                    }
                }
            }
        }
    }

    // Fill open-ended trailing word `end_ms` using the next line's `timestamp_ms` where available
    // (purely bounding the active word's duration to the next line's real timestamp).
    for i in 0..lines.len() {
        let next_start = lines.get(i + 1).map(|l| l.timestamp_ms);
        let line_end = lines[i].end_ms.or(next_start);
        if let Some(last_word) = lines[i].words.last_mut()
            && last_word.end_ms.is_none()
            && let Some(end) = line_end
            && end > last_word.start_ms
        {
            last_word.end_ms = Some(end);
        }
    }

    ParsedLrc {
        metadata,
        lines,
        plain_lines,
    }
}

/// Parses an LRC timestamp string (without enclosing `[]` or `<>`) into milliseconds.
///
/// Accepts:
/// - `mm:ss`
/// - `mm:ss.x`, `mm:ss.xx`, `mm:ss.xxx` (or more fractional digits truncated to ms)
/// - `mm:ss:xx`, `mm:ss:xxx` (colon fractional separator used by some LRC generators)
/// - `hh:mm:ss`, `hh:mm:ss.xx`, `hh:mm:ss.xxx`
pub fn parse_timestamp_ms(tag: &str) -> Option<u64> {
    let tag = tag.trim();
    if tag.is_empty() {
        return None;
    }

    let parts: Vec<&str> = tag.split(':').collect();
    match parts.len() {
        // mm:ss or mm:ss.frac
        2 => {
            let mins = parse_nonneg_u64(parts[0])?;
            let (secs, ms) = parse_secs_and_frac(parts[1])?;
            if secs >= 60 {
                return None;
            }
            Some((mins.checked_mul(60)?.checked_add(secs)?).checked_mul(1000)? + ms)
        }
        // Either hh:mm:ss(.frac) OR mm:ss:xx (colon centiseconds/ms when middle part has no dot and 3rd has no dot)
        3 => {
            if parts[2].contains('.') || parts[2].contains(',') {
                // Definitely hh:mm:ss.frac (or hh:mm:ss,frac)
                let hours = parse_nonneg_u64(parts[0])?;
                let mins = parse_nonneg_u64(parts[1])?;
                if mins >= 60 {
                    return None;
                }
                let (secs, ms) = parse_secs_and_frac(parts[2])?;
                if secs >= 60 {
                    return None;
                }
                let total_secs = hours
                    .checked_mul(3600)?
                    .checked_add(mins.checked_mul(60)?)?
                    .checked_add(secs)?;
                Some(total_secs.checked_mul(1000)? + ms)
            } else {
                // Disambiguate `[mm:ss:xx]` (2- or 3-digit fractional centiseconds/ms) vs `[hh:mm:ss]`:
                // Standard LRC uses `[mm:ss:xx]` when `parts[2]` has 2-3 digits and `parts[0]` isn't
                // explicitly hour-scale; however `[01:02:03]` with 2 digits could be `hh:mm:ss` or `mm:ss:cs`.
                // Convention: if `parts[2]` has 3 digits it's ALWAYS ms (`mm:ss:xxx`);
                // if `parts[1]` >= 60 it's invalid; if `parts[2]` >= 60 it's ALWAYS centiseconds (`mm:ss:cs`);
                // otherwise treat 2-digit `parts[2]` in standard LRC as centiseconds (`mm:ss:cs`)
                // unless `parts[0]` has 2 digits and `parts[1]` < 60 and `parts[2]` < 60 where `mm:ss:cs`
                // is overwhelmingly more common in LRC files (e.g. `[00:12:45]`).
                let p0 = parse_nonneg_u64(parts[0])?;
                let p1 = parse_nonneg_u64(parts[1])?;
                if p1 >= 60 {
                    return None;
                }
                let p2_trim = parts[2].trim();
                let ms = parse_frac_ms(p2_trim)?;
                Some((p0.checked_mul(60)?.checked_add(p1)?).checked_mul(1000)? + ms)
            }
        }
        _ => None,
    }
}

fn parse_nonneg_u64(s: &str) -> Option<u64> {
    let trimmed = s.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    trimmed.parse::<u64>().ok()
}

fn parse_secs_and_frac(s: &str) -> Option<(u64, u64)> {
    let trimmed = s.trim();
    if let Some((sec_part, frac_part)) = trimmed.split_once('.').or_else(|| trimmed.split_once(','))
    {
        let secs = parse_nonneg_u64(sec_part)?;
        let ms = parse_frac_ms(frac_part)?;
        Some((secs, ms))
    } else {
        let secs = parse_nonneg_u64(trimmed)?;
        Some((secs, 0))
    }
}

fn parse_frac_ms(frac: &str) -> Option<u64> {
    let digits: String = frac
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.len() != frac.trim().len() {
        return None;
    }
    match digits.len() {
        0 => Some(0),
        1 => Some(digits.parse::<u64>().ok()? * 100),
        2 => Some(digits.parse::<u64>().ok()? * 10),
        _ => digits[..3].parse::<u64>().ok(),
    }
}

fn parse_metadata_tag(tag: &str, meta: &mut LyricsMetadata) -> bool {
    let Some((key, val)) = tag.split_once(':') else {
        return false;
    };
    let val = val.trim();
    match key.trim().to_ascii_lowercase().as_str() {
        "ti" => {
            if !val.is_empty() {
                meta.title = Some(val.to_owned());
            }
            true
        }
        "ar" => {
            if !val.is_empty() {
                meta.artist = Some(val.to_owned());
            }
            true
        }
        "al" => {
            if !val.is_empty() {
                meta.album = Some(val.to_owned());
            }
            true
        }
        "by" => {
            if !val.is_empty() {
                meta.author = Some(val.to_owned());
            }
            true
        }
        "offset" => {
            if let Ok(parsed) = val.parse::<i64>() {
                meta.lrc_offset_ms = parsed;
            }
            true
        }
        "length" | "re" | "ve" | "tool" | "au" | "lr" => true,
        _ => false,
    }
}

/// Parses Enhanced LRC inline word timestamps `<mm:ss.xx>` inside a lyric line.
///
/// Returns `(clean_full_text, parsed_words, trailing_end_ms)`.
/// If no valid `<timestamp>` tags are present, returns `(original_content, Vec::new(), None)`.
fn parse_inline_word_tags(content: &str) -> (String, Vec<LyricWord>, Option<u64>) {
    if !content.contains('<') {
        return (content.to_owned(), Vec::new(), None);
    }

    let mut clean_text = String::with_capacity(content.len());
    let mut raw_segments: Vec<(Option<u64>, String)> = Vec::new();
    let mut current_ts: Option<u64> = None;
    let mut current_buf = String::new();
    let mut found_any_tag = false;
    let mut trailing_end_ms: Option<u64> = None;

    let bytes = content.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<'
            && let Some(rel_close) = content[i + 1..].find('>')
        {
            let tag_inner = &content[i + 1..i + 1 + rel_close];
            if let Some(ts) = parse_timestamp_ms(tag_inner) {
                found_any_tag = true;
                if !current_buf.is_empty() {
                    raw_segments.push((current_ts, std::mem::take(&mut current_buf)));
                }
                current_ts = Some(ts);
                i += rel_close + 2;
                continue;
            }
        }

        let ch = content[i..].chars().next().unwrap_or(' ');
        current_buf.push(ch);
        clean_text.push(ch);
        i += ch.len_utf8();
    }

    if !found_any_tag {
        return (content.to_owned(), Vec::new(), None);
    }

    if !current_buf.is_empty() {
        raw_segments.push((current_ts, current_buf));
    } else if let Some(ts) = current_ts {
        // A `<mm:ss.xx>` at the very end of the line marks the explicit end time of the last word!
        trailing_end_ms = Some(ts);
    }

    let mut words: Vec<LyricWord> = Vec::with_capacity(raw_segments.len());
    for (ts_opt, seg) in raw_segments {
        if seg.is_empty() {
            continue;
        }
        // A whitespace-only segment between two `<ts>` tags (e.g. `<00:05.35> <00:05.50>world`)
        // represents an explicit end-timestamp for the preceding word plus inter-word spacing.
        if seg.trim().is_empty() {
            if let Some(prev) = words.last_mut() {
                if let Some(ts) = ts_opt
                    && prev.end_ms.is_none()
                    && (prev.start_ms == u64::MAX || ts >= prev.start_ms)
                {
                    prev.end_ms = Some(ts);
                }
                prev.text.push_str(&seg);
            }
            continue;
        }
        words.push(LyricWord {
            start_ms: ts_opt.unwrap_or(u64::MAX),
            end_ms: None,
            text: seg,
        });
    }

    let clean_trimmed = clean_text.trim().to_owned();
    (clean_trimmed, words, trailing_end_ms)
}

/// Resolves leading untagged text (if any) to `line_timestamp_ms`, sorts monotonic word starts,
/// and populates each word's `end_ms` from the next word's real `start_ms` (or `trailing_end_ms`).
fn finalize_line_words(
    line_timestamp_ms: u64,
    mut words: Vec<LyricWord>,
    trailing_end_ms: Option<u64>,
) -> Vec<LyricWord> {
    if words.is_empty() {
        return words;
    }

    for w in &mut words {
        if w.start_ms == u64::MAX {
            w.start_ms = line_timestamp_ms;
        }
    }

    // Trim leading whitespace on first token and trailing whitespace on last token so rendered
    // spans match `line.text` cleanly while keeping inter-word spaces and punctuation intact.
    if let Some(first) = words.first_mut() {
        let trimmed = first.text.trim_start();
        if trimmed.len() != first.text.len() {
            first.text = trimmed.to_owned();
        }
    }
    if let Some(last) = words.last_mut() {
        let trimmed = last.text.trim_end();
        if trimmed.len() != last.text.len() {
            last.text = trimmed.to_owned();
        }
    }
    words.retain(|w| !w.text.is_empty());

    // Keep word timestamps non-decreasing in display order so highlighting never jumps backward.
    for i in 1..words.len() {
        if words[i].start_ms < words[i - 1].start_ms {
            words[i].start_ms = words[i - 1].start_ms;
        }
    }

    for i in 0..words.len() {
        if words[i].end_ms.is_none() {
            if let Some(next) = words.get(i + 1) {
                words[i].end_ms = Some(next.start_ms);
            } else if let Some(end) = trailing_end_ms
                && end >= words[i].start_ms
            {
                words[i].end_ms = Some(end);
            }
        }
    }

    words
}

/// Legacy compatibility helper returning chronologically sorted, offset-baked `Vec<LyricLine>`.
pub fn parse_lrc_shifted(input: &str) -> Vec<LyricLine> {
    let doc = parse_lrc_document(input);
    let offset = doc.metadata.lrc_offset_ms;
    doc.lines
        .into_iter()
        .map(|mut line| {
            line.timestamp_ms = (line.timestamp_ms as i64 - offset).max(0) as u64;
            line.end_ms = line.end_ms.map(|e| (e as i64 - offset).max(0) as u64);
            for w in &mut line.words {
                w.start_ms = (w.start_ms as i64 - offset).max(0) as u64;
                w.end_ms = w.end_ms.map(|e| (e as i64 - offset).max(0) as u64);
            }
            line
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_various_timestamp_formats() {
        assert_eq!(parse_timestamp_ms("00:00.00"), Some(0));
        assert_eq!(parse_timestamp_ms("00:12.5"), Some(12_500));
        assert_eq!(parse_timestamp_ms("00:12.50"), Some(12_500));
        assert_eq!(parse_timestamp_ms("00:12,50"), Some(12_500));
        assert_eq!(parse_timestamp_ms("00:12.505"), Some(12_505));
        assert_eq!(parse_timestamp_ms("00:12,505"), Some(12_505));
        assert_eq!(parse_timestamp_ms("01:05"), Some(65_000));
        assert_eq!(parse_timestamp_ms("02:15:34"), Some(135_340));
        assert_eq!(parse_timestamp_ms("01:02:03.45"), Some(3_723_450));
        assert_eq!(parse_timestamp_ms("01:02:03,450"), Some(3_723_450));
        assert_eq!(parse_timestamp_ms("125:10.25"), Some(7_510_250));
        assert_eq!(parse_timestamp_ms("00:60.00"), None);
        assert_eq!(parse_timestamp_ms("-01:00.00"), None);
        assert_eq!(parse_timestamp_ms("bad:tag"), None);
    }

    #[test]
    fn parses_enhanced_lrc_word_timestamps_with_punctuation_and_trailing_end() {
        let input = "\u{feff}\
[ar:Daft Punk]
[ti:Instant Crush]
[offset:250]
[00:12.00]<00:12.00>I <00:12.30>didn't <00:12.75>want <00:13.10>to <00:13.30>be, <00:13.80>the one!<00:14.50>
[00:15.00]
[00:22.00]Plain synced line without word tags
";
        let doc = parse_lrc_document(input);
        assert_eq!(doc.metadata.artist.as_deref(), Some("Daft Punk"));
        assert_eq!(doc.metadata.title.as_deref(), Some("Instant Crush"));
        assert_eq!(doc.metadata.lrc_offset_ms, 250);
        assert!(doc.has_word_timestamps());
        assert_eq!(doc.lines.len(), 2);

        let l0 = &doc.lines[0];
        assert_eq!(l0.timestamp_ms, 12_000);
        assert_eq!(l0.end_ms, Some(14_500));
        assert_eq!(l0.text, "I didn't want to be, the one!");
        assert_eq!(l0.words.len(), 6);
        assert_eq!(l0.words[0].text, "I ");
        assert_eq!(l0.words[0].start_ms, 12_000);
        assert_eq!(l0.words[0].end_ms, Some(12_300));
        assert_eq!(l0.words[1].text, "didn't ");
        assert_eq!(l0.words[4].text, "be, ");
        assert_eq!(l0.words[5].text, "the one!");
        assert_eq!(l0.words[5].start_ms, 13_800);
        assert_eq!(l0.words[5].end_ms, Some(14_500));

        // Second line must NOT have invented word timestamps!
        let l1 = &doc.lines[1];
        assert_eq!(l1.timestamp_ms, 22_000);
        assert!(l1.words.is_empty());
    }

    #[test]
    fn parses_empty_interlude_break_as_previous_line_end_ms() {
        let input = "\
[00:10.00]First verse line
[00:14.20]
[00:35.00]Second verse line
";
        let doc = parse_lrc_document(input);
        assert_eq!(doc.lines.len(), 2);
        assert_eq!(doc.lines[0].end_ms, Some(14_200));
        assert_eq!(doc.lines[1].end_ms, None);
    }

    #[test]
    fn handles_multi_timestamp_lines_and_missing_timestamps_gracefully() {
        let input = "\
[00:10.00][01:00.00]<00:10.00>Chorus <00:10.60>now<00:11.20>
[00:20.00]First line
Untimed second line
";
        let doc = parse_lrc_document(input);
        assert_eq!(doc.lines.len(), 3);
        assert_eq!(doc.lines[0].timestamp_ms, 10_000);
        assert_eq!(doc.lines[0].words[1].start_ms, 10_600);
        assert_eq!(doc.lines[1].timestamp_ms, 20_000);
        assert_eq!(doc.lines[1].text, "First line\nUntimed second line");
        assert!(doc.lines[1].words.is_empty());
        // Second chorus occurrence rebases word timestamps cleanly by +50,000ms.
        assert_eq!(doc.lines[2].timestamp_ms, 60_000);
        assert_eq!(doc.lines[2].words[0].start_ms, 60_000);
        assert_eq!(doc.lines[2].words[1].start_ms, 60_600);
        assert_eq!(doc.lines[2].end_ms, Some(61_200));
    }

    #[test]
    fn preserves_plain_lines_when_no_timestamps_present() {
        let input = "Line one\nLine two\n\nLine four";
        let doc = parse_lrc_document(input);
        assert!(!doc.is_synced());
        assert_eq!(
            doc.plain_lines,
            vec!["Line one", "Line two", "", "Line four"]
        );
    }
}
