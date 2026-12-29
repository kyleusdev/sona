use iced::alignment::{Horizontal, Vertical};
use iced::widget::{button, column, container, image, row, space, text};
use iced::{Background, Border, ContentFit, Element, Length, Radians, Rotation};

use crate::app::i18n::t;
use crate::app::message::Message;
use crate::app::state::AppState;
use crate::app::theme::{self, typo};
use crate::ui::artwork_transition::artwork_fallback;
use crate::ui::components::truncate_text;
use crate::ui::icons;
use crate::ytm::models::Track;

/// Decorative 3D cover-art carousel mode for the Queue (`Download_6` aesthetic):
/// Displays recent history on the left, the active track prominently in the center, and upcoming
/// tracks receding with tilted perspective & depth opacity on the right. Clicking any card jumps
/// straight to that track while keeping Sona's full playback controls one click away.
pub fn view(state: &AppState) -> Element<'_, Message> {
    let tk = state.tokens;
    let lang = state.lang();

    let Some(curr) = &state.queue.current else {
        return container(
            text(t(
                lang,
                "Очередь пуста — выберите трек или запустите «Мою волну».",
                "Queue is empty — pick a track or start My Wave.",
            ))
            .size(13)
            .color(tk.muted),
        )
        .padding([28, 16])
        .width(Length::Fill)
        .align_x(Horizontal::Center)
        .into();
    };

    let prev_2 = state
        .queue
        .history
        .len()
        .checked_sub(2)
        .and_then(|i| state.queue.history.get(i));
    let prev_1 = state.queue.history.last();
    let next_1 = state.queue.up_next.first();
    let next_2 = state.queue.up_next.get(1);

    let mut stage = row![].spacing(14).align_y(Vertical::Center);

    // Step Previous arrow
    stage = stage.push(
        button(icons::chevron_left(18.0, tk.text))
            .padding(10)
            .style(theme::glass_pill_button)
            .on_press(Message::PreviousTrack),
    );

    if let Some(tr) = prev_2 {
        stage = stage.push(carousel_card(
            state,
            tr,
            96.0,
            -0.16,
            0.46,
            false,
            Message::PlayTrack(tr.clone()),
        ));
    }
    if let Some(tr) = prev_1 {
        stage = stage.push(carousel_card(
            state,
            tr,
            132.0,
            -0.08,
            0.74,
            false,
            Message::PreviousTrack,
        ));
    }

    // Active center cover
    stage = stage.push(carousel_card(
        state,
        curr,
        186.0,
        0.0,
        1.0,
        true,
        Message::TogglePlayPause,
    ));

    if let Some(tr) = next_1 {
        stage = stage.push(carousel_card(
            state,
            tr,
            132.0,
            0.08,
            0.74,
            false,
            Message::JumpToQueueIndex(0),
        ));
    }
    if let Some(tr) = next_2 {
        stage = stage.push(carousel_card(
            state,
            tr,
            96.0,
            0.16,
            0.46,
            false,
            Message::JumpToQueueIndex(1),
        ));
    }

    // Step Next arrow
    stage = stage.push(
        button(icons::chevron_right(18.0, tk.text))
            .padding(10)
            .style(theme::glass_pill_button)
            .on_press(Message::NextTrack),
    );

    let caption = column![
        text(truncate_text(&curr.title, 44))
            .size(15)
            .font(typo::bold())
            .color(tk.text),
        text(truncate_text(&curr.artist_display(), 44))
            .size(12)
            .color(tk.muted),
    ]
    .spacing(2)
    .align_x(Horizontal::Center);

    container(
        column![
            container(stage)
                .width(Length::Fill)
                .align_x(Horizontal::Center)
                .padding([12, 0]),
            caption,
        ]
        .spacing(10)
        .align_x(Horizontal::Center)
        .width(Length::Fill),
    )
    .padding([14, 16])
    .width(Length::Fill)
    .style(theme::subtle_surface_strip)
    .into()
}

fn carousel_card<'a>(
    state: &'a AppState,
    track: &'a Track,
    size: f32,
    tilt_rad: f32,
    opacity: f32,
    is_center: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let tk = state.tokens;
    let rad = if is_center { 14.0 } else { 11.0 };

    let art: Element<'_, Message> = if let Some(url) = track.best_thumbnail_url()
        && let Some(handle) = state.image_cache.peek(url)
    {
        image(handle)
            .width(Length::Fixed(size))
            .height(Length::Fixed(size))
            .content_fit(ContentFit::Cover)
            .border_radius(rad)
            .opacity(opacity)
            .rotation(Rotation::Floating(Radians(tilt_rad)))
            .into()
    } else {
        artwork_fallback(size, rad)
    };

    let border_col = if is_center {
        theme::with_alpha(tk.accent, 0.72)
    } else {
        tk.border
    };

    let card = container(
        column![
            container(art)
                .padding(if is_center { 3 } else { 1 })
                .style(move |_| container::Style {
                    background: Some(Background::Color(theme::with_alpha(
                        tk.surface,
                        if is_center { 0.85 } else { 0.45 },
                    ))),
                    border: Border {
                        color: border_col,
                        width: if is_center { 1.6 } else { 1.0 },
                        radius: (rad + 2.0).into(),
                    },
                    ..Default::default()
                }),
            if is_center {
                space::horizontal().height(Length::Fixed(0.0)).into()
            } else {
                Element::from(
                    text(truncate_text(&track.title, 14))
                        .size(10.5)
                        .color(theme::with_alpha(tk.muted, opacity)),
                )
            },
        ]
        .spacing(5)
        .align_x(Horizontal::Center),
    );

    button(card)
        .padding(4)
        .style(theme::ghost_button)
        .on_press(on_press)
        .into()
}
