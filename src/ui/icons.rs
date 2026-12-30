use std::sync::OnceLock;

use iced::widget::svg;
use iced::{Color, Length};

/// Iconsax Bold Oval vector SVG icons embedded directly in the binary.
///
/// Pure `fill="currentColor"` compound vector silhouettes with uniform bold optical weight
/// and true geometric cutouts (`fill-rule="evenodd"`) so Iced's monochrome
/// `svg::Style { color: Some(color) }` tinting stays crisp and balanced at 12–24px.
fn icon_from_handle<'a>(handle: svg::Handle, size: f32, color: Color) -> svg::Svg<'a> {
    svg(handle)
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |_theme, _status| svg::Style { color: Some(color) })
}

macro_rules! cached_icon {
    ($fn_name:ident, $const_name:ident) => {
        pub fn $fn_name<'a>(size: f32, color: Color) -> svg::Svg<'a> {
            static HANDLE: OnceLock<svg::Handle> = OnceLock::new();
            let handle = HANDLE
                .get_or_init(|| svg::Handle::from_memory($const_name))
                .clone();
            icon_from_handle(handle, size, color)
        }
    };
}

// Sona monochrome 4-point star emblem (embedded from assets/sona-logo.svg)
const LOGO_MARK: &[u8] = include_bytes!("../../assets/sona-logo.svg");

/// Renders the Sona logo mark tinted to the active theme's ink color so it stays crisp on both
/// dark and light themes.
pub fn logo_mark<'a>(size: f32, color: Color) -> svg::Svg<'a> {
    static HANDLE: OnceLock<svg::Handle> = OnceLock::new();
    let handle = HANDLE
        .get_or_init(|| svg::Handle::from_memory(LOGO_MARK))
        .clone();
    icon_from_handle(handle, size, color)
}

// Navigation & Core UI
const HOME: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M20.04 6.822l-5.76-4.03c-1.57-1.1-3.98-1.04-5.49.13l-5.01 3.91c-1 .78-1.79 2.38-1.79 3.64v6.9c0 2.55 2.07 4.63 4.62 4.63h10.78c2.55 0 4.62-2.07 4.62-4.62v-6.78c0-1.35-.87-3.01-1.97-3.78zm-7.29 11.18c0 .41-.34.75-.75.75s-.75-.34-.75-.75v-3c0-.41.34-.75.75-.75s.75.34.75.75v3z"/></svg>"##;

const SEARCH: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path fill-rule="evenodd" clip-rule="evenodd" d="M10.8 2.6a8.2 8.2 0 100 16.4 8.2 8.2 0 000-16.4zM10.8 5.5a5.3 5.3 0 110 10.6 5.3 5.3 0 010-10.6z"/><path d="M15.04 17.16L19.54 21.66A1.5 1.5 0 0 1 21.66 19.54L17.16 15.04A1.5 1.5 0 0 1 15.04 17.16Z"/></svg>"##;

const LIBRARY: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><rect x="3.1" y="4.4" width="3.5" height="15.2" rx="1.6"/><rect x="8.1" y="4.4" width="3.5" height="15.2" rx="1.6"/><path d="M13.32 6.48Q12.9 5.2 14.2 4.84L14.9 4.66Q16.2 4.3 16.62 5.58L20.48 17.52Q20.9 18.8 19.6 19.16L18.9 19.34Q17.6 19.7 17.18 18.42Z"/></svg>"##;

const HEART: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path fill-rule="evenodd" clip-rule="evenodd" d="M16.44 3.1c-1.81 0-3.43.88-4.44 2.23A5.55 5.55 0 007.56 3.1C4.49 3.1 2 5.6 2 8.69c0 1.19.19 2.29.52 3.31 1.58 5 6.45 7.99 8.86 8.81.34.12.9.12 1.24 0 2.41-.82 7.28-3.81 8.86-8.81.33-1.02.52-2.12.52-3.31 0-3.09-2.49-5.59-5.56-5.59zM16.44 5.55c1.73 0 3.12 1.4 3.12 3.14 0 .88-.14 1.71-.39 2.51-1.26 3.96-5.21 6.4-7.17 7.12-1.96-.72-5.91-3.16-7.17-7.12-.25-.8-.39-1.63-.39-2.51 0-1.74 1.39-3.14 3.12-3.14 1.28 0 2.45.72 3.09 1.84.28.49.82.76 1.35.76s1.07-.27 1.35-.76c.64-1.12 1.81-1.84 3.09-1.84z"/></svg>"##;

const HEART_FILLED: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M16.44 3.102c-1.81 0-3.43.88-4.44 2.23a5.549 5.549 0 00-4.44-2.23c-3.07 0-5.56 2.5-5.56 5.59 0 1.19.19 2.29.52 3.31 1.58 5 6.45 7.99 8.86 8.81.34.12.9.12 1.24 0 2.41-.82 7.28-3.81 8.86-8.81.33-1.02.52-2.12.52-3.31 0-3.09-2.49-5.59-5.56-5.59z"/></svg>"##;

const LIST_MUSIC: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><rect x="2.5" y="4.3" width="16.0" height="2.6" rx="1.3"/><rect x="2.5" y="9.9" width="10.2" height="2.6" rx="1.3"/><rect x="2.5" y="15.5" width="9.0" height="2.6" rx="1.3"/><path d="M21.1 9.6l-3.4-.9a1.45 1.45 0 00-1.85 1.4v4.45a3.35 3.35 0 102.3 3.18v-5.75l2.35.62a1.15 1.15 0 001.42-.83l.06-.22a1.15 1.15 0 00-.88-1.95z"/></svg>"##;

