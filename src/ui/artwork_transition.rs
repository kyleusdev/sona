use std::time::Instant;

use iced::alignment::{Horizontal, Vertical};
use iced::widget::{container, image, space, stack};
use iced::{Background, Border, Color, ContentFit, Element, Length};

use crate::app::message::Message;
use crate::app::theme;
use crate::storage::image_cache::ImageCache;
use crate::ui::animation_manager::ImageCrossfade;
use crate::ui::animation_presets::presets;
use crate::ui::icons;

/// Graceful missing/fallback artwork card (used when a track has no artwork or download failed).
pub fn artwork_fallback<'a>(size: f32, radius: f32) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    container(icons::music_note(size * 0.34, tk.subtle))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .style(move |_theme| {
            let tk = theme::active_tokens();
            container::Style {
                background: Some(Background::Color(tk.raised)),
                text_color: Some(tk.subtle),
                border: Border {
                    color: tk.border,
                    width: 1.0,
                    radius: radius.into(),
                },
                ..Default::default()
            }
        })
        .into()
}

/// Quiet, understated loading placeholder with a gentle monochrome luminance pulse
/// (avoids flashy rainbow shimmers while clearly indicating active async fetch).
pub fn artwork_loading_placeholder<'a>(
    size: f32,
    radius: f32,
    anim_time: f32,
) -> Element<'a, Message> {
    let tk = theme::active_tokens();
    let phase = (anim_time * std::f32::consts::TAU / presets::LOADING_CYCLE_SECS).sin() * 0.5 + 0.5;
    let fill_col = theme::mix(tk.surface, tk.raised, 0.45 + phase * 0.55);
    let icon_alpha = 0.28 + phase * 0.18;

    container(icons::music_note(size * 0.32, tk.ink(icon_alpha)))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .style(move |_theme| {
            let tk = theme::active_tokens();
            container::Style {
                background: Some(Background::Color(fill_col)),
                border: Border {
                    color: tk.ink(0.06 + phase * 0.03),
                    width: 1.0,
                    radius: radius.into(),
                },
                ..Default::default()
            }
        })
        .into()
}

/// Renders a single cover thumbnail with proper loading vs failed vs loaded presentation,
/// preserving square aspect ratio via `ContentFit::Cover`.
pub fn cover_art_stateful<'a>(
    cache: &ImageCache,
    url: Option<&str>,
    size: f32,
    radius: f32,
    anim_time: f32,
) -> Element<'a, Message> {
    if let Some(u) = url {
        if let Some(handle) = cache.peek(u) {
            return image(handle)
                .width(Length::Fixed(size))
                .height(Length::Fixed(size))
                .content_fit(ContentFit::Cover)
                .border_radius(radius)
                .into();
        }
        if cache.is_loading(u) && !cache.is_failed(u) {
            return artwork_loading_placeholder(size, radius, anim_time);
        }
    }
    artwork_fallback(size, radius)
}

/// Renders cover art shaped according to [`crate::storage::config::CoverShape`],
/// prioritizing an optional user-assigned Media Library cover image/GIF override.
#[allow(clippy::too_many_arguments)]
pub fn cover_with_shape_or_override<'a>(
    crossfade: &ImageCrossfade,
    cache: &ImageCache,
    url: Option<&str>,
    override_handle: Option<iced::widget::image::Handle>,
    size: f32,
    shape: crate::storage::config::CoverShape,
    default_radius: f32,
    now: Instant,
    anim_time: f32,
    playing: bool,
    reduce_animations: bool,
) -> Element<'a, Message> {
    if let Some(handle) = override_handle {
        let rad = shape.radius_for(size, default_radius);
        if shape != crate::storage::config::CoverShape::Vinyl {
            return image(handle)
                .width(Length::Fixed(size))
                .height(Length::Fixed(size))
                .content_fit(ContentFit::Cover)
                .border_radius(rad)
                .into();
        }
        let angle = if playing && !reduce_animations {
            (anim_time * 0.42) % std::f32::consts::TAU
        } else {
            0.0
        };
        let inner_size = (size * 0.68).max(16.0);
        let inner_art = image(handle)
            .width(Length::Fixed(inner_size))
            .height(Length::Fixed(inner_size))
            .content_fit(ContentFit::Cover)
            .border_radius(inner_size * 0.5)
            .rotation(iced::Rotation::Floating(iced::Radians(angle)));
        let hole_size = (size * 0.14).clamp(6.0, 26.0);
        let center_hole = container(space::horizontal())
            .width(Length::Fixed(hole_size))
            .height(Length::Fixed(hole_size))
            .style(move |_| {
                let tk = theme::active_tokens();
                container::Style {
                    background: Some(Background::Color(tk.background)),
                    border: Border {
                        color: Color::from_rgba(1.0, 1.0, 1.0, 0.22),
                        width: 1.5,
                        radius: (hole_size * 0.5).into(),
                    },
                    ..Default::default()
                }
            });
        return container(
            stack![
                container(inner_art)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center),
                container(center_hole)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center),
            ]
            .width(Length::Fill)
            .height(Length::Fill),
        )
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |_| container::Style {
            background: Some(Background::Color(Color::from_rgb(0.06, 0.06, 0.07))),
            border: Border {
                color: Color::from_rgba(1.0, 1.0, 1.0, 0.14),
                width: 1.5,
                radius: (size * 0.5).into(),
            },
            ..Default::default()
        })
        .into();
    }
    cover_with_shape(
        crossfade,
        cache,
        url,
        size,
        shape,
        default_radius,
        now,
        anim_time,
        playing,
        reduce_animations,
    )
}

