use super::{Action, State};
use crate::{
    App, Msg, Page,
    icons::{Glyph, Tint},
    installer::size,
    ui::{LILAC, MUTED, PANEL, action, bold, note},
};
use chrono::{DateTime, Local};
use iced::{
    Alignment, Element, Fill, border, color,
    widget::{column, container, progress_bar, row, space, text},
};
use lolymc_runtime::relocate::{Operation, Preview};

const PER_PAGE: usize = 8;

fn card<'a>(content: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    container(content)
        .width(Fill)
        .padding(18)
        .style(|_| container::background(PANEL).border(border::rounded(14)))
        .into()
}

fn control(label: &str, message: Action, accent: bool) -> Element<'_, Msg> {
    action(label, Msg::Relocate(message), accent).into()
}

fn date(seconds: u64) -> String {
    i64::try_from(seconds)
        .ok()
        .and_then(|v| DateTime::from_timestamp(v, 0))
        .map(|stamp| {
            stamp
                .with_timezone(&Local)
                .format("%d.%m.%Y в %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "Дата неизвестна".into())
}

fn metric(label: &str, value: String) -> Element<'_, Msg> {
    column![note(label), text(value).size(21).color(LILAC)]
        .spacing(4)
        .width(Fill)
        .into()
}

impl State {
    fn pages(&self, count: usize) -> Element<'_, Msg> {
        let pages = count.div_ceil(PER_PAGE);
        if pages <= 1 {
            return space::vertical().height(0).into();
        }
        row![
            text(format!("Страница {} из {pages}", self.page + 1))
                .color(MUTED)
                .width(Fill),
            (self.page > 0).then(|| control("Назад", Action::Page(self.page - 1), false)),
            (self.page + 1 < pages).then(|| control("Дальше", Action::Page(self.page + 1), false)),
        ]
        .align_y(Alignment::Center)
        .spacing(10)
        .into()
    }

    fn items(&self) -> Element<'_, Msg> {
        let catalog = &self.catalog;
        let mut body = column![note("Сборки остаются на прежних дисках вместе с мирами и резервными копиями. Срок хранения не ограничен.")].spacing(12);
        if catalog.items.is_empty() && catalog.warnings.is_empty() && self.error.is_empty() {
            return body.push(card(column![
                bold("Корзина пуста",20),
                note("Чтобы убрать сборку из библиотеки, откройте её карточку и выберите перемещение в корзину.")
            ].spacing(8))).into();
        }
        let total = catalog
            .items
            .iter()
            .fold(0u64, |sum, ticket| sum.saturating_add(ticket.bytes()));
        if !catalog.items.is_empty() {
            body = body
                .push(
                    row![
                        metric("Сборки", catalog.items.len().to_string()),
                        metric("Занято на дисках", size(total))
                    ]
                    .spacing(12),
                )
                .push(self.pages(catalog.items.len()));
        }
        for (index, ticket) in catalog
            .items
            .iter()
            .enumerate()
            .skip(self.page * PER_PAGE)
            .take(PER_PAGE)
        {
            let item = ticket.entry();
            body = body.push(card(
                column![
                    row![
                        bold(&item.name, 19).width(Fill),
                        text(size(ticket.bytes())).color(LILAC),
                    ]
                    .align_y(Alignment::Center)
                    .spacing(12),
                    text(format!(
                        "Minecraft {}    ·    Миров {}    ·    {}",
                        item.version,
                        ticket.save_count(),
                        date(ticket.timestamp())
                    ))
                    .size(14)
                    .color(MUTED),
                    text(ticket.directory().display().to_string()).size(14),
                    control("Посмотреть и восстановить", Action::Inspect(index), true),
                ]
                .spacing(10),
            ));
        }
        for warning in &catalog.warnings {
            body = body.push(text(warning).size(14).color(color!(0xffce98)));
        }
        body.into()
    }

    fn summary<'a>(&'a self, preview: &'a Preview) -> Element<'a, Msg> {
        let entry = preview.entry();
        let location = preview.directory();
        let worlds = preview.saves();
        let world_bytes = worlds.iter().map(|world| world.bytes).sum();
        let mut info = column![
            row![
                bold(&entry.name, 21).width(Fill),
                text(format!("Minecraft {}", entry.version)).color(MUTED)
            ]
            .align_y(Alignment::Center)
            .spacing(8),
            text(location.display().to_string()).size(15),
            row![
                metric("Всего", size(preview.bytes())),
                metric(
                    "Миры",
                    format!("{}  ·  {}", worlds.len(), size(world_bytes))
                ),
                metric("Резервные копии", size(preview.backup_bytes())),
            ]
            .spacing(10),
        ]
        .spacing(14);
        if let Some(time) = preview.discarded_at() {
            info = info.push(
                text(format!("В корзине с {}", date(time)))
                    .size(14)
                    .color(MUTED),
            );
        }
        let mut body = column![card(info)].spacing(12);
        if worlds.is_empty() {
            return body.push(note("В папке saves нет миров.")).into();
        }
        body = body.push(bold("Сохранённые миры", 18)).push(
            text(location.join("saves").display().to_string())
                .color(MUTED)
                .size(14),
        );
        let mut saves = column![].spacing(10);
        for world in worlds.iter().skip(self.page * PER_PAGE).take(PER_PAGE) {
            saves = saves.push(
                row![
                    text(&world.name).width(Fill),
                    text(size(world.bytes)).color(LILAC),
                ]
                .spacing(12),
            );
        }
        body.push(card(saves)).push(self.pages(worlds.len())).into()
    }

    fn controls<'a>(&'a self, preview: &'a Preview) -> Element<'a, Msg> {
        let id = &preview.entry().id;
        let Some(op) = &self.pending else {
            return column![
                bold("Переместить на другой диск или в другую папку",18),
                note("Выберите папку данных LolyMC. В ней появятся сборка и её резервные копии. Для копирования потребуется место под весь объём."),
                control("Выбрать папку",Action::Choose,true),
                space::vertical().height(4),
                bold("Убрать из библиотеки",18),
                note("Сборку можно вернуть из корзины вместе с мирами, модами и настройками запуска."),
                control("В корзину…",Action::AskTrash,false),
            ].spacing(10).into();
        };
        let (heading, detail, location, label) = match op {
            Operation::Move(root) => (
                "Переместить сборку?",
                "Проверим копию каждого файла перед переключением папки. Общие библиотеки, Java и ресурсы останутся на прежнем диске. Для первого запуска могут потребоваться загрузки.",
                root.join("instances").join(id),
                "Переместить",
            ),
            Operation::Trash => (
                "Переместить сборку в корзину?",
                "Сборка исчезнет из библиотеки. Все файлы сохранятся на этом диске, место не освободится.",
                preview.root().join(".lolymc-trash"),
                "Переместить в корзину",
            ),
            Operation::Restore => (
                "Вернуть сборку в библиотеку?",
                "Сборка и резервные копии вернутся на прежнее место. Если папка уже занята, восстановление остановится.",
                preview.root().join("instances").join(id),
                "Восстановить",
            ),
        };
        column![
            bold(heading, 20),
            text(location.display().to_string()).size(15).color(LILAC),
            note(detail),
            row![
                control(label, Action::Confirm, true),
                control("Отмена", Action::Dismiss, false)
            ]
            .spacing(10)
        ]
        .spacing(10)
        .into()
    }
}