const LIST_PLUS: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M19.21 15.012c-1.09-.07-2.21.33-3.04 1.16a4.008 4.008 0 000 5.66c.53.53 1.18.88 1.87 1.05.38.1.78.13 1.18.11.95-.04 1.88-.42 2.61-1.15a3.98 3.98 0 001.05-3.79c-.16-.69-.52-1.34-1.05-1.87a3.952 3.952 0 00-2.62-1.17zm2.03 3.97c0 .21-.08.39-.22.53s-.32.22-.53.22h-.74v.78c0 .21-.08.39-.22.53s-.32.22-.53.22c-.41 0-.75-.34-.75-.75v-.78h-.75c-.41 0-.75-.34-.75-.75s.34-.75.75-.75h.75v-.71c0-.41.34-.75.75-.75s.75.34.75.75v.71h.74c.42 0 .75.34.75.75zM12.228 12.07c-.41 0-.74.33-.74.74s.33.74.74.74.74-.33.74-.74-.33-.74-.74-.74zM6.76 13.059c-.41 0-.74.33-.74.74s.33.74.74.74.74-.33.74-.74-.33-.74-.74-.74z"/><path d="M16.19 2H7.81c-.28 0-.55.01-.81.05-3.15.29-5 2.4-5 5.76v8.38c0 3.36 1.85 5.47 5 5.76.26.04.53.05.81.05h5.69c.39 0 .64-.44.49-.8-.29-.69-.49-1.49-.49-2.2 0-3.03 2.47-5.5 5.5-5.5.76 0 1.5.15 2.18.45.37.16.82-.09.82-.49V7.81C22 4.17 19.83 2 16.19 2zm-1.71 6.05v4.76c0 .01-.01.02-.01.04a2.243 2.243 0 01-2.24 2.21c-1.24 0-2.24-1.01-2.24-2.24 0-1.24 1.01-2.24 2.24-2.24.26 0 .51.05.75.14V9.03l-3.97 1.08v3.7c0 .01-.01.02-.01.03a2.234 2.234 0 01-2.24 2.2c-1.24 0-2.24-1.01-2.24-2.24a2.25 2.25 0 012.24-2.24c.26 0 .51.05.74.14V7.79c0-.93.58-1.68 1.47-1.92l2.98-.82c.93-.25 1.5 0 1.82.24.46.35.69.92.69 1.68v1.08h.02z"/></svg>"##;

const HISTORY: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M12 2C6.49 2 2 6.49 2 12s4.49 10 10 10 10-4.49 10-10S17.51 2 12 2zm4.35 13.57a.746.746 0 01-1.03.26l-3.1-1.85c-.77-.46-1.34-1.47-1.34-2.36v-4.1c0-.41.34-.75.75-.75s.75.34.75.75v4.1c0 .36.3.89.61 1.07l3.1 1.85c.36.21.48.67.26 1.03z"/></svg>"##;

const SETTINGS: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M20.1 9.221c-1.81 0-2.55-1.28-1.65-2.85.52-.91.21-2.07-.7-2.59l-1.73-.99c-.79-.47-1.81-.19-2.28.6l-.11.19c-.9 1.57-2.38 1.57-3.29 0l-.11-.19a1.641 1.641 0 00-2.26-.6l-1.73.99c-.91.52-1.22 1.69-.7 2.6.91 1.56.17 2.84-1.64 2.84-1.04 0-1.9.85-1.9 1.9v1.76c0 1.04.85 1.9 1.9 1.9 1.81 0 2.55 1.28 1.64 2.85-.52.91-.21 2.07.7 2.59l1.73.99c.79.47 1.81.19 2.28-.6l.11-.19c.9-1.57 2.38-1.57 3.29 0l.11.19c.47.79 1.49 1.07 2.28.6l1.73-.99c.91-.52 1.22-1.69.7-2.59-.91-1.57-.17-2.85 1.64-2.85 1.04 0 1.9-.85 1.9-1.9v-1.76a1.92 1.92 0 00-1.91-1.9zm-8.1 6.03c-1.79 0-3.25-1.46-3.25-3.25s1.46-3.25 3.25-3.25 3.25 1.46 3.25 3.25-1.46 3.25-3.25 3.25z"/></svg>"##;

// Transport & Playback
const PLAY: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M6 7.3Q6 4.1 8.78 5.68L17.12 10.42Q19.9 12 17.12 13.58L8.78 18.32Q6 19.9 6 16.7Z"/></svg>"##;

const PAUSE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M10.65 19.11V4.89c0-1.35-.57-1.89-2.01-1.89H5.01C3.57 3 3 3.54 3 4.89v14.22C3 20.46 3.57 21 5.01 21h3.63c1.44 0 2.01-.54 2.01-1.89zM21.002 19.11V4.89c0-1.35-.57-1.89-2.01-1.89h-3.63c-1.43 0-2.01.54-2.01 1.89v14.22c0 1.35.57 1.89 2.01 1.89h3.63c1.44 0 2.01-.54 2.01-1.89z"/></svg>"##;

const LOADING: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><circle cx="5.2" cy="12" r="2.35"/><circle cx="12" cy="12" r="2.35"/><circle cx="18.8" cy="12" r="2.35"/></svg>"##;

const SKIP_BACK: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><rect x="3.8" y="4.8" width="2.8" height="14.4" rx="1.4"/><path d="M20.1 7.4Q20.1 4.8 17.89 6.16L10.61 10.64Q8.4 12 10.61 13.36L17.89 17.84Q20.1 19.2 20.1 16.6Z"/></svg>"##;

const SKIP_FORWARD: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M3.9 7.4Q3.9 4.8 6.11 6.16L13.39 10.64Q15.6 12 13.39 13.36L6.11 17.84Q3.9 19.2 3.9 16.6Z"/><rect x="17.4" y="4.8" width="2.8" height="14.4" rx="1.4"/></svg>"##;

const SHUFFLE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M3.2 18.25h2.25c1.55 0 2.95-.78 3.78-2.08l4.75-7.44c.42-.65 1.13-1.03 1.9-1.03h2.9v-2.3h-2.9c-1.55 0-2.95.78-3.78 2.08l-4.75 7.44c-.42.65-1.13 1.03-1.9 1.03H3.2a1.15 1.15 0 100 2.3z"/><path d="M3.2 7.7h2.25c.77 0 1.48.38 1.9 1.03l1.25 1.96a1.15 1.15 0 101.94-1.24L9.29 7.49A4.48 4.48 0 005.45 5.4H3.2a1.15 1.15 0 100 2.3z"/><path d="M13.46 14.55a1.15 1.15 0 001.94-1.24l-.02-.03a1.15 1.15 0 00-1.92 1.27z"/><path d="M18.78 15.95h-2.9c-.77 0-1.48-.38-1.9-1.03l-1.1-1.72a1.15 1.15 0 10-1.94 1.24l1.1 1.72a4.48 4.48 0 003.84 2.09h2.9v-2.3z"/><path d="M16.8 4.2Q16.8 3.2 17.61 3.78L20.69 5.97Q21.5 6.55 20.69 7.13L17.61 9.32Q16.8 9.9 16.8 8.9Z"/><path d="M16.8 14.75Q16.8 13.75 17.61 14.33L20.69 16.52Q21.5 17.1 20.69 17.68L17.61 19.87Q16.8 20.45 16.8 19.45Z"/></svg>"##;

