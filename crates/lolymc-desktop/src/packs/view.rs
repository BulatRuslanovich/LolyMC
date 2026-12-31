use super::{
    Action, Picker, Review,
    files::{Files, Filter, Row, unverified},
};
use crate::{
    App, Msg,
    installer::size,
    ui::{action, bold, colors, note},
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
        text(tr!(
            packs_files,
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
            tr!(content_back),
            Action::Offset(start.saturating_sub(PAGE)),
            false,
        ));
    }
    if start + PAGE < total {
        row = row.push(control(
            tr!(content_next),
            Action::Offset(start + PAGE),
            false,
        ));
    }
    row.into()
}

impl App {
    pub fn packs_view(&self) -> Element<'_, Msg> {
        let mut col = column![bold(tr!(packs_import_and_export), 28)].spacing(16);
        if self.packs.busy {
            return col.push(self.task_info()).into();
        }
        if self.job.is_some() {
            return col
                .push(note(tr!(packs_finish_the_current_operation_before)))
                .into();
        }
        if !self.packs.message.is_empty() && self.packs.message != tr!(packs_review_modpack) {
            col = col.push(text(&self.packs.message).size(15).color(colors().accent));
        }
        match &self.packs.review {
            Some(Review::Import(plan)) => self.import_view(col, plan),
            Some(Review::Export(plan)) => self.export_view(col, plan),
            None => {
                use crate::icons::Glyph;
                use crate::ui::{Motif, feature, heading, panel};
                let sources = row![
                    control(tr!(packs_open_file), Action::Browse(Picker::File), true),
                    control(
                        tr!(packs_choose_folder),
                        Action::Browse(Picker::Folder),
                        false
                    )
                ]
                .spacing(10);
                let import = column![
                    bold(tr!(packs_import_instance), 21),
                    note(tr!(packs_drop_a_mrpack_curseforge_zip)),
                    sources
                ]
                .spacing(16);
                let transfer = column![
                    heading(Glyph::Import, tr!(packs_from_another_launcher)),
                    note(tr!(packs_transfer_one_instance_with_its))
                ]
                .spacing(8)
                .width(Fill);
                col = col.push(feature(Motif::Parcel, import)).push(panel(
                    row![
                        transfer,
                        action(
                            tr!(packs_transfer_instance),
                            Msg::StartTransfer(false),
                            false
                        )
                    ]
                    .spacing(16)
                    .align_y(Alignment::Center),
                ));
                if let Some(entry) = self.current() {
                    col = col.push(panel(
                        row![
                            column![
                                heading(Glyph::Packs, tr!(packs_export_as_mrpack)),
                                text(format!("{}   ·   Minecraft {}", entry.name, entry.version))
                                    .color(colors().accent)
                                    .size(15)
                                    .wrapping(text::Wrapping::WordOrGlyph),
                                note(tr!(packs_choose_local_mods_and_resources))
                            ]
                            .spacing(8)
                            .width(Fill),
                            control(tr!(packs_prepare_export), Action::Export, false)
                        ]
                        .spacing(16)
                        .align_y(Alignment::Center),
                    ));
                }
                col = col.push(
                    column![
                        bold(tr!(packs_import_from_curseforge), 16),
                        note(tr!(packs_for_local_packs_choose_files)),
                        note(tr!(packs_to_resume_open_the_same))
                    ]
                    .spacing(6),
                );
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
            tr!(packs_at_least)
        } else {
            tr!(packs_file_size)
        };
        col = col
            .push(
                text(format!(
                    "{}{}   ·   Minecraft {}   ·   {loader}",
                    doc.format.label(),
                    release,
                    doc.game
                ))
                .color(colors().accent),
            )
            .push(
                text(plan.source().display().to_string())
                    .size(14)
                    .color(colors().muted),
            )
            .push(
                crate::ui::field(tr!(packs_new_instance_name), &self.packs.name)
                    .on_input(|s| Msg::Packs(Action::ChangeName(s)))
                    .padding(11),
            )
            .push(text(tr!(
                packs_local_online_or_cached_missing,
                [missing, online, prefix],
                size(plan.bytes()),
                files.local
            )))
            .push(
                text(tr!(
                    packs_new_folder_in,
                    std::path::Path::new(&self.data.root)
                        .join("instances")
                        .display()
                ))
                .size(14)
                .color(colors().muted),
            )
            .push(
                text(tr!(packs_mods_and_scripts_may_run))
                    .size(14)
                    .color(color!(0xffce98)),
            );
        for msg in &doc.notes {
            col = col.push(note(msg));
        }
        if files.unverified > 0 {
            col = col.push(
                text(tr!(
                    packs_missing_manifest_json_hashes_compare,
                    files.unverified
                ))
                .size(14)
                .color(color!(0xffce98)),
            );
        }
        let mut buttons = row![].spacing(10);
        if !legacy(&doc.game) {
            if plan.files().len() > 0 {
                col = col
                    .push(
                        row![
                            control(
                                tr!(packs_search_folder),
                                Action::Browse(Picker::Files),
                                false
                            ),
                            control(tr!(packs_save_list), Action::Checklist, false),
                        ]
                        .spacing(10),
                    )
                    .push(note(tr!(packs_search_checks_names_and_hashes)));
            }
            if missing == 0 {
                buttons = buttons.push(control(tr!(modrinth_create_instance), Action::Apply, true));
            } else if self.packs.filter != Filter::Missing || !self.packs.query.is_empty() {
                buttons = buttons.push(control(tr!(packs_show_missing), Action::Missing, true));
            }
        }
        col = col.push(buttons.push(control(tr!(packs_close), Action::Reset, false)));
        if plan.files().len() + plan.overrides().len() == 0 {
            return col.into();
        }
        let mut filters = vec![Filter::All, Filter::Missing, Filter::Optional];
        if doc.format == Format::CurseForge {
            filters.push(Filter::Unverified);
        }
        col = col.push(
            row![
                crate::ui::field(tr!(packs_file_name_path_or_project), &self.packs.query)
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
                tr!(packs_all_required_files_selected)
            } else {
                tr!(packs_no_matches)
            };
            return col
                .push(
                    row![
                        note(empty).width(Fill),
                        control(tr!(packs_show_all), Action::ClearSearch, false)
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
                            text(tr!(packs_from_pack, size(bytes))).size(14)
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
                tr!(packs_will_be_skipped).to_owned()
            } else if let Some(path) = file.manual {
                tr!(packs_local, [path])
            } else if let Some(url) = file.download {
                tr!(packs_download, [url])
            } else {
                tr!(packs_select_a_file_manually).into()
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
                        colors().muted
                    })
                    .size(14),
            );
            if let Source::CurseForge(cf) = &file.remote.source {
                let expanded = self.packs.expanded == Some(i);
                let label = if unverified(&file) {
                    tr!(packs_check_the_file_id_with)
                } else if file.manual.is_some() {
                    tr!(packs_hashes_match_manifest_json)
                } else {
                    tr!(packs_pack_includes_checksums)
                };
                let color = if unverified(&file) {
                    color!(0xffce98)
                } else {
                    colors().accent
                };
                let mut verification =
                    row![text(label).size(14).color(color).width(Fill)].align_y(Alignment::Center);
                if file.manual.is_some() || !unverified(&file) {
                    verification = verification.push(control(
                        if expanded {
                            tr!(packs_hide_hashes)
                        } else {
                            tr!(packs_show_hashes)
                        },
                        Action::Expand(i),
                        expanded,
                    ));
                }
                item = item.push(verification);
                if expanded {
                    for (name, value) in [
                        (tr!(packs_pack_sha_1), cf.sha1.as_deref()),
                        (tr!(packs_pack_md5), cf.md5.as_deref()),
                        (tr!(packs_local_sha_256), plan.manual_sha256(i)),
                    ] {
                        if let Some(hash) = value {
                            item = item.push(
                                text(format!("{name}   {hash}"))
                                    .size(13)
                                    .color(colors().muted),
                            );
                        }
                    }
                }
            }
            let mut controls = row![].spacing(8).align_y(Alignment::Center);
            if file.remote.required {
                controls = controls.push(note(tr!(packs_required)));
            } else {
                controls = controls.push(
                    checkbox(file.selected)
                        .label(tr!(content_add))
                        .on_toggle(move |v| Msg::Packs(Action::Toggle(i, v))),
                );
            }
            controls = controls.push(space::horizontal());
            if file.manual.is_some() {
                controls = controls.push(control(tr!(packs_reset), Action::ClearManual(i), false));
            }
            if file.remote.project_page().is_some() {
                controls = controls.push(control(tr!(packs_author_page), Action::Author(i), false));
            }
            if matches!(file.remote.source, Source::CurseForge(_)) {
                controls = controls.push(control(tr!(packs_file_page), Action::FilePage(i), false));
            }
            controls = controls.push(control(
                tr!(packs_choose_file),
                Action::Browse(Picker::Manual(i)),
                file.missing(),
            ));
            col = col.push(
                container(item.push(controls))
                    .width(Fill)
                    .padding(14)
                    .style(|_| iced::widget::container::Style {
                        background: Some(colors().panel.into()),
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
        col = col
            .push(bold(&plan.entry().name, 21))
            .push(note(tr!(packs_modpack_version)))
            .push(
                crate::ui::field(tr!(packs_for_example_1_0), &self.packs.name)
                    .on_input(|s| Msg::Packs(Action::ChangeName(s)))
                    .padding(10),
            )
            .push(note(tr!(packs_original_downloads_keep_their_links)))
            .push(
                checkbox(choice.local)
                    .label(tr!(packs_include_local_and_modified_mods))
                    .on_toggle(|v| Msg::Packs(Action::Local(v))),
            )
            .push(
                checkbox(choice.settings)
                    .label(tr!(packs_include_mod_settings_data_packs))
                    .on_toggle(|v| Msg::Packs(Action::Settings(v))),
            );
        if choice.settings || choice.local {
            col = col.push(
                text(tr!(packs_check_settings_for_personal_data))
                    .size(14)
                    .color(color!(0xffce98)),
            );
        }
        col = col
            .push(
                text(tr!(
                    packs_selected_files_uncompressed_attachments,
                    included.count(),
                    size(local_size)
                ))
                .color(colors().accent),
            )
            .push(
                row![
                    control(tr!(packs_save_mrpack), Action::Browse(Picker::Save), true),
                    control(tr!(content_cancel), Action::Reset, false)
                ]
                .spacing(10),
            );
        let total = plan.files().len();
        if total != 0 {
            col = col.push(pages(self.packs.offset, total));
        }
        for item in plan.files().iter().skip(self.packs.offset).take(PAGE) {
            let label = if !item.included(choice) {
                tr!(packs_skip)
            } else if item.url.is_some() {
                tr!(packs_link)
            } else {
                tr!(packs_attachment)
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
