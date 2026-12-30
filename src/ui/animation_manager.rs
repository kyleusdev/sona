use std::time::Instant;

use iced::widget::image::Handle as ImageHandle;
use iced::{Animation, Color};

use crate::app::theme::palette;
use crate::audio::eq::{EQ_BAND_COUNT, EqPreset};
use crate::storage::config::SeekBarStyle;
use crate::ui::animated_controls::{
    SOURCE_PILL_SPACING, SOURCE_PILL_WIDTHS, WAVE_MOOD_PILL_SPACING, WAVE_MOOD_PILL_WIDTHS,
    bool_target, step_toggle, toggle_is_moving, variable_pill_slot,
};
use crate::ui::animation_presets::{
    AnimationPreset, CriticallyDampedSpring, MotionCurve, TimedTransition, exp_approach, presets,
    staggered,
};

/// Authoritative boolean targets for every animated toggle switch in Sona.
///
/// Keeping targets driven directly by real state guarantees switches always stay 100% in sync
/// whether toggled by click, preset auto-enable, or remote listening-room sync.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ToggleTargets {
    pub eq_enabled: bool,
    pub room_guest_queue: bool,
    pub room_collaborative: bool,
    pub continue_where_left_off: bool,
    pub auto_update_yt_dlp: bool,
    pub loudness_normalization: bool,
    pub sinc_resampler: bool,
    pub true_peak_limiter: bool,
    pub prefer_native_sample_rate: bool,
    pub prefer_local_lossless: bool,
    pub use_ytm_premium_cookies: bool,
    pub smtc_enabled: bool,
    pub discord_rpc_enabled: bool,
    pub tray_enabled: bool,
    pub hide_to_tray_on_close: bool,
    pub reduce_animations: bool,
    pub show_tracks_listened: bool,
    pub lyrics_centered: bool,
    pub lyrics_active_pill: bool,
    pub cover_adaptive_theme: bool,
    pub glass_enabled: bool,
    pub cover_visualizer_enabled: bool,
    pub particle_parallax: bool,
    pub artist_avatars: bool,
}

/// Smoothly animated `0.0..=1.0` thumb progress values for every toggle switch in Sona.
#[derive(Debug, Clone, Copy)]
pub struct ToggleAnimations {
    pub eq_enabled: f32,
    pub room_guest_queue: f32,
    pub room_collaborative: f32,
    pub continue_where_left_off: f32,
    pub auto_update_yt_dlp: f32,
    pub loudness_normalization: f32,
    pub sinc_resampler: f32,
    pub true_peak_limiter: f32,
    pub prefer_native_sample_rate: f32,
    pub prefer_local_lossless: f32,
    pub use_ytm_premium_cookies: f32,
    pub smtc_enabled: f32,
    pub discord_rpc_enabled: f32,
    pub tray_enabled: f32,
    pub hide_to_tray_on_close: f32,
    pub reduce_animations: f32,
    pub show_tracks_listened: f32,
    pub lyrics_centered: f32,
    pub lyrics_active_pill: f32,
    pub cover_adaptive_theme: f32,
    pub glass_enabled: f32,
    pub cover_visualizer_enabled: f32,
    pub particle_parallax: f32,
    pub artist_avatars: f32,
}

impl ToggleAnimations {
    pub fn from_targets(t: ToggleTargets) -> Self {
        Self {
            eq_enabled: bool_target(t.eq_enabled),
            room_guest_queue: bool_target(t.room_guest_queue),
            room_collaborative: bool_target(t.room_collaborative),
            continue_where_left_off: bool_target(t.continue_where_left_off),
            auto_update_yt_dlp: bool_target(t.auto_update_yt_dlp),
            loudness_normalization: bool_target(t.loudness_normalization),
            sinc_resampler: bool_target(t.sinc_resampler),
            true_peak_limiter: bool_target(t.true_peak_limiter),
            prefer_native_sample_rate: bool_target(t.prefer_native_sample_rate),
            prefer_local_lossless: bool_target(t.prefer_local_lossless),
            use_ytm_premium_cookies: bool_target(t.use_ytm_premium_cookies),
            smtc_enabled: bool_target(t.smtc_enabled),
            discord_rpc_enabled: bool_target(t.discord_rpc_enabled),
            tray_enabled: bool_target(t.tray_enabled),
            hide_to_tray_on_close: bool_target(t.hide_to_tray_on_close),
            reduce_animations: bool_target(t.reduce_animations),
            show_tracks_listened: bool_target(t.show_tracks_listened),
            lyrics_centered: bool_target(t.lyrics_centered),
            lyrics_active_pill: bool_target(t.lyrics_active_pill),
            cover_adaptive_theme: bool_target(t.cover_adaptive_theme),
            glass_enabled: bool_target(t.glass_enabled),
            cover_visualizer_enabled: bool_target(t.cover_visualizer_enabled),
            particle_parallax: bool_target(t.particle_parallax),
            artist_avatars: bool_target(t.artist_avatars),
        }
    }

    pub fn tick(&mut self, targets: ToggleTargets, dt: f32) {
        self.eq_enabled = step_toggle(self.eq_enabled, targets.eq_enabled, dt);
        self.room_guest_queue = step_toggle(self.room_guest_queue, targets.room_guest_queue, dt);
        self.room_collaborative =
            step_toggle(self.room_collaborative, targets.room_collaborative, dt);
        self.continue_where_left_off = step_toggle(
            self.continue_where_left_off,
            targets.continue_where_left_off,
            dt,
        );
        self.auto_update_yt_dlp =
            step_toggle(self.auto_update_yt_dlp, targets.auto_update_yt_dlp, dt);
        self.loudness_normalization = step_toggle(
            self.loudness_normalization,
            targets.loudness_normalization,
            dt,
        );
        self.sinc_resampler = step_toggle(self.sinc_resampler, targets.sinc_resampler, dt);
        self.true_peak_limiter = step_toggle(self.true_peak_limiter, targets.true_peak_limiter, dt);
        self.prefer_native_sample_rate = step_toggle(
            self.prefer_native_sample_rate,
            targets.prefer_native_sample_rate,
            dt,
        );
        self.prefer_local_lossless = step_toggle(
            self.prefer_local_lossless,
            targets.prefer_local_lossless,
            dt,
        );
        self.use_ytm_premium_cookies = step_toggle(
            self.use_ytm_premium_cookies,
            targets.use_ytm_premium_cookies,
            dt,
        );
        self.smtc_enabled = step_toggle(self.smtc_enabled, targets.smtc_enabled, dt);
        self.discord_rpc_enabled =
            step_toggle(self.discord_rpc_enabled, targets.discord_rpc_enabled, dt);
        self.tray_enabled = step_toggle(self.tray_enabled, targets.tray_enabled, dt);
        self.hide_to_tray_on_close = step_toggle(
            self.hide_to_tray_on_close,
            targets.hide_to_tray_on_close,
            dt,
        );
        self.reduce_animations = step_toggle(self.reduce_animations, targets.reduce_animations, dt);
        self.show_tracks_listened =
            step_toggle(self.show_tracks_listened, targets.show_tracks_listened, dt);
        self.lyrics_centered = step_toggle(self.lyrics_centered, targets.lyrics_centered, dt);
        self.lyrics_active_pill =
            step_toggle(self.lyrics_active_pill, targets.lyrics_active_pill, dt);
        self.cover_adaptive_theme =
            step_toggle(self.cover_adaptive_theme, targets.cover_adaptive_theme, dt);
        self.glass_enabled = step_toggle(self.glass_enabled, targets.glass_enabled, dt);
        self.cover_visualizer_enabled = step_toggle(
            self.cover_visualizer_enabled,
            targets.cover_visualizer_enabled,
            dt,
        );
        self.particle_parallax = step_toggle(self.particle_parallax, targets.particle_parallax, dt);
        self.artist_avatars = step_toggle(self.artist_avatars, targets.artist_avatars, dt);
    }

