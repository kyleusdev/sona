use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::widget::{self, Tree};
use iced::advanced::{Clipboard, Shell, Widget};
use iced::alignment::{Horizontal, Vertical};
use iced::widget::image::Handle as ImageHandle;
use iced::widget::{button, column, container, row, text};
use iced::{
    Background, Border, Color, Element, Event, Length, Rectangle, Renderer, Shadow, Size, Theme,
    mouse,
};

use crate::app::i18n::t;
use crate::app::message::Message;
use crate::app::state::AppState;
use crate::app::theme::{self, typo};
use crate::ui::animation_presets::lerp;
use crate::ui::components::truncate_text;
use crate::ui::icons;

/// Smoothly rolling 3D Cover-Flow Carousel for the Queue (`Download_6` aesthetic):
/// - Crisp unclipped rounded corners on every card (zero rotated-vs-unrotated border distortion)
/// - Continuous spring-driven horizontal roll, scale, Y-axis depth foreshortening, and opacity
///   whenever switching tracks (`Previous`, `Next`, `Jump`, drag-swipe, or mouse wheel)
/// - Draws back-to-front (`-2`, `+2`, `-1`, `+1`, center `0`) so cards glide cleanly past one another.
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

    let mut cards: Vec<CarouselItem> = Vec::with_capacity(5);
    if let Some(tr) = prev_2 {
        cards.push(CarouselItem {
            slot: -2.0,
            handle: tr
                .best_thumbnail_url()
                .and_then(|u| state.image_cache.peek(u)),
            on_click: Message::PlayTrack(tr.clone()),
        });
    }
    if let Some(tr) = prev_1 {
        cards.push(CarouselItem {
            slot: -1.0,
            handle: tr
                .best_thumbnail_url()
                .and_then(|u| state.image_cache.peek(u)),
            on_click: Message::PreviousTrack,
        });
    }
    cards.push(CarouselItem {
        slot: 0.0,
        handle: curr
            .best_thumbnail_url()
            .and_then(|u| state.image_cache.peek(u)),
        on_click: Message::TogglePlayPause,
    });
    if let Some(tr) = next_1 {
        cards.push(CarouselItem {
            slot: 1.0,
            handle: tr
                .best_thumbnail_url()
                .and_then(|u| state.image_cache.peek(u)),
            on_click: Message::JumpToQueueIndex(0),
        });
    }
    if let Some(tr) = next_2 {
        cards.push(CarouselItem {
            slot: 2.0,
            handle: tr
                .best_thumbnail_url()
                .and_then(|u| state.image_cache.peek(u)),
            on_click: Message::JumpToQueueIndex(1),
        });
    }

    let slide_offset = if state.config.appearance.reduce_animations {
        0.0
    } else {
        state.anim.carousel_slide.value.clamp(-1.5, 1.5)
    };

    let stage_widget: Element<'_, Message> = Element::new(CarouselStage {
        cards,
        slide_offset,
        corner_radius: state.config.appearance.corner_style.cover_radius().max(4.0),
        surface: tk.panel_surface(),
        raised: tk.panel_raised(),
        border: tk.border,
        accent: tk.accent,
        is_light: tk.is_light,
    });

    let stage_row = row![
        button(icons::chevron_left(18.0, tk.text))
            .padding(10)
            .style(theme::glass_pill_button)
            .on_press(Message::PreviousTrack),
        stage_widget,
        button(icons::chevron_right(18.0, tk.text))
            .padding(10)
            .style(theme::glass_pill_button)
            .on_press(Message::NextTrack),
    ]
    .spacing(10)
    .align_y(Vertical::Center)
    .width(Length::Fill);

    let side_titles = row![
        container(
            text(
                prev_1
                    .map(|tr| truncate_text(&tr.title, 20))
                    .unwrap_or_default()
            )
            .size(11)
            .color(tk.subtle),
        )
        .width(Length::FillPortion(1))
        .align_x(Horizontal::Right),
        column![
            text(truncate_text(&curr.title, 44))
                .size(15.5)
                .font(typo::bold())
                .color(tk.text),
            text(truncate_text(&curr.artist_display(), 44))
                .size(12)
                .color(tk.muted),
        ]
        .spacing(2)
        .align_x(Horizontal::Center)
        .width(Length::FillPortion(2)),
        container(
            text(
                next_1
                    .map(|tr| truncate_text(&tr.title, 20))
                    .unwrap_or_default()
            )
            .size(11)
            .color(tk.subtle),
        )
        .width(Length::FillPortion(1))
        .align_x(Horizontal::Left),
    ]
    .spacing(16)
    .align_y(Vertical::Center)
    .width(Length::Fill);

    container(
        column![stage_row, side_titles]
            .spacing(10)
            .align_x(Horizontal::Center)
            .width(Length::Fill),
    )
    .padding([14, 18])
    .width(Length::Fill)
    .style(theme::subtle_surface_strip)
    .into()
}