/// Renders cover art shaped according to [`crate::storage::config::CoverShape`]
/// (`Square`, `Rounded`, `Circle`, or smoothly rotating `Vinyl` record with center spindle hole).
#[allow(clippy::too_many_arguments)]
pub fn cover_with_shape<'a>(
    crossfade: &ImageCrossfade,
    cache: &ImageCache,
    url: Option<&str>,
    size: f32,
    shape: crate::storage::config::CoverShape,
    default_radius: f32,
    now: Instant,
    anim_time: f32,
    playing: bool,
    reduce_animations: bool,
) -> Element<'a, Message> {
    let rad = shape.radius_for(size, default_radius);
    if shape != crate::storage::config::CoverShape::Vinyl {
        return crossfading_cover(crossfade, cache, url, size, rad, now, anim_time);
    }

    let angle = if playing && !reduce_animations {
        (anim_time * 0.42) % std::f32::consts::TAU
    } else {
        0.0
    };

    let inner_size = (size * 0.68).max(16.0);
    let inner_art: Element<'_, Message> = if let Some(u) = url
        && let Some(handle) = cache.peek(u)
    {
        image(handle)
            .width(Length::Fixed(inner_size))
            .height(Length::Fixed(inner_size))
            .content_fit(ContentFit::Cover)
            .border_radius(inner_size * 0.5)
            .rotation(iced::Rotation::Floating(iced::Radians(angle)))
            .into()
    } else {
        artwork_fallback(inner_size, inner_size * 0.5)
    };

    let hole_size = (size * 0.14).clamp(6.0, 26.0);
    let center_hole = container(space::horizontal())
        .width(Length::Fixed(hole_size))
        .height(Length::Fixed(hole_size))
        .style(move |_| {
            let tk = theme::active_tokens();
            container::Style {
                background: Some(Background::Color(tk.background)),
                border: Border {
                    color: Color::from_rgba(1.0, 1.0, 1.0, 0.22),
                    width: 1.5,
                    radius: (hole_size * 0.5).into(),
                },
                ..Default::default()
            }
        });

    let disc = container(
        stack![
            container(inner_art)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
            container(center_hole)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
        ]
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .width(Length::Fixed(size))
    .height(Length::Fixed(size))
    .style(move |_| container::Style {
        background: Some(Background::Color(Color::from_rgb(0.06, 0.06, 0.07))),
        border: Border {
            color: Color::from_rgba(1.0, 1.0, 1.0, 0.14),
            width: 1.5,
            radius: (size * 0.5).into(),
        },
        ..Default::default()
    });

    disc.into()
}

/// GPU-accelerated crossfading cover artwork widget for the Player Bar and Fullscreen stage.
///
/// Keeps the previous cover art visible during async decode/download and crossfades smoothly
/// via Iced's native `Image::opacity()` so switching tracks NEVER flashes blank.
#[allow(clippy::too_many_arguments)]
pub fn crossfading_cover<'a>(
    crossfade: &ImageCrossfade,
    cache: &ImageCache,
    url: Option<&str>,
    size: f32,
    radius: f32,
    now: Instant,
    anim_time: f32,
) -> Element<'a, Message> {
    let t = crossfade.progress(now);
    let prev = crossfade.previous_handle.clone();
    let curr = crossfade
        .current_handle
        .clone()
        .or_else(|| url.and_then(|u| cache.peek(u)));

    let base_layer: Element<'_, Message> = if let Some(u) = url
        && curr.is_none()
        && prev.is_none()
        && cache.is_loading(u)
        && !cache.is_failed(u)
    {
        artwork_loading_placeholder(size, radius, anim_time)
    } else {
        artwork_fallback(size, radius)
    };

    match (prev, curr) {
        (Some(old_h), Some(new_h)) if t < 0.995 => {
            let old_img = image(old_h)
                .width(Length::Fixed(size))
                .height(Length::Fixed(size))
                .content_fit(ContentFit::Cover)
                .border_radius(radius)
                .opacity((1.0 - t).clamp(0.0, 1.0));
            let new_img = image(new_h)
                .width(Length::Fixed(size))
                .height(Length::Fixed(size))
                .content_fit(ContentFit::Cover)
                .border_radius(radius)
                .opacity(t.clamp(0.0, 1.0));

            stack![base_layer, old_img, new_img]
                .width(Length::Fixed(size))
                .height(Length::Fixed(size))
                .into()
        }
        (Some(old_h), None) => {
            // Either waiting on async decode for incoming track (t == 0.0 -> full opacity)
            // or fading gracefully to fallback when the new track has no artwork (t -> 1.0).
            let old_opacity = (1.0 - t).clamp(0.0, 1.0);
            if old_opacity <= 0.01 {
                base_layer
            } else {
                let old_img = image(old_h)
                    .width(Length::Fixed(size))
                    .height(Length::Fixed(size))
                    .content_fit(ContentFit::Cover)
                    .border_radius(radius)
                    .opacity(old_opacity);

                stack![base_layer, old_img]
                    .width(Length::Fixed(size))
                    .height(Length::Fixed(size))
                    .into()
            }
        }
        (_, Some(new_h)) => {
            if t < 0.995 {
                let new_img = image(new_h)
                    .width(Length::Fixed(size))
                    .height(Length::Fixed(size))
                    .content_fit(ContentFit::Cover)
                    .border_radius(radius)
                    .opacity(t.clamp(0.0, 1.0));
                stack![base_layer, new_img]
                    .width(Length::Fixed(size))
                    .height(Length::Fixed(size))
                    .into()
            } else {
                image(new_h)
                    .width(Length::Fixed(size))
                    .height(Length::Fixed(size))
                    .content_fit(ContentFit::Cover)
                    .border_radius(radius)
                    .into()
            }
        }
        (None, None) => base_layer,
    }
}

