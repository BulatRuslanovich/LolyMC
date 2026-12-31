use super::{Action, Folder, Section, State};
use crate::{
    App, Msg, Page,
    installer::{self, size},
    ui::{action, bold, colors, note},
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
            background: Some(colors().panel.into()),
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
    column![note(title), text(value).size(20).color(colors().accent)]
        .spacing(4)
        .width(Fill)
        .into()
}

fn pages(section: Section, offset: usize, total: usize) -> Element<'static, Msg> {
    let upto = offset.saturating_add(PAGE).min(total);
    row![
        text(tr!(transfer_of, [total, upto], offset.saturating_add(1)))
            .color(colors().muted)
            .size(14)
            .width(Fill),
        (offset > 0).then(|| button(
            tr!(content_back),
            Action::List(section, offset.saturating_sub(PAGE)),
            false
        )),
        (upto < total).then(|| button(tr!(content_next), Action::List(section, upto), false)),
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
                    tr!(transfer_new_instance_data_folder)
                } else {
                    tr!(transfer_export_folder)
                }),
                text(self.destination.display().to_string()).size(15),
            ]
            .width(Fill)
            .spacing(4),
            button(
                tr!(transfer_change_folder),
                Action::Browse(Folder::Destination),
                false
            )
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
            (tr!(transfer_summary), Section::Summary),
            (tr!(transfer_files), Section::Files),
            (tr!(transfer_compatibility), Section::Issues),
            (tr!(transfer_to_disable), Section::Disabled),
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
                    .push(note(tr!(transfer_source_folder)))
                    .push(text(plan.directory().display().to_string()).size(15));
                if let Some(item) = plan.target() {
                    let memory = item.overrides.memory_mib.map_or_else(
                        || tr!(transfer_from_library_settings).into(),
                        |mib| tr!(transfer_mib, [mib]),
                    );
                    col = col.push(text(tr!(transfer_memory, [memory])).size(15));
                }
                for message in plan.notes.iter().skip(offset).take(PAGE) {
                    col = col.push(text(message).size(15).color(colors().muted));
                }
            }
            Section::Files => {
                if total == 0 {
                    col = col.push(note(tr!(transfer_no_game_files_in_this)));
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
                            text(size(bytes)).color(colors().muted).size(14)
                        ]
                        .spacing(12),
                    );
                }
            }
            Section::Issues => {
                if total == 0 {
                    col =
                        col.push(text(tr!(transfer_no_conflicts_detected_in_metadata)).color(GOOD));
                }
                col = col.push(note(tr!(transfer_checks_use_mod_metadata_launch)));
                for issue in issues.iter().skip(offset).take(PAGE) {
                    let color = match issue.severity {
                        Severity::Error => ERROR,
                        Severity::Warning => WARNING,
                        Severity::Info => colors().muted,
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
                col = col.push(note(tr!(transfer_disabled_mods_in_the_copy)));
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
                        tr!(transfer_instance_copy)
                    } else {
                        tr!(transfer_transfer_from_polymc_or_prism)
                    },
                    28
                ),
                space::horizontal(),
                action(
                    if clone {
                        tr!(content_instance)
                    } else {
                        tr!(transfer_back_to_import)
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
            let mut active =
                column![text(&self.status).size(18).color(colors().accent)].spacing(12);
            if let Some(done) = self.progress {
                active = active.push(progress_bar(0.0..=1., done));
            }
            active = active.push(note(tr!(transfer_you_can_switch_pages_the)));
            return col
                .push(card(active))
                .push(
                    self.can_cancel()
                        .then(|| action(tr!(relocate_cancel), Msg::Cancel, false)),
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
                                tr!(transfer_personal_data_saved)
                            } else {
                                tr!(transfer_copy_saved_to_disk)
                            },
                            19
                        ),
                        text(path.display().to_string()).color(colors().accent),
                        note(if exported {
                            tr!(transfer_back_up_your_original_worlds)
                        } else {
                            tr!(transfer_adding_the_copy_again_reuses)
                        })
                    ]
                    .spacing(9),
                ));
            }
            return col
                .push(
                    row![
                        (!exported).then(|| button(
                            tr!(transfer_add_again),
                            Action::Register,
                            true
                        )),
                        button(tr!(transfer_open_folder), Action::OpenFolder, exported),
                        button(
                            if exported {
                                tr!(transfer_new_transfer)
                            } else {
                                tr!(packs_close)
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
                .push(note(tr!(transfer_finish_the_current_operation_before)))
                .push(action(
                    tr!(content_activity),
                    Msg::Go(Page::Activity),
                    false,
                ))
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
                tr!(transfer_other_folder)
            } else {
                tr!(packs_choose_folder)
            },
            Action::Browse(Folder::Source),
            !chosen,
        );
        let source = column![
            bold(tr!(transfer_choose_an_instance_folder), 21),
            note(tr!(transfer_it_must_contain_instance_cfg)),
            select
        ]
        .spacing(16);
        let options = column![
            bold(tr!(transfer_what_to_transfer), 18),
            checkbox(state.personal)
                .label(tr!(transfer_worlds_and_screenshots_only))
                .on_toggle(|v| Msg::Transfer(Action::Personal(v))),
            note(tr!(transfer_we_will_check_the_game))
        ]
        .spacing(12);
        col = col
            .push(crate::ui::feature(crate::ui::Motif::Compass, source))
            .push(crate::ui::panel(options));
        if chosen {
            col = col.push(
                text(state.source.display().to_string())
                    .color(colors().muted)
                    .size(15),
            );
        }
        col.push(chosen.then(|| button(tr!(transfer_check_instance), Action::Inspect, true)))
            .into()
    }

    fn transfer_editor<'a>(
        &'a self,
        mut col: Column<'a, Msg>,
        original: &'a Entry,
    ) -> Element<'a, Msg> {
        let state = &self.transfer;
        col = col.push(card(
            column![
                note(tr!(transfer_source_instance)),
                text(&original.name).size(19),
                text(edition(original)).color(colors().accent).size(15),
                note(tr!(transfer_choose_versions_for_the_new))
            ]
            .spacing(6),
        ));
        if !self.transfer_source_current() {
            return col
                .push(text(tr!(transfer_source_instance_changed_start_copying)).color(WARNING))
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
                    bold(tr!(transfer_minecraft_version), 17),
                    space::horizontal(),
                    checkbox(state.snapshots)
                        .label(tr!(transfer_snapshots))
                        .on_toggle(|v| Msg::Transfer(Action::Snapshots(v)))
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .push(
                row![
                    crate::ui::field(tr!(transfer_for_example_1_21_1), &state.game)
                        .padding(11)
                        .on_input(|v| Msg::Transfer(Action::Game(v))),
                    (!versions.is_empty()).then(|| crate::ui::choice(
                        versions,
                        None::<String>,
                        |v| { Msg::Transfer(Action::Game(v)) }
                    )
                    .placeholder(tr!(transfer_from_list))
                    .padding(11)
                    .width(160)),
                    if self.installer.loading {
                        Element::from(note(tr!(transfer_loading)))
                    } else {
                        action(
                            tr!(content_refresh_list),
                            Msg::Install(installer::Action::Refresh),
                            false,
                        )
                        .into()
                    }
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .push(bold(tr!(transfer_loader), 17));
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
                    crate::ui::field(tr!(transfer_loader_version), &state.loader)
                        .padding(11)
                        .on_input(|v| Msg::Transfer(Action::Loader(v))),
                    (!versions.is_empty()).then(|| crate::ui::choice(
                        versions,
                        None::<String>,
                        |v| { Msg::Transfer(Action::Loader(v)) }
                    )
                    .placeholder(tr!(transfer_from_list))
                    .padding(11)
                    .width(155)),
                    button(tr!(transfer_find_version), Action::FetchLoaders, false)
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
                    text(tr!(transfer_a_prerelease_loader_is_selected))
                        .size(14)
                        .color(WARNING),
                );
            }
        }
        col.push(note(tr!(transfer_refreshing_and_looking_up_versions)))
            .push(button(tr!(transfer_check_copy), Action::Inspect, true))
            .into()
    }

    fn transfer_review<'a>(&'a self, mut col: Column<'a, Msg>, plan: &'a Plan) -> Element<'a, Msg> {
        let state = &self.transfer;
        let instance = plan.target().is_some();
        let mut head = column![note(if instance {
            tr!(transfer_new_instance)
        } else {
            tr!(transfer_separate_export)
        })]
        .spacing(7)
        .width(Fill);
        if let Some(entry) = plan.target() {
            head = head.push(text(edition(entry)).size(18)).push(
                crate::ui::field(tr!(transfer_copy_name), &state.name)
                    .padding(10)
                    .on_input(|name| Msg::Transfer(Action::Name(name))),
            );
        } else {
            head = head
                .push(text(tr!(transfer_worlds_and_screenshots)).size(19))
                .push(
                    text(tr!(transfer_opening_a_world_in_a))
                        .size(14)
                        .color(WARNING),
                );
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
                    metric(tr!(transfer_game_files), plan.count().to_string()),
                    metric(
                        tr!(transfer_copy_size),
                        size(plan.bytes().saturating_add(plan.cover_bytes()))
                    ),
                    metric(tr!(transfer_skipped_items), plan.skipped().to_string())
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
                col = col.push(
                    text(tr!(transfer_try_opening_the_copy_first))
                        .size(15)
                        .color(WARNING),
                );
            }
        } else {
            col = col.push(note(tr!(transfer_mods_run_third_party_code)));
        }
        col = col.push(state.destination_row(instance));
        if !plan.incompatible().is_empty() {
            col = col.push(
                checkbox(state.disable)
                    .label(tr!(
                        transfer_disable_incompatible_mods_only_in,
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
                tr!(transfer_no_conflicts_detected_in_metadata_alt).into()
            } else {
                tr!(transfer_errors_warnings, [errors, warnings])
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
            tr!(transfer_create_copy)
        } else {
            tr!(transfer_save_data)
        };
        col = col.push(
            row![
                problem
                    .is_none()
                    .then(|| button(apply_label, Action::Apply, true)),
                (instance && self.transfer_name(state.name.trim()) != state.name.trim())
                    .then(|| button(tr!(transfer_suggest_name), Action::SuggestName, true)),
                button(tr!(transfer_change_settings), Action::Edit, false),
                state.original.is_none().then(|| button(
                    tr!(transfer_different_instance),
                    Action::Reset,
                    false
                ))
            ]
            .spacing(9),
        );
        col.push(state.list(plan)).into()
    }
}