struct CarouselItem {
    slot: f32,
    handle: Option<ImageHandle>,
    on_click: Message,
}

#[derive(Default)]
struct CarouselDragState {
    drag_start_x: Option<f32>,
    drag_current_x: f32,
    dragged: bool,
    hovered_idx: Option<usize>,
}

struct CarouselStage {
    cards: Vec<CarouselItem>,
    slide_offset: f32,
    corner_radius: f32,
    surface: Color,
    raised: Color,
    border: Color,
    accent: Color,
    is_light: bool,
}

impl CarouselStage {
    fn card_geometry(&self, bounds: Rectangle, eff_slot: f32) -> (Rectangle, f32, f32) {
        let cx = bounds.x + bounds.width * 0.5;
        let cy = bounds.y + bounds.height * 0.5;
        let dist = eff_slot.abs();
        let depth = (dist / 2.0).clamp(0.0, 1.0);

        // Smooth scale curve: center = 186px, adjacent = ~136px, outer = ~96px
        let height = lerp(186.0, 94.0, depth.powf(0.88));
        // Subtle Y-axis perspective foreshortening without crooked 2D corner rotation
        let foreshorten = 1.0 - (dist.min(2.0) * 0.085);
        let width = height * foreshorten;

        // Progressive spacing so outer cards tuck naturally behind closer cards
        let step_unit = (bounds.width * 0.22).clamp(112.0, 158.0);
        let offset_x = eff_slot.signum() * dist.powf(0.92) * step_unit;
        let offset_y = depth * 6.0;

        let rect = Rectangle {
            x: cx + offset_x - width * 0.5,
            y: cy + offset_y - height * 0.5,
            width,
            height,
        };
        let opacity = lerp(1.0, 0.36, depth.powf(0.85));
        let radius = lerp(self.corner_radius + 4.0, self.corner_radius.max(6.0), depth);
        (rect, opacity, radius)
    }

    fn effective_drag_slots(&self, drag: &CarouselDragState, bounds: Rectangle) -> f32 {
        if let Some(start) = drag.drag_start_x {
            let step = (bounds.width * 0.22).clamp(112.0, 158.0);
            ((drag.drag_current_x - start) / step).clamp(-1.2, 1.2)
        } else {
            0.0
        }
    }

    fn draw_order(&self, drag_slots: f32) -> Vec<usize> {
        let mut indices: Vec<usize> = (0..self.cards.len()).collect();
        // Draw furthest cards first, active center card last (on top)
        indices.sort_by(|&a, &b| {
            let da = (self.cards[a].slot + self.slide_offset + drag_slots).abs();
            let db = (self.cards[b].slot + self.slide_offset + drag_slots).abs();
            db.total_cmp(&da)
        });
        indices
    }
}

