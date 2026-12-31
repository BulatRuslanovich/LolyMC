use super::{Action, Folder, Section, State};
use crate::{
    App, Msg, Page,
    installer::{self, size},
    ui::{LILAC, MUTED, PANEL, action, bold, note},
};
use iced::{
    Alignment, Color, Element, Fill, border, color,
    widget::{Column, checkbox, column, container, image, progress_bar, row, space, text},
};
use lolymc_core::{
    content::{Issue, Severity},
    loader::Kind,
};
use lolymc_runtime::{
    storage::Entry,
    transfer::{Outcome, Plan},
};

const PAGE: usize = 16;
const WARNING: Color = color!(0xffcb96);
const ERROR: Color = color!(0xffafa9);
const GOOD: Color = color!(0x97e2bc);

fn button(label: &str, cmd: Action, primary: bool) -> Element<'_, Msg> {
    action(label, Msg::Transfer(cmd), primary).into()
}

fn card<'a>(content: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    container(content)
        .width(Fill)
        .padding(18)
        .style(|_| container::Style {
            background: Some(PANEL.into()),
            border: border::rounded(14),
            ..Default::default()
        })
        .into()
}

fn edition(item: &Entry) -> String {
    let loader = item
        .loader
        .as_ref()
        .map(ToString::to_string)
        .unwrap_or_else(|| "Vanilla".into());
    format!("Minecraft {}    ·    {loader}", item.version)
}

fn metric(title: &'static str, value: String) -> Element<'static, Msg> {
    column![note(title), text(value).size(20).color(LILAC)]
        .spacing(4)
        .width(Fill)
        .into()
}

fn pages(section: Section, offset: usize, total: usize) -> Element<'static, Msg> {
    let upto = offset.saturating_add(PAGE).min(total);
    row![
        text(format!("{}–{upto} из {total}", offset.saturating_add(1)))
            .color(MUTED)
            .size(14)
            .width(Fill),
        (offset > 0).then(|| button(
            "Назад",
            Action::List(section, offset.saturating_sub(PAGE)),
            false
        )),
        (upto < total).then(|| button("Далее", Action::List(section, upto), false)),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

impl State {
    fn destination_row(&self, instance: bool) -> Element<'_, Msg> {
        row![
            column![
                note(if instance {
                    "Папка данных для новой сборки"
                } else {
                    "Папка для экспорта"
                }),
                text(self.destination.display().to_string()).size(15),
            ]
            .width(Fill)
            .spacing(4),
            button("Изменить папку", Action::Browse(Folder::Destination), false)
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .into()
    }

    fn issues<'a>(&self, plan: &'a Plan) -> &'a [Issue] {
        if self.disable {
            &plan.after_disabling
        } else {
            &plan.issues
        }
    }

    fn list<'a>(&'a self, plan: &'a Plan) -> Element<'a, Msg> {
        let issues = self.issues(plan);
        let mut tabs = row![].spacing(7);
        for (label, section) in [
            ("Сводка", Section::Summary),
            ("Файлы", Section::Files),
            ("Совместимость", Section::Issues),
            ("К отключению", Section::Disabled),
        ] {
            if (section == Section::Disabled && plan.incompatible().is_empty())
                || (section == Section::Issues && plan.target().is_none())
            {
                continue;
            }
            tabs = tabs.push(button(
                label,
                Action::List(section, 0),
                self.section == section,
            ));
        }
        let mut col = column![tabs].spacing(10);
        let total = match self.section {
            Section::Files => plan.count() as usize,
            Section::Summary => plan.notes.len(),
            Section::Issues => issues.len(),
            Section::Disabled => plan.incompatible().len(),
        };
        let offset = self.offset.min(total.saturating_sub(1) / PAGE * PAGE);
        if total > PAGE {
            col = col.push(pages(self.section, offset, total));
        }
        match self.section {
            Section::Summary => {
                col = col
                    .push(note("Исходная папка"))
                    .push(text(plan.directory().display().to_string()).size(15));
                if let Some(item) = plan.target() {
                    let memory = item.overrides.memory_mib.map_or_else(
                        || "из настроек библиотеки".into(),
                        |mib| format!("{mib} МиБ"),
                    );
                    col = col.push(text(format!("Память — {memory}")).size(15));
                }
                for message in plan.notes.iter().skip(offset).take(PAGE) {
                    col = col.push(text(message).size(15).color(MUTED));
                }
            }
            Section::Files => {
                if total == 0 {
                    col = col.push(note("У сборки пока нет игровых файлов."));
                }
                for (path, bytes) in plan.files().skip(offset).take(PAGE) {
                    let disabled = self.disable && plan.incompatible().contains(path);
                    col = col.push(
                        row![
                            text(if disabled {
                                format!("{path}.disabled")
                            } else {
                                path.to_owned()
                            })
                            .size(14)
                            .width(Fill),
                            text(size(bytes)).color(MUTED).size(14)
                        ]
                        .spacing(12),
                    );
                }
            }
            Section::Issues => {
                if total == 0 {
                    col = col.push(text("Явных конфликтов в метаданных нет.").color(GOOD));
                }
                col=col.push(note("Проверка основана на данных модов. Фактическая совместимость станет известна при запуске."));
                for issue in issues.iter().skip(offset).take(PAGE) {
                    let color = match issue.severity {
                        Severity::Error => ERROR,
                        Severity::Warning => WARNING,
                        Severity::Info => MUTED,
                    };
                    col = col.push(
                        column![
                            text(&issue.message).color(color).size(15),
                            note(&issue.path)
                        ]
                        .spacing(3),
                    );
                }
            }
            Section::Disabled => {
                col=col.push(note("При отключении в копии к имени файла добавится .disabled. Мод можно включить снова в разделе «Моды и ресурсы»."));
                for file in plan.incompatible().iter().skip(offset).take(PAGE) {
                    col = col.push(text(file).size(15));
                }
            }
        }
        col.into()
    }
}