const REPEAT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M3.87 15.57A5.88 5.88 0 0 1 7.8 5.32A1.18 1.18 0 0 1 7.8 7.67A3.53 3.53 0 0 0 5.44 13.82A1.18 1.18 0 0 1 3.87 15.57Z"/><rect x="7.4" y="5.32" width="10.2" height="2.35" rx="1.15"/><path d="M15.5 4.15Q15.5 3.2 16.29 3.73L19.61 5.97Q20.4 6.5 19.61 7.03L16.29 9.27Q15.5 9.8 15.5 8.85Z"/><path d="M20.13 8.43A5.88 5.88 0 0 1 16.2 18.68A1.18 1.18 0 0 1 16.2 16.33A3.53 3.53 0 0 0 18.56 10.18A1.18 1.18 0 0 1 20.13 8.43Z"/><rect x="6.4" y="16.33" width="10.2" height="2.35" rx="1.15"/><path d="M8.5 15.15Q8.5 14.2 7.71 14.73L4.39 16.97Q3.6 17.5 4.39 18.03L7.71 20.27Q8.5 20.8 8.5 19.85Z"/></svg>"##;

const REPEAT_ONE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M3.87 15.57A5.88 5.88 0 0 1 7.8 5.32A1.18 1.18 0 0 1 7.8 7.67A3.53 3.53 0 0 0 5.44 13.82A1.18 1.18 0 0 1 3.87 15.57Z"/><rect x="7.4" y="5.32" width="10.2" height="2.35" rx="1.15"/><path d="M15.5 4.15Q15.5 3.2 16.29 3.73L19.61 5.97Q20.4 6.5 19.61 7.03L16.29 9.27Q15.5 9.8 15.5 8.85Z"/><path d="M20.13 8.43A5.88 5.88 0 0 1 16.2 18.68A1.18 1.18 0 0 1 16.2 16.33A3.53 3.53 0 0 0 18.56 10.18A1.18 1.18 0 0 1 20.13 8.43Z"/><rect x="6.4" y="16.33" width="10.2" height="2.35" rx="1.15"/><path d="M8.5 15.15Q8.5 14.2 7.71 14.73L4.39 16.97Q3.6 17.5 4.39 18.03L7.71 20.27Q8.5 20.8 8.5 19.85Z"/><path d="M12.2 9.1c-.45 0-.86.18-1.15.48l-.85.85a.95.95 0 001.34 1.34l.06-.06v2.8a1.05 1.05 0 102.1 0V10.2c0-.61-.49-1.1-1.5-1.1z"/></svg>"##;

// Volume
const VOLUME_2: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M12.6 4.7c-.6-.35-1.45-.25-2.25.28L7.4 6.95c-.35.22-.76.35-1.18.35H5.0C3.15 7.3 2 8.45 2 10.3v3.4c0 1.85 1.15 3 3 3h1.22c.42 0 .83.13 1.18.35l2.95 1.97c.8.53 1.65.63 2.25.28.62-.35.95-1.1.95-2.1V6.8c0-1-.33-1.75-.95-2.1z"/><path d="M16.57 8.1A5.42 5.42 0 0 1 16.57 15.9A1.12 1.12 0 0 1 15.01 14.28A3.17 3.17 0 0 0 15.01 9.72A1.12 1.12 0 0 1 16.57 8.1Z"/><path d="M18.77 5.37A8.93 8.93 0 0 1 18.77 18.63A1.12 1.12 0 0 1 17.27 16.96A6.67 6.67 0 0 0 17.27 7.04A1.12 1.12 0 0 1 18.77 5.37Z"/></svg>"##;

const VOLUME_1: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M12.6 4.7c-.6-.35-1.45-.25-2.25.28L7.4 6.95c-.35.22-.76.35-1.18.35H5.0C3.15 7.3 2 8.45 2 10.3v3.4c0 1.85 1.15 3 3 3h1.22c.42 0 .83.13 1.18.35l2.95 1.97c.8.53 1.65.63 2.25.28.62-.35.95-1.1.95-2.1V6.8c0-1-.33-1.75-.95-2.1z"/><path d="M17.06 7.71A5.77 5.77 0 0 1 17.06 16.29A1.18 1.18 0 0 1 15.49 14.55A3.42 3.42 0 0 0 15.49 9.45A1.18 1.18 0 0 1 17.06 7.71Z"/></svg>"##;

const VOLUME_X: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M12.6 4.7c-.6-.35-1.45-.25-2.25.28L7.4 6.95c-.35.22-.76.35-1.18.35H5.0C3.15 7.3 2 8.45 2 10.3v3.4c0 1.85 1.15 3 3 3h1.22c.42 0 .83.13 1.18.35l2.95 1.97c.8.53 1.65.63 2.25.28.62-.35.95-1.1.95-2.1V6.8c0-1-.33-1.75-.95-2.1z"/><path d="M15.36 9.98L20.56 15.58A1.15 1.15 0 0 1 22.24 14.02L17.04 8.42A1.15 1.15 0 0 1 15.36 9.98Z"/><path d="M20.56 8.42L15.36 14.02A1.15 1.15 0 0 1 17.04 15.58L22.24 9.98A1.15 1.15 0 0 1 20.56 8.42Z"/></svg>"##;

// Lyrics, EQ, Rooms & Social
const MIC_2: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M19.12 9.12c-.39 0-.7.31-.7.7v1.58c0 3.54-2.88 6.42-6.42 6.42s-6.42-2.88-6.42-6.42V9.81c0-.39-.31-.7-.7-.7-.39 0-.7.31-.7.7v1.58c0 4.07 3.13 7.42 7.12 7.78v2.13c0 .39.31.7.7.7.39 0 .7-.31.7-.7v-2.13c3.98-.35 7.12-3.71 7.12-7.78V9.81a.707.707 0 00-.7-.69z"/><path d="M11.998 2c-2.44 0-4.42 1.98-4.42 4.42v5.12c0 2.44 1.98 4.42 4.42 4.42s4.42-1.98 4.42-4.42V6.42c0-2.44-1.98-4.42-4.42-4.42zm1.31 6.95c-.07.26-.3.43-.56.43-.05 0-.1-.01-.15-.02-.39-.11-.8-.11-1.19 0-.32.09-.63-.1-.71-.41-.09-.31.1-.63.41-.71.59-.16 1.21-.16 1.8 0 .3.08.48.4.4.71zm.53-1.94a.58.58 0 01-.55.38c-.07 0-.13-.01-.2-.03-.7-.26-1.48-.26-2.18 0a.59.59 0 01-.75-.35c-.11-.3.05-.64.35-.74a4.36 4.36 0 012.98 0c.3.11.46.44.35.74z"/></svg>"##;