impl Widget<Message, Theme, Renderer> for CarouselStage {
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<CarouselDragState>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(CarouselDragState::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fixed(218.0))
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.resolve(Length::Fill, Length::Fixed(218.0), Size::ZERO))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let st = tree.state.downcast_mut::<CarouselDragState>();

        match event {
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if st.drag_start_x.is_some() {
                    st.drag_current_x = position.x;
                    if (position.x - st.drag_start_x.unwrap_or(position.x)).abs() > 8.0 {
                        st.dragged = true;
                    }
                    shell.request_redraw();
                } else {
                    let order = self.draw_order(0.0);
                    let mut hit = None;
                    for &idx in order.iter().rev() {
                        let eff = self.cards[idx].slot + self.slide_offset;
                        let (rect, _, _) = self.card_geometry(bounds, eff);
                        if rect.contains(*position) {
                            hit = Some(idx);
                            break;
                        }
                    }
                    if hit != st.hovered_idx {
                        st.hovered_idx = hit;
                        shell.request_redraw();
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(pos) = cursor.position_in(bounds) {
                    let abs_x = bounds.x + pos.x;
                    st.drag_start_x = Some(abs_x);
                    st.drag_current_x = abs_x;
                    st.dragged = false;
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if let Some(start_x) = st.drag_start_x.take() {
                    let delta = st.drag_current_x - start_x;
                    let was_drag = st.dragged;
                    st.dragged = false;
                    if was_drag && delta.abs() >= 36.0 {
                        if delta < 0.0 {
                            shell.publish(Message::NextTrack);
                        } else {
                            shell.publish(Message::PreviousTrack);
                        }
                        shell.capture_event();
                    } else if let Some(pos) = cursor.position() {
                        let order = self.draw_order(0.0);
                        for &idx in order.iter().rev() {
                            let eff = self.cards[idx].slot + self.slide_offset;
                            let (rect, _, _) = self.card_geometry(bounds, eff);
                            if rect.contains(pos) {
                                shell.publish(self.cards[idx].on_click.clone());
                                shell.capture_event();
                                break;
                            }
                        }
                    }
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) if cursor.is_over(bounds) => {
                let step = match delta {
                    mouse::ScrollDelta::Lines { x, y } => {
                        if x.abs() > y.abs() {
                            *x
                        } else {
                            *y
                        }
                    }
                    mouse::ScrollDelta::Pixels { x, y } => {
                        if x.abs() > y.abs() {
                            *x / 40.0
                        } else {
                            *y / 40.0
                        }
                    }
                };
                if step > 0.25 {
                    shell.publish(Message::PreviousTrack);
                    shell.capture_event();
                } else if step < -0.25 {
                    shell.publish(Message::NextTrack);
                    shell.capture_event();
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let st = tree.state.downcast_ref::<CarouselDragState>();
        if st.drag_start_x.is_some() {
            mouse::Interaction::Grabbing
        } else if st.hovered_idx.is_some() || cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        use iced::advanced::image::Renderer as _;

        let bounds = layout.bounds();
        let st = tree.state.downcast_ref::<CarouselDragState>();
        let drag_slots = self.effective_drag_slots(st, bounds);
        let order = self.draw_order(drag_slots);

        for idx in order {
            let item = &self.cards[idx];
            let eff_slot = item.slot + self.slide_offset + drag_slots;
            let (mut rect, opacity, rad) = self.card_geometry(bounds, eff_slot);
            let center_focus = (1.0 - eff_slot.abs()).clamp(0.0, 1.0);
            let hovered = st.hovered_idx == Some(idx);
            if hovered && center_focus < 0.9 {
                rect.y -= 3.0;
            }

            // Soft elevation shadow behind the card
            let frame_pad = lerp(1.5, 3.0, center_focus);
            let frame_rect = Rectangle {
                x: rect.x - frame_pad,
                y: rect.y - frame_pad,
                width: rect.width + frame_pad * 2.0,
                height: rect.height + frame_pad * 2.0,
            };
            let border_col = if center_focus > 0.35 {
                theme::with_alpha(self.accent, lerp(0.18, 0.78, center_focus))
            } else if hovered {
                theme::with_alpha(self.accent, 0.36)
            } else {
                theme::with_alpha(self.border, opacity)
            };

            renderer.fill_quad(
                Quad {
                    bounds: frame_rect,
                    border: Border {
                        color: border_col,
                        width: lerp(1.0, 1.75, center_focus),
                        radius: (rad + frame_pad * 0.6).into(),
                    },
                    shadow: Shadow {
                        color: Color::from_rgba(
                            0.0,
                            0.0,
                            0.0,
                            if self.is_light {
                                0.14 * opacity
                            } else {
                                0.42 * opacity
                            },
                        ),
                        offset: iced::Vector::new(0.0, lerp(4.0, 10.0, center_focus)),
                        blur_radius: lerp(8.0, 22.0, center_focus),
                    },
                    snap: false,
                },
                Background::Color(theme::with_alpha(self.surface, opacity)),
            );

            if let Some(handle) = &item.handle {
                let mut img = iced::advanced::image::Image::new(handle.clone()).opacity(opacity);
                img.border_radius = rad.into();
                renderer.draw_image(img, rect, rect);
            } else {
                renderer.fill_quad(
                    Quad {
                        bounds: rect,
                        border: Border {
                            radius: rad.into(),
                            ..Default::default()
                        },
                        ..Quad::default()
                    },
                    Background::Color(theme::with_alpha(self.raised, opacity)),
                );
            }

            // Subtle depth veil on receding side covers so the center cover commands visual focus
            let veil_alpha = (1.0 - center_focus) * if self.is_light { 0.14 } else { 0.28 };
            if veil_alpha > 0.01 {
                renderer.fill_quad(
                    Quad {
                        bounds: rect,
                        border: Border {
                            radius: rad.into(),
                            ..Default::default()
                        },
                        ..Quad::default()
                    },
                    Background::Color(Color::from_rgba(
                        if self.is_light { 1.0 } else { 0.04 },
                        if self.is_light { 1.0 } else { 0.04 },
                        if self.is_light { 1.0 } else { 0.05 },
                        veil_alpha,
                    )),
                );
            }
        }
    }
}
