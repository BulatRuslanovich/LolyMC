use super::*;
use iced::widget::{Column, column};

impl App {
    fn versions(&self) -> Column<'_, Msg> {
        let f = &self.form;
        let mut form = column![caption("Версия Minecraft")].spacing(10);
        let mut selection = row![input("Например, 1.21.1", &f.version, Change::Version)]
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
                    .placeholder("Из списка")
                    .width(134),
            );
        }
        if !self.demo {
            selection = if self.installer.loading {
                selection.push(note("Загрузка…"))
            } else {
                selection.push(action(
                    if self.installer.versions.is_empty() {
                        "Получить версии"
                    } else {
                        "Обновить список"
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
                    .label("Показывать снапшоты")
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
        form = form.push(caption("Загрузчик")).push(choices);
        if let Some(kind) = f.kind {
            let mut loader = row![input(
                "Версия загрузчика",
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
                    .placeholder("Из списка")
                    .width(134),
                );
            }
            if !self.demo {
                loader = if self.installer.loader_busy {
                    loader.push(note("Загрузка…"))
                } else {
                    loader.push(action(
                        "Подобрать версию",
                        Msg::Install(Action::LoaderList),
                        false,
                    ))
                }
            }
            form = form.push(loader);
            if choices.is_some() {
                form = form.push(
                    iced::widget::checkbox(self.installer.prereleases)
                        .label("Показать тестовые версии загрузчика")
                        .on_toggle(|v| Msg::Install(Action::Prereleases(v))),
                );
            }
        }

        form
    }
    fn defaults_form(&self) -> Element<'_, Msg> {
        let f = &self.form;
        let nick = field("Например, Steve", &f.profile)
            .id("profile-nick")
            .on_input(|s| Msg::Edit(Change::Profile(s)));
        let fields = column![
            caption("Игровой ник"),
            nick,
            note(if self.page == Page::Welcome {
                "От 1 до 16 символов. Подойдут латинские буквы, цифры и знак _."
            } else {
                "При смене ника меняется ID игрока. На серверах могут измениться инвентарь и права."
            }),
            space::vertical().height(2),
            caption("Папка для новых сборок"),
            row![
                input("Полный путь", &f.root, Change::Root),
                action("Выбрать", Msg::BrowseRoot, false).id("browse-root")
            ]
            .spacing(10),
        ]
        .spacing(10);
        panel(fields)
    }

    fn advanced_form(&self, global: bool) -> Element<'_, Msg> {
        let f = &self.form;
        let mut form = column![heading(Glyph::Settings, "Параметры запуска")].spacing(12);
        if !global {
            let profiles = choice(self.data.profiles.as_slice(), None::<String>, |v| {
                Msg::Edit(Change::Profile(v))
            })
            .placeholder("Из списка")
            .width(152);
            let player = row![
                input("Ник для сборки", &f.profile, Change::Profile),
                profiles,
                action("Сбросить", Msg::Edit(Change::Profile(String::new())), false)
            ]
            .spacing(8);
            form = form
                .push(note("Пустые поля наследуют общие настройки. Выбранный профиль закрепится за сборкой."))
                .push(caption("Профиль игрока"))
                .push(player);
            if self.page == Page::Create {
                form = form.push(caption("Папка данных")).push(input(
                    "По умолчанию",
                    &f.root,
                    Change::Root,
                ));
            }
        } else {
            form = form.push(caption("Лимит загрузки, КиБ/с")).push(input(
                "0 — без ограничения",
                &f.limit,
                Change::Limit,
            ));
        }
        form.push(caption("Java x64"))
            .push(
                row![
                    input("auto или путь к Java", &f.java, Change::Java),
                    action("Выбрать", Msg::BrowseJava, false).id("browse-java")
                ]
                .spacing(8),
            )
            .push(
                row![
                    column![
                        caption("Память, МиБ"),
                        input("Авто", &f.memory, Change::Memory)
                    ]
                    .spacing(8)
                    .width(138),
                    column![
                        caption("Параметры JVM"),
                        input("Например, -XX:+UseG1GC", &f.jvm, Change::Jvm)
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
            caption("Название сборки"),
            field("Например, Мой мир", &f.name)
                .id("instance-name")
                .on_input(|s| Msg::Edit(Change::Name(s))),
        ]
        .spacing(10);
        if self.page == Page::Create {
            form = form.push(self.versions());
            if self.loading.visible {
                form = form.push(note("Получаем доступные версии…"));
            }
        }
        form = form
            .push(caption("Группа"))
            .push(input("Необязательно", &f.group, Change::Group));
        panel(form)
    }

    fn instance_preview(&self) -> Element<'_, Msg> {
        let f = &self.form;
        let name = if f.name.trim().is_empty() {
            "Новая сборка"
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
                .color(MUTED)
                .wrapping(text::Wrapping::WordOrGlyph),
            row![self.avatar(nick, 28), line(nick, 14, MEDIUM, LILAC)]
                .spacing(8)
                .align_y(Alignment::Center)
        ]
        .spacing(12);
        container(column![scene, container(details).padding(14)].width(Fill))
            .padding(4)
            .style(|_| container::background(PANEL).border(border::rounded(12)))
            .into()
    }

    pub(super) fn editor(&self) -> Element<'_, Msg> {
        let f = &self.form;
        let welcome = self.page == Page::Welcome;
        let global = matches!(self.page, Page::Welcome | Page::Settings);
        let mut page = column![].spacing(if self.layout().short { 12 } else { 20 });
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
                            bold("Добро пожаловать в LolyMC", 28),
                            note("Для локального профиля не нужны регистрация и интернет.")
                        ]
                        .spacing(4)
                    ]
                    .spacing(14)
                    .align_y(Alignment::Center),
                );
        } else {
            page = page.push(bold(
                match self.page {
                    Page::Settings => "Настройки",
                    Page::Create => "Новая сборка",
                    _ => "Параметры сборки",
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
            // The native switch handles pointer events only. Use Control for
            // both pointer and keyboard activation, and the switch for drawing.
            use iced::widget::toggler;
            let is_toggled = !f.reduced_motion;
            let label = "Анимации интерфейса";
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
            "Скрыть дополнительные параметры"
        } else {
            "Дополнительные параметры"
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
        form = form.push(
            row![
                action(
                    match self.page {
                        Page::Welcome => "Начать",
                        Page::Create => "Создать сборку",
                        _ => "Сохранить",
                    },
                    Msg::Submit,
                    true
                ),
                (!welcome).then(|| action("Отмена", Msg::Back, false))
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
                    note("Активный профиль"),
                    action("Профили", Msg::Go(Page::Profiles), false)
                ]
                .spacing(10),
            )
        } else {
            let tip = if self.page == Page::Create {
                "После создания вы увидите размер загрузки и сможете проверить файлы перед установкой."
            } else {
                "Для смены версии игры или загрузчика создайте копию сборки."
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
