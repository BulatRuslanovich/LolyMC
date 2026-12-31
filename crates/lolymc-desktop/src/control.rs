//! Native focus and pointer handling shared by navigation, cards and actions.
use crate::{
    Msg,
    ui::{INK, MEDIUM, colors},
};
use iced::{
    Color, Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{Id, Operation, Tree, operation::Focusable, tree},
    },
    border, color,
    keyboard::{self, Key, key::Named},
    time::{Duration, Instant},
    touch,
    widget::{container, text},
    window,
};
use std::sync::atomic::{AtomicBool, Ordering};

static MOTION: AtomicBool = AtomicBool::new(true);

pub fn enable_motion(enabled: bool) {
    MOTION.store(enabled, Ordering::Relaxed);
}

pub fn motion() -> bool {
    MOTION.load(Ordering::Relaxed)
}

#[derive(Clone, Copy)]
pub enum Style {
    Action(bool),
    Nav(bool),
    Card(bool),
    Switch(bool),
    Plain,
    Selected,
    Link,
    Danger,
}

impl Style {
    fn colors(self) -> (Color, Color, Color) {
        let line = colors().outline;
        match self {
            Self::Action(true) => (colors().accent, colors().base, colors().accent),
            Self::Action(false) => (colors().panel, INK, line),
            Self::Nav(true) => (colors().active, colors().accent, Color::TRANSPARENT),
            Self::Nav(false) => (colors().rail, colors().muted, Color::TRANSPARENT),
            Self::Card(true) | Self::Switch(true) => {
                (colors().active, colors().accent, colors().accent)
            }
            Self::Card(false) => (colors().panel, INK, line),
            Self::Switch(false) => (colors().panel, colors().muted, line),
            Self::Plain => (colors().base, INK, Color::TRANSPARENT),
            Self::Selected => (colors().active, INK, Color::TRANSPARENT),
            Self::Link => (colors().base, colors().accent, Color::TRANSPARENT),
            Self::Danger => (color!(0x2b1d25), color!(0xffb5ba), color!(0xa05e6d)),
        }
    }
}

pub(crate) struct Control<'a> {
    content: Element<'a, Msg>,
    label: String,
    id: Id,
    tip: bool,
    msg: Option<Msg>,
    style: Style,
}

impl<'a> Control<'a> {
    pub fn new(
        label: &str,
        content: impl Into<Element<'a, Msg>>,
        msg: Option<Msg>,
        style: Style,
    ) -> Self {
        Self {
            content: content.into(),
            label: label.into(),
            id: label.to_owned().into(),
            tip: false,
            msg,
            style,
        }
    }
    pub fn id(mut self, id: impl Into<Id>) -> Self {
        self.id = id.into();
        self
    }
    pub fn tooltip(mut self, label: &str) -> Self {
        self.label = label.into();
        self.tip()
    }
    pub fn tip(mut self) -> Self {
        self.tip = true;
        self
    }
}

impl<'a> From<Control<'a>> for Element<'a, Msg> {
    fn from(value: Control<'a>) -> Self {
        Self::new(value)
    }
}

struct State {
    id: Id,
    focused: bool,
    reveal: bool,
    pressed: bool,
    tip_tree: Option<Tree>,
    hovered: Option<Instant>,
    start: Instant,
    from: Color,
    to: Color,
    duration: f32,
}

// Slow down towards the destination. A reversal starts at the displayed color.
pub fn ease_out(progress: f32) -> f32 {
    1. - (1. - progress.clamp(0., 1.)).powi(3)
}

impl State {
    fn new(id: Id, bg: Color) -> Self {
        Self {
            id,
            focused: false,
            reveal: false,
            pressed: false,
            tip_tree: None,
            hovered: None,
            start: Instant::now(),
            from: bg,
            to: bg,
            duration: 0.1,
        }
    }
    fn color(&self, now: Instant) -> Color {
        let t = if motion() {
            ease_out(now.saturating_duration_since(self.start).as_secs_f32() / self.duration)
        } else {
            1.
        };
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Color::from_rgba(
            mix(self.from.r, self.to.r),
            mix(self.from.g, self.to.g),
            mix(self.from.b, self.to.b),
            self.to.a,
        )
    }
}
impl Focusable for State {
    fn is_focused(&self) -> bool {
        self.focused
    }
    fn focus(&mut self) {
        self.focused = true;
        self.reveal = true;
    }
    fn unfocus(&mut self) {
        self.focused = false;
        self.reveal = false;
    }
}

const HINT_DELAY: Duration = Duration::from_millis(350);