/// GPU-accelerated crossfading blurred backdrop for Fullscreen Lyrics mode.
///
/// Renders cached pre-blurred `128x128` handles scaled smoothly across the viewport, preserving
/// the previous track's blurred artwork while the new track's blur computes asynchronously so
/// switching tracks produces a silky atmospheric crossfade with zero black flash.
pub fn crossfading_backdrop<'a>(
    crossfade: &ImageCrossfade,
    cache: &ImageCache,
    url: Option<&str>,
    accent: Color,
    overall_opacity: f32,
    now: Instant,
) -> Element<'a, Message> {
    crossfading_backdrop_drifting(
        crossfade,
        cache,
        url,
        accent,
        overall_opacity,
        now,
        0.0,
        false,
    )
}

/// GPU-accelerated crossfading blurred backdrop with slow organic scale/rotation drift when playing.
#[allow(clippy::too_many_arguments)]
pub fn crossfading_backdrop_drifting<'a>(
    crossfade: &ImageCrossfade,
    cache: &ImageCache,
    url: Option<&str>,
    accent: Color,
    overall_opacity: f32,
    now: Instant,
    anim_time: f32,
    drift_active: bool,
) -> Element<'a, Message> {
    let master_alpha = overall_opacity.clamp(0.0, 1.0);
    let t = crossfade.progress(now);
    let prev = crossfade.previous_handle.clone();
    let curr = crossfade
        .current_handle
        .clone()
        .or_else(|| url.and_then(|u| cache.peek_blurred(u)));

    // Gentle slow breathing scale & subtle drift angle so blurred album colors softly float.
    let drift_scale = if drift_active {
        1.14 + (anim_time * 0.14).sin() * 0.05
    } else {
        1.10
    };
    let drift_rot = if drift_active {
        iced::Rotation::Floating(iced::Radians((anim_time * 0.08).cos() * 0.055))
    } else {
        iced::Rotation::Floating(iced::Radians(0.0))
    };

    let base_canvas = container(space::horizontal())
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::ambient_shell_container(accent));

    let mut layers: Vec<Element<'_, Message>> = vec![base_canvas.into()];

    match (prev, curr) {
        (Some(old_h), Some(new_h)) if t < 0.995 => {
            layers.push(
                image(old_h)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .content_fit(ContentFit::Cover)
                    .scale(drift_scale)
                    .rotation(drift_rot)
                    .opacity(((1.0 - t) * master_alpha).clamp(0.0, 1.0))
                    .into(),
            );
            layers.push(
                image(new_h)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .content_fit(ContentFit::Cover)
                    .scale(drift_scale)
                    .rotation(drift_rot)
                    .opacity((t * master_alpha).clamp(0.0, 1.0))
                    .into(),
            );
        }
        (Some(old_h), None) => {
            let alpha = ((1.0 - t) * master_alpha).clamp(0.0, 1.0);
            if alpha > 0.01 {
                layers.push(
                    image(old_h)
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .content_fit(ContentFit::Cover)
                        .scale(drift_scale)
                        .rotation(drift_rot)
                        .opacity(alpha)
                        .into(),
                );
            }
        }
        (_, Some(new_h)) => {
            layers.push(
                image(new_h)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .content_fit(ContentFit::Cover)
                    .scale(drift_scale)
                    .rotation(drift_rot)
                    .opacity((t * master_alpha).clamp(0.0, 1.0))
                    .into(),
            );
        }
        (None, None) => {}
    }

    iced::widget::Stack::with_children(layers)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}