const LYRICS_BADGE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M16.19 2H7.81C4.17 2 2 4.17 2 7.81v8.37C2 19.83 4.17 22 7.81 22h8.37c3.64 0 5.81-2.17 5.81-5.81V7.81C22 4.17 19.83 2 16.19 2zm1.48 7.22a.76.76 0 01-1.01.34c-1.23-.62-2.56-.96-3.91-1.06v7.79c0 .41-.34.75-.75.75s-.75-.34-.75-.75V8.5c-1.35.1-2.68.44-3.91 1.06-.11.05-.23.07-.34.07a.75.75 0 01-.34-1.42c3.34-1.67 7.33-1.67 10.67 0 .38.19.53.64.34 1.01z"/></svg>"##;

const SLIDERS: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><rect x="4.05" y="3.0" width="2.3" height="18.0" rx="1.15"/><rect x="10.85" y="3.0" width="2.3" height="18.0" rx="1.15"/><rect x="17.65" y="3.0" width="2.3" height="18.0" rx="1.15"/><rect x="2.1" y="7.1" width="6.2" height="3.6" rx="1.8"/><rect x="8.9" y="13.5" width="6.2" height="3.6" rx="1.8"/><rect x="15.7" y="8.6" width="6.2" height="3.6" rx="1.8"/></svg>"##;

const SLIDERS_H: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><rect x="2.4" y="6.1" width="3.0" height="2.6" rx="1.3"/><rect x="13.6" y="6.1" width="8.0" height="2.6" rx="1.3"/><circle cx="9.5" cy="7.4" r="3.3"/><rect x="2.4" y="15.3" width="8.0" height="2.6" rx="1.3"/><rect x="18.6" y="15.3" width="3.0" height="2.6" rx="1.3"/><circle cx="14.5" cy="16.6" r="3.3"/></svg>"##;

const USERS: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M9 2C6.38 2 4.25 4.13 4.25 6.75c0 2.57 2.01 4.65 4.63 4.74.08-.01.16-.01.22 0h.07a4.738 4.738 0 004.58-4.74C13.75 4.13 11.62 2 9 2zM14.08 14.149c-2.79-1.86-7.34-1.86-10.15 0-1.27.85-1.97 2-1.97 3.23s.7 2.37 1.96 3.21c1.4.94 3.24 1.41 5.08 1.41 1.84 0 3.68-.47 5.08-1.41 1.26-.85 1.96-1.99 1.96-3.23-.01-1.23-.7-2.37-1.96-3.21zM19.99 7.338c.16 1.94-1.22 3.64-3.13 3.87h-.05c-.06 0-.12 0-.17.02-.97.05-1.86-.26-2.53-.83 1.03-.92 1.62-2.3 1.5-3.8a4.64 4.64 0 00-.77-2.18 3.592 3.592 0 015.15 2.92z"/><path d="M21.988 16.59c-.08.97-.7 1.81-1.74 2.38-1 .55-2.26.81-3.51.78.72-.65 1.14-1.46 1.22-2.32.1-1.24-.49-2.43-1.67-3.38-.67-.53-1.45-.95-2.3-1.26 2.21-.64 4.99-.21 6.7 1.17.92.74 1.39 1.67 1.3 2.63z"/></svg>"##;

const USER: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M12 12a5 5 0 100-10 5 5 0 000 10zM12 14.5c-5.01 0-9.09 3.36-9.09 7.5 0 .28.22.5.5.5h17.18c.28 0 .5-.22.5-.5 0-4.14-4.08-7.5-9.09-7.5z"/></svg>"##;

const USER_PLUS: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M12 15c-5.01 0-9.09 3.36-9.09 7.5 0 .28.22.5.5.5h17.18c.28 0 .5-.22.5-.5 0-4.14-4.08-7.5-9.09-7.5zM15.71 3.66A4.948 4.948 0 0012 2c-1.4 0-2.68.57-3.59 1.51C7.54 4.41 7 5.65 7 7c0 .94.26 1.82.73 2.57.25.43.57.82.95 1.14.87.8 2.03 1.29 3.32 1.29 1.83 0 3.41-.98 4.28-2.43.26-.43.46-.91.57-1.41.1-.37.15-.76.15-1.16 0-1.28-.49-2.45-1.29-3.34zm-1.84 4.26h-.93v.97a.939.939 0 11-1.88 0v-.97h-.93a.939.939 0 110-1.88h.93v-.89a.939.939 0 111.88 0v.89h.93a.939.939 0 110 1.88z"/></svg>"##;

const HEADPHONES: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M2.75 18.65c-.41 0-.75-.34-.75-.75v-5.7c-.05-2.71.96-5.27 2.84-7.19 1.88-1.91 4.4-2.96 7.11-2.96C17.49 2.05 22 6.56 22 12.1v5.7c0 .41-.34.75-.75.75s-.75-.34-.75-.75v-5.7c0-4.71-3.83-8.55-8.55-8.55-2.31 0-4.45.89-6.04 2.51-1.6 1.63-2.45 3.8-2.41 6.12v5.71c0 .42-.33.76-.75.76z"/><path d="M5.94 12.45h-.13c-2.1 0-3.81 1.71-3.81 3.81v1.88c0 2.1 1.71 3.81 3.81 3.81h.13c2.1 0 3.81-1.71 3.81-3.81v-1.88c0-2.1-1.71-3.81-3.81-3.81zM18.19 12.45h-.13c-2.1 0-3.81 1.71-3.81 3.81v1.88c0 2.1 1.71 3.81 3.81 3.81h.13c2.1 0 3.81-1.71 3.81-3.81v-1.88c0-2.1-1.71-3.81-3.81-3.81z"/></svg>"##;