impl Widget<Msg, Theme, Renderer> for Control<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State::new(self.id.clone(), self.style.colors().0))
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        let s = tree.state.downcast_mut::<State>();
        if s.id != self.id {
            tree.state = self.state()
        } else if self.msg.is_none() && !matches!(self.style, Style::Nav(_)) {
            s.unfocus();
            s.pressed = false;
        }
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], r, limits)
    }
    fn operate(&mut self, tree: &mut Tree, l: Layout<'_>, _: &Renderer, op: &mut dyn Operation) {
        op.text(Some(&self.id), l.bounds(), &self.label);
        if self.msg.is_some() {
            op.focusable(
                Some(&self.id),
                l.bounds(),
                tree.state.downcast_mut::<State>(),
            );
        }
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        e: &Event,
        l: Layout<'_>,
        cursor: mouse::Cursor,
        r: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            e,
            l,
            cursor,
            r,
            clipboard,
            shell,
            viewport,
        );
        let s = tree.state.downcast_mut::<State>();
        let bounds = l.bounds();
        let over = cursor.is_over(bounds) && cursor.is_over(*viewport);
        let now = Instant::now();
        if s.hovered.is_some() != over {
            s.hovered = over.then_some(now);
            shell.request_redraw();
        }
        if self.tip
            && let Some(since) = s.hovered
            && now < since + HINT_DELAY
        {
            shell.request_redraw_at(since + HINT_DELAY);
        }
        let Some(msg) = &self.msg else { return };
        match e {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. }) => {
                s.unfocus();
                s.pressed = over && !shell.is_event_captured();
                if s.pressed {
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerLifted { .. }) => {
                if s.pressed && over && !shell.is_event_captured() {
                    shell.publish(msg.clone());
                    shell.capture_event();
                }
                s.pressed = false;
            }
            Event::Touch(touch::Event::FingerLost { .. })
            | Event::Window(window::Event::Unfocused) => s.pressed = false,
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Named(Named::Enter | Named::Space),
                repeat: false,
                modifiers,
                ..
            }) if s.focused && modifiers.is_empty() && !shell.is_event_captured() => {
                shell.publish(msg.clone());
                shell.capture_event();
            }
            Event::Window(window::Event::RedrawRequested(_)) if s.reveal => {
                s.reveal = false;
                let top = bounds.y - viewport.y - 8.;
                let bottom = bounds.y + bounds.height - viewport.y - viewport.height + 8.;
                // Keep the saved scroll offset when a large card was already
                // partly visible on return from its details.
                let visible = bounds.intersection(viewport).map_or(0., |r| r.height);
                if visible < bounds.height.min(40.) && (top < 0. || bottom > 0.) {
                    shell.publish(Msg::Reveal(if top < 0. { top } else { bottom }));
                }
            }
            _ => {}
        }
        let mut target = self.style.colors().0;
        if over {
            let change = if s.pressed { -0.07 } else { 0.07 };
            target.r = (target.r + change).clamp(0., 1.);
            target.g = (target.g + change).clamp(0., 1.);
            target.b = (target.b + change).clamp(0., 1.);
        }
        if s.to != target {
            s.from = s.color(now);
            s.to = target;
            s.start = now;
            s.duration = if matches!(self.style, Style::Switch(_)) {
                0.12
            } else {
                0.1
            };
            shell.request_redraw();
        }
        if motion() && s.from != s.to && now.duration_since(s.start).as_secs_f32() < s.duration {
            shell.request_redraw();
        }
    }
    fn draw(
        &self,
        tree: &Tree,
        r: &mut Renderer,
        theme: &Theme,
        _: &renderer::Style,
        l: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = l.bounds();
        if !bounds.intersects(viewport) {
            return;
        }
        let s = tree.state.downcast_ref::<State>();
        let (_, mut ink, mut line) = self.style.colors();
        let mut bg = s.color(Instant::now());
        if self.msg.is_none() && !matches!(self.style, Style::Nav(_)) {
            bg = colors().panel;
            ink = color!(0xa19cac);
            line = color!(0x444051);
        }
        let radius = if matches!(self.style, Style::Card(_)) {
            12
        } else {
            8
        };
        if s.focused {
            line = color!(0xf7de99);
        } else if s.hovered.is_some() && self.msg.is_some() {
            line = colors().accent;
        }
        r.fill_quad(
            renderer::Quad {
                bounds,
                border: border::rounded(radius)
                    .color(line)
                    .width(if s.focused { 2. } else { 1. }),
                ..Default::default()
            },
            bg,
        );
        self.content.as_widget().draw(
            &tree.children[0],
            r,
            theme,
            &renderer::Style { text_color: ink },
            l,
            cursor,
            viewport,
        );
    }
    fn mouse_interaction(
        &self,
        _: &Tree,
        l: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        if self.msg.is_some() && cursor.is_over(l.bounds()) && cursor.is_over(*viewport) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        l: Layout<'b>,
        _: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Msg, Theme, Renderer>> {
        let s = tree.state.downcast_mut::<State>();
        if !self.tip
            || !l.bounds().intersects(viewport)
            || !(s.focused || s.hovered.is_some_and(|t| t.elapsed() >= HINT_DELAY))
        {
            return None;
        }
        let tip: Element<Msg> = container(
            text(self.label.clone())
                .size(14)
                .font(MEDIUM)
                .color(INK)
                .wrapping(text::Wrapping::WordOrGlyph),
        )
        .padding([8, 12])
        .max_width(480)
        .style(|_| {
            container::background(color!(0x302d40))
                .border(border::rounded(8).width(1).color(colors().accent))
        })
        .into();
        Some(overlay::Element::new(Box::new(Hint {
            anchor: l.bounds() + translation,
            tree: s.tip_tree.get_or_insert_with(|| Tree::new(&tip)),
            tip,
        })))
    }
}

