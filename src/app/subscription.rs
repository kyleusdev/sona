use futures::{SinkExt, Stream};
use iced::keyboard::{self, Key, key::Named};
use iced::{Event, Subscription, event, stream, window};

use crate::app::message::Message;
use crate::app::state::AppState;
use crate::audio::engine::AudioEventSlot;
use crate::integrations::smtc::SmtcEventSlot;
use crate::integrations::tray::TrayEventSlot;
use crate::rooms::RoomsEventSlot;

/// Application-wide Iced subscriptions:
/// - Dedicated AudioEngine events
/// - Windows SMTC media key events
/// - System Tray icon & context menu events
/// - In-app keyboard shortcuts (`Space`, `Ctrl+F`, `Left`/`Right`, `Up`/`Down`, `M`)
/// - Window open / resize / close-request lifecycle events
pub fn subscribe(state: &AppState) -> Subscription<Message> {
    let mut subs = vec![
        Subscription::run_with(state.smtc_events.clone(), smtc_event_stream),
        Subscription::run_with(state.tray_events.clone(), tray_event_stream),
        Subscription::run_with(state.rooms_events.clone(), rooms_event_stream),
        window::open_events().map(Message::WindowOpened),
        window::resize_events().map(|(_, size)| Message::WindowResized(size)),
        window::close_requests().map(Message::WindowCloseRequested),
        event::listen_with(handle_keyboard_shortcut),
    ];

    if let Some(slot) = &state.audio_events {
        subs.push(Subscription::run_with(slot.clone(), audio_event_stream));
    }

    Subscription::batch(subs)
}

fn handle_keyboard_shortcut(
    event: Event,
    status: event::Status,
    _window: window::Id,
) -> Option<Message> {
    let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event else {
        return None;
    };

    // Ctrl+F always focuses the Search view, even when typing inside another input.
    if modifiers.command()
        && let Key::Character(ref ch) = key
        && ch.eq_ignore_ascii_case("f")
    {
        return Some(Message::FocusSearch);
    }

    // Escape closes active overlays (Lyrics / EQ / Rooms).
    if matches!(key.as_ref(), Key::Named(Named::Escape)) {
        return Some(Message::CloseOverlays);
    }

    // Do not steal plain keystrokes (Space, M, Arrows) while a text_input has focus.
    if status == event::Status::Captured {
        return None;
    }

    // Ignore modified shortcuts for single-key controls.
    if modifiers.command() || modifiers.alt() {
        return None;
    }

    match key.as_ref() {
        Key::Named(Named::Space) => Some(Message::TogglePlayPause),
        Key::Named(Named::ArrowLeft) => Some(Message::SeekRelative(-5)),
        Key::Named(Named::ArrowRight) => Some(Message::SeekRelative(5)),
        Key::Named(Named::ArrowUp) => Some(Message::VolumeStep(0.05)),
        Key::Named(Named::ArrowDown) => Some(Message::VolumeStep(-0.05)),
        Key::Character("m" | "M") => Some(Message::ToggleMute),
        _ => None,
    }
}

fn audio_event_stream(slot: &AudioEventSlot) -> impl Stream<Item = Message> + use<> {
    let slot = slot.clone();
    stream::channel(64, async move |mut output| {
        let Some(mut rx) = slot.take().await else {
            futures::future::pending::<()>().await;
            return;
        };

        while let Some(event) = rx.recv().await {
            if output.send(Message::AudioEvent(event)).await.is_err() {
                break;
            }
        }
    })
}

fn smtc_event_stream(slot: &SmtcEventSlot) -> impl Stream<Item = Message> + use<> {
    let slot = slot.clone();
    stream::channel(32, async move |mut output| {
        let Some(mut rx) = slot.take().await else {
            futures::future::pending::<()>().await;
            return;
        };

        while let Some(action) = rx.recv().await {
            if output.send(Message::SmtcEvent(action)).await.is_err() {
                break;
            }
        }
    })
}

fn rooms_event_stream(slot: &RoomsEventSlot) -> impl Stream<Item = Message> + use<> {
    let slot = slot.clone();
    stream::channel(64, async move |mut output| {
        let Some(mut rx) = slot.take().await else {
            futures::future::pending::<()>().await;
            return;
        };

        while let Some(event) = rx.recv().await {
            if output.send(Message::RoomEvent(event)).await.is_err() {
                break;
            }
        }
    })
}

fn tray_event_stream(slot: &TrayEventSlot) -> impl Stream<Item = Message> + use<> {
    let slot = slot.clone();
    stream::channel(32, async move |mut output| {
        let Some(mut rx) = slot.take().await else {
            futures::future::pending::<()>().await;
            return;
        };

        while let Some(action) = rx.recv().await {
            if output.send(Message::TrayEvent(action)).await.is_err() {
                break;
            }
        }
    })
}
