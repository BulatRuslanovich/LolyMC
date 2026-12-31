//! Single-line labels. Shape only when the text or its available width changes.
use crate::Msg;
use iced::{
    Color, Element, Fill, Font, Length, Point, Rectangle, Renderer, Size, Theme,
    advanced::{
        Layout, Widget, layout, mouse, renderer,
        text::{self, Paragraph as _, Renderer as _},
        widget::{Tree, tree},
    },
};

type Paragraph = <Renderer as text::Renderer>::Paragraph;

struct Label {
    content: String,
    size: u32,
    font: Font,
    color: Color,
}
#[derive(Default)]
struct State {
    original: String,
    width: f32,
    paragraph: Paragraph,
}

pub fn line<'a>(s: impl Into<String>, size: u32, font: Font, color: Color) -> Element<'a, Msg> {
    Element::new(Label {
        content: s.into().replace(['\r', '\n'], " "),
        size,
        font,
        color,
    })
}

impl Widget<Msg, Theme, Renderer> for Label {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }
    fn size(&self) -> Size<Length> {
        Size::new(Fill, (self.size + 5).into())
    }
    fn layout(&mut self, tree: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        let size = limits.resolve(Fill, self.size().height, Size::ZERO);
        let s = tree.state.downcast_mut::<State>();
        if s.width != size.width
            || s.original != self.content
            || s.paragraph.font() != self.font
            || s.paragraph.size().0 != self.size as f32
        {
            s.width = size.width;
            s.original.clone_from(&self.content);
            let shape = |content: &str| {
                Paragraph::with_text(text::Text {
                    content,
                    bounds: size,
                    size: (self.size as f32).into(),
                    font: self.font,
                    align_x: text::Alignment::Left,
                    align_y: iced::alignment::Vertical::Top,
                    line_height: Default::default(),
                    shaping: text::Shaping::Advanced,
                    wrapping: text::Wrapping::None,
                })
            };
            s.paragraph = shape(&self.content);
            if s.paragraph.min_width() > size.width {
                let x = (size.width - shape("…").min_width() - 2.).max(0.);
                let end = s
                    .paragraph
                    .hit_test(Point::new(x, size.height / 2.))
                    .map_or(0, |hit| hit.cursor());
                let mut prefix = self.content.get(..end).unwrap_or_default().trim_end();
                loop {
                    s.paragraph = shape(&format!("{prefix}…"));
                    if prefix.is_empty() || s.paragraph.min_width() <= size.width {
                        break;
                    }
                    prefix = &prefix[..prefix.char_indices().next_back().unwrap().0];
                }
            }
        }
        layout::Node::new(size)
    }
    fn draw(
        &self,
        tree: &Tree,
        r: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        l: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        if let Some(bounds) = l.bounds().intersection(viewport) {
            r.fill_paragraph(
                &tree.state.downcast_ref::<State>().paragraph,
                l.position(),
                self.color,
                bounds,
            );
        }
    }
}
