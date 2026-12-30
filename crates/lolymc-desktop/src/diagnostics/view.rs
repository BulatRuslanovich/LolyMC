use super::{Action, PAGE, State};
use crate::{
    App, Msg, Page,
    ui::{INK, LILAC, MUTED, PANEL, action, bold, note},
};
use chrono::{DateTime, Local};
use iced::{
    Alignment, Color, Element, Fill, Font, border, color,
    widget::{column, container, pick_list, row, scrollable, space, text, text_input},
};
use lolymc_core::diagnostics::{Issue, Level};
use lolymc_runtime::diagnostics::{Document, Source};
use std::fmt;

#[derive(Clone, Copy, PartialEq)]
struct Filter(Option<Level>);
impl fmt::Display for Filter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.0 {
            None => "Все уровни",
            Some(Level::Error) => "Ошибки",
            Some(Level::Warning) => "Предупреждения",
            Some(Level::Info) => "Информация",
            Some(Level::Debug) => "Отладка",
        })
    }
}

fn control(label: &str, command: Action, active: bool) -> Element<'_, Msg> {
    action(label, Msg::Diagnostics(command), active).into()
}

fn label(source: Source) -> &'static str {
    match source {
        Source::Console => "Консоль запуска",
        Source::Latest => "latest.log",
        Source::Crash => "Последний сбой",
    }
}

fn accent(level: Level) -> Color {
    match level {
        Level::Error => color!(0xffa3ae),
        Level::Warning => color!(0xffce98),
        Level::Info => INK,
        Level::Debug => MUTED,
    }
}

fn advice(issue: Option<Issue>) -> (&'static str, &'static str) {
    match issue {
        Some(Issue::Java) => (
            "Проверьте версию Java",
            "Сравните требуемую версию с выбранной Java x64. В параметрах сборки можно вернуть автоматический выбор.",
        ),
        Some(Issue::Dependency) => (
            "Возможно, нужна зависимость",
            "В разделе «Моды и ресурсы» проверьте обязательные моды, их версии и совместимость с загрузчиком.",
        ),
        Some(Issue::DamagedFile) => (
            "Файл отсутствует или повреждён",
            "Для файлов игры откройте «Проверить и восстановить». Если указан мод, проверьте его архив и источник.",
        ),
        Some(Issue::Heap) => (
            "Игре не хватает памяти",
            "Проверьте лимит памяти сборки и требования модов. Увеличивайте лимит, только если в системе есть свободная память.",
        ),
        Some(Issue::NativeMemory) => (
            "Java не смогла выделить память",
            "Закройте лишние программы и проверьте параметры JVM. Слишком высокий лимит тоже может мешать запуску.",
        ),
        None => (
            "Причина не определена",
            "Изучите исходное сообщение и соседние строки. Ошибка в журнале не всегда приводит к остановке игры.",
        ),
    }
}

fn diagnosis(doc: &Document) -> Option<Element<'_, Msg>> {
    let (index, line) = doc.journal.diagnostic()?;
    let (title, hint) = advice(line.issue);
    Some(
        container(
            column![
                row![
                    bold(title, 17).width(Fill),
                    text(format!("Строка {}", index + 1)).size(13).color(MUTED)
                ]
                .align_y(Alignment::Center),
                scrollable(
                    text(&line.text)
                        .font(Font::MONOSPACE)
                        .size(13)
                        .color(accent(Level::Error))
                        .width(Fill)
                )
                .height(46),
                note(hint)
            ]
            .spacing(6),
        )
        .width(Fill)
        .padding(14)
        .style(|_| container::Style {
            background: Some(PANEL.into()),
            border: border::rounded(12),
            ..Default::default()
        })
        .into(),
    )
}

fn location(doc: &Document) -> Option<Element<'_, Msg>> {
    let path = doc.path.as_ref()?;
    let date = doc
        .modified
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|duration| DateTime::from_timestamp(duration.as_secs().try_into().ok()?, 0))
        .map(|date| {
            date.with_timezone(&Local)
                .format("%d.%m.%Y %H:%M   ·   ")
                .to_string()
        })
        .unwrap_or_default();
    Some(
        text(format!("{date}{}", path.display()))
            .size(13)
            .color(MUTED)
            .into(),
    )
}

