use super::{Action, State};
use crate::{
    App, Msg, Page,
    installer::size,
    ui::{INK, MEDIUM, REGULAR, action, bold, colors, line, note, summary},
};
use iced::{
    Alignment, Element, Fill, border, color,
    widget::{column, container, row, space, text},
};
use lolymc_core::{
    content::Kind,
    modrinth::{PAGE_SIZE, Plan},
};
use lolymc_runtime::modrinth::{Details, Order};

fn control(label: &str, msg: Action, active: bool) -> crate::control::Control<'_> {
    action(label, Msg::Modrinth(msg), active)
}

fn panel<'a>(content: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    container(content)
        .width(Fill)
        .padding(16)
        .style(|_| container::Style {
            background: Some(colors().panel.into()),
            border: border::rounded(12),
            ..Default::default()
        })
        .into()
}

impl App {
    pub fn modrinth_view(&self) -> Element<'_, Msg> {
        let state = &self.modrinth;
        let mut page = column![
            row![
                bold(
                    if state.curse {
                        "CurseForge"
                    } else {
                        "Modrinth"
                    },
                    28
                )
                .width(Fill),
                state.busy.as_ref().map(|(label, _)| row![
                    note(label),
                    control(tr!(content_cancel), Action::Cancel, false)
                ]
                .spacing(12)
                .align_y(Alignment::Center))
            ]
            .height(40)
            .align_y(Alignment::Center)
        ]
        .spacing(16);
        let Some(instance) = &state.instance else {
            return page
                .push(note(tr!(modrinth_create_an_instance_to_find)))
                .push(action(
                    tr!(modrinth_create_instance),
                    Msg::Go(Page::Create),
                    true,
                ))
                .into();
        };
        let loader = instance
            .entry
            .loader
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_else(|| "Vanilla".into());
        page = page.push(
            row![
                column![
                    bold(&instance.entry.name, 18),
                    text(format!(
                        "Minecraft {}    ·    {loader}",
                        instance.entry.version
                    ))
                    .size(14)
                    .color(colors().muted)
                ]
                .spacing(4)
                .width(Fill),
                action(
                    tr!(content_mods_and_resources),
                    Msg::Go(Page::Content),
                    false
                )
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        );
        if let Some(ready) = &state.ready {
            let (_, entry) = ready.target();
            let mut controls = row![].spacing(10);
            if self.pending_modrinth_review() && self.job.is_none() {
                controls =
                    controls.push(control(tr!(modrinth_review_changes), Action::Resume, true));
            }
            controls = controls.push(control(tr!(modrinth_discard_plan), Action::Dismiss, false));
            page = page.push(panel(
                column![
                    bold(tr!(modrinth_download_complete), 18),
                    text(tr!(modrinth_files_for_are_cached_the, entry.name)),
                    note(if self.pending_modrinth_review() {
                        tr!(modrinth_apply_or_discard_this_plan)
                    } else {
                        tr!(modrinth_open_the_catalog_for_the)
                    }),
                    controls
                ]
                .spacing(8),
            ));
        }
        if state.transfer.is_some() {
            page = page.push(self.task_info());
        }
        if !state.error.is_empty() {
            page = page.push(text(&state.error).color(color!(0xffb388)));
        }
        if let Some(plan) = &state.plan {
            page.push(review(plan, self.job.is_some(), state.ready.is_some()))
                .into()
        } else if let Some(details) = &state.details {
            page.push(state.project(details, &self.thumbnails)).into()
        } else {
            page = page.push(state.search(instance.entry.loader.is_some(), &self.thumbnails));
            if state.busy.is_some() && state.hits.is_none() && self.loading.visible {
                page = page.push(crate::ui::skeleton(4));
            }
            page.into()
        }
    }
}

