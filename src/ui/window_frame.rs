use iced::mouse::Interaction;
use iced::widget::{column, container, mouse_area, row, space};
use iced::window::Direction;
use iced::{Element, Length};

use crate::app::message::Message;
use crate::app::theme;

const EDGE_THICKNESS: f32 = 4.0;
const CORNER_SIZE: f32 = 6.0;

/// Wraps the frameless window shell with native 8-direction resize strips (`window::drag_resize`)
/// when windowed, and renders flush edge-to-edge (preserving Fitts's Law for window controls)
/// when maximized.
pub fn wrap<'a>(content: Element<'a, Message>, maximized: bool) -> Element<'a, Message> {
    if maximized {
        return container(content)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::window_frame_container(true))
            .into();
    }

    let top_strip = row![
        resize_handle(
            Direction::NorthWest,
            Interaction::ResizingDiagonallyDown,
            Length::Fixed(CORNER_SIZE),
            Length::Fixed(EDGE_THICKNESS),
        ),
        resize_handle(
            Direction::North,
            Interaction::ResizingVertically,
            Length::Fill,
            Length::Fixed(EDGE_THICKNESS),
        ),
        resize_handle(
            Direction::NorthEast,
            Interaction::ResizingDiagonallyUp,
            Length::Fixed(CORNER_SIZE),
            Length::Fixed(EDGE_THICKNESS),
        ),
    ]
    .width(Length::Fill)
    .height(Length::Fixed(EDGE_THICKNESS));

    let middle = row![
        resize_handle(
            Direction::West,
            Interaction::ResizingHorizontally,
            Length::Fixed(EDGE_THICKNESS),
            Length::Fill,
        ),
        container(content).width(Length::Fill).height(Length::Fill),
        resize_handle(
            Direction::East,
            Interaction::ResizingHorizontally,
            Length::Fixed(EDGE_THICKNESS),
            Length::Fill,
        ),
    ]
    .width(Length::Fill)
    .height(Length::Fill);

    let bottom_strip = row![
        resize_handle(
            Direction::SouthWest,
            Interaction::ResizingDiagonallyUp,
            Length::Fixed(CORNER_SIZE),
            Length::Fixed(EDGE_THICKNESS),
        ),
        resize_handle(
            Direction::South,
            Interaction::ResizingVertically,
            Length::Fill,
            Length::Fixed(EDGE_THICKNESS),
        ),
        resize_handle(
            Direction::SouthEast,
            Interaction::ResizingDiagonallyDown,
            Length::Fixed(CORNER_SIZE),
            Length::Fixed(EDGE_THICKNESS),
        ),
    ]
    .width(Length::Fill)
    .height(Length::Fixed(EDGE_THICKNESS));

    container(column![top_strip, middle, bottom_strip])
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::window_frame_container(false))
        .into()
}

fn resize_handle<'a>(
    direction: Direction,
    cursor: Interaction,
    width: Length,
    height: Length,
) -> Element<'a, Message> {
    mouse_area(container(space::horizontal()).width(width).height(height))
        .on_press(Message::WindowDragResize(direction))
        .interaction(cursor)
        .into()
}
