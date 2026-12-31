use super::*;
use iced::widget::{Column, column};

impl App {
    fn versions(&self) -> Column<'_, Msg> {
        let f = &self.form;
        let mut form = column![caption(tr!(transfer_minecraft_version))].spacing(10);
        let mut selection = row![input(
            tr!(transfer_for_example_1_21_1),
            &f.version,
            Change::Version
        )]
        .spacing(10)
        .align_y(Alignment::Center);
        if !self.installer.versions.is_empty() {
            let opts = self
                .installer
                .versions
                .iter()
                .filter(|v| v.release || self.installer.snapshots)
                .map(|v| v.id.clone())
                .collect::<Vec<_>>();
            selection = selection.push(
                choice(opts, None::<String>, |v| Msg::Edit(Change::Version(v)))
                    .placeholder(tr!(transfer_from_list))
                    .width(134),
            );
        }
        if !self.demo {
            selection = if self.installer.loading {
                selection.push(note(tr!(transfer_loading)))
            } else {
                selection.push(action(
                    if self.installer.versions.is_empty() {
                        tr!(ui_get_versions)
                    } else {
                        tr!(content_refresh_list)
                    },
                    Msg::Install(Action::Refresh),
                    false,
                ))
            };
        }
        form = form.push(selection);
        if !self.installer.versions.is_empty() {
            form = form.push(
                iced::widget::checkbox(self.installer.snapshots)
                    .label(tr!(ui_show_snapshots))
                    .on_toggle(|v| Msg::Install(Action::Snapshots(v))),
            );
        }
        let mut choices = row![].spacing(8);
        for (name, kind) in [
            ("Vanilla", None),
            ("Fabric", Some(Kind::Fabric)),
            ("Quilt", Some(Kind::Quilt)),
            ("NeoForge", Some(Kind::NeoForge)),
            ("Forge", Some(Kind::Forge)),
        ] {
            choices = choices.push(tab(name, Msg::Edit(Change::Loader(kind)), f.kind == kind));
        }
        form = form.push(caption(tr!(transfer_loader))).push(choices);
        if let Some(kind) = f.kind {
            let mut loader = row![input(
                tr!(transfer_loader_version),
                &f.loader_version,
                Change::LoaderVersion
            )]
            .spacing(10)
            .align_y(Alignment::Center);
            let choices = self
                .installer
                .loader_choices
                .as_ref()
                .filter(|(k, game, _)| *k == kind && *game == f.version);
            if let Some((_, _, versions)) = choices {
                let list = versions
                    .iter()
                    .filter(|r| r.stable || self.installer.prereleases)
                    .map(|r| r.version.clone())
                    .collect::<Vec<_>>();
                loader = loader.push(
                    choice(list, None::<String>, |v| {
                        Msg::Edit(Change::LoaderVersion(v))
                    })
                    .placeholder(tr!(transfer_from_list))
                    .width(134),
                );
            }
            if !self.demo {
                loader = if self.installer.loader_busy {
                    loader.push(note(tr!(transfer_loading)))
                } else {
                    loader.push(action(
                        tr!(transfer_find_version),
                        Msg::Install(Action::LoaderList),
                        false,
                    ))
                }
            }
            form = form.push(loader);
            if choices.is_some() {
                form = form.push(
                    iced::widget::checkbox(self.installer.prereleases)
                        .label(tr!(ui_show_prerelease_loaders))
                        .on_toggle(|v| Msg::Install(Action::Prereleases(v))),
                );
            }
        }