    pub fn is_moving(&self, targets: ToggleTargets) -> bool {
        toggle_is_moving(self.eq_enabled, targets.eq_enabled)
            || toggle_is_moving(self.room_guest_queue, targets.room_guest_queue)
            || toggle_is_moving(self.room_collaborative, targets.room_collaborative)
            || toggle_is_moving(
                self.continue_where_left_off,
                targets.continue_where_left_off,
            )
            || toggle_is_moving(self.auto_update_yt_dlp, targets.auto_update_yt_dlp)
            || toggle_is_moving(self.loudness_normalization, targets.loudness_normalization)
            || toggle_is_moving(self.sinc_resampler, targets.sinc_resampler)
            || toggle_is_moving(self.true_peak_limiter, targets.true_peak_limiter)
            || toggle_is_moving(
                self.prefer_native_sample_rate,
                targets.prefer_native_sample_rate,
            )
            || toggle_is_moving(self.prefer_local_lossless, targets.prefer_local_lossless)
            || toggle_is_moving(
                self.use_ytm_premium_cookies,
                targets.use_ytm_premium_cookies,
            )
            || toggle_is_moving(self.smtc_enabled, targets.smtc_enabled)
            || toggle_is_moving(self.discord_rpc_enabled, targets.discord_rpc_enabled)
            || toggle_is_moving(self.tray_enabled, targets.tray_enabled)
            || toggle_is_moving(self.hide_to_tray_on_close, targets.hide_to_tray_on_close)
            || toggle_is_moving(self.reduce_animations, targets.reduce_animations)
            || toggle_is_moving(self.show_tracks_listened, targets.show_tracks_listened)
            || toggle_is_moving(self.lyrics_centered, targets.lyrics_centered)
            || toggle_is_moving(self.lyrics_active_pill, targets.lyrics_active_pill)
            || toggle_is_moving(self.cover_adaptive_theme, targets.cover_adaptive_theme)
            || toggle_is_moving(self.glass_enabled, targets.glass_enabled)
            || toggle_is_moving(
                self.cover_visualizer_enabled,
                targets.cover_visualizer_enabled,
            )
            || toggle_is_moving(self.particle_parallax, targets.particle_parallax)
            || toggle_is_moving(self.artist_avatars, targets.artist_avatars)
    }
}

/// Crossfade state pairing an outgoing `ImageHandle` with an incoming `ImageHandle` so images
/// never flash to blank during track switches or asynchronous image decoding / blurring.
#[derive(Debug, Clone)]
pub struct ImageCrossfade {
    pub current_url: Option<String>,
    pub current_handle: Option<ImageHandle>,
    pub previous_handle: Option<ImageHandle>,
    pub transition: TimedTransition,
}

impl ImageCrossfade {
    pub fn new(preset: AnimationPreset) -> Self {
        Self {
            current_url: None,
            current_handle: None,
            previous_handle: None,
            transition: TimedTransition::settled(preset),
        }
    }

    /// Transitions toward `next_url` using `next_handle` if already decoded in L1 cache.
    ///
    /// If `next_handle` is `None` (still loading/blurring off-thread), `previous_handle` preserves
    /// the outgoing image cleanly so the UI NEVER flashes to black while waiting.
    pub fn set_target(
        &mut self,
        next_url: Option<String>,
        next_handle: Option<ImageHandle>,
        now: Instant,
    ) {
        if self.current_url == next_url && next_handle.is_none() {
            return;
        }

        let url_changed = self.current_url != next_url;
        if url_changed {
            // Preserve the last rendered image as outgoing layer during async load.
            if let Some(prev) = self.current_handle.take() {
                self.previous_handle = Some(prev);
            }
            self.current_url = next_url;
        }

        if let Some(handle) = next_handle {
            let had_different = url_changed || self.current_handle.is_none();
            self.current_handle = Some(handle);
            if had_different {
                self.transition.trigger(now);
            }
        } else if self.current_url.is_none() {
            // Track explicitly has no artwork — crossfade cleanly out to fallback placeholder.
            self.current_handle = None;
            if self.previous_handle.is_some() {
                self.transition.trigger(now);
            }
        }
    }

    /// Called when an asynchronous decode/blur completes for `url`.
    pub fn on_handle_ready(&mut self, url: &str, handle: ImageHandle, now: Instant) {
        if self.current_url.as_deref() != Some(url) {
            return;
        }
        if self.current_handle.is_none() {
            self.current_handle = Some(handle);
            self.transition.trigger(now);
        }
    }

    /// Advances the crossfade and drops `previous_handle` once settled to free RAM immediately.
    pub fn tick(&mut self, now: Instant) -> bool {
        let animating = self.transition.tick(now);
        if !animating && (self.current_handle.is_some() || self.current_url.is_none()) {
            self.previous_handle = None;
        }
        animating
    }

    pub fn progress(&self, now: Instant) -> f32 {
        if self.current_handle.is_none()
            && self.previous_handle.is_some()
            && self.current_url.is_some()
        {
            // Still waiting on async decode/blur for new URL: keep outgoing image at full opacity.
            0.0
        } else {
            self.transition.progress(now)
        }
    }

