use super::{Action, Mode, State};
use crate::{
    Msg,
    ui::{self, LILAC, WARN, action, bold, note, panel, tab},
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
        let cancel = || button("Отмена", Cancel, false);
        let mut content = column![bold("Скин Minecraft", 20)].width(Fill).spacing(12);
        if self.loading {
            content = content.push(note("Читаем скин…"));
            if self.importing() {
                content = content.push(cancel());
            }
        } else if self.writing.is_some() {
            content = content.push(note(if self.status.is_empty() {
                "Завершаем операцию…"
            } else {
                &self.status
            }));
        } else {
            match &self.mode {
                Mode::Import => {
                    content = content.push(note("Перетащите в окно PNG 64×64 или 64×32 до 1 МиБ. Перед сохранением можно выбрать модель."))
                        .push(row![button("Выбрать PNG", Browse, true), cancel()].spacing(8));
                }
                Mode::Pair => {
                    content = content.push(note("Войдите на Chank 4 с этим ником и введите /lolyskin. Нажмите «Скопировать ссылку» в чате. Она действует 3 минуты. Оставайтесь в игре."))
                        .push(row![button("Вставить ссылку", Paste, true), cancel()].spacing(8));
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
                            .color(LILAC)
                            .wrapping(text::Wrapping::WordOrGlyph),
                        );
                    }
                    if self.saved.as_ref().is_some_and(|s| s.command().is_none()) {
                        content = content.push(note("В MineSkin отправятся PNG без метаданных и тип модели. Текстура будет доступна по ссылке."));
                    }
                    content = content.push(note(if link.is_some() {
                        "Сервер получит ваш ник, ID скина и тип модели. После применения скин увидят другие игроки."
                    } else {
                        "После обработки скопируйте команду /skin url и вставьте её в чат сервера со SkinsRestorer."
                    }));
                    let label = if link.is_some() {
                        "Применить"
                    } else {
                        "Отправить в MineSkin"
                    };
                    content = content.push(row![button(label, Confirm, true), cancel()].spacing(8));
                }
                Mode::Remove => {
                    content = content.push(note("Удалить скин из локального профиля? На сервере он останется. Для сброса в игре используйте /skin clear."))
                        .push(row![button("Удалить локально", Confirm, false), cancel()].spacing(8));
                }
                Mode::Idle => {
                    if let Some(skin) = self.skin() {
                        let mut model = row![note("Модель")].spacing(8).align_y(Alignment::Center);
                        if skin.texture().height() == 64 {
                            for (label, kind) in
                                [("Обычная", Body::Classic), ("Тонкие руки", Body::Slim)]
                            {
                                model = model.push(tab(
                                    label,
                                    Msg::Skin(Action::Model(kind)),
                                    skin.model() == kind,
                                ));
                            }
                        } else {
                            model = model.push(note("Классическая   ·   64×32"));
                        }
                        content = content.push(model);
                        if self.draft.is_some() {
                            content = content.push(note("Скин сохранится на этом компьютере. Если у профиля нет аватара, появится лицо персонажа."))
                                .push(row![button("Сохранить скин", Save, true), cancel()].spacing(8));
                        } else {
                            content = content
                                .push(
                                    row![
                                        button("Применить на сервере", Pair, true),
                                        button(
                                            if skin.command().is_some() {
                                                "Скопировать команду"
                                            } else {
                                                "Команда для чата"
                                            },
                                            Command,
                                            false
                                        )
                                    ]
                                    .spacing(8),
                                )
                                .push(
                                    row![
                                        button("Заменить", Import, false),
                                        button("Удалить", Remove, false)
                                    ]
                                    .spacing(8),
                                );
                        }
                    } else {
                        content = content.push(note("Загрузите PNG и примерьте его на персонаже. Скин можно применить на Chank 4 или другом сервере со SkinsRestorer."))
                            .push(button("Добавить скин", Import, true));
                    }
                }
            }
            if !self.error.is_empty() {
                content = content.push(text(&self.error).color(WARN).size(14));
            } else if !self.status.is_empty() {
                content = content.push(text(&self.status).color(LILAC).size(14));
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
        let preview = column![scene, button("Повернуть", Rotate, false)]
            .spacing(8)
            .align_x(Alignment::Center);
        panel(
            row![preview, content]
                .spacing(24)
                .align_y(Alignment::Center),
        )
    }
}
