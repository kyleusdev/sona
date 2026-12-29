use iced::advanced::layout::{self, Layout};
use iced::advanced::overlay;
use iced::advanced::renderer;
use iced::advanced::widget::{self, Tree};
use iced::advanced::{Clipboard, Shell, Widget};
use iced::widget::image::Handle as ImageHandle;
use iced::{Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector, mouse};

const CURSOR_DISPLAY_SIZE: f32 = 34.0;

/// Wraps the application root inside `window_frame::wrap` to display an opt-in custom image/GIF
/// cursor overlay without mouse-move `Message` traffic, while preserving native resize cursors on
/// window edges and rendering cleanly above tooltips (`Overlay::index = f32::MAX`).
///
/// Always keeps a stable `CustomCursorLayer` node in the widget tree (pass-through when `None`)
/// so enabling/disabling a custom cursor never destroys descendant `scrollable` states.
pub fn wrap<'a, Message: 'a>(
    content: Element<'a, Message>,
    cursor_handle: Option<ImageHandle>,
) -> Element<'a, Message> {
    Element::new(CustomCursorLayer {
        content,
        handle: cursor_handle,
    })
}

#[derive(Default)]
struct CursorState {
    pos: Option<Point>,
}

struct CustomCursorLayer<'a, Message> {
    content: Element<'a, Message>,
    handle: Option<ImageHandle>,
}

impl<Message> Widget<Message, Theme, Renderer> for CustomCursorLayer<'_, Message> {
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<CursorState>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(CursorState::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if self.handle.is_some() {
            let state = tree.state.downcast_mut::<CursorState>();
            match event {
                Event::Mouse(mouse::Event::CursorMoved { position }) => {
                    state.pos = Some(*position);
                    shell.request_redraw();
                }
                Event::Mouse(mouse::Event::CursorLeft) => {
                    state.pos = None;
                    shell.request_redraw();
                }
                _ => {}
            }
        }

        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let child_interaction = self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        );
        if self.handle.is_some() && cursor.is_over(layout.bounds()) {
            mouse::Interaction::Hidden
        } else {
            child_interaction
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let state = tree.state.downcast_ref::<CursorState>();
        let cursor_pos = state.pos;
        let child_overlay = self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        );

        let mut elements = Vec::with_capacity(2);
        if let Some(child) = child_overlay {
            elements.push(child);
        }
        if let (Some(handle), Some(pos)) = (&self.handle, cursor_pos) {
            elements.push(overlay::Element::new(Box::new(CursorImageOverlay {
                position: pos + translation,
                handle: handle.clone(),
            })));
        }

        if elements.is_empty() {
            None
        } else {
            Some(overlay::Group::with_children(elements).overlay())
        }
    }
}

struct CursorImageOverlay {
    position: Point,
    handle: ImageHandle,
}

impl<Message> overlay::Overlay<Message, Theme, Renderer> for CursorImageOverlay {
    fn layout(&mut self, _renderer: &Renderer, _bounds: Size) -> layout::Node {
        layout::Node::new(Size::new(CURSOR_DISPLAY_SIZE, CURSOR_DISPLAY_SIZE))
            .move_to(self.position)
    }

    fn index(&self) -> f32 {
        f32::MAX
    }

    fn mouse_interaction(
        &self,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        mouse::Interaction::None
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
    ) {
        use iced::advanced::image::Renderer as _;
        let bounds = layout.bounds();
        let img = iced::advanced::image::Image::new(self.handle.clone());
        renderer.draw_image(img, bounds, bounds);
    }
}
