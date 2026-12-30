use futures::{SinkExt, Stream};
use iced::keyboard::{self, Key, key::Named};
use iced::{Event, Subscription, event, stream, window};

use crate::app::message::Message;
use crate::app::state::AppState;
use crate::audio::engine::AudioEventSlot;
use crate::connect::ConnectEventSlot;
use crate::integrations::smtc::SmtcEventSlot;
use crate::integrations::tray::TrayEventSlot;
use crate::rooms::RoomsEventSlot;

/// Application-wide Iced subscriptions:
/// - Smooth vsync 60 FPS frame ticker when animated canvases or transitions are active
/// - Dedicated AudioEngine events
/// - Windows SMTC media key events
/// - System Tray icon & context menu events
/// - In-app keyboard shortcuts (`Space`, `Ctrl+K` / `Ctrl+F`, `Esc`, `Left`/`Right`, `Up`/`Down`, `M`)
/// - Window open / resize / close-request lifecycle events
pub fn subscribe(state: &AppState) -> Subscription<Message> {
    let mut subs = vec![
        Subscription::run_with(state.smtc_events.clone(), smtc_event_stream),
        Subscription::run_with(state.tray_events.clone(), tray_event_stream),
        Subscription::run_with(state.rooms_events.clone(), rooms_event_stream),
        Subscription::run_with(state.connect_events.clone(), connect_event_stream),
        window::open_events().map(Message::WindowOpened),
        window::resize_events().map(|(id, size)| Message::WindowResized(id, size)),
        window::close_requests().map(Message::WindowCloseRequested),
        event::listen_with(handle_window_and_keyboard_event),
    ];

    if state.needs_animation_frames() {
        subs.push(window::frames().map(Message::Tick));
    }

    if state.lyrics_open {
        subs.push(event::listen_with(|event, _status, _window| {
            if matches!(event, Event::Mouse(iced::mouse::Event::CursorMoved { .. })) {
                Some(Message::FullscreenMouseMoved)
            } else {
                None
            }
        }));
    }

    if state.queue_drag_from.is_some() {
        subs.push(event::listen_with(|event, _status, _window| {
            if matches!(
                event,
                Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left
                ))
            ) {
                Some(Message::CommitQueueDrag)
            } else {
                None
            }
        }));
    }

    if let Some(slot) = &state.audio_events {
        subs.push(Subscription::run_with(slot.clone(), audio_event_stream));
    }

    Subscription::batch(subs)
}

fn handle_window_and_keyboard_event(
    event: Event,
    status: event::Status,
    _window: window::Id,
) -> Option<Message> {
    if let Event::Window(window::Event::FileDropped(path)) = event {
        return Some(Message::FileDropped(path));
    }

    let Event::Keyboard(keyboard::Event::KeyPressed {
        key,
        physical_key,
        modifiers,
        ..
    }) = event
    else {
        return None;
    };

    // Ctrl+K or Ctrl+F always focuses the Search pill; Ctrl+1..5 & Ctrl+, jump between primary sections
    // (matched via physical_key as well so shortcuts work identically on Russian and English layouts).
    if modifiers.command() {
        if let Key::Character(ref ch) = key
            && (ch.eq_ignore_ascii_case("f") || ch.eq_ignore_ascii_case("k"))
        {
            return Some(Message::FocusSearch);
        }
        if let keyboard::key::Physical::Code(code) = physical_key {
            use keyboard::key::Code;
            match code {
                Code::KeyF | Code::KeyK => return Some(Message::FocusSearch),
                Code::Digit1 if status != event::Status::Captured => {
                    return Some(Message::Navigate(crate::app::message::Route::Home));
                }
                Code::Digit2 if status != event::Status::Captured => {
                    return Some(Message::FocusSearch);
                }
                Code::Digit3 if status != event::Status::Captured => {
                    return Some(Message::Navigate(crate::app::message::Route::LikedSongs));
                }
                Code::Digit4 if status != event::Status::Captured => {
                    return Some(Message::Navigate(crate::app::message::Route::Library));
                }
                Code::Digit5 if status != event::Status::Captured => {
                    return Some(Message::Navigate(crate::app::message::Route::Queue));
                }
                Code::Comma if status != event::Status::Captured => {
                    return Some(Message::Navigate(crate::app::message::Route::Settings));
                }
                _ => {}
            }
        }
    }

    // Escape closes active overlays (Context Menu / Lyrics / EQ / Rooms / Playlist Modal).
    if matches!(key.as_ref(), Key::Named(Named::Escape)) {
        return Some(Message::CloseOverlays);
    }

    // Do not steal plain keystrokes while a text_input has focus.
    if status == event::Status::Captured {
        return None;
    }

    // Ignore Ctrl/Alt modified shortcuts for single-key controls.
    if modifiers.command() || modifiers.alt() {
        return None;
    }

    if modifiers.shift() {
        return match key.as_ref() {
            Key::Named(Named::ArrowLeft) => Some(Message::PreviousTrack),
            Key::Named(Named::ArrowRight) => Some(Message::NextTrack),
            _ => None,
        };
    }

    match key.as_ref() {
        Key::Named(Named::Space) => Some(Message::TogglePlayPause),
        Key::Named(Named::ArrowLeft) => Some(Message::SeekRelative(-5)),
        Key::Named(Named::ArrowRight) => Some(Message::SeekRelative(5)),
        Key::Named(Named::ArrowUp) => Some(Message::VolumeStep(0.05)),
        Key::Named(Named::ArrowDown) => Some(Message::VolumeStep(-0.05)),
        Key::Character("m" | "M") => Some(Message::ToggleMute),
        Key::Character("l" | "L") => Some(Message::ToggleLyrics),
        Key::Character("e" | "E") => Some(Message::ToggleEqModal),
        Key::Character("q" | "Q") => Some(Message::ToggleQueueDrawer),
        Key::Character("s" | "S") => Some(Message::ToggleShuffle),
        Key::Character("r" | "R") => Some(Message::CycleRepeat),
        Key::Character("n" | "N") => Some(Message::NextTrack),
        Key::Character("p" | "P") => Some(Message::PreviousTrack),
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

        while let Some((generation, event)) = rx.recv().await {
            if output
                .send(Message::RoomEvent(generation, event))
                .await
                .is_err()
            {
                break;
            }
        }
    })
}

fn connect_event_stream(slot: &ConnectEventSlot) -> impl Stream<Item = Message> + use<> {
    let slot = slot.clone();
    stream::channel(64, async move |mut output| {
        let Some(mut rx) = slot.take().await else {
            futures::future::pending::<()>().await;
            return;
        };

        while let Some((generation, event)) = rx.recv().await {
            if output
                .send(Message::ConnectEvent(generation, event))
                .await
                .is_err()
            {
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