        form
    }
    fn defaults_form(&self) -> Element<'_, Msg> {
        let f = &self.form;
        let nick = field(tr!(ui_for_example_steve), &f.profile)
            .id("profile-nick")
            .on_input(|s| Msg::Edit(Change::Profile(s)));
        let fields = column![
            caption(tr!(ui_player_name)),
            nick,
            note(if self.page == Page::Welcome {
                tr!(ui_use_1_16_latin_letters)
            } else {
                tr!(ui_changing_your_name_changes_your)
            }),
            space::vertical().height(2),
            caption(tr!(ui_folder_for_new_instances)),
            row![
                input(tr!(ui_full_path), &f.root, Change::Root),
                action(tr!(modrinth_select), Msg::BrowseRoot, false).id("browse-root")
            ]
            .spacing(10),
        ]
        .spacing(10);
        panel(fields)
    }

    fn advanced_form(&self, global: bool) -> Element<'_, Msg> {
        let f = &self.form;
        let mut form = column![heading(Glyph::Settings, tr!(ui_launch_options))].spacing(12);
        if !global {
            let profiles = choice(self.data.profiles.as_slice(), None::<String>, |v| {
                Msg::Edit(Change::Profile(v))
            })
            .placeholder(tr!(transfer_from_list))
            .width(152);
            let player = row![
                input(tr!(ui_instance_player_name), &f.profile, Change::Profile),
                profiles,
                action(
                    tr!(packs_reset),
                    Msg::Edit(Change::Profile(String::new())),
                    false
                )
            ]
            .spacing(8);
            form = form
                .push(note(tr!(ui_blank_fields_use_global_settings)))
                .push(caption(tr!(ui_player_profile)))
                .push(player);
            if self.page == Page::Create {
                form = form.push(caption(tr!(ui_data_folder))).push(input(
                    tr!(ui_default),
                    &f.root,
                    Change::Root,
                ));
            }
        } else {
            form = form.push(caption(tr!(ui_download_limit_kib_s))).push(input(
                tr!(ui_0_for_unlimited),
                &f.limit,
                Change::Limit,
            ));
        }
        form.push(caption("Java x64"))
            .push(
                row![
                    input(tr!(ui_auto_or_path_to_java), &f.java, Change::Java),
                    action(tr!(modrinth_select), Msg::BrowseJava, false).id("browse-java")
                ]
                .spacing(8),
            )
            .push(
                row![
                    column![
                        caption(tr!(ui_memory_mib)),
                        input(tr!(ui_auto), &f.memory, Change::Memory)
                    ]
                    .spacing(8)
                    .width(138),
                    column![
                        caption(tr!(ui_jvm_arguments)),
                        input(tr!(ui_for_example_xx_useg1gc), &f.jvm, Change::Jvm)
                    ]
                    .spacing(8)
                ]
                .spacing(16),
            )
            .into()
    }

    fn instance_form(&self) -> Element<'_, Msg> {
        let f = &self.form;
        let mut form = column![
            caption(tr!(ui_instance_name)),
            field(tr!(ui_for_example_my_world), &f.name)
                .id("instance-name")
                .on_input(|s| Msg::Edit(Change::Name(s))),
        ]
        .spacing(10);
        if self.page == Page::Create {
            form = form.push(self.versions());
            if self.loading.visible {
                form = form.push(note(tr!(ui_loading_available_versions)));
            }
        }
        form = form.push(caption(tr!(ui_group))).push(input(
            tr!(ui_optional),
            &f.group,
            Change::Group,
        ));
        panel(form)
    }

    fn instance_preview(&self) -> Element<'_, Msg> {
        let f = &self.form;
        let name = if f.name.trim().is_empty() {
            tr!(transfer_new_instance)
        } else {
            f.name.trim()
        };
        let loader = f
            .kind
            .map(|kind| kind.to_string())
            .unwrap_or_else(|| "Vanilla".to_owned());
        let version = if f.version.is_empty() {
            loader
        } else {
            format!("Minecraft {}   ·   {loader}", f.version)
        };
        let nick = if f.profile.trim().is_empty() {
            &self.data.nick
        } else {
            f.profile.trim()
        };
        let scene = if self.page == Page::Create {
            artwork::cover(self.data.instances.len(), None, 104)
        } else {
            self.cover(self.selected(), 104)
        };
        let details = column![
            bold(name, 18),
            text(version)
                .size(14)
                .color(colors().muted)
                .wrapping(text::Wrapping::WordOrGlyph),
            row![
                self.avatar(nick, 28),
                line(nick, 14, MEDIUM, colors().accent)
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        ]
        .spacing(12);
        container(column![scene, container(details).padding(14)].width(Fill))
            .padding(4)
            .style(|_| container::background(colors().panel).border(border::rounded(12)))
            .into()
    }

    pub(super) fn editor(&self) -> Element<'_, Msg> {
        let f = &self.form;
        let welcome = self.page == Page::Welcome;
        let global = matches!(self.page, Page::Welcome | Page::Settings);
        let mut page = column![].spacing(if self.layout().short { 12 } else { 20 });
        let languages = || {
            row![
                tab("Русский", Msg::Edit(Change::English(false)), !f.english),
                tab("English", Msg::Edit(Change::English(true)), f.english)
            ]
            .spacing(8)
        };
        if welcome {
            page = page
                .push(artwork::cover(
                    0,
                    None,
                    if self.layout().short { 96 } else { 152 },
                ))
                .push(
                    row![
                        icons::mark(44),
                        column![
                            bold(tr!(ui_welcome_to_lolymc), 28),
                            note(tr!(ui_local_profiles_work_offline_without))
                        ]
                        .spacing(4)
                        .width(Fill),
                        languages()
                    ]
                    .spacing(14)
                    .align_y(Alignment::Center),
                );
        } else {
            page = page.push(bold(
                match self.page {
                    Page::Settings => tr!(ui_settings),
                    Page::Create => tr!(transfer_new_instance),
                    _ => tr!(ui_instance_settings),
                },
                28,
            ));
        }
        let mut form = column![if global {
            self.defaults_form()
        } else {
            self.instance_form()
        }]
        .spacing(16)
        .width(Fill);
        if global {
            use lolymc_runtime::storage::Appearance;
            let mut themes = row![].spacing(8);
            for (name, theme) in [
                (tr!(ui_lavender), Appearance::Lavender),
                (tr!(ui_mint), Appearance::Mint),
                (tr!(ui_contrast), Appearance::Contrast),
            ] {
                themes = themes.push(tab(
                    name,
                    Msg::Edit(Change::Appearance(theme)),
                    f.appearance == theme,
                ));
            }
            if !welcome {
                form = form.push(
                    column![
                        caption(tr!(ui_language)),
                        languages(),
                        caption(tr!(ui_theme)),
                        themes
                    ]
                    .spacing(10),
                );
            }
            // The native switch handles pointer events only. Use Control for
            // both pointer and keyboard activation, and the switch for drawing.
            use iced::widget::toggler;
            let is_toggled = !f.reduced_motion;
            let label = tr!(ui_interface_animations);
            let switch = toggler(is_toggled).label(label).style(move |theme, _| {
                toggler::default(theme, toggler::Status::Active { is_toggled })
            });
            form = form.push(Control::new(
                label,
                container(switch).padding([0, 12]).center_y(40),
                Some(Msg::Edit(Change::Motion(!is_toggled))),
                Style::Plain,
            ));
        }
        let label = if f.advanced {
            tr!(ui_hide_advanced_settings)
        } else {
            tr!(ui_advanced_settings)
        };
        form = form.push(
            icon_button(
                if f.advanced {
                    Glyph::Down
                } else {
                    Glyph::Arrow
                },
                label,
                Msg::Edit(Change::Advanced),
                Style::Plain,
            )
            .id("advanced"),
        );
        if f.advanced {
            form = form.push(panel(self.advanced_form(global)));
        }
        if self.job.is_some() && self.page == Page::Create {
            form = form.push(self.task_info());
        }
        if global && !welcome && !self.demo {
            let enabled = f.check_updates;
            let label = tr!(ui_check_for_updates_at_startup);
            let switch = iced::widget::toggler(enabled)
                .label(label)
                .style(move |theme, _| {
                    iced::widget::toggler::default(
                        theme,
                        iced::widget::toggler::Status::Active {
                            is_toggled: enabled,
                        },
                    )
                });
            let updates = Control::new(
                label,
                container(switch).padding([0, 12]).center_y(40),
                Some(Msg::Edit(Change::CheckUpdates(!enabled))),
                Style::Plain,
            );
            form = form.push(panel(column![updates, self.update_panel()].spacing(8)));
        }
        form = form.push(
            row![
                action(
                    match self.page {
                        Page::Welcome => tr!(ui_get_started),
                        Page::Create => tr!(modrinth_create_instance),
                        _ => tr!(ui_save),
                    },
                    Msg::Submit,
                    true
                ),
                (!welcome).then(|| action(tr!(content_cancel), Msg::Back, false))
            ]
            .spacing(12),
        );
        if welcome {
            return page.push(form).into();
        }
        let side: Element<'_, Msg> = if global {
            panel(
                column![
                    self.avatar(&self.data.nick, 56),
                    bold(&self.data.nick, 20),
                    note(tr!(ui_active_profile)),
                    action(tr!(ui_profiles), Msg::Go(Page::Profiles), false)
                ]
                .spacing(10),
            )
        } else {
            let tip = if self.page == Page::Create {
                tr!(ui_after_creation_review_files_and)
            } else {
                tr!(ui_make_a_copy_to_change)
            };
            column![self.instance_preview(), note(tip)]
                .spacing(16)
                .into()
        };
        let side_width = (self.layout().width * 0.30).clamp(240., 328.);
        page.push(row![form, container(side).width(side_width)].spacing(20))
            .max_width(1120)
            .into()
    }
}