impl State {
    fn pages(&self) -> Element<'_, Msg> {
        let start = self.start;
        let count = self.matches.len();
        let end = (start + PAGE).min(count);
        let mut nav = row![
            text(format!("Строки {}–{} из {count}", start + 1, end))
                .size(14)
                .color(MUTED)
                .width(Fill)
        ]
        .align_y(Alignment::Center)
        .spacing(8);
        if start > 0 {
            nav = nav
                .push(control("В начало", Action::Offset(0), false))
                .push(control(
                    "Раньше",
                    Action::Offset(start.saturating_sub(PAGE)),
                    false,
                ));
        }
        if end < count {
            nav = nav
                .push(control("Дальше", Action::Offset(end), false))
                .push(control("В конец", Action::Offset(count), false));
        }
        nav.into()
    }

    fn review_view(&self, report: &str) -> Element<'_, Msg> {
        let mut body = column![
            bold("Проверка экспорта", 26),
            note("В файл попадут все строки по текущему фильтру. Останутся только номера, уровни и типовые события. Произвольные сообщения, имена, пути, адреса и чат скрыты."),
        ].spacing(12);
        if !self.message.is_empty() {
            body = body.push(text(&self.message).color(LILAC));
        }
        if self.saving {
            body = body.push(note("Сохранение в новый файл .txt…"));
        } else {
            body = body
                .push(
                    row![
                        control("Сохранить .txt", Action::Save, true),
                        control("Вернуться к журналу", Action::Dismiss, false)
                    ]
                    .spacing(10),
                )
                .push(self.pages());
        }
        let preview = report
            .lines()
            .skip(self.start)
            .take(PAGE)
            .collect::<Vec<_>>()
            .join("\n");
        body.push(text(preview).font(Font::MONOSPACE).size(14))
            .into()
    }

    fn rows<'a>(&self, doc: &'a Document) -> Element<'a, Msg> {
        let mut lines = column![].spacing(6);
        for &idx in self.matches.iter().skip(self.start).take(PAGE) {
            let line = &doc.journal.lines[idx];
            lines = lines.push(
                row![
                    text(format!("{:>4}", idx + 1))
                        .font(Font::MONOSPACE)
                        .size(13)
                        .color(MUTED)
                        .width(38),
                    text(line.level.label())
                        .font(Font::MONOSPACE)
                        .size(13)
                        .color(accent(line.level))
                        .width(48),
                    text(&line.text)
                        .font(Font::MONOSPACE)
                        .size(13)
                        .color(accent(line.level))
                        .width(Fill)
                ]
                .spacing(6),
            );
        }
        lines.into()
    }
}

impl App {
    pub fn diagnostics_view(&self) -> Element<'_, Msg> {
        let state = &self.diagnostics;
        if let Some(report) = &state.review {
            return state.review_view(report.text());
        }
        let mut body = column![
            row![
                action("К сборке", Msg::Go(Page::Details), false),
                space::horizontal(),
                (!state.loading).then(|| control("Обновить", Action::Refresh, false))
            ]
            .spacing(10),
            bold("Журнал и диагностика", 28),
            note(self.current().map_or("", |it| &it.name))
        ]
        .spacing(12)
        .width(Fill);
        if state.loading {
            return body.push(note("Чтение журналов сборки…")).into();
        }
        if !state.message.is_empty() {
            body = body.push(text(&state.message).color(LILAC));
        }
        for warning in &state.data.warnings {
            body = body.push(
                text(format!("Не удалось прочитать журнал. {warning}"))
                    .size(14)
                    .color(accent(Level::Warning)),
            );
        }
        let Some(doc) = state.document() else {
            return body.push(note("Журналов пока нет. После запуска здесь появятся сообщения игры и отчёт, если она завершится с ошибкой.")).into();
        };
        let mut sources = row![].spacing(8);
        for file in &state.data.documents {
            sources = sources.push(control(
                label(file.source),
                Action::Show(file.source),
                file.source == doc.source,
            ));
        }
        body = body.push(sources).push(location(doc));
        if doc.source == Source::Console {
            body = body.push(note("До 500 последних сообщений и состояние запуска. Нажмите «Обновить», чтобы увидеть новые строки."));
        } else if doc.truncated {
            body = body.push(note(if doc.source == Source::Latest {
                "Показан конец журнала. Строки пронумерованы в пределах фрагмента."
            } else {
                "Показано начало отчёта. Полный текст доступен в исходном файле."
            }));
        }
        body = body.push(diagnosis(doc));
        if doc.source != Source::Crash && doc.journal.diagnostic().is_some() {
            if let Some(report) = state
                .data
                .documents
                .iter()
                .find(|file| file.source == Source::Crash)
            {
                body = body
                    .push(note(
                        "Последний отчёт о сбое мог остаться от предыдущей игры. Сверьте дату.",
                    ))
                    .push(location(report));
            } else {
                body = body.push(note("Отдельный отчёт о сбое не найден."));
            }
        }
        let levels = [
            None,
            Some(Level::Error),
            Some(Level::Warning),
            Some(Level::Info),
            Some(Level::Debug),
        ]
        .map(Filter);
        body = body.push(
            row![
                text_input("Поиск по журналу", &state.query)
                    .on_input(|query| Msg::Diagnostics(Action::Search(query)))
                    .padding(10),
                pick_list(
                    levels,
                    Some(Filter(state.level)),
                    |filter| Msg::Diagnostics(Action::Level(filter.0))
                )
                .padding(10),
                (!state.matches.is_empty()).then(|| control("Экспорт…", Action::Review, false))
            ]
            .align_y(Alignment::Center)
            .spacing(10),
        );
        if state.matches.is_empty() {
            body = body.push(note(if doc.journal.lines.is_empty() {
                "Этот журнал пуст."
            } else {
                "Нет совпадений. Измените запрос или выберите другой уровень."
            }));
        } else {
            body = body.push(state.pages()).push(state.rows(doc));
        }
        body.into()
    }
}