const MESSAGE_CIRCLE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M17 2H7C4.24 2 2 4.23 2 6.98v6.98c0 2.75 2.24 4.98 5 4.98h1.5c.27 0 .63.18.8.4l1.5 1.99c.66.88 1.74.88 2.4 0l1.5-1.99c.19-.25.49-.4.8-.4H17c2.76 0 5-2.23 5-4.98V6.98C22 4.23 19.76 2 17 2zM8 12c-.56 0-1-.45-1-1s.45-1 1-1 1 .45 1 1-.44 1-1 1zm4 0c-.56 0-1-.45-1-1s.45-1 1-1 1 .45 1 1-.44 1-1 1zm4 0c-.56 0-1-.45-1-1s.45-1 1-1 1 .45 1 1-.44 1-1 1z"/></svg>"##;

const CROWN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M17 22H7c-.41 0-.75-.34-.75-.75s.34-.75.75-.75h10c.41 0 .75.34.75.75s-.34.75-.75.75zM20.35 5.52l-4 2.86c-.53.38-1.29.15-1.52-.46l-1.89-5.04c-.32-.87-1.55-.87-1.87 0l-1.9 5.03c-.23.62-.98.85-1.51.46l-4-2.86c-.8-.56-1.86.23-1.53 1.16l4.16 11.65c.14.4.52.66.94.66h9.53c.42 0 .8-.27.94-.66l4.16-11.65c.34-.93-.72-1.72-1.51-1.15zm-5.85 9.23h-5c-.41 0-.75-.34-.75-.75s.34-.75.75-.75h5c.41 0 .75.34.75.75s-.34.75-.75.75z"/></svg>"##;

const PANEL_LEFT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M2 7.811v8.38c0 1.49.36 2.73 1.05 3.68.29.42.66.79 1.08 1.08.82.6 1.86.95 3.09 1.03V2.031C3.94 2.241 2 4.371 2 7.811zM20.95 4.13c-.29-.42-.66-.79-1.08-1.08C18.92 2.36 17.68 2 16.19 2H8.72v20h7.47c3.64 0 5.81-2.17 5.81-5.81V7.81c0-1.49-.36-2.73-1.05-3.68zm-5.45 9.9c.29.29.29.77 0 1.06-.15.15-.34.22-.53.22s-.38-.07-.53-.22l-2.56-2.56a.754.754 0 010-1.06l2.56-2.56c.29-.29.77-.29 1.06 0 .29.29.29.77 0 1.06L13.48 12l2.02 2.03z"/></svg>"##;

const MORE_HORIZONTAL: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><circle cx="5.4" cy="12" r="2.15"/><circle cx="12" cy="12" r="2.15"/><circle cx="18.6" cy="12" r="2.15"/></svg>"##;

const WAVEFORM: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><rect x="2.2" y="8.8" width="2.4" height="6.4" rx="1.2"/><rect x="6.5" y="5.4" width="2.4" height="13.2" rx="1.2"/><rect x="10.8" y="2.6" width="2.4" height="18.8" rx="1.2"/><rect x="15.1" y="5.4" width="2.4" height="13.2" rx="1.2"/><rect x="19.4" y="8.8" width="2.4" height="6.4" rx="1.2"/></svg>"##;

// Window Controls & Utility Actions
const MINUS: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><rect x="4" y="10.55" width="16" height="2.9" rx="1.45"/></svg>"##;

const SQUARE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path fill-rule="evenodd" clip-rule="evenodd" d="M8.4 3.5h7.2c3.2 0 4.9 1.7 4.9 4.9v7.2c0 3.2-1.7 4.9-4.9 4.9H8.4c-3.2 0-4.9-1.7-4.9-4.9V8.4c0-3.2 1.7-4.9 4.9-4.9zM8.6 6.2c-1.5 0-2.4.9-2.4 2.4v6.8c0 1.5.9 2.4 2.4 2.4h6.8c1.5 0 2.4-.9 2.4-2.4V8.6c0-1.5-.9-2.4-2.4-2.4H8.6z"/></svg>"##;

const RESTORE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path fill-rule="evenodd" clip-rule="evenodd" d="M7.2 7.5h6.1c2.4 0 3.7 1.3 3.7 3.7v6.1c0 2.4-1.3 3.7-3.7 3.7H7.2c-2.4 0-3.7-1.3-3.7-3.7v-6.1c0-2.4 1.3-3.7 3.7-3.7zM7.4 10c-.9 0-1.4.5-1.4 1.4v5.7c0 .9.5 1.4 1.4 1.4h5.7c.9 0 1.4-.5 1.4-1.4v-5.7c0-.9-.5-1.4-1.4-1.4H7.4z"/><path d="M10.7 3h5.6c2.6 0 4.2 1.6 4.2 4.2v5.6c0 1.9-.9 3.2-2.4 3.7v-2.7c.1-.3.1-.6.1-1V7.6c0-1.5-.8-2.3-2.3-2.3h-5.2c-.4 0-.7 0-1 .1H7.1c.5-1.5 1.7-2.4 3.6-2.4z"/></svg>"##;

const X_ICON: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M18.64 5.36a1.38 1.38 0 00-1.95 0L12 10.05 7.31 5.36a1.38 1.38 0 00-1.95 1.95L10.05 12l-4.69 4.69a1.38 1.38 0 101.95 1.95L12 13.95l4.69 4.69a1.38 1.38 0 001.95-1.95L13.95 12l4.69-4.69a1.38 1.38 0 000-1.95z"/></svg>"##;

const COPY: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M16 12.9v4.2c0 3.5-1.4 4.9-4.9 4.9H6.9C3.4 22 2 20.6 2 17.1v-4.2C2 9.4 3.4 8 6.9 8h4.2c3.5 0 4.9 1.4 4.9 4.9z"/><path d="M17.1 2h-4.2C9.817 2 8.37 3.094 8.07 5.739c-.064.553.395 1.011.952 1.011H11.1c4.2 0 6.15 1.95 6.15 6.15v2.078c0 .557.457 1.015 1.01.952C20.907 15.63 22 14.183 22 11.1V6.9C22 3.4 20.6 2 17.1 2z"/></svg>"##;