impl App {
    pub fn relocate_view(&self) -> Element<'_, Msg> {
        let state = &self.relocate;
        let (icon, title) = if state.trash {
            (Glyph::Trash, "Корзина")
        } else {
            (Glyph::Library, "Хранилище сборки")
        };
        let mut body = column![].width(Fill).spacing(16);
        if state.active.is_none() {
            let back = if state.trash && state.preview.is_some() {
                action("К корзине", Msg::StartRelocate(true), false)
            } else if state.trash || !state.success.is_empty() || self.current().is_none() {
                action("В библиотеку", Msg::Go(Page::Library), false)
            } else {
                action("К сборке", Msg::Go(Page::Details), false)
            };
            body = body.push(
                row![
                    back,
                    space::horizontal(),
                    (!state.trash && state.success.is_empty()).then(|| action(
                        "Корзина",
                        Msg::StartRelocate(true),
                        false
                    )),
                    (state.scan.is_none() && state.success.is_empty()).then(|| action(
                        "Обновить",
                        Msg::StartRelocate(state.trash),
                        false
                    ))
                ]
                .spacing(10),
            );
        }
        body = body.push(
            row![icon.draw(Tint::Accent, 28), bold(title, 29)]
                .align_y(Alignment::Center)
                .spacing(12),
        );
        if !state.error.is_empty() {
            body = body.push(text(&state.error).color(color!(0xffce98)));
        }
        if !state.success.is_empty() {
            let next = state
                .completed_id
                .as_ref()
                .and_then(|id| self.data.instances.iter().position(|entry| &entry.id == id))
                .map_or_else(
                    || action("Открыть корзину", Msg::StartRelocate(true), true),
                    |index| action("Открыть сборку", Msg::Select(index), true),
                );
            return body
                .push(card(
                    column![text(&state.success).size(18), next].spacing(12),
                ))
                .into();
        }
        if state.scan.is_some() {
            return body
                .push(note("Проверяем расположение и объём файлов…"))
                .into();
        }
        if state.active.is_some() {
            body = body.push(text(&self.status).color(LILAC));
            if let Some(progress) = self.progress {
                body = body.push(progress_bar(0.0..=1., progress));
            }
            if !state.publishing && !state.finalizing {
                body = body.push(action("Отменить", Msg::Cancel, false));
            }
        }
        if let Some(preview) = state.preview.as_ref() {
            body = body.push(state.summary(preview));
            if self.job.is_none() {
                body = body.push(state.controls(preview));
            } else if state.active.is_none() {
                body = body.push(note(
                    "Завершите текущую задачу, чтобы изменить расположение сборки.",
                ));
            }
        } else if state.trash {
            body = body.push(state.items());
        }
        body.into()
    }
}
