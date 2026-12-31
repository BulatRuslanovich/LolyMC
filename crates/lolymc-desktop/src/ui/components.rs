//! Reusable form controls, section panels and empty states.
use super::{GREEN, INK, MEDIUM, Motif, WARN, bold, colors, note};
use crate::{
    Msg,
    control::{Control, Style},
    icons::{Glyph, Tint},
};
use iced::{
    Alignment, Element, Fill, Theme, border, color,
    widget::{self, column, container, pick_list, row, text, text_input},
};
use std::{borrow::Borrow, sync::LazyLock};

pub fn theme(_: &crate::App) -> Theme {
    static THEMES: LazyLock<[Theme; 3]> = LazyLock::new(|| {
        super::palette::ALL.map(|c| {
            Theme::custom(
                "LolyMC",
                iced::theme::Palette {
                    background: c.base,
                    text: INK,
                    primary: c.accent,
                    success: GREEN,
                    warning: WARN,
                    danger: color!(0xff9199),
                },
            )
        })
    });
    THEMES[super::palette::index()].clone()
}

pub fn field<'a>(hint: &str, value: &str) -> widget::TextInput<'a, Msg> {
    text_input(hint, value)
        .size(15)
        .padding([10, 12])
        .style(|_, status| {
            let color = match status {
                text_input::Status::Focused { .. } => colors().accent,
                text_input::Status::Hovered => color!(0xa29ab6),
                _ => colors().outline,
            };
            text_input::Style {
                background: colors().surface.into(),
                border: border::rounded(8).width(1).color(color),
                placeholder: colors().muted,
                value: INK,
                icon: colors().muted,
                selection: colors().selection,
            }
        })
}

pub fn choice<'a, T, L, V>(
    values: L,
    selected: Option<V>,
    select: impl Fn(T) -> Msg + 'a,
) -> widget::PickList<'a, T, L, V, Msg>
where
    T: ToString + PartialEq + Clone + 'a,
    L: Borrow<[T]> + 'a,
    V: Borrow<T> + 'a,
{
    pick_list(values, selected, select)
        .text_size(15)
        .padding([10, 12])
        .style(|_, status| pick_list::Style {
            text_color: INK,
            placeholder_color: colors().muted,
            handle_color: colors().accent,
            background: colors().surface.into(),
            border: border::rounded(8).width(1).color(
                if matches!(status, pick_list::Status::Active) {
                    colors().outline
                } else {
                    colors().accent
                },
            ),
        })
}

pub fn panel<'a>(content: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    container(content)
        .width(Fill)
        .padding(20)
        .style(|_| {
            container::background(colors().surface)
                .border(border::rounded(16).width(1).color(color!(0x302f3c)))
        })
        .into()
}

pub fn caption(label: &str) -> widget::Text<'_> {
    text(label).font(MEDIUM).size(15).color(INK)
}

pub fn heading(icon: Glyph, label: &str) -> Element<'_, Msg> {
    row![icon.draw(Tint::Accent, 20), bold(label, 18)]
        .spacing(10)
        .align_y(Alignment::Center)
        .into()
}

pub fn tab(label: &str, msg: Msg, selected: bool) -> Control<'_> {
    Control::new(
        label,
        container(text(label).size(15).font(MEDIUM))
            .padding([0, 14])
            .center_y(40),
        Some(msg),
        Style::Switch(selected),
    )
}

pub fn empty<'a>(motif: Motif, title: &'a str, detail: &'a str) -> Element<'a, Msg> {
    let body = column![motif.draw(4), bold(title, 20), note(detail).center()]
        .spacing(12)
        .align_x(Alignment::Center)
        .max_width(500);
    container(body)
        .center_x(Fill)
        .padding([28, 20])
        .style(|_| container::background(color!(0x16161f)).border(border::rounded(16)))
        .into()
}

pub fn feature<'a>(motif: Motif, content: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    let body = row![container(content).width(Fill), motif.draw(4)]
        .spacing(16)
        .align_y(Alignment::Center);
    container(body)
        .padding(24)
        .width(Fill)
        .style(|_| {
            container::background(
                iced::gradient::Linear::new(iced::Radians(std::f32::consts::FRAC_PI_2))
                    .add_stop(0., colors().panel)
                    .add_stop(1., color!(0x29233c)),
            )
            .border(border::rounded(16).width(1).color(color!(0x453b5d)))
        })
        .into()
}
