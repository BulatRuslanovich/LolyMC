use super::{Action, Mode, State};
use crate::{
    Msg,
    ui::{self, WARN, action, bold, colors, note, panel, tab},
};
use iced::{
    Alignment, Element, Fill, border, color,
    widget::{column, container, image, row, text},
};
use lolymc_runtime::skins::Model as Body;

fn button(label: &'static str, action_: Action, main: bool) -> Element<'static, Msg> {
    action(label, Msg::Skin(action_), main).into()
}

impl State {
    pub fn view(&self) -> Element<'_, Msg> {
        use Action::*;
        let cancel = || button(tr!(content_cancel), Cancel, false);
        let mut content = column![bold(tr!(skins_minecraft_skin), 20)]
            .width(Fill)
            .spacing(12);
        if self.loading {
            content = content.push(note(tr!(skins_reading_skin)));
            if self.importing() {
                content = content.push(cancel());
            }
        } else if self.writing.is_some() {
            content = content.push(note(if self.status.is_empty() {
                tr!(skins_finishing_operation)
            } else {
                &self.status
            }));
        } else {
            match &self.mode {
                Mode::Import => {
                    content = content.push(note(tr!(skins_drop_a_64_64_or))).push(
                        row![button(tr!(skins_choose_png), Browse, true), cancel()].spacing(8),
                    );
                }
                Mode::Pair => {
                    content = content.push(note(tr!(skins_join_chank_4_with_this))).push(
                        row![button(tr!(skins_paste_link), Paste, true), cancel()].spacing(8),
                    );
                }
                Mode::Consent(link) => {
                    if let Some(link) = link {
                        content = content.push(
                            text(format!(
                                "{}   ·   {}",
                                self.owner.as_deref().unwrap_or_default(),
                                link.host()
                            ))
                            .size(15)
                            .color(colors().accent)
                            .wrapping(text::Wrapping::WordOrGlyph),
                        );
                    }
                    if self.saved.as_ref().is_some_and(|s| s.command().is_none()) {
                        content = content.push(note(tr!(skins_mineskin_will_receive_the_png)));
                    }
                    content = content.push(note(if link.is_some() {
                        tr!(skins_the_server_will_receive_your)
                    } else {
                        tr!(skins_after_processing_copy_the_skin)
                    }));
                    let label = if link.is_some() {
                        tr!(content_apply)
                    } else {
                        tr!(skins_send_to_mineskin)
                    };
                    content = content.push(row![button(label, Confirm, true), cancel()].spacing(8));
                }
                Mode::Remove => {
                    content = content
                        .push(note(tr!(skins_remove_the_skin_from_your)))
                        .push(
                            row![button(tr!(skins_remove_locally), Confirm, false), cancel()]
                                .spacing(8),
                        );
                }
                Mode::Idle => {
                    if let Some(skin) = self.skin() {
                        let mut model = row![note(tr!(skins_model))]
                            .spacing(8)
                            .align_y(Alignment::Center);
                        if skin.texture().height() == 64 {
                            for (label, kind) in [
                                (tr!(skins_classic), Body::Classic),
                                (tr!(skins_slim), Body::Slim),
                            ] {
                                model = model.push(tab(
                                    label,
                                    Msg::Skin(Action::Model(kind)),
                                    skin.model() == kind,
                                ));
                            }
                        } else {
                            model = model.push(note(tr!(skins_legacy_64_32)));
                        }
                        content = content.push(model);
                        if self.draft.is_some() {
                            content = content.push(note(tr!(skins_the_skin_will_be_saved))).push(
                                row![button(tr!(skins_save_skin), Save, true), cancel()].spacing(8),
                            );
                        } else {
                            content = content
                                .push(
                                    row![
                                        button(tr!(skins_apply_on_server), Pair, true),
                                        button(
                                            if skin.command().is_some() {
                                                tr!(skins_copy_command)
                                            } else {
                                                tr!(skins_chat_command)
                                            },
                                            Command,
                                            false
                                        )
                                    ]
                                    .spacing(8),
                                )
                                .push(
                                    row![
                                        button(tr!(content_replace), Import, false),
                                        button(tr!(skins_remove), Remove, false)
                                    ]
                                    .spacing(8),
                                );
                        }
                    } else {
                        content = content
                            .push(note(tr!(skins_choose_a_png_to_preview)))
                            .push(button(tr!(skins_add_skin), Import, true));
                    }
                }
            }
            if !self.error.is_empty() {
                content = content.push(text(&self.error).color(WARN).size(14));
            } else if !self.status.is_empty() {
                content = content.push(text(&self.status).color(colors().accent).size(14));
            }
        }
        let Some(handle) = self.image.as_ref() else {
            return ui::feature(ui::Motif::Island, content);
        };
        let scene = container(
            image(handle.clone())
                .width(120)
                .height(176)
                .filter_method(image::FilterMethod::Nearest),
        )
        .center_x(148)
        .center_y(182)
        .style(|_| container::background(color!(0x242133)).border(border::rounded(12)));
        let preview = column![scene, button(tr!(skins_rotate), Rotate, false)]
            .spacing(8)
            .align_x(Alignment::Center);
        panel(
            row![preview, content]
                .spacing(24)
                .align_y(Alignment::Center),
        )
    }
}