const CHECK: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M12 2C6.49 2 2 6.49 2 12s4.49 10 10 10 10-4.49 10-10S17.51 2 12 2zm4.78 7.7l-5.67 5.67a.75.75 0 01-1.06 0l-2.83-2.83a.754.754 0 010-1.06c.29-.29.77-.29 1.06 0l2.3 2.3 5.14-5.14c.29-.29.77-.29 1.06 0 .29.29.29.76 0 1.06z"/></svg>"##;

const SEND: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M16.14 2.96l-9.03 3c-6.07 2.03-6.07 5.34 0 7.36l2.68.89.89 2.68c2.02 6.07 5.34 6.07 7.36 0l3.01-9.02c1.34-4.05-.86-6.26-4.91-4.91zm.32 5.38l-3.8 3.82c-.15.15-.34.22-.53.22s-.38-.07-.53-.22a.754.754 0 010-1.06l3.8-3.82c.29-.29.77-.29 1.06 0 .29.29.29.77 0 1.06z"/></svg>"##;

const LOG_OUT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M16.8 2h-2.6C11 2 9 4 9 7.2v4.05h6.25c.41 0 .75.34.75.75s-.34.75-.75.75H9v4.05C9 20 11 22 14.2 22h2.59c3.2 0 5.2-2 5.2-5.2V7.2C22 4 20 2 16.8 2z"/><path d="M4.561 11.25l2.07-2.07c.15-.15.22-.34.22-.53s-.07-.39-.22-.53a.754.754 0 00-1.06 0l-3.35 3.35c-.29.29-.29.77 0 1.06l3.35 3.35c.29.29.77.29 1.06 0 .29-.29.29-.77 0-1.06l-2.07-2.07h4.44v-1.5h-4.44z"/></svg>"##;

// Supporting UI Glyphs
const MUSIC_NOTE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M20.89 5.179v11.3c0 1.98-1.61 3.59-3.59 3.59a3.6 3.6 0 01-3.59-3.59c0-1.97 1.62-3.58 3.59-3.58.84 0 1.59.29 2.2.77v-5.95l-9.21 2.62v8.07a3.6 3.6 0 01-3.59 3.59c-1.98 0-3.59-1.61-3.59-3.59 0-1.97 1.61-3.58 3.59-3.58.83 0 1.58.29 2.19.76v-8.84c0-1.47.89-2.61 2.3-2.99l5.78-1.58c1.17-.32 2.16-.21 2.86.33.71.53 1.06 1.43 1.06 2.67z"/></svg>"##;

const ALERT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M21.76 15.92L15.36 4.4C14.5 2.85 13.31 2 12 2s-2.5.85-3.36 2.4l-6.4 11.52c-.81 1.47-.9 2.88-.25 3.99.65 1.11 1.93 1.72 3.61 1.72h12.8c1.68 0 2.96-.61 3.61-1.72.65-1.11.56-2.53-.25-3.99zM11.25 9c0-.41.34-.75.75-.75s.75.34.75.75v5c0 .41-.34.75-.75.75s-.75-.34-.75-.75V9zm1.46 8.71l-.15.12c-.06.04-.12.07-.18.09-.06.03-.12.05-.19.06-.06.01-.13.02-.19.02s-.13-.01-.2-.02a.636.636 0 01-.18-.06.757.757 0 01-.18-.09l-.15-.12c-.18-.19-.29-.45-.29-.71 0-.26.11-.52.29-.71l.15-.12c.06-.04.12-.07.18-.09.06-.03.12-.05.18-.06.13-.03.27-.03.39 0 .07.01.13.03.19.06.06.02.12.05.18.09l.15.12c.18.19.29.45.29.71 0 .26-.11.52-.29.71z"/></svg>"##;

const CHEVRON_UP: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M19.57 14.13L12.97 7.53A1.38 1.38 0 0 1 11.03 9.47L17.63 16.07A1.38 1.38 0 0 1 19.57 14.13Z"/><path d="M11.03 7.53L4.43 14.13A1.38 1.38 0 0 1 6.37 16.07L12.97 9.47A1.38 1.38 0 0 1 11.03 7.53Z"/></svg>"##;

const CHEVRON_DOWN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M4.43 9.87L11.03 16.47A1.38 1.38 0 0 1 12.97 14.53L6.37 7.93A1.38 1.38 0 0 1 4.43 9.87Z"/><path d="M12.97 16.47L19.57 9.87A1.38 1.38 0 0 1 17.63 7.93L11.03 14.53A1.38 1.38 0 0 1 12.97 16.47Z"/></svg>"##;

const CHEVRON_LEFT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M14.13 4.43L7.53 11.03A1.38 1.38 0 0 1 9.47 12.97L16.07 6.37A1.38 1.38 0 0 1 14.13 4.43Z"/><path d="M7.53 12.97L14.13 19.57A1.38 1.38 0 0 1 16.07 17.63L9.47 11.03A1.38 1.38 0 0 1 7.53 12.97Z"/></svg>"##;

const CHEVRON_RIGHT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M9.87 19.57L16.47 12.97A1.38 1.38 0 0 1 14.53 11.03L7.93 17.63A1.38 1.38 0 0 1 9.87 19.57Z"/><path d="M16.47 11.03L9.87 4.43A1.38 1.38 0 0 1 7.93 6.37L14.53 12.97A1.38 1.38 0 0 1 16.47 11.03Z"/></svg>"##;

const PLUS: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M18.6 10.6h-5.2V5.4a1.4 1.4 0 10-2.8 0v5.2H5.4a1.4 1.4 0 100 2.8h5.2v5.2a1.4 1.4 0 102.8 0v-5.2h5.2a1.4 1.4 0 100-2.8z"/></svg>"##;

const REFRESH_CW: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M20.04 15.75A8.88 8.88 0 1 1 19.84 7.83A1.27 1.27 0 0 1 17.58 9.03A6.32 6.32 0 1 0 17.73 14.67A1.27 1.27 0 0 1 20.04 15.75Z"/><path d="M19.97 4.24Q20.8 3.6 20.74 4.65L20.46 9.15Q20.4 10.2 19.38 9.95L15.22 8.95Q14.2 8.7 15.03 8.06Z"/></svg>"##;