struct Hint<'a> {
    anchor: Rectangle,
    tree: &'a mut Tree,
    tip: Element<'static, Msg>,
}
impl overlay::Overlay<Msg, Theme, Renderer> for Hint<'_> {
    fn layout(&mut self, r: &Renderer, bounds: Size) -> layout::Node {
        let node =
            self.tip
                .as_widget_mut()
                .layout(self.tree, r, &layout::Limits::new(Size::ZERO, bounds));
        let size = node.size();
        let x = self.anchor.x.min(bounds.width - size.width - 4.).max(4.);
        let y = self.anchor.y + self.anchor.height + 4.;
        node.move_to(Point::new(
            x,
            if y + size.height > bounds.height {
                self.anchor.y - size.height - 4.
            } else {
                y
            },
        ))
    }
    fn draw(
        &self,
        r: &mut Renderer,
        t: &Theme,
        s: &renderer::Style,
        l: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        self.tip
            .as_widget()
            .draw(self.tree, r, t, s, l, cursor, &l.bounds());
    }
}

/// A non-interactive veil fades out above a new page. Input always goes
/// straight through to the new widgets, including while reversing direction.
pub struct PanelFade(pub crate::library::Screen);
struct Transition {
    screen: crate::library::Screen,
    at: Option<Instant>,
}
impl Widget<Msg, Theme, Renderer> for PanelFade {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Transition>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Transition {
            screen: self.0,
            at: None,
        })
    }
    fn diff(&self, tree: &mut Tree) {
        let s = tree.state.downcast_mut::<Transition>();
        if s.screen != self.0 {
            s.screen = self.0;
            s.at = motion().then(Instant::now);
        }
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }
    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        _: &Event,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        _: &Rectangle,
    ) {
        let s = tree.state.downcast_mut::<Transition>();
        if motion()
            && s.at
                .is_some_and(|at| at.elapsed() < Duration::from_millis(150))
        {
            shell.request_redraw();
        } else {
            s.at = None;
        }
    }
    fn draw(
        &self,
        tree: &Tree,
        r: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        l: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        if motion()
            && let Some(at) = tree.state.downcast_ref::<Transition>().at
        {
            let remaining = 1. - ease_out(at.elapsed().as_secs_f32() / 0.15);
            r.fill_quad(
                renderer::Quad {
                    bounds: l.bounds(),
                    ..Default::default()
                },
                Color {
                    a: 0.36 * remaining,
                    ..colors().base
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_eases_into_a_stable_final_frame() {
        assert_eq!(ease_out(-0.2), 0.);
        assert_eq!(ease_out(0.), 0.);
        assert_eq!(ease_out(1.), 1.);
        assert_eq!(ease_out(1.2), 1.);
        let steps = (0..=10)
            .map(|i| ease_out(i as f32 / 10.))
            .collect::<Vec<_>>();
        for frame in steps.windows(3) {
            assert!(frame[2] > frame[1]);
            assert!(frame[2] - frame[1] < frame[1] - frame[0]);
        }
    }

    #[test]
    fn text_and_control_edges_have_contrast_on_dark_surfaces() {
        let luminance = |color: Color| {
            let [r, g, b, _] = color.into_linear();
            0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
        };
        let contrast = |a, b| {
            let (x, y) = (luminance(a), luminance(b));
            x.max(y) / x.min(y)
        };
        use lolymc_runtime::storage::Appearance;
        for theme in [Appearance::Mint, Appearance::Contrast, Appearance::Lavender] {
            crate::ui::palette::activate(theme);
            for style in [
                Style::Action(true),
                Style::Action(false),
                Style::Card(true),
                Style::Card(false),
                Style::Switch(true),
                Style::Switch(false),
                Style::Danger,
            ] {
                let (bg, ink, edge) = style.colors();
                assert!(contrast(ink, bg) >= 4.5);
                assert!(contrast(edge, colors().base) >= 3.);
                assert!(contrast(edge, colors().panel) >= 3.);
                assert!(contrast(color!(0xf7de99), colors().panel) >= 3.);
            }
        }
    }
}