    pub fn is_animating(&self, now: Instant) -> bool {
        self.transition.is_animating(now)
    }
}

/// Centralized **Quiet Precision** animation controller shared across Sona's UI.
///
/// Replaces scattered ad-hoc interpolation fields and provides a single authoritative
/// `needs_frames()` check so settled idle screens drop to ~0% GUI CPU.
pub struct AnimationManager {
    pub start: Instant,
    pub now: Instant,
    pub time: f32,

    // Panel, Drawer, Disclosure & Modal Animations
    pub sidebar: Animation<bool>,
    pub playlists_expanded: Animation<bool>,
    pub settings_advanced: Animation<bool>,
    pub advanced_cookies: Animation<bool>,
    pub context_menu_playlists: Animation<bool>,
    pub room_settings: Animation<bool>,
    pub room_server_config: Animation<bool>,
    pub lyrics_import: Animation<bool>,
    pub wave_config: Animation<bool>,
    pub library_search: Animation<bool>,
    pub library_local: Animation<bool>,
    pub library_tab_underline: [Animation<bool>; 4],
    pub custom_theme: Animation<bool>,
    pub custom_slot_picker_anim: [Animation<bool>; 5],
    pub bg_controls: Animation<bool>,
    pub glass_controls: Animation<bool>,
    pub particle_controls: Animation<bool>,
    pub custom_url: Animation<bool>,
    pub preset_save: Animation<bool>,
    pub queue_carousel: Animation<bool>,
    pub fullscreen: Animation<bool>,
    pub fullscreen_panel: Animation<bool>,
    pub eq_modal: Animation<bool>,
    pub rooms_modal: Animation<bool>,
    pub connect_modal: Animation<bool>,
    pub connect_manual_key: Animation<bool>,
    pub playlist_modal: Animation<bool>,
    pub context_menu: Animation<bool>,
    pub toast: Animation<bool>,

    // Coordinated Page, Tab, Track & Artwork Transitions
    pub route_transition: TimedTransition,
    pub settings_tab_transition: TimedTransition,
    pub search_tab_transition: TimedTransition,
    pub library_tab_transition: TimedTransition,
    pub detail_reveal: TimedTransition,
    pub fs_panel_swap: TimedTransition,
    pub like_pop: TimedTransition,
    pub track_transition: TimedTransition,
    pub artwork_crossfade: ImageCrossfade,
    pub backdrop_crossfade: ImageCrossfade,

    // Lyrics Line Transition & Smooth Scroll Spring
    pub lyric_line_transition: TimedTransition,
    pub prev_active_lyric_line: Option<usize>,
    pub lyrics_scroll_spring: CriticallyDampedSpring,
    pub lyrics_scroll_driving: bool,

    // Sidebar Active Route Indicator Springs (smoothly gliding highlight pills across all nav modes)
    pub nav_indicator_spring: CriticallyDampedSpring,
    pub nav_indicator_alpha: f32,
    pub target_nav_indicator_alpha: f32,
    pub top_tabs_pill: CriticallyDampedSpring,
    pub top_tabs_pill_alpha: f32,
    pub target_top_tabs_pill_alpha: f32,
    pub rail_nav_pill: CriticallyDampedSpring,
    pub rail_nav_pill_alpha: f32,
    pub target_rail_nav_pill_alpha: f32,
    pub horiz_rail_pill: CriticallyDampedSpring,
    pub horiz_rail_pill_alpha: f32,
    pub target_horiz_rail_pill_alpha: f32,
    pub carousel_slide: CriticallyDampedSpring,
    pub fs_split_spring: CriticallyDampedSpring,

    // Smooth Animated Toggle Switches (EQ, Rooms, Settings)
    pub toggles: ToggleAnimations,

    // Smoothly Gliding Pill Indicators (Topbar Source Bar, Wave Moods, Segmented Controls)
    pub source_pill_x: CriticallyDampedSpring,
    pub source_pill_w: CriticallyDampedSpring,
    pub wave_mood_pill_x: CriticallyDampedSpring,
    pub wave_mood_pill_w: CriticallyDampedSpring,
    pub vis_mode_pill: CriticallyDampedSpring,
    pub eq_preset_pill: CriticallyDampedSpring,
    pub eq_preset_pill_alpha: f32,
    pub target_eq_preset_pill_alpha: f32,
    pub search_tab_pill: CriticallyDampedSpring,
    pub playlist_tab_pill: CriticallyDampedSpring,
    pub room_tab_pill: CriticallyDampedSpring,
    pub wave_style_pill: CriticallyDampedSpring,
    pub corner_style_pill: CriticallyDampedSpring,
    pub dock_style_pill: CriticallyDampedSpring,
    pub language_pill: CriticallyDampedSpring,
    pub loudness_target_pill: CriticallyDampedSpring,
    pub audio_cache_pill: CriticallyDampedSpring,
    pub settings_tab_pill: CriticallyDampedSpring,

    // Smooth Continuous Display Values & Seek Bar Hover / Preview Demos
    pub wave_phase: f32,
    pub seek_bar_hovered: bool,
    pub seek_bar_hover: f32,
    pub seek_bar_play_blend: f32,
    pub hovered_seek_preview: Option<SeekBarStyle>,
    pub seek_preview_hover: [f32; 6],
    pub seek_preview_phase: [f32; 6],
    pub display_accent: [f32; 3],
    pub target_accent: [f32; 3],
    pub display_eq_bands: [f32; EQ_BAND_COUNT],
    pub display_preamp_db: f32,
    pub display_volume: f32,
    pub visualizer_mode_blend: f32,
    pub target_visualizer_mode: f32,
    pub visualizer_visibility: f32,
    pub target_visualizer_visibility: f32,
}