const TRASH_2: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M21.07 5.23c-1.61-.16-3.22-.28-4.84-.37v-.01l-.22-1.3c-.15-.92-.37-2.3-2.71-2.3h-2.62c-2.33 0-2.55 1.32-2.71 2.29l-.21 1.28c-.93.06-1.86.12-2.79.21l-2.04.2c-.42.04-.72.41-.68.82.04.41.4.71.82.67l2.04-.2c5.24-.52 10.52-.32 15.82.21h.08c.38 0 .71-.29.75-.68a.766.766 0 00-.69-.82zM19.23 8.14c-.24-.25-.57-.39-.91-.39H5.68c-.34 0-.68.14-.91.39-.23.25-.36.59-.34.94l.62 10.26c.11 1.52.25 3.42 3.74 3.42h6.42c3.49 0 3.63-1.89 3.74-3.42l.62-10.25c.02-.36-.11-.7-.34-.95zm-5.57 9.61h-3.33c-.41 0-.75-.34-.75-.75s.34-.75.75-.75h3.33c.41 0 .75.34.75.75s-.34.75-.75.75zm.84-4h-5c-.41 0-.75-.34-.75-.75s.34-.75.75-.75h5c.41 0 .75.34.75.75s-.34.75-.75.75z"/></svg>"##;

const LINK_2: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M7.2 17.45A5.45 5.45 0 0 1 7.2 6.55A1.25 1.25 0 0 1 7.2 9.05A2.95 2.95 0 0 0 7.2 14.95A1.25 1.25 0 0 1 7.2 17.45Z"/><rect x="6.8" y="6.55" width="3.9" height="2.5" rx="1.25"/><rect x="6.8" y="14.95" width="3.9" height="2.5" rx="1.25"/><path d="M16.8 6.55A5.45 5.45 0 0 1 16.8 17.45A1.25 1.25 0 0 1 16.8 14.95A2.95 2.95 0 0 0 16.8 9.05A1.25 1.25 0 0 1 16.8 6.55Z"/><rect x="13.3" y="6.55" width="3.9" height="2.5" rx="1.25"/><rect x="13.3" y="14.95" width="3.9" height="2.5" rx="1.25"/><rect x="7.8" y="10.75" width="8.4" height="2.5" rx="1.25"/></svg>"##;

const FOLDER_PLUS: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M21.017 7.992c.398.566-.076 1.258-.769 1.258H3a1 1 0 01-1-1V6.42C2 3.98 3.98 2 6.42 2h2.32c1.63 0 2.14.53 2.79 1.4l1.4 1.86c.31.41.35.46.93.46h2.79c1.805 0 3.402.897 4.367 2.272zM21.983 11.747a1 1 0 00-1-.997H3a1 1 0 00-1 1v4.9C2 19.6 4.4 22 7.35 22h9.3C19.6 22 22 19.6 22 16.65l-.017-4.903zM14.5 16.75h-1.69v1.75a.749.749 0 11-1.5 0v-1.75H9.5c-.41 0-.75-.34-.75-.75s.34-.75.75-.75h1.81V13.5a.749.749 0 111.5 0v1.75h1.69c.41 0 .75.34.75.75s-.34.75-.75.75z"/></svg>"##;

const MAXIMIZE_2: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M16.19 2H7.81C4.17 2 2 4.17 2 7.81v8.37C2 19.83 4.17 22 7.81 22h8.37c3.64 0 5.81-2.17 5.81-5.81V7.81C22 4.17 19.83 2 16.19 2zm-4.66 11.53l-3.72 3.72H10c.41 0 .75.34.75.75s-.34.75-.75.75H6c-.1 0-.2-.02-.29-.06a.782.782 0 01-.41-.41.868.868 0 01-.05-.28v-4c0-.41.34-.75.75-.75s.75.34.75.75v2.19l3.72-3.72c.29-.29.77-.29 1.06 0 .29.29.29.77 0 1.06zM18.75 10c0 .41-.34.75-.75.75s-.75-.34-.75-.75V7.81l-3.72 3.72c-.15.15-.34.22-.53.22s-.38-.07-.53-.22a.754.754 0 010-1.06l3.72-3.72H14c-.41 0-.75-.34-.75-.75s.34-.75.75-.75h4c.1 0 .19.02.29.06.18.08.33.22.41.41.03.09.05.18.05.28v4z"/></svg>"##;

const MINIMIZE_2: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path fill-rule="evenodd" clip-rule="evenodd" d="M16.19 2H7.81C4.17 2 2 4.17 2 7.81v8.37C2 19.83 4.17 22 7.81 22h8.37c3.64 0 5.81-2.17 5.81-5.81V7.81C22 4.17 19.83 2 16.19 2zM18.53 6.53l-3.12 3.12h2.09c.41 0 .75.34.75.75s-.34.75-.75.75h-3.9c-.1 0-.2-.02-.29-.06a.78.78 0 01-.41-.41.79.79 0 01-.05-.28V6.5c0-.41.34-.75.75-.75s.75.34.75.75v2.09l3.12-3.12a.75.75 0 011.06 1.06zM5.47 17.47l3.12-3.12H6.5c-.41 0-.75-.34-.75-.75s.34-.75.75-.75h3.9c.1 0 .2.02.29.06.18.08.33.22.41.41.03.09.05.18.05.28v3.9c0 .41-.34.75-.75.75s-.75-.34-.75-.75v-2.09l-3.12 3.12a.75.75 0 11-1.06-1.06z"/></svg>"##;

const DOWNLOAD: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M16.8 9h-4.05v4.44l2.07-2.07c.15-.15.34-.22.53-.22s.38.07.53.22c.29.29.29.77 0 1.06l-3.35 3.35c-.29.29-.77.29-1.06 0l-3.35-3.35a.754.754 0 010-1.06c.29-.29.77-.29 1.06 0l2.07 2.07V9H7.2C4 9 2 11 2 14.2v2.59C2 20 4 22 7.2 22h9.59c3.2 0 5.2-2 5.2-5.2v-2.6C22 11 20 9 16.8 9zM12.75 2.75c0-.41-.34-.75-.75-.75s-.75.34-.75.75V9h1.5V2.75z"/></svg>"##;