impl State {
    fn search(&self, mods: bool, icons: &crate::thumbnails::State) -> Element<'_, Msg> {
        let mut categories = row![].spacing(8);
        for kind in Kind::ALL {
            if kind != Kind::Mod || mods {
                categories = categories.push(crate::ui::tab(
                    kind.title(),
                    Msg::Modrinth(Action::Kind(kind)),
                    kind == self.kind,
                ));
            }
        }
        categories = categories.push(space::horizontal()).push(control(
            if self.compact {
                tr!(content_descriptions)
            } else {
                tr!(content_compact)
            },
            Action::Compact,
            self.compact,
        ));
        let mut page = column![
            row![
                crate::ui::tab(
                    "Modrinth",
                    Msg::Modrinth(Action::Provider(false)),
                    !self.curse
                ),
                crate::ui::tab(
                    "CurseForge",
                    Msg::Modrinth(Action::Provider(true)),
                    self.curse
                )
            ]
            .spacing(8),
            categories,
            row![
                crate::ui::field(tr!(modrinth_name_or_keywords), &self.query)
                    .on_input(|s| Msg::Modrinth(Action::Query(s)))
                    .on_submit(Msg::Modrinth(Action::Search(0)))
                    .padding(11)
                    .width(Fill),
                crate::ui::choice(Order::ALL, Some(self.order), |v| {
                    Msg::Modrinth(Action::Order(v))
                })
                .padding(11),
                control(tr!(modrinth_search), Action::Search(0), true),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
        ]
        .spacing(14);
        if !mods {
            page = page.push(note(tr!(modrinth_vanilla_supports_resource_packs_mods)));
        }
        if self.kind == Kind::ShaderPack {
            page = page.push(note(tr!(modrinth_shaders_need_a_compatible_engine)));
        }
        if self.replace.is_some() {
            page = page.push(control(tr!(modrinth_installed_files), Action::Back, false));
        }
        let Some(results) = &self.hits else {
            if self.busy.is_none() && self.error.is_empty() {
                page = page.push(crate::ui::empty(
                    crate::ui::Motif::Compass,
                    if self.curse {
                        tr!(modrinth_search_curseforge)
                    } else {
                        tr!(modrinth_search_modrinth)
                    },
                    tr!(modrinth_enter_a_name_or_select),
                ));
            }
            return page.into();
        };
        let mut navigation = row![
            text(tr!(
                modrinth_results_page,
                results.total_hits,
                self.offset / PAGE_SIZE + 1
            ))
            .size(14)
            .color(colors().muted),
            space::horizontal(),
        ]
        .align_y(Alignment::Center)
        .spacing(8);
        if self.offset > 0 {
            navigation = navigation.push(control(
                tr!(content_back),
                Action::Search(self.offset.saturating_sub(PAGE_SIZE)),
                false,
            ));
        }
        if self.offset.saturating_add(PAGE_SIZE) < results.total_hits {
            navigation = navigation.push(control(
                tr!(content_next),
                Action::Search(self.offset + PAGE_SIZE),
                false,
            ));
        }
        if self.offset > 0 || !results.hits.is_empty() {
            page = page.push(navigation);
        }
        if results.hits.is_empty() {
            return page
                .push(crate::ui::empty(
                    crate::ui::Motif::Compass,
                    tr!(modrinth_nothing_found),
                    tr!(modrinth_try_another_name_or_category),
                ))
                .into();
        }
        for hit in &results.hits {
            let mut details = column![line(&hit.title, 17, MEDIUM, INK)]
                .spacing(4)
                .width(Fill);
            let mut byline = hit.author.clone().unwrap_or_else(|| {
                if self.curse {
                    "CurseForge".into()
                } else {
                    "Modrinth".into()
                }
            });
            if let Some(version) = &hit.latest_version {
                byline.push_str(&tr!(modrinth_version_id, [version]));
            }
            byline.push_str(&tr!(modrinth_downloads, hit.downloads));
            if !self.compact {
                details = details
                    .push(line(byline.clone(), 14, REGULAR, colors().accent))
                    .push(summary(&hit.description));
            }
            let card = row![
                icons.icon(hit.icon_url.as_deref().unwrap_or_default(), &hit.title, 40),
                details,
                self.compact
                    .then(|| line(byline, 14, REGULAR, colors().muted)),
                control(
                    tr!(modrinth_details),
                    Action::Project(hit.id.clone()),
                    false
                )
                .id(format!("project-{}", hit.id))
                .tooltip(&hit.title)
            ]
            .spacing(16)
            .align_y(Alignment::Center);
            page = page.push(panel(card));
        }
        page.into()
    }