impl AnimationManager {
    pub fn new(
        now: Instant,
        initial_volume: f32,
        initial_eq_bands: [f32; EQ_BAND_COUNT],
        initial_preamp_db: f32,
        initial_toggles: ToggleTargets,
        initial_eq_preset: EqPreset,
    ) -> Self {
        let make_bool = |initial: bool, preset: AnimationPreset| {
            Animation::new(initial)
                .duration(preset.duration)
                .easing(preset.curve.to_iced_easing())
        };

        let (src_x, src_w) = variable_pill_slot(&SOURCE_PILL_WIDTHS, SOURCE_PILL_SPACING, 0);
        let (mood_x, mood_w) =
            variable_pill_slot(&WAVE_MOOD_PILL_WIDTHS, WAVE_MOOD_PILL_SPACING, 0);
        let (preset_idx, preset_alpha) = match eq_preset_builtin_index(initial_eq_preset) {
            Some(idx) => (idx as f32, 1.0),
            None => (0.0, 0.0),
        };
        const PILL_OMEGA: f32 = 26.0;

        Self {
            start: now,
            now,
            time: 0.0,
            sidebar: make_bool(false, presets::SIDEBAR_TOGGLE),
            playlists_expanded: make_bool(true, presets::PLAYLISTS_COLLAPSE),
            settings_advanced: make_bool(false, presets::DISCLOSURE_SLIDE),
            advanced_cookies: make_bool(false, presets::DISCLOSURE_SLIDE),
            context_menu_playlists: make_bool(false, presets::DISCLOSURE_SLIDE),
            room_settings: make_bool(false, presets::DISCLOSURE_SLIDE),
            room_server_config: make_bool(false, presets::DISCLOSURE_SLIDE),
            lyrics_import: make_bool(false, presets::DISCLOSURE_SLIDE),
            wave_config: make_bool(false, presets::DISCLOSURE_SLIDE),
            library_search: make_bool(false, presets::DISCLOSURE_SLIDE),
            library_local: make_bool(false, presets::DISCLOSURE_SLIDE),
            library_tab_underline: [
                make_bool(true, presets::TAB_SWITCH),
                make_bool(false, presets::TAB_SWITCH),
                make_bool(false, presets::TAB_SWITCH),
                make_bool(false, presets::TAB_SWITCH),
            ],
            custom_theme: make_bool(false, presets::DISCLOSURE_SLIDE),
            custom_slot_picker_anim: [
                make_bool(false, presets::DISCLOSURE_SLIDE),
                make_bool(false, presets::DISCLOSURE_SLIDE),
                make_bool(false, presets::DISCLOSURE_SLIDE),
                make_bool(false, presets::DISCLOSURE_SLIDE),
                make_bool(false, presets::DISCLOSURE_SLIDE),
            ],
            bg_controls: make_bool(false, presets::DISCLOSURE_SLIDE),
            glass_controls: make_bool(false, presets::DISCLOSURE_SLIDE),
            particle_controls: make_bool(false, presets::DISCLOSURE_SLIDE),
            custom_url: make_bool(false, presets::DISCLOSURE_SLIDE),
            preset_save: make_bool(false, presets::DISCLOSURE_SLIDE),
            queue_carousel: make_bool(false, presets::SLIDE_PANEL),
            fullscreen: make_bool(false, presets::FULLSCREEN_OVERLAY),
            fullscreen_panel: make_bool(false, presets::FULLSCREEN_SIDE_PANEL),
            eq_modal: make_bool(false, presets::MODAL_TRANSITION),
            rooms_modal: make_bool(false, presets::MODAL_TRANSITION),
            connect_modal: make_bool(false, presets::MODAL_TRANSITION),
            connect_manual_key: make_bool(false, presets::DISCLOSURE_SLIDE),
            playlist_modal: make_bool(false, presets::MODAL_TRANSITION),
            context_menu: make_bool(false, presets::CONTEXT_MENU),
            toast: make_bool(false, presets::TOAST_TRANSITION),
            route_transition: TimedTransition::settled(presets::SLIDE_ROUTE),
            settings_tab_transition: TimedTransition::settled(presets::TAB_SWITCH),
            search_tab_transition: TimedTransition::settled(presets::TAB_SWITCH),
            library_tab_transition: TimedTransition::settled(presets::TAB_SWITCH),
            detail_reveal: TimedTransition::settled(presets::SLIDE_ROUTE),
            fs_panel_swap: TimedTransition::settled(presets::SLIDE_ROUTE),
            like_pop: TimedTransition::settled(presets::LIKE_POP),
            track_transition: TimedTransition::settled(presets::TRACK_TRANSITION),
            artwork_crossfade: ImageCrossfade::new(presets::ARTWORK_CROSSFADE),
            backdrop_crossfade: ImageCrossfade::new(presets::BACKDROP_CROSSFADE),
            lyric_line_transition: TimedTransition::settled(presets::LYRIC_LINE_TRANSITION),
            prev_active_lyric_line: None,
            lyrics_scroll_spring: CriticallyDampedSpring::new(
                0.0,
                presets::LYRICS_SCROLL_OMEGA,
                0.0008,
            ),
            lyrics_scroll_driving: false,
            nav_indicator_spring: CriticallyDampedSpring::new(0.0, 22.0, 0.002),
            nav_indicator_alpha: 1.0,
            target_nav_indicator_alpha: 1.0,
            top_tabs_pill: CriticallyDampedSpring::new(0.0, 22.0, 0.002),
            top_tabs_pill_alpha: 0.0,
            target_top_tabs_pill_alpha: 0.0,
            rail_nav_pill: CriticallyDampedSpring::new(0.0, 22.0, 0.002),
            rail_nav_pill_alpha: 1.0,
            target_rail_nav_pill_alpha: 1.0,
            horiz_rail_pill: CriticallyDampedSpring::new(0.0, 22.0, 0.002),
            horiz_rail_pill_alpha: 1.0,
            target_horiz_rail_pill_alpha: 1.0,
            carousel_slide: CriticallyDampedSpring::new(0.0, 13.5, 0.002),
            fs_split_spring: CriticallyDampedSpring::new(0.0, 10.5, 0.002),
            toggles: ToggleAnimations::from_targets(initial_toggles),
            source_pill_x: CriticallyDampedSpring::new(src_x, PILL_OMEGA, 0.25),
            source_pill_w: CriticallyDampedSpring::new(src_w, PILL_OMEGA, 0.25),
            wave_mood_pill_x: CriticallyDampedSpring::new(mood_x, PILL_OMEGA, 0.25),
            wave_mood_pill_w: CriticallyDampedSpring::new(mood_w, PILL_OMEGA, 0.25),
            vis_mode_pill: CriticallyDampedSpring::new(0.0, PILL_OMEGA, 0.004),
            eq_preset_pill: CriticallyDampedSpring::new(preset_idx, PILL_OMEGA, 0.004),
            eq_preset_pill_alpha: preset_alpha,
            target_eq_preset_pill_alpha: preset_alpha,
            search_tab_pill: CriticallyDampedSpring::new(0.0, PILL_OMEGA, 0.004),
            playlist_tab_pill: CriticallyDampedSpring::new(0.0, PILL_OMEGA, 0.004),
            room_tab_pill: CriticallyDampedSpring::new(0.0, PILL_OMEGA, 0.004),
            wave_style_pill: CriticallyDampedSpring::new(0.0, PILL_OMEGA, 0.004),
            corner_style_pill: CriticallyDampedSpring::new(1.0, PILL_OMEGA, 0.004),
            dock_style_pill: CriticallyDampedSpring::new(0.0, PILL_OMEGA, 0.004),
            language_pill: CriticallyDampedSpring::new(0.0, PILL_OMEGA, 0.004),
            loudness_target_pill: CriticallyDampedSpring::new(1.0, PILL_OMEGA, 0.004),
            audio_cache_pill: CriticallyDampedSpring::new(1.0, PILL_OMEGA, 0.004),
            settings_tab_pill: CriticallyDampedSpring::new(0.0, PILL_OMEGA, 0.004),
            wave_phase: 0.0,
            seek_bar_hovered: false,
            seek_bar_hover: 0.0,
            seek_bar_play_blend: 0.0,
            hovered_seek_preview: None,
            seek_preview_hover: [0.0; 6],
            seek_preview_phase: [0.0; 6],
            display_accent: palette::DEFAULT_ACCENT_RGB,
            target_accent: palette::DEFAULT_ACCENT_RGB,
            display_eq_bands: initial_eq_bands,
            display_preamp_db: initial_preamp_db,
            display_volume: initial_volume.clamp(0.0, 1.0),
            visualizer_mode_blend: 0.0,
            target_visualizer_mode: 0.0,
            visualizer_visibility: 1.0,
            target_visualizer_visibility: 1.0,
        }
    }