const ARROW_UP_DOWN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M16.19 2H7.81C4.17 2 2 4.17 2 7.81v8.37C2 19.83 4.17 22 7.81 22h8.37c3.64 0 5.81-2.17 5.81-5.81V7.81C22 4.17 19.83 2 16.19 2zm-5.2 15c0 .1-.02.19-.06.29-.08.18-.22.33-.41.41a.717.717 0 01-.58 0 .776.776 0 01-.24-.16l-2.95-2.95a.754.754 0 010-1.06c.29-.29.77-.29 1.06 0l1.67 1.67V7c0-.41.34-.75.75-.75s.76.34.76.75v10zm6.25-6.52c-.15.15-.34.22-.53.22s-.38-.07-.53-.22l-1.67-1.67V17c0 .41-.34.75-.75.75s-.75-.34-.75-.75V7c0-.1.02-.19.06-.29.08-.18.22-.33.41-.41.18-.08.39-.08.57 0 .09.04.17.09.24.16l2.95 2.95c.29.3.29.78 0 1.07z"/></svg>"##;

const DISC: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm0 12.5a2.5 2.5 0 010-5 2.5 2.5 0 010 5z"/></svg>"##;

const PICTURE_IN_PICTURE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M16.19 2H7.81C4.17 2 2 4.17 2 7.81v8.37C2 19.83 4.17 22 7.81 22h8.37c3.64 0 5.81-2.17 5.81-5.81V7.81C22 4.17 19.83 2 16.19 2zm2.31 14.4c0 1.5-.6 2.1-2.1 2.1h-3.8c-1.5 0-2.1-.6-2.1-2.1v-1.8c0-1.5.6-2.1 2.1-2.1h3.8c1.5 0 2.1.6 2.1 2.1v1.8z"/></svg>"##;

const ALIGN_LEFT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><rect x="3.0" y="4.7" width="18.0" height="2.7" rx="1.35"/><rect x="3.0" y="10.65" width="11.5" height="2.7" rx="1.35"/><rect x="3.0" y="16.6" width="15.0" height="2.7" rx="1.35"/></svg>"##;

const ALIGN_CENTER: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><rect x="3.0" y="4.7" width="18.0" height="2.7" rx="1.35"/><rect x="6.25" y="10.65" width="11.5" height="2.7" rx="1.35"/><rect x="4.5" y="16.6" width="15.0" height="2.7" rx="1.35"/></svg>"##;

const ALIGN_RIGHT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><rect x="3.0" y="4.7" width="18.0" height="2.7" rx="1.35"/><rect x="9.5" y="10.65" width="11.5" height="2.7" rx="1.35"/><rect x="6.0" y="16.6" width="15.0" height="2.7" rx="1.35"/></svg>"##;

const DEVICES: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M5.5 4C3.57 4 2 5.57 2 7.5v7C2 16.43 3.57 18 5.5 18H12v-7.5C12 8.57 13.57 7 15.5 7H20V6.5C20 5.12 18.88 4 17.5 4H5.5zM1.5 19.5c0-.69.56-1.25 1.25-1.25H12v2.5H2.75c-.69 0-1.25-.56-1.25-1.25z"/><path fill-rule="evenodd" clip-rule="evenodd" d="M15.5 8.75c-1.1 0-2 .9-2 2v8.5c0 1.1.9 2 2 2h4.75c1.1 0 2-.9 2-2v-8.5c0-1.1-.9-2-2-2H15.5zm2.38 9.25a1 1 0 100 2 1 1 0 000-2z"/></svg>"##;

cached_icon!(home, HOME);
cached_icon!(search, SEARCH);
cached_icon!(library, LIBRARY);
cached_icon!(heart, HEART);
cached_icon!(heart_filled, HEART_FILLED);
cached_icon!(list_music, LIST_MUSIC);
cached_icon!(list_plus, LIST_PLUS);
cached_icon!(history, HISTORY);
cached_icon!(settings, SETTINGS);
cached_icon!(play, PLAY);
cached_icon!(pause, PAUSE);
cached_icon!(loading, LOADING);
cached_icon!(skip_back, SKIP_BACK);
cached_icon!(skip_forward, SKIP_FORWARD);
cached_icon!(shuffle, SHUFFLE);
cached_icon!(repeat, REPEAT);
cached_icon!(repeat_one, REPEAT_ONE);
cached_icon!(volume_2, VOLUME_2);
cached_icon!(volume_1, VOLUME_1);
cached_icon!(volume_x, VOLUME_X);
cached_icon!(mic_2, MIC_2);
cached_icon!(lyrics_badge, LYRICS_BADGE);
cached_icon!(sliders, SLIDERS);
cached_icon!(sliders_h, SLIDERS_H);
cached_icon!(users, USERS);
cached_icon!(user, USER);
cached_icon!(user_plus, USER_PLUS);
cached_icon!(headphones, HEADPHONES);
cached_icon!(message_circle, MESSAGE_CIRCLE);
cached_icon!(crown, CROWN);
cached_icon!(panel_left, PANEL_LEFT);
cached_icon!(more_horizontal, MORE_HORIZONTAL);
cached_icon!(waveform, WAVEFORM);
cached_icon!(minus, MINUS);
cached_icon!(square, SQUARE);
cached_icon!(restore, RESTORE);
cached_icon!(x, X_ICON);
cached_icon!(copy, COPY);
cached_icon!(check, CHECK);
cached_icon!(send, SEND);
cached_icon!(log_out, LOG_OUT);
cached_icon!(music_note, MUSIC_NOTE);
cached_icon!(alert, ALERT);
cached_icon!(chevron_up, CHEVRON_UP);
cached_icon!(chevron_down, CHEVRON_DOWN);
cached_icon!(chevron_left, CHEVRON_LEFT);
cached_icon!(chevron_right, CHEVRON_RIGHT);
cached_icon!(plus, PLUS);
cached_icon!(refresh_cw, REFRESH_CW);
cached_icon!(trash_2, TRASH_2);
cached_icon!(link_2, LINK_2);
cached_icon!(folder_plus, FOLDER_PLUS);
cached_icon!(maximize_2, MAXIMIZE_2);
cached_icon!(minimize_2, MINIMIZE_2);
cached_icon!(download, DOWNLOAD);
cached_icon!(arrow_up_down, ARROW_UP_DOWN);
cached_icon!(disc, DISC);
cached_icon!(picture_in_picture, PICTURE_IN_PICTURE);
cached_icon!(align_left, ALIGN_LEFT);
cached_icon!(align_center, ALIGN_CENTER);
cached_icon!(align_right, ALIGN_RIGHT);
cached_icon!(devices, DEVICES);
