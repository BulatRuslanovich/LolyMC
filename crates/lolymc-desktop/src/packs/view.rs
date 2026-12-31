use super::{
    Action, Picker, Review,
    files::{Files, Filter, Row, unverified},
};
use crate::{
    App, Msg,
    installer::size,
    ui::{LILAC, MUTED, PANEL, action, bold, note},
};
use iced::{
    Alignment, Element, Fill, border, color,
    widget::{Column, checkbox, column, container, row, space, text},
};
use lolymc_core::packs::{Format, Source, legacy};
use lolymc_runtime::packs::{Export, Plan};

const PAGE: usize = 16;
fn control(label: &str, cmd: Action, active: bool) -> Element<'_, Msg> {
    action(label, Msg::Packs(cmd), active).into()
}
fn pages(start: usize, total: usize) -> Element<'static, Msg> {
    let mut row = row![
        text(format!(
            "Файлы   {}–{} / {}",
            start + 1,
            (start + PAGE).min(total),
            total
        ))
        .width(Fill)
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if start > 0 {
        row = row.push(control(
            "Назад",
            Action::Offset(start.saturating_sub(PAGE)),
            false,
        ));
    }
    if start + PAGE < total {
        row = row.push(control("Далее", Action::Offset(start + PAGE), false));
    }
    row.into()
}