    /// Updates the smoothly rolling topbar source filter pill target `(x, width)`.
    pub fn set_source_filter_index(&mut self, idx: usize) {
        let (x, w) = variable_pill_slot(&SOURCE_PILL_WIDTHS, SOURCE_PILL_SPACING, idx);
        self.source_pill_x.set_target(x);
        self.source_pill_w.set_target(w);
    }

    /// Snaps the topbar source slidebar pill directly to `(x, width)` during active cursor dragging
    /// so the thumb tracks the pointer 1:1 with zero rubber-band lag.
    pub fn drag_source_pill(&mut self, x: f32, w: f32) {
        self.source_pill_x.snap(x);
        self.source_pill_w.snap(w);
    }

    /// Updates the smoothly rolling Home "Моя волна" mood pill target `(x, width)`.
    pub fn set_wave_mood_index(&mut self, idx: usize) {
        let (x, w) = variable_pill_slot(&WAVE_MOOD_PILL_WIDTHS, WAVE_MOOD_PILL_SPACING, idx);
        self.wave_mood_pill_x.set_target(x);
        self.wave_mood_pill_w.set_target(w);
    }

    /// Snaps the Home "Моя волна" mood slidebar pill directly to `(x, width)` during dragging.
    pub fn drag_wave_mood_pill(&mut self, x: f32, w: f32) {
        self.wave_mood_pill_x.snap(x);
        self.wave_mood_pill_w.snap(w);
    }

    /// Updates the smoothly gliding sidebar selection pills across all navigation modes
    /// (`FullSidebar`, `TopTabs`, vertical `IconRail`, and horizontal `IconRail`).
    pub fn sync_nav_pills(
        &mut self,
        full_idx: Option<usize>,
        top_tabs_idx: Option<usize>,
        rail_idx: Option<usize>,
        horiz_rail_idx: Option<usize>,
        snap: bool,
    ) {
        let update_slot = |spring: &mut CriticallyDampedSpring,
                           alpha: &mut f32,
                           target_alpha: &mut f32,
                           idx: Option<usize>| {
            if let Some(i) = idx {
                let target = i as f32;
                if snap || (*alpha < 0.05 && *target_alpha < 0.5) {
                    spring.snap(target);
                } else {
                    spring.set_target(target);
                }
                *target_alpha = 1.0;
                if snap {
                    *alpha = 1.0;
                }
            } else {
                *target_alpha = 0.0;
                if snap {
                    *alpha = 0.0;
                }
            }
        };

        update_slot(
            &mut self.nav_indicator_spring,
            &mut self.nav_indicator_alpha,
            &mut self.target_nav_indicator_alpha,
            full_idx,
        );
        update_slot(
            &mut self.top_tabs_pill,
            &mut self.top_tabs_pill_alpha,
            &mut self.target_top_tabs_pill_alpha,
            top_tabs_idx,
        );
        update_slot(
            &mut self.rail_nav_pill,
            &mut self.rail_nav_pill_alpha,
            &mut self.target_rail_nav_pill_alpha,
            rail_idx,
        );
        update_slot(
            &mut self.horiz_rail_pill,
            &mut self.horiz_rail_pill_alpha,
            &mut self.target_horiz_rail_pill_alpha,
            horiz_rail_idx,
        );
    }

    /// Updates the smoothly sliding EQ preset pill (`Flat | Club | Bass boost | Vocal | Air`).
    pub fn set_eq_preset(&mut self, preset: EqPreset) {
        if let Some(idx) = eq_preset_builtin_index(preset) {
            if self.eq_preset_pill_alpha < 0.05 {
                // Reappearing from Custom: snap to target slot cleanly before fading in.
                self.eq_preset_pill.snap(idx as f32);
            } else {
                self.eq_preset_pill.set_target(idx as f32);
            }
            self.target_eq_preset_pill_alpha = 1.0;
        } else {
            self.target_eq_preset_pill_alpha = 0.0;
        }
    }