impl App {
    pub fn transfer_view(&self) -> Element<'_, Msg> {
        let state = &self.transfer;
        let clone = state.original.is_some();
        let mut col = column![
            row![
                bold(
                    if clone {
                        "Копия сборки"
                    } else {
                        "Перенос из PolyMC и Prism"
                    },
                    28
                ),
                space::horizontal(),
                action(
                    if clone {
                        "К сборке"
                    } else {
                        "К импорту"
                    },
                    Msg::Go(if clone { Page::Details } else { Page::Packs }),
                    false
                )
            ]
            .align_y(Alignment::Center)
            .spacing(8)
        ]
        .spacing(16);
        if state.busy {
            let mut active = column![text(&self.status).size(18).color(LILAC)].spacing(12);
            if let Some(done) = self.progress {
                active = active.push(progress_bar(0.0..=1., done));
            }
            active = active.push(note(
                "Можно перейти в другой раздел. Перенос продолжится в фоне.",
            ));
            return col
                .push(card(active))
                .push(
                    self.can_cancel()
                        .then(|| action("Отменить", Msg::Cancel, false)),
                )
                .into();
        }
        if !state.message.is_empty() {
            col = col.push(text(&state.message).color(WARNING).size(15));
        }
        if let Some(receipt) = &state.receipt {
            let exported = matches!(receipt, Outcome::Exported(_));
            if let Some(path) = state.receipt_path() {
                col = col.push(card(
                    column![
                        bold(
                            if exported {
                                "Личные данные сохранены"
                            } else {
                                "Копия сохранена на диске"
                            },
                            19
                        ),
                        text(path.display().to_string()).color(LILAC),
                        note(if exported {
                            "Сохраните исходные миры до запуска в другой версии Minecraft."
                        } else {
                            "Повторное добавление в библиотеку использует уже сохранённые файлы."
                        })
                    ]
                    .spacing(9),
                ));
            }
            return col
                .push(
                    row![
                        (!exported).then(|| button("Добавить повторно", Action::Register, true)),
                        button("Открыть папку", Action::OpenFolder, exported),
                        button(
                            if exported {
                                "Новый перенос"
                            } else {
                                "Закрыть"
                            },
                            Action::Reset,
                            false
                        )
                    ]
                    .spacing(9),
                )
                .into();
        }
        if self.job.is_some() {
            return col
                .push(note("Завершите текущую операцию перед переносом."))
                .push(action("Активность", Msg::Go(Page::Activity), false))
                .into();
        }
        if let Some(plan) = &state.review {
            return self.transfer_review(col, plan);
        }
        if let Some(original) = state.original.as_deref() {
            return self.transfer_editor(col, original);
        }
        let chosen = !state.source.as_os_str().is_empty();
        let select = button(
            if chosen {
                "Другая папка"
            } else {
                "Выбрать папку"
            },
            Action::Browse(Folder::Source),
            !chosen,
        );
        let source = column![
            bold("Выберите папку сборки", 21),
            note("В ней должны быть instance.cfg и папка .minecraft или minecraft. Папку сборки можно перетащить в окно."),
            select
        ]
        .spacing(16);
        let options = column![
            bold("Что перенести", 18),
            checkbox(state.personal)
                .label("Только миры и скриншоты")
                .on_toggle(|v| Msg::Transfer(Action::Personal(v))),
            note("Перед копированием проверим версию игры, загрузчик, моды, миры и размер сборки. Исходные файлы останутся на месте.")
        ]
        .spacing(12);
        col = col
            .push(crate::ui::feature(crate::ui::Motif::Compass, source))
            .push(crate::ui::panel(options));
        if chosen {
            col = col.push(
                text(state.source.display().to_string())
                    .color(MUTED)
                    .size(15),
            );
        }
        col.push(chosen.then(|| button("Проверить сборку", Action::Inspect, true)))
            .into()
    }

    fn transfer_editor<'a>(
        &'a self,
        mut col: Column<'a, Msg>,
        original: &'a Entry,
    ) -> Element<'a, Msg> {
        let state = &self.transfer;
        col=col.push(card(column![
            note("Исходная сборка"),
            text(&original.name).size(19),
            text(edition(original)).color(LILAC).size(15),
            note("Выберите версии для новой копии. Оригинал останется доступен с прежними параметрами.")
        ].spacing(6)));
        if !self.transfer_source_current() {
            return col
                .push(
                    text("Исходная сборка изменилась. Откройте копирование из её карточки заново.")
                        .color(WARNING),
                )
                .into();
        }
        let versions: Vec<_> = self
            .installer
            .versions
            .iter()
            .filter(|version| version.release || state.snapshots)
            .map(|v| v.id.clone())
            .collect();
        col = col
            .push(
                row![
                    bold("Версия Minecraft", 17),
                    space::horizontal(),
                    checkbox(state.snapshots)
                        .label("Снимки")
                        .on_toggle(|v| Msg::Transfer(Action::Snapshots(v)))
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .push(
                row![
                    crate::ui::field("Например, 1.21.1", &state.game)
                        .padding(11)
                        .on_input(|v| Msg::Transfer(Action::Game(v))),
                    (!versions.is_empty()).then(|| crate::ui::choice(
                        versions,
                        None::<String>,
                        |v| { Msg::Transfer(Action::Game(v)) }
                    )
                    .placeholder("Из списка")
                    .padding(11)
                    .width(160)),
                    if self.installer.loading {
                        Element::from(note("Загрузка…"))
                    } else {
                        action(
                            "Обновить список",
                            Msg::Install(installer::Action::Refresh),
                            false,
                        )
                        .into()
                    }
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .push(bold("Загрузчик", 17));
        let mut kinds = row![].spacing(7);
        for (label, kind) in [
            ("Vanilla", None),
            ("Fabric", Some(Kind::Fabric)),
            ("Quilt", Some(Kind::Quilt)),
            ("NeoForge", Some(Kind::NeoForge)),
            ("Forge", Some(Kind::Forge)),
        ] {
            kinds = kinds.push(button(label, Action::Kind(kind), state.kind == kind));
        }
        col = col.push(kinds);
        if state.kind.is_some() {
            let versions: Vec<_> = state.releases.iter().map(|r| r.version.clone()).collect();
            col = col.push(
                row![
                    crate::ui::field("Версия загрузчика", &state.loader)
                        .padding(11)
                        .on_input(|v| Msg::Transfer(Action::Loader(v))),
                    (!versions.is_empty()).then(|| crate::ui::choice(
                        versions,
                        None::<String>,
                        |v| { Msg::Transfer(Action::Loader(v)) }
                    )
                    .placeholder("Из списка")
                    .padding(11)
                    .width(155)),
                    button("Подобрать версию", Action::FetchLoaders, false)
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
            if let Some(selected) = state
                .releases
                .iter()
                .find(|r| r.version == state.loader.trim())
                && !selected.stable
            {
                col = col.push(
                    text("Выбран предварительный выпуск загрузчика.")
                        .size(14)
                        .color(WARNING),
                );
            }
        }
        col.push(note("Для обновления списка и подбора версии нужен интернет. Проверку и копирование можно выполнить автономно."))
            .push(button("Проверить копию",Action::Inspect,true)).into()
    }

    fn transfer_review<'a>(&'a self, mut col: Column<'a, Msg>, plan: &'a Plan) -> Element<'a, Msg> {
        let state = &self.transfer;
        let instance = plan.target().is_some();
        let mut head = column![note(if instance {
            "Новая сборка"
        } else {
            "Отдельный экспорт"
        })]
        .spacing(7)
        .width(Fill);
        if let Some(entry) = plan.target() {
            head = head.push(text(edition(entry)).size(18)).push(
                crate::ui::field("Название копии", &state.name)
                    .padding(10)
                    .on_input(|name| Msg::Transfer(Action::Name(name))),
            );
        } else {
            head=head.push(text("Миры и скриншоты").size(19))
                .push(text("Открытие мира в другой версии Minecraft может изменить его навсегда. Сохраните исходные файлы.").size(14).color(WARNING));
        }
        let preview = if let Some(handle) = state.preview.as_ref() {
            Some(Element::from(
                image(handle.clone())
                    .width(132)
                    .height(84)
                    .content_fit(iced::ContentFit::Contain),
            ))
        } else {
            state
                .original
                .as_ref()
                .and_then(|original| self.data.instances.iter().position(|e| e.id == original.id))
                .map(|index| {
                    container(self.cover(index, 134))
                        .width(142)
                        .height(100)
                        .clip(true)
                        .into()
                })
        };
        col = col.push(card(
            column![
                row![preview, head].spacing(16).align_y(Alignment::Center),
                row![
                    metric("Игровые файлы", plan.count().to_string()),
                    metric(
                        "Объём копии",
                        size(plan.bytes().saturating_add(plan.cover_bytes()))
                    ),
                    metric("Пропущено объектов", plan.skipped().to_string())
                ]
                .spacing(10)
            ]
            .spacing(16),
        ));
        if !instance {
            if let Some(reason) = plan.notes.first()
                && !state.personal
            {
                col = col.push(text(reason).size(15).color(WARNING));
            }
        } else if let Some(source) = state.original.as_deref() {
            if plan.target().is_some_and(|target| {
                target.version != source.version || target.loader != source.loader
            }) {
                col=col.push(text("Откройте мир сначала в копии. При смене версии или модов часть построек и предметов может исчезнуть.").size(15).color(WARNING));
            }
        } else {
            col=col.push(note("Моды выполняют сторонний код при запуске игры. Переносите сборки из доверенных источников."));
        }
        col = col.push(state.destination_row(instance));
        if !plan.incompatible().is_empty() {
            col = col.push(
                checkbox(state.disable)
                    .label(format!(
                        "Отключить несовместимые моды только в копии ({})",
                        plan.incompatible().len()
                    ))
                    .on_toggle(|disable| Msg::Transfer(Action::Disable(disable))),
            );
        }
        if instance {
            let issues = state.issues(plan);
            let errors = issues
                .iter()
                .filter(|i| i.severity == Severity::Error)
                .count();
            let warnings = issues
                .iter()
                .filter(|i| i.severity == Severity::Warning)
                .count();
            let summary = if errors == 0 && warnings == 0 {
                "Явных конфликтов в метаданных нет".into()
            } else {
                format!("Ошибки — {errors}    ·    Предупреждения — {warnings}")
            };
            col = col.push(text(summary).size(15).color(if errors > 0 {
                ERROR
            } else if warnings > 0 {
                WARNING
            } else {
                GOOD
            }));
        }
        let problem = self.transfer_problem(plan);
        if let Some(message) = problem {
            col = col.push(text(message).size(15).color(WARNING));
        }
        let apply_label = if instance {
            "Создать копию"
        } else {
            "Сохранить данные"
        };
        col = col.push(
            row![
                problem
                    .is_none()
                    .then(|| button(apply_label, Action::Apply, true)),
                (instance && self.transfer_name(state.name.trim()) != state.name.trim())
                    .then(|| button("Подобрать имя", Action::SuggestName, true)),
                button("Изменить параметры", Action::Edit, false),
                state
                    .original
                    .is_none()
                    .then(|| button("Другая сборка", Action::Reset, false))
            ]
            .spacing(9),
        );
        col.push(state.list(plan)).into()
    }
}