    fn project<'a>(
        &'a self,
        details: &'a Details,
        icons: &crate::thumbnails::State,
    ) -> Element<'a, Msg> {
        let p = &details.project;
        let mut page = column![
            row![
                control(
                    if self.replace.is_some() {
                        tr!(modrinth_back_to_files)
                    } else {
                        tr!(modrinth_back_to_search)
                    },
                    Action::Back,
                    false
                ),
                icons.icon(p.icon_url.as_deref().unwrap_or_default(), &p.title, 72),
                column![bold(&p.title, 23), p.author.as_deref().map(note)]
                    .spacing(4)
                    .width(Fill),
                action(
                    tr!(content_project_page),
                    Msg::Link(if self.curse {
                        format!("https://www.curseforge.com/projects/{}", p.id)
                    } else {
                        format!("https://modrinth.com/{}/{}", p.project_type, p.id)
                    }),
                    false
                )
            ]
            .align_y(Alignment::Center)
            .spacing(14),
            text(&p.description).size(16),
        ]
        .spacing(12);
        if self.curse && details.choices.is_empty() {
            page = page.push(note(tr!(catalog_manual)));
        }
        if !p.body.is_empty() {
            page = page.push(control(
                if self.expanded {
                    tr!(modrinth_hide_description)
                } else {
                    tr!(modrinth_author_description)
                },
                Action::Expand,
                false,
            ));
            if self.expanded && self.body.is_empty() {
                page = page.push(panel(text(&p.body).wrapping(text::Wrapping::WordOrGlyph)));
            } else if self.expanded {
                page = page.push(panel(
                    iced::widget::markdown::view(&self.body, iced::Theme::Dark).map(Msg::Link),
                ))
            }
        }
        if let Some(old) = &self.replace {
            page = page.push(
                text(tr!(
                    modrinth_installed_file_version_id,
                    old.path,
                    old.version
                ))
                .size(15)
                .color(colors().accent),
            );
        }
        let mut choices = details
            .choices
            .iter()
            .enumerate()
            .filter(|(_, f)| self.prerelease || f.stable())
            .peekable();
        page = page.push(
            row![
                bold(tr!(modrinth_compatible_versions), 18).width(Fill),
                control(
                    if self.prerelease {
                        tr!(modrinth_beta_and_alpha_enabled)
                    } else {
                        tr!(modrinth_releases_only)
                    },
                    Action::Prerelease,
                    self.prerelease
                )
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        );
        if choices.peek().is_none() {
            page = page.push(note(if details.choices.is_empty() {
                tr!(modrinth_no_compatible_client_files_for)
            } else {
                tr!(modrinth_no_stable_releases_you_can)
            }));
        }
        for (index, file) in choices.by_ref().take(self.versions) {
            let date = file.published.get(..10).unwrap_or("");
            let select: Element<'_, Msg> = if self
                .replace
                .as_ref()
                .is_some_and(|old| old.version == file.version)
            {
                text(tr!(modrinth_installed)).color(colors().accent).into()
            } else {
                control(tr!(modrinth_select), Action::Select(index), true).into()
            };
            page = page.push(panel(
                row![
                    column![
                        bold(&file.number, 17),
                        text(format!(
                            "{date}    ·    {}    ·    {}",
                            file.channel,
                            size(file.artifact.size)
                        ))
                        .size(14)
                        .color(colors().muted),
                        note(&file.filename)
                    ]
                    .spacing(5)
                    .width(Fill),
                    select
                ]
                .align_y(Alignment::Center)
                .spacing(12),
            ));
        }
        if choices.peek().is_some() {
            page = page.push(control(tr!(modrinth_more_versions), Action::More, false));
        }
        page.into()
    }
}

fn review(plan: &Plan, busy: bool, pending: bool) -> Element<'_, Msg> {
    let mut page = column![
        bold(tr!(modrinth_files_and_required_dependencies), 21),
        text(tr!(modrinth_files, plan.files.len(), size(plan.bytes()))).color(colors().accent),
        note(tr!(modrinth_files_will_be_cached_first)),
    ]
    .spacing(12);
    for (index, file) in plan.files.iter().enumerate() {
        let label = if index == 0 {
            tr!(modrinth_main_file)
        } else {
            tr!(modrinth_required_dependency)
        };
        let previous = plan.replacement(&file.project);
        let destination = file
            .kind
            .path(&file.filename, previous.is_none_or(|old| old.enabled))
            .unwrap_or_else(|_| file.filename.clone());
        let change = if let Some(old) = previous {
            let disabled = if old.enabled {
                ""
            } else {
                tr!(modrinth_stays_disabled)
            };
            text(tr!(
                modrinth_replace_id,
                [disabled, label],
                old.path,
                old.version
            ))
            .color(color!(0xffce98))
        } else {
            text(tr!(modrinth_add, [label])).color(colors().muted)
        };
        page = page.push(panel(
            column![
                change.size(14),
                row![
                    bold(&file.title, 17).width(Fill),
                    text(size(file.artifact.size))
                        .size(14)
                        .color(colors().muted)
                ]
                .spacing(10),
                text(format!(
                    "{}    ·    {}    ·    {}",
                    file.number, file.channel, file.version
                ))
                .size(14)
                .color(colors().accent),
                text(destination).size(14),
            ]
            .spacing(6),
        ));
    }
    for message in &plan.notes {
        page = page.push(note(message));
    }
    let mut controls =
        row![control(tr!(modrinth_back_to_versions), Action::Back, false)].spacing(12);
    if busy {
        controls = controls.push(action(
            tr!(modrinth_open_activity),
            Msg::Go(Page::Activity),
            false,
        ));
    } else if !pending {
        controls = controls.push(control(
            tr!(modrinth_download_and_verify),
            Action::Download,
            true,
        ));
    }
    page.push(controls).into()
}