    /// Advances all smooth springs, exponential interpolators, and timed crossfades by one frame.
    /// Returns the clamped delta time (`dt` in seconds).
    pub fn tick(
        &mut self,
        now: Instant,
        target_eq_bands: &[f32; EQ_BAND_COUNT],
        target_preamp_db: f32,
        target_volume: f32,
        toggle_targets: ToggleTargets,
    ) -> f32 {
        let dt = now
            .saturating_duration_since(self.now)
            .as_secs_f32()
            .clamp(0.001, 0.05);
        self.now = now;
        self.time = now.saturating_duration_since(self.start).as_secs_f32();

        // 1. Dynamic accent RGB smoothing
        for i in 0..3 {
            let (next, _) = exp_approach(
                self.display_accent[i],
                self.target_accent[i],
                presets::ACCENT_LERP_RATE,
                dt,
                0.0015,
            );
            self.display_accent[i] = next;
        }

        // 2. 10-band EQ spline & preamp smoothing
        for i in 0..EQ_BAND_COUNT {
            let (next, _) = exp_approach(
                self.display_eq_bands[i],
                target_eq_bands[i],
                presets::EQ_CURVE_LERP_RATE,
                dt,
                0.015,
            );
            self.display_eq_bands[i] = next;
        }
        let (next_preamp, _) = exp_approach(
            self.display_preamp_db,
            target_preamp_db,
            presets::EQ_CURVE_LERP_RATE,
            dt,
            0.015,
        );
        self.display_preamp_db = next_preamp;

        // 3. Smooth volume display interpolation
        let (next_vol, _) = exp_approach(
            self.display_volume,
            target_volume.clamp(0.0, 1.0),
            presets::VOLUME_LERP_RATE,
            dt,
            0.002,
        );
        self.display_volume = next_vol;

        // 4. Visualizer mode crossfade (Spectrum <-> Waveform) & visibility fade
        let (next_vis, _) = exp_approach(
            self.visualizer_mode_blend,
            self.target_visualizer_mode,
            10.0,
            dt,
            0.002,
        );
        self.visualizer_mode_blend = next_vis;
        let (next_vis_alpha, _) = exp_approach(
            self.visualizer_visibility,
            self.target_visualizer_visibility,
            11.0,
            dt,
            0.002,
        );
        self.visualizer_visibility = next_vis_alpha;

        // 5. Timed one-shot transitions & image crossfades
        self.route_transition.tick(now);
        self.settings_tab_transition.tick(now);
        self.search_tab_transition.tick(now);
        self.library_tab_transition.tick(now);
        self.detail_reveal.tick(now);
        self.fs_panel_swap.tick(now);
        self.like_pop.tick(now);
        self.track_transition.tick(now);
        self.artwork_crossfade.tick(now);
        self.backdrop_crossfade.tick(now);
        self.lyric_line_transition.tick(now);

        // 5b. Live seek bar hover + Settings progress-bar preview demos
        let seek_hover_target = if self.seek_bar_hovered { 1.0 } else { 0.0 };
        let (next_sh, _) = exp_approach(self.seek_bar_hover, seek_hover_target, 18.0, dt, 0.003);
        self.seek_bar_hover = next_sh;

        let hovered_idx = self.hovered_seek_preview.map(SeekBarStyle::index);
        for i in 0..SeekBarStyle::ALL.len() {
            let target = if hovered_idx == Some(i) { 1.0 } else { 0.0 };
            let (next_h, _) = exp_approach(self.seek_preview_hover[i], target, 13.0, dt, 0.003);
            self.seek_preview_hover[i] = next_h;
            if next_h > 0.01 {
                self.seek_preview_phase[i] =
                    (self.seek_preview_phase[i] + dt * (0.45 + next_h * 1.15)) % 10_000.0;
            } else {
                self.seek_preview_phase[i] = 0.0;
            }
        }

        // 6. Smooth springs & toggle switches
        if self.lyrics_scroll_driving && !self.lyrics_scroll_spring.step(dt) {
            self.lyrics_scroll_driving = false;
        }
        self.nav_indicator_spring.step(dt);
        let (next_na, _) = exp_approach(
            self.nav_indicator_alpha,
            self.target_nav_indicator_alpha,
            18.0,
            dt,
            0.003,
        );
        self.nav_indicator_alpha = next_na;
        self.top_tabs_pill.step(dt);
        let (next_tta, _) = exp_approach(
            self.top_tabs_pill_alpha,
            self.target_top_tabs_pill_alpha,
            18.0,
            dt,
            0.003,
        );
        self.top_tabs_pill_alpha = next_tta;
        self.rail_nav_pill.step(dt);
        let (next_rna, _) = exp_approach(
            self.rail_nav_pill_alpha,
            self.target_rail_nav_pill_alpha,
            18.0,
            dt,
            0.003,
        );
        self.rail_nav_pill_alpha = next_rna;
        self.horiz_rail_pill.step(dt);
        let (next_hra, _) = exp_approach(
            self.horiz_rail_pill_alpha,
            self.target_horiz_rail_pill_alpha,
            18.0,
            dt,
            0.003,
        );
        self.horiz_rail_pill_alpha = next_hra;
        self.carousel_slide.step(dt);
        self.fs_split_spring.step(dt);
        self.toggles.tick(toggle_targets, dt);
        self.source_pill_x.step(dt);
        self.source_pill_w.step(dt);
        self.wave_mood_pill_x.step(dt);
        self.wave_mood_pill_w.step(dt);
        self.vis_mode_pill.step(dt);
        self.eq_preset_pill.step(dt);
        let (next_pa, _) = exp_approach(
            self.eq_preset_pill_alpha,
            self.target_eq_preset_pill_alpha,
            16.0,
            dt,
            0.003,
        );
        self.eq_preset_pill_alpha = next_pa;
        self.search_tab_pill.step(dt);
        self.playlist_tab_pill.step(dt);
        self.room_tab_pill.step(dt);
        self.wave_style_pill.step(dt);
        self.corner_style_pill.step(dt);
        self.dock_style_pill.step(dt);
        self.language_pill.step(dt);
        self.loudness_target_pill.step(dt);
        self.audio_cache_pill.step(dt);
        self.settings_tab_pill.step(dt);

        dt
    }

    /// Smoothly integrates wave phase by `dt * speed(rms)` and blends the seek bar's playing
    /// amplitude (`0.0 <-> 1.0`) so wavy & equalizer bars morph gracefully on play/pause.
    pub fn advance_wave(&mut self, dt: f32, playing: bool, rms_energy: f32) {
        let play_target = if playing { 1.0 } else { 0.0 };
        let (next_blend, _) = exp_approach(self.seek_bar_play_blend, play_target, 10.0, dt, 0.003);
        self.seek_bar_play_blend = next_blend;

        if playing || next_blend > 0.01 {
            let speed = (0.85 + rms_energy.clamp(0.0, 1.0) * 0.45) * next_blend.max(0.15);
            self.wave_phase = (self.wave_phase + dt * speed) % 10_000.0;
        }
    }

    /// Triggers coordinated track change animations (staggered metadata + artwork/backdrop crossfades).
    pub fn on_track_changed(
        &mut self,
        cover_url: Option<String>,
        cover_handle: Option<ImageHandle>,
        blurred_handle: Option<ImageHandle>,
        now: Instant,
    ) {
        self.now = now;
        self.track_transition.trigger(now);
        self.artwork_crossfade
            .set_target(cover_url.clone(), cover_handle, now);
        self.backdrop_crossfade
            .set_target(cover_url, blurred_handle, now);
        self.prev_active_lyric_line = None;
        self.lyric_line_transition.finish();
        self.lyrics_scroll_spring.snap(0.0);
        self.lyrics_scroll_driving = false;
    }

