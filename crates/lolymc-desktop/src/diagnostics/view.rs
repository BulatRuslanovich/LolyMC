use super::{Action, PAGE, State};
use crate::{
    App, Msg,
    ui::{INK, action, bold, colors, note},
};
use iced::{
    Alignment, Color, Element, Fill, Font, border, color,
    widget::{column, container, row, scrollable, text},
};
use lolymc_core::diagnostics::{Issue, Level};
use lolymc_runtime::diagnostics::{Document, Source};
use std::fmt;

#[derive(Clone, Copy, PartialEq)]
struct Filter(Option<Level>);
impl fmt::Display for Filter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.0 {
            None => tr!(diagnostics_all_levels),
            Some(Level::Error) => tr!(diagnostics_errors),
            Some(Level::Warning) => tr!(diagnostics_warnings),
            Some(Level::Info) => tr!(diagnostics_info),
            Some(Level::Debug) => tr!(diagnostics_debug),
        })
    }
}

fn control(label: &str, command: Action, active: bool) -> Element<'_, Msg> {
    action(label, Msg::Diagnostics(command), active).into()
}

fn label(source: Source) -> &'static str {
    match source {
        Source::Console => tr!(diagnostics_launch_console),
        Source::Latest => "latest.log",
        Source::Crash => tr!(diagnostics_latest_crash),
    }
}

fn accent(level: Level) -> Color {
    match level {
        Level::Error => color!(0xffa3ae),
        Level::Warning => color!(0xffce98),
        Level::Info => INK,
        Level::Debug => colors().muted,
    }
}

fn advice(issue: Option<Issue>) -> (&'static str, &'static str) {
    match issue {
        Some(Issue::Java) => (
            tr!(diagnostics_check_your_java_version),
            tr!(diagnostics_compare_the_required_version_with),
        ),
        Some(Issue::Dependency) => (
            tr!(diagnostics_a_dependency_may_be_missing),
            tr!(diagnostics_check_required_mods_versions_and),
        ),
        Some(Issue::DamagedFile) => (
            tr!(diagnostics_missing_or_damaged_file),
            tr!(diagnostics_for_game_files_use_verify),
        ),
        Some(Issue::Heap) => (
            tr!(diagnostics_the_game_ran_out_of),
            tr!(diagnostics_check_instance_memory_and_mod),
        ),
        Some(Issue::NativeMemory) => (
            tr!(diagnostics_java_could_not_allocate_memory),
            tr!(diagnostics_close_unused_applications_and_check),
        ),
        None => (
            tr!(diagnostics_cause_unknown),
            tr!(diagnostics_read_the_original_message_and),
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
                    text(tr!(diagnostics_line, index + 1))
                        .size(13)
                        .color(colors().muted)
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
            background: Some(colors().panel.into()),
            border: border::rounded(12),
            ..Default::default()
        })
        .into(),
    )
}

fn location(doc: &Document) -> Option<Element<'_, Msg>> {
    let path = doc.path.as_ref()?;
    let date = crate::dates::log_prefix(doc.modified);
    Some(
        text(format!("{date}{}", path.display()))
            .size(13)
            .color(colors().muted)
            .into(),
    )
}

impl State {
    fn pages(&self) -> Element<'_, Msg> {
        let start = self.start;
        let count = self.matches.len();
        let end = (start + PAGE).min(count);
        let mut nav = row![
            text(tr!(diagnostics_lines_of, [count], start + 1, end))
                .size(14)
                .color(colors().muted)
                .width(Fill)
        ]
        .align_y(Alignment::Center)
        .spacing(8);
        if start > 0 {
            nav = nav
                .push(control(tr!(diagnostics_first), Action::Offset(0), false))
                .push(control(
                    tr!(diagnostics_previous),
                    Action::Offset(start.saturating_sub(PAGE)),
                    false,
                ));
        }
        if end < count {
            nav = nav
                .push(control(tr!(diagnostics_next), Action::Offset(end), false))
                .push(control(tr!(diagnostics_last), Action::Offset(count), false));
        }
        nav.into()
    }

    fn review_view(&self, report: &str) -> Element<'_, Msg> {
        let mut body = column![
            bold(tr!(diagnostics_review_export), 26),
            note(tr!(diagnostics_exports_all_filtered_lines_with)),
        ]
        .spacing(12);
        if !self.message.is_empty() {
            body = body.push(text(&self.message).color(colors().accent));
        }
        if self.saving {
            body = body.push(note(tr!(diagnostics_saving_to_a_new_txt)));
        } else {
            body = body
                .push(
                    row![
                        control(tr!(diagnostics_save_txt), Action::Save, true),
                        control(tr!(diagnostics_back_to_log), Action::Dismiss, false)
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
                        .color(colors().muted)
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
                bold(tr!(diagnostics_logs_and_diagnostics), 28).width(Fill),
                (!state.loading).then(|| control(tr!(diagnostics_refresh), Action::Refresh, false)),
                action(tr!(content_back), Msg::Back, false)
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            text(self.current().map_or("", |it| &it.name))
                .color(colors().accent)
                .size(16)
        ]
        .spacing(16)
        .width(Fill);
        if state.loading {
            return body
                .push(note(tr!(diagnostics_reading_instance_logs)))
                .into();
        }
        if !state.message.is_empty() {
            body = body.push(text(&state.message).color(colors().accent));
        }
        for warning in &state.data.warnings {
            body = body.push(
                text(tr!(diagnostics_could_not_read_log, [warning]))
                    .size(14)
                    .color(accent(Level::Warning)),
            );
        }
        let Some(doc) = state.document() else {
            return body
                .push(crate::ui::empty(
                    crate::ui::Motif::Book,
                    tr!(diagnostics_no_logs_yet),
                    tr!(diagnostics_game_messages_will_appear_here),
                ))
                .into();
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
            body = body.push(note(tr!(diagnostics_up_to_500_recent_messages)));
        } else if doc.truncated {
            body = body.push(note(if doc.source == Source::Latest {
                tr!(diagnostics_showing_the_end_of_the)
            } else {
                tr!(diagnostics_showing_the_start_of_the)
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
                    .push(note(tr!(diagnostics_the_latest_crash_report_may)))
                    .push(location(report));
            } else {
                body = body.push(note(tr!(diagnostics_no_separate_crash_report_found)));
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
                crate::ui::field(tr!(diagnostics_search_logs), &state.query)
                    .on_input(|query| Msg::Diagnostics(Action::Search(query)))
                    .padding(10),
                crate::ui::choice(
                    levels,
                    Some(Filter(state.level)),
                    |filter| Msg::Diagnostics(Action::Level(filter.0))
                )
                .padding(10),
                (!state.matches.is_empty()).then(|| control(
                    tr!(diagnostics_export),
                    Action::Review,
                    false
                ))
            ]
            .align_y(Alignment::Center)
            .spacing(10),
        );
        if state.matches.is_empty() {
            body = body.push(note(if doc.journal.lines.is_empty() {
                tr!(diagnostics_this_log_is_empty)
            } else {
                tr!(diagnostics_no_matches_change_your_search)
            }));
        } else {
            body = body.push(state.pages()).push(state.rows(doc));
        }
        body.into()
    }
}