impl App {
    pub fn packs_view(&self) -> Element<'_, Msg> {
        let mut col = column![bold("Импорт и экспорт", 28)].spacing(16);
        if self.packs.busy {
            return col.push(self.task_info()).into();
        }
        if self.job.is_some() {
            return col
                .push(note("Завершите текущую операцию перед работой с пакетами."))
                .into();
        }
        if !self.packs.message.is_empty() && self.packs.message != "Проверьте состав модпака"
        {
            col = col.push(text(&self.packs.message).size(15).color(LILAC));
        }
        match &self.packs.review {
            Some(Review::Import(plan)) => self.import_view(col, plan),
            Some(Review::Export(plan)) => self.export_view(col, plan),
            None => {
                use crate::icons::Glyph;
                use crate::ui::{Motif, feature, heading, panel};
                let sources = row![
                    control("Открыть файл", Action::Browse(Picker::File), true),
                    control("Выбрать папку", Action::Browse(Picker::Folder), false)
                ]
                .spacing(10);
                let import = column![
                    bold("Импорт сборки", 21),
                    note("Перетащите сюда .mrpack, ZIP CurseForge или папку с manifest.json. Перед установкой можно проверить содержимое."),
                    sources
                ]
                .spacing(16);
                let transfer = column![
                    heading(Glyph::Import, "Из другого лаунчера"),
                    note("Перенесите одну сборку вместе с мирами из PolyMC или Prism Launcher.")
                ]
                .spacing(8)
                .width(Fill);
                col = col.push(feature(Motif::Parcel, import)).push(panel(
                    row![
                        transfer,
                        action("Перенести сборку", Msg::StartTransfer(false), false)
                    ]
                    .spacing(16)
                    .align_y(Alignment::Center),
                ));
                if let Some(entry) = self.current() {
                    col = col.push(panel(
                        row![
                            column![
                                heading(Glyph::Packs, "Экспорт в .mrpack"),
                                text(format!("{}   ·   Minecraft {}", entry.name, entry.version))
                                    .color(LILAC)
                                    .size(15)
                                    .wrapping(text::Wrapping::WordOrGlyph),
                                note("Выберите локальные моды и ресурсы, которые войдут в архив.")
                            ]
                            .spacing(8)
                            .width(Fill),
                            control("Подготовить экспорт", Action::Export, false)
                        ]
                        .spacing(16)
                        .align_y(Alignment::Center),
                    ));
                }
                col = col.push(column![
                    bold("Импорт из CurseForge", 16),
                    note("Поиск и автоматическая загрузка недоступны. Откройте локальный пакет и выберите файлы со страниц авторов. Ключ не нужен."),
                    note("Чтобы продолжить импорт, откройте тот же пакет и укажите папку с уже выбранными файлами.")
                ].spacing(6));
                col.into()
            }
        }
    }

    fn import_view<'a>(&'a self, mut col: Column<'a, Msg>, plan: &'a Plan) -> Element<'a, Msg> {
        let doc = plan.description();
        let loader = doc
            .loader
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_else(|| "Vanilla".into());
        let release = doc
            .release
            .as_ref()
            .map(|r| format!("   ·   {r}"))
            .unwrap_or_default();
        let files = Files::new(plan, &self.packs);
        let missing = files.missing;
        let online = files.online;
        let prefix = if files.unknown_size {
            "Не менее"
        } else {
            "Размер файлов"
        };
        col=col.push(text(format!("{}{}   ·   Minecraft {}   ·   {loader}",doc.format.label(),release,doc.game)).color(LILAC))
            .push(text(plan.source().display().to_string()).size(14).color(MUTED))
            .push(crate::ui::field("Название новой сборки",&self.packs.name)
                .on_input(|s|Msg::Packs(Action::ChangeName(s))).padding(11))
            .push(text(format!("{prefix}   {}   ·   выбрано с диска   {}   ·   из сети или кэша   {online}   ·   осталось выбрать   {missing}",size(plan.bytes()), files.local)))
            .push(text(format!("Новая папка в {}",std::path::Path::new(&self.data.root).join("instances").display())).size(14).color(MUTED))
            .push(text("Код модов и скриптов может выполняться при запуске игры. Используйте пакеты из надёжных источников.").size(14).color(color!(0xffce98)));
        for msg in &doc.notes {
            col = col.push(note(msg));
        }
        if files.unverified > 0 {
            col = col.push(text(format!(
                "Без хеша в manifest.json — {}. Сверьте номера проекта и файла на CurseForge. Вычисленный SHA-256 позволит обнаружить последующие изменения.",
                files.unverified
            )).size(14).color(color!(0xffce98)));
        }
        let mut buttons = row![].spacing(10);
        if !legacy(&doc.game) {
            if plan.files().len() > 0 {
                col = col.push(row![
                    control("Найти в папке", Action::Browse(Picker::Files), false),
                    control("Сохранить список", Action::Checklist, false),
                ].spacing(10))
                .push(note("Поиск сверяет имена и контрольные суммы. Если хеша в пакете нет, сначала выберите файл вручную. Сохранённый список позволит восстановить выбор в этой папке."));
            }
            if missing == 0 {
                buttons = buttons.push(control("Создать сборку", Action::Apply, true));
            } else if self.packs.filter != Filter::Missing || !self.packs.query.is_empty() {
                buttons = buttons.push(control("Показать недостающие", Action::Missing, true));
            }
        }
        col = col.push(buttons.push(control("Закрыть", Action::Reset, false)));
        if plan.files().len() + plan.overrides().len() == 0 {
            return col.into();
        }
        let mut filters = vec![Filter::All, Filter::Missing, Filter::Optional];
        if doc.format == Format::CurseForge {
            filters.push(Filter::Unverified);
        }
        col = col.push(
            row![
                crate::ui::field("Имя файла, путь или номер проекта", &self.packs.query)
                    .on_input(|query| Msg::Packs(Action::Query(query)))
                    .padding(10)
                    .width(Fill),
                crate::ui::choice(filters, Some(self.packs.filter), |f| Msg::Packs(
                    Action::Filter(f)
                ))
                .padding(10)
            ]
            .spacing(10),
        );
        let total = files.rows.len();
        if total == 0 {
            let empty = if self.packs.filter == Filter::Missing && missing == 0 {
                "Все необходимые файлы выбраны."
            } else {
                "Совпадений нет."
            };
            return col
                .push(
                    row![
                        note(empty).width(Fill),
                        control("Показать все", Action::ClearSearch, false)
                    ]
                    .align_y(Alignment::Center),
                )
                .into();
        }
        let start = files.start(self.packs.offset, PAGE);
        col = col.push(pages(start, total));
        for record in files.rows.into_iter().skip(start).take(PAGE) {
            let i = match record {
                Row::Override(target, bytes) => {
                    col = col.push(
                        row![
                            note(target).width(Fill),
                            text(format!("Из пакета   ·   {}", size(bytes))).size(14)
                        ]
                        .spacing(10),
                    );
                    continue;
                }
                Row::File(index) => index,
            };
            let Some(file) = plan.files().nth(i) else {
                continue;
            };
            let mut item = column![text(file.remote.label()).size(16)].spacing(8);
            let mode = if !file.selected {
                "Не будет установлен".to_owned()
            } else if let Some(path) = file.manual {
                format!("С диска   ·   {path}")
            } else if let Some(url) = file.download {
                format!("Загрузка   ·   {url}")
            } else {
                "Выберите файл вручную".into()
            };
            let bytes = file
                .size
                .map(|v| format!("   ·   {}", size(v)))
                .unwrap_or_default();
            item = item.push(
                text(format!("{mode}{bytes}"))
                    .color(if file.missing() {
                        color!(0xffce98)
                    } else {
                        MUTED
                    })
                    .size(14),
            );
            if let Source::CurseForge(cf) = &file.remote.source {
                let expanded = self.packs.expanded == Some(i);
                let label = if unverified(&file) {
                    "Проверьте номер файла у автора"
                } else if file.manual.is_some() {
                    "Хеши совпадают с manifest.json"
                } else {
                    "В пакете указаны контрольные суммы"
                };
                let color = if unverified(&file) {
                    color!(0xffce98)
                } else {
                    LILAC
                };
                let mut verification =
                    row![text(label).size(14).color(color).width(Fill)].align_y(Alignment::Center);
                if file.manual.is_some() || !unverified(&file) {
                    verification = verification.push(control(
                        if expanded {
                            "Скрыть хеши"
                        } else {
                            "Показать хеши"
                        },
                        Action::Expand(i),
                        expanded,
                    ));
                }
                item = item.push(verification);
                if expanded {
                    for (name, value) in [
                        ("SHA-1 из пакета", cf.sha1.as_deref()),
                        ("MD5 из пакета", cf.md5.as_deref()),
                        ("SHA-256 с диска", plan.manual_sha256(i)),
                    ] {
                        if let Some(hash) = value {
                            item =
                                item.push(text(format!("{name}   {hash}")).size(13).color(MUTED));
                        }
                    }
                }
            }
            let mut controls = row![].spacing(8).align_y(Alignment::Center);
            if file.remote.required {
                controls = controls.push(note("Обязательный"));
            } else {
                controls = controls.push(
                    checkbox(file.selected)
                        .label("Добавить")
                        .on_toggle(move |v| Msg::Packs(Action::Toggle(i, v))),
                );
            }
            controls = controls.push(space::horizontal());
            if file.manual.is_some() {
                controls = controls.push(control("Сбросить", Action::ClearManual(i), false));
            }
            if file.remote.project_page().is_some() {
                controls = controls.push(control("У автора", Action::Author(i), false));
            }
            if matches!(file.remote.source, Source::CurseForge(_)) {
                controls = controls.push(control("К файлу", Action::FilePage(i), false));
            }
            controls = controls.push(control(
                "Выбрать файл",
                Action::Browse(Picker::Manual(i)),
                file.missing(),
            ));
            col = col.push(
                container(item.push(controls))
                    .width(Fill)
                    .padding(14)
                    .style(|_| iced::widget::container::Style {
                        background: Some(PANEL.into()),
                        border: border::rounded(12),
                        ..Default::default()
                    }),
            );
        }
        col.into()
    }

    fn export_view<'a>(&'a self, mut col: Column<'a, Msg>, plan: &'a Export) -> Element<'a, Msg> {
        let choice = self.packs.choice;
        let included = plan.files().iter().filter(|item| item.included(choice));
        let local_size: u64 = included
            .clone()
            .filter(|item| item.url.is_none())
            .map(|item| item.size)
            .sum();
        col=col.push(bold(&plan.entry().name,21))
            .push(note("Версия модпака"))
            .push(crate::ui::field("Например, 1.0",&self.packs.name).on_input(|s|Msg::Packs(Action::ChangeName(s))).padding(10))
            .push(note("Для неизменённых загрузок сохраняются ссылки и контрольные суммы. Миры, скриншоты, отключённые файлы и профили не входят в пакет."))
            .push(checkbox(choice.local).label("Добавить локальные и изменённые моды, ресурспаки и шейдеры")
                .on_toggle(|v|Msg::Packs(Action::Local(v))))
            .push(checkbox(choice.settings).label("Добавить настройки модов, наборы данных и скрипты")
                .on_toggle(|v|Msg::Packs(Action::Settings(v))));
        if choice.settings || choice.local {
            col=col.push(text("Перед передачей архива проверьте настройки на наличие личных данных и разрешения авторов на распространение файлов.").size(14).color(color!(0xffce98)));
        }
        col = col
            .push(
                text(format!(
                    "Выбрано файлов   {}   ·   вложения до сжатия   {}",
                    included.count(),
                    size(local_size)
                ))
                .color(LILAC),
            )
            .push(
                row![
                    control("Сохранить .mrpack", Action::Browse(Picker::Save), true),
                    control("Отмена", Action::Reset, false)
                ]
                .spacing(10),
            );
        let total = plan.files().len();
        if total != 0 {
            col = col.push(pages(self.packs.offset, total));
        }
        for item in plan.files().iter().skip(self.packs.offset).take(PAGE) {
            let label = if !item.included(choice) {
                "Пропуск"
            } else if item.url.is_some() {
                "Ссылка"
            } else {
                "Вложение"
            };
            col = col.push(
                row![
                    note(&item.path).width(Fill),
                    text(format!("{label}   ·   {}", size(item.size))).size(14)
                ]
                .spacing(10),
            );
        }
        col.into()
    }
}