    /// Triggers subtle emphasis transition when the active synced lyric line changes.
    pub fn on_active_lyric_changed(&mut self, previous: Option<usize>, now: Instant) {
        self.now = now;
        self.prev_active_lyric_line = previous;
        self.lyric_line_transition.trigger(now);
    }

    /// Updates the smooth target scroll offset for synced lyrics (`0.0..=1.0`).
    pub fn set_lyrics_scroll_target(&mut self, target_y: f32, snap_immediately: bool) {
        let clamped = target_y.clamp(0.0, 1.0);
        if snap_immediately {
            self.lyrics_scroll_spring.snap(clamped);
            self.lyrics_scroll_driving = false;
        } else {
            self.lyrics_scroll_spring.set_target(clamped);
            self.lyrics_scroll_driving = self.lyrics_scroll_spring.is_moving();
        }
    }

    /// Triggers coordinated staggered values for the active track transition:
    /// returns `(artwork_t, title_t, artist_t)` all in `0.0..=1.0`.
    pub fn track_stagger(&self) -> (f32, f32, f32) {
        let master = self.track_transition.progress(self.now);
        let art = staggered(master, 0.0, 0.72, MotionCurve::EaseOutCubic);
        let title = staggered(master, 0.08, 0.85, MotionCurve::EaseOutQuart);
        let artist = staggered(master, 0.20, 1.0, MotionCurve::EaseOutCubic);
        (art, title, artist)
    }

    /// Returns the smoothly interpolated accent color.
    pub fn accent_color(&self) -> Color {
        Color::from_rgb(
            self.display_accent[0],
            self.display_accent[1],
            self.display_accent[2],
        )
    }

    /// Starts a smooth spring roll on the 3D cover carousel (`+1.0` = rolling in from right / Next,
    /// `-1.0` = rolling in from left / Prev).
    pub fn trigger_carousel_slide(&mut self, dir: f32) {
        self.carousel_slide.snap(dir.clamp(-1.5, 1.5));
        self.carousel_slide.set_target(0.0);
    }

    /// Returns `true` if ANY UI transition, spring, crossfade, or interpolator is still in motion.
    pub fn has_active_transitions(
        &self,
        target_eq_bands: &[f32; EQ_BAND_COUNT],
        target_preamp_db: f32,
        target_volume: f32,
        toggle_targets: ToggleTargets,
    ) -> bool {
        let now = self.now;
        if self.sidebar.is_animating(now)
            || self.playlists_expanded.is_animating(now)
            || self.settings_advanced.is_animating(now)
            || self.advanced_cookies.is_animating(now)
            || self.context_menu_playlists.is_animating(now)
            || self.room_settings.is_animating(now)
            || self.room_server_config.is_animating(now)
            || self.lyrics_import.is_animating(now)
            || self.wave_config.is_animating(now)
            || self.library_search.is_animating(now)
            || self.library_local.is_animating(now)
            || self
                .library_tab_underline
                .iter()
                .any(|a| a.is_animating(now))
            || self.custom_theme.is_animating(now)
            || self
                .custom_slot_picker_anim
                .iter()
                .any(|a| a.is_animating(now))
            || self.bg_controls.is_animating(now)
            || self.glass_controls.is_animating(now)
            || self.particle_controls.is_animating(now)
            || self.custom_url.is_animating(now)
            || self.preset_save.is_animating(now)
            || self.queue_carousel.is_animating(now)
            || self.fullscreen.is_animating(now)
            || self.fullscreen_panel.is_animating(now)
            || self.eq_modal.is_animating(now)
            || self.rooms_modal.is_animating(now)
            || self.connect_modal.is_animating(now)
            || self.connect_manual_key.is_animating(now)
            || self.playlist_modal.is_animating(now)
            || self.context_menu.is_animating(now)
            || self.toast.is_animating(now)
            || self.route_transition.is_animating(now)
            || self.settings_tab_transition.is_animating(now)
            || self.search_tab_transition.is_animating(now)
            || self.library_tab_transition.is_animating(now)
            || self.detail_reveal.is_animating(now)
            || self.fs_panel_swap.is_animating(now)
            || self.like_pop.is_animating(now)
            || self.track_transition.is_animating(now)
            || self.artwork_crossfade.is_animating(now)
            || self.backdrop_crossfade.is_animating(now)
            || self.lyric_line_transition.is_animating(now)
            || self.lyrics_scroll_driving
            || self.nav_indicator_spring.is_moving()
            || (self.nav_indicator_alpha - self.target_nav_indicator_alpha).abs() > 0.004
            || self.top_tabs_pill.is_moving()
            || (self.top_tabs_pill_alpha - self.target_top_tabs_pill_alpha).abs() > 0.004
            || self.rail_nav_pill.is_moving()
            || (self.rail_nav_pill_alpha - self.target_rail_nav_pill_alpha).abs() > 0.004
            || self.horiz_rail_pill.is_moving()
            || (self.horiz_rail_pill_alpha - self.target_horiz_rail_pill_alpha).abs() > 0.004
            || self.carousel_slide.is_moving()
            || self.fs_split_spring.is_moving()
            || self.toggles.is_moving(toggle_targets)
            || self.source_pill_x.is_moving()
            || self.source_pill_w.is_moving()
            || self.wave_mood_pill_x.is_moving()
            || self.wave_mood_pill_w.is_moving()
            || self.vis_mode_pill.is_moving()
            || self.eq_preset_pill.is_moving()
            || (self.eq_preset_pill_alpha - self.target_eq_preset_pill_alpha).abs() > 0.004
            || self.search_tab_pill.is_moving()
            || self.playlist_tab_pill.is_moving()
            || self.room_tab_pill.is_moving()
            || self.wave_style_pill.is_moving()
            || self.corner_style_pill.is_moving()
            || self.dock_style_pill.is_moving()
            || self.language_pill.is_moving()
            || self.loudness_target_pill.is_moving()
            || self.audio_cache_pill.is_moving()
            || self.settings_tab_pill.is_moving()
            || self.hovered_seek_preview.is_some()
            || self.seek_preview_hover.iter().any(|&h| h > 0.004)
            || (self.seek_bar_hover - if self.seek_bar_hovered { 1.0 } else { 0.0 }).abs() > 0.004
        {
            return true;
        }

        if (0..3).any(|i| (self.display_accent[i] - self.target_accent[i]).abs() > 0.002) {
            return true;
        }
        if (self.display_volume - target_volume.clamp(0.0, 1.0)).abs() > 0.003 {
            return true;
        }
        if (self.visualizer_mode_blend - self.target_visualizer_mode).abs() > 0.003
            || (self.visualizer_visibility - self.target_visualizer_visibility).abs() > 0.003
        {
            return true;
        }
        self.display_eq_bands
            .iter()
            .zip(target_eq_bands.iter())
            .any(|(a, b)| (a - b).abs() > 0.02)
            || (self.display_preamp_db - target_preamp_db).abs() > 0.02
    }
}

