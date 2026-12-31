use super::{Action, State};
use crate::{
    App, Msg, Page,
    installer::size,
    ui::{action, bold, colors, note},
};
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
        .style(|_| container::background(colors().panel).border(border::rounded(14)))
        .into()
}

fn control(label: &str, message: Action, accent: bool) -> Element<'_, Msg> {
    action(label, Msg::Relocate(message), accent).into()
}

fn metric(label: &str, value: String) -> Element<'_, Msg> {
    column![note(label), text(value).size(21).color(colors().accent)]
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
            text(tr!(relocate_page_of, [pages], self.page + 1))
                .color(colors().muted)
                .width(Fill),
            (self.page > 0).then(|| control(tr!(content_back), Action::Page(self.page - 1), false)),
            (self.page + 1 < pages).then(|| control(
                tr!(diagnostics_next),
                Action::Page(self.page + 1),
                false
            )),
        ]
        .align_y(Alignment::Center)
        .spacing(10)
        .into()
    }

    fn items(&self) -> Element<'_, Msg> {
        let catalog = &self.catalog;
        let mut body = column![note(tr!(relocate_instances_stay_on_their_original))].spacing(12);
        if catalog.items.is_empty() && catalog.warnings.is_empty() && self.error.is_empty() {
            return crate::ui::empty(
                crate::ui::Motif::Parcel,
                tr!(relocate_trash_is_empty),
                tr!(relocate_instances_removed_from_the_library),
            );
        }
        let total = catalog
            .items
            .iter()
            .fold(0u64, |sum, ticket| sum.saturating_add(ticket.bytes()));
        if !catalog.items.is_empty() {
            body = body
                .push(
                    row![
                        metric(tr!(relocate_instances), catalog.items.len().to_string()),
                        metric(tr!(relocate_disk_usage), size(total))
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
                        text(size(ticket.bytes())).color(colors().accent),
                    ]
                    .align_y(Alignment::Center)
                    .spacing(12),
                    text(tr!(
                        relocate_minecraft_worlds,
                        item.version,
                        ticket.save_count(),
                        crate::dates::trash(ticket.timestamp())
                    ))
                    .size(14)
                    .color(colors().muted),
                    text(ticket.directory().display().to_string()).size(14),
                    control(
                        tr!(relocate_review_and_restore),
                        Action::Inspect(index),
                        true
                    ),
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
                text(format!("Minecraft {}", entry.version)).color(colors().muted)
            ]
            .align_y(Alignment::Center)
            .spacing(8),
            text(location.display().to_string()).size(15),
            row![
                metric(tr!(relocate_total), size(preview.bytes())),
                metric(
                    tr!(relocate_worlds),
                    format!("{}  ·  {}", worlds.len(), size(world_bytes))
                ),
                metric(tr!(relocate_backups), size(preview.backup_bytes())),
            ]
            .spacing(10),
        ]
        .spacing(14);
        if let Some(time) = preview.discarded_at() {
            info = info.push(
                text(tr!(relocate_in_trash_since, crate::dates::trash(time)))
                    .size(14)
                    .color(colors().muted),
            );
        }
        let mut body = column![card(info)].spacing(12);
        if worlds.is_empty() {
            return body.push(note(tr!(relocate_no_worlds_in_the_saves))).into();
        }
        body = body.push(bold(tr!(relocate_saved_worlds), 18)).push(
            text(location.join("saves").display().to_string())
                .color(colors().muted)
                .size(14),
        );
        let mut saves = column![].spacing(10);
        for world in worlds.iter().skip(self.page * PER_PAGE).take(PER_PAGE) {
            saves = saves.push(
                row![
                    text(&world.name).width(Fill),
                    text(size(world.bytes)).color(colors().accent),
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
                bold(tr!(relocate_move_to_another_drive_or), 18),
                note(tr!(relocate_choose_a_lolymc_data_folder)),
                control(tr!(packs_choose_folder), Action::Choose, true),
                space::vertical().height(4),
                bold(tr!(relocate_remove_from_library), 18),
                note(tr!(relocate_restore_the_instance_from_trash)),
                control(tr!(relocate_move_to_trash), Action::AskTrash, false),
            ]
            .spacing(10)
            .into();
        };
        let (heading, detail, location, label) = match op {
            Operation::Move(root) => (
                tr!(relocate_move_instance),
                tr!(relocate_every_file_will_be_verified),
                root.join("instances").join(id),
                tr!(relocate_move),
            ),
            Operation::Trash => (
                tr!(relocate_move_instance_to_trash),
                tr!(relocate_the_instance_will_disappear_from),
                preview.root().join(".lolymc-trash"),
                tr!(relocate_move_to_trash_alt),
            ),
            Operation::Restore => (
                tr!(relocate_restore_instance_to_library),
                tr!(relocate_the_instance_and_backups_will),
                preview.root().join("instances").join(id),
                tr!(relocate_restore),
            ),
        };
        column![
            bold(heading, 20),
            text(location.display().to_string())
                .size(15)
                .color(colors().accent),
            note(detail),
            row![
                control(label, Action::Confirm, true),
                control(tr!(content_cancel), Action::Dismiss, false)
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
        let title = if state.trash {
            tr!(relocate_trash)
        } else {
            tr!(relocate_instance_storage)
        };
        let mut header = row![bold(title, 28).width(Fill)]
            .align_y(Alignment::Center)
            .spacing(10);
        if state.active.is_none() {
            let back = if state.trash && state.preview.is_some() {
                action(tr!(relocate_back_to_trash), Msg::StartRelocate(true), false)
            } else if state.trash || !state.success.is_empty() || self.current().is_none() {
                action(tr!(relocate_library), Msg::Go(Page::Library), false)
            } else {
                action(tr!(content_instance), Msg::Go(Page::Details), false)
            };
            header = header
                .push(
                    (!state.trash && state.success.is_empty())
                        .then(|| action(tr!(relocate_trash), Msg::StartRelocate(true), false)),
                )
                .push((state.scan.is_none() && state.success.is_empty()).then(|| {
                    action(
                        tr!(diagnostics_refresh),
                        Msg::StartRelocate(state.trash),
                        false,
                    )
                }))
                .push(back);
        }
        let mut body = column![header].width(Fill).spacing(16);
        if !state.error.is_empty() {
            body = body.push(text(&state.error).color(color!(0xffce98)));
        }
        if !state.success.is_empty() {
            let next = state
                .completed_id
                .as_ref()
                .and_then(|id| self.data.instances.iter().position(|entry| &entry.id == id))
                .map_or_else(
                    || action(tr!(relocate_open_trash), Msg::StartRelocate(true), true),
                    |index| action(tr!(relocate_open_instance), Msg::Select(index), true),
                );
            return body
                .push(card(
                    column![text(&state.success).size(18), next].spacing(12),
                ))
                .into();
        }
        if state.scan.is_some() {
            return body
                .push(note(tr!(relocate_checking_file_locations_and_sizes)))
                .into();
        }
        if state.active.is_some() {
            body = body.push(text(&self.status).color(colors().accent));
            if let Some(progress) = self.progress {
                body = body.push(progress_bar(0.0..=1., progress));
            }
            if self.can_cancel() {
                body = body.push(action(tr!(relocate_cancel), Msg::Cancel, false));
            }
        }
        if let Some(preview) = state.preview.as_ref() {
            body = body.push(state.summary(preview));
            if self.job.is_none() {
                body = body.push(state.controls(preview));
            } else if state.active.is_none() {
                body = body.push(note(tr!(relocate_finish_the_current_task_before)));
            }
        } else if state.trash {
            body = body.push(state.items());
        }
        body.into()
    }
}