fn eq_preset_builtin_index(preset: EqPreset) -> Option<usize> {
    EqPreset::BUILTIN.iter().position(|&p| p == preset)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn animation_manager_settles_to_idle_when_transitions_finish() {
        let t0 = Instant::now();
        let eq = [0.0; EQ_BAND_COUNT];
        let mut toggles = ToggleTargets::default();
        let mut mgr = AnimationManager::new(t0, 0.75, eq, 0.0, toggles, EqPreset::Flat);
        assert!(!mgr.has_active_transitions(&eq, 0.0, 0.75, toggles));

        mgr.sidebar.go_mut(true, t0);
        mgr.route_transition.trigger(t0);
        mgr.set_lyrics_scroll_target(0.6, false);
        mgr.set_source_filter_index(2);
        mgr.vis_mode_pill.set_target(1.0);
        toggles.eq_enabled = true;
        assert!(mgr.has_active_transitions(&eq, 0.0, 0.75, toggles));

        // Simulate 1.2s at 60 FPS; every spring, toggle, and transition must settle cleanly to idle.
        let mut cur = t0;
        for _ in 0..72 {
            cur += Duration::from_millis(16);
            mgr.tick(cur, &eq, 0.0, 0.75, toggles);
        }
        assert!(
            !mgr.has_active_transitions(&eq, 0.0, 0.75, toggles),
            "expected all animations to settle after 1.2s"
        );
        assert_eq!(mgr.toggles.eq_enabled, 1.0);

        // Verify disclosures, seek hover, and Settings seek preview demos wake frames and settle back to 0% CPU.
        mgr.settings_advanced.go_mut(true, cur);
        mgr.hovered_seek_preview = Some(SeekBarStyle::Wavy);
        mgr.seek_bar_hovered = true;
        assert!(mgr.has_active_transitions(&eq, 0.0, 0.75, toggles));

        for _ in 0..20 {
            cur += Duration::from_millis(16);
            mgr.tick(cur, &eq, 0.0, 0.75, toggles);
        }
        assert!(mgr.seek_preview_hover[SeekBarStyle::Wavy.index()] > 0.8);
        assert!(mgr.seek_preview_phase[SeekBarStyle::Wavy.index()] > 0.1);
        assert!(mgr.seek_bar_hover > 0.8);

        mgr.hovered_seek_preview = None;
        mgr.seek_bar_hovered = false;
        for _ in 0..80 {
            cur += Duration::from_millis(16);
            mgr.tick(cur, &eq, 0.0, 0.75, toggles);
        }
        assert!(!mgr.has_active_transitions(&eq, 0.0, 0.75, toggles));
        assert_eq!(mgr.seek_preview_phase[SeekBarStyle::Wavy.index()], 0.0);
    }

    #[test]
    fn image_crossfade_preserves_previous_handle_while_next_is_loading() {
        let t0 = Instant::now();
        let mut cf = ImageCrossfade::new(presets::BACKDROP_CROSSFADE);
        let h1 = ImageHandle::from_rgba(1, 1, vec![255, 0, 0, 255]);
        let h2 = ImageHandle::from_rgba(1, 1, vec![0, 0, 255, 255]);

        cf.set_target(Some("url1".into()), Some(h1.clone()), t0);
        assert!(cf.current_handle.is_some());
        cf.tick(t0 + Duration::from_millis(600));
        assert!(cf.previous_handle.is_none());

        // Switch to url2 while its decoded handle is not ready yet: previous must stay alive!
        let t1 = t0 + Duration::from_millis(700);
        cf.set_target(Some("url2".into()), None, t1);
        assert!(cf.previous_handle.is_some());
        assert!(cf.current_handle.is_none());
        assert_eq!(cf.progress(t1), 0.0);

        // Once url2 finishes decoding off-thread, crossfade begins smoothly from 0 -> 1.
        let t2 = t1 + Duration::from_millis(100);
        cf.on_handle_ready("url2", h2, t2);
        assert!(cf.current_handle.is_some());
        assert!(cf.is_animating(t2));
        cf.tick(t2 + Duration::from_millis(600));
        assert!(!cf.is_animating(t2 + Duration::from_millis(600)));
        assert!(cf.previous_handle.is_none());
    }

    #[test]
    fn nav_pills_roll_smoothly_across_tabs_and_settle_to_idle() {
        let t0 = Instant::now();
        let eq = [0.0; EQ_BAND_COUNT];
        let toggles = ToggleTargets::default();
        let mut mgr = AnimationManager::new(t0, 0.75, eq, 0.0, toggles, EqPreset::Flat);

        // Entering TopTabs pill from Home snaps to Settings (5) and fades in cleanly.
        mgr.sync_nav_pills(None, Some(5), None, Some(7), false);
        assert!((mgr.top_tabs_pill.value - 5.0).abs() < 1e-4);
        assert!(mgr.has_active_transitions(&eq, 0.0, 0.75, toggles));

        let mut cur = t0;
        for _ in 0..35 {
            cur += Duration::from_millis(16);
            mgr.tick(cur, &eq, 0.0, 0.75, toggles);
        }
        assert!(mgr.top_tabs_pill_alpha > 0.99);

        // Switching inside TopTabs pill from Settings (5) -> Queue (0) rolls smoothly via spring.
        mgr.sync_nav_pills(Some(4), Some(0), Some(4), Some(1), false);
        assert!(mgr.top_tabs_pill.is_moving());
        cur += Duration::from_millis(48);
        mgr.tick(cur, &eq, 0.0, 0.75, toggles);
        assert!(
            mgr.top_tabs_pill.value > 0.2 && mgr.top_tabs_pill.value < 4.8,
            "expected mid-flight roll, got {}",
            mgr.top_tabs_pill.value
        );

        for _ in 0..60 {
            cur += Duration::from_millis(16);
            mgr.tick(cur, &eq, 0.0, 0.75, toggles);
        }
        assert!(!mgr.has_active_transitions(&eq, 0.0, 0.75, toggles));
        assert!((mgr.top_tabs_pill.value - 0.0).abs() < 1e-3);
    }
}
