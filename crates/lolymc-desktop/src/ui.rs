use crate::{
    App, Change, Msg, Page, art,
    installer::{Action, size},
};
use iced::{
    Alignment, Color, Element, Fill, Font, Theme, border, color, font,
    widget::{
        button, column, container, image, pick_list, row, scrollable, space, stack, text,
        text_input,
    },
};
use lolymc_core::loader::{Kind, Loader};
fn loader_label(value: Option<&Loader>) -> String {
    value
        .map(ToString::to_string)
        .unwrap_or_else(|| "Vanilla".into())
}
pub(crate) const INK: Color = color!(0xf5f3fc);
pub(crate) const MUTED: Color = color!(0xb2afc5);
pub(crate) const LILAC: Color = color!(0xc2a5ff);
pub(crate) const PANEL: Color = color!(0x22212e);
pub(crate) const BASE: Color = color!(0x111117);

pub(crate) fn bold<'a>(s: &'a str, n: u32) -> iced::widget::Text<'a> {
    text(s)
        .size(n)
        .font(Font {
            weight: font::Weight::Bold,
            ..Font::DEFAULT
        })
        .color(INK)
}
pub(crate) fn note(s: &str) -> iced::widget::Text<'_> {
    text(s).size(14).color(MUTED)
}
pub(crate) fn action(label: &str, msg: Msg, active: bool) -> button::Button<'_, Msg> {
    button(text(label).size(15))
        .padding([11, 16])
        .on_press(msg)
        .style(move |_, status| {
            let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let bg = match (active, hover) {
                (true, true) => color!(0xdac6ff),
                (true, false) => LILAC,
                (false, true) => color!(0x39364a),
                _ => PANEL,
            };
            button::Style {
                background: Some(bg.into()),
                text_color: if active { BASE } else { INK },
                border: border::rounded(9),
                ..Default::default()
            }
        })
}
fn scene<'a>(i: usize, h: u32) -> Element<'a, Msg> {
    image(art::scene(i, h > 120))
        .filter_method(image::FilterMethod::Nearest)
        .content_fit(iced::ContentFit::Fill)
        .width(Fill)
        .height(h)
        .into()
}
pub(crate) fn input<'a>(hint: &str, value: &str, change: fn(String) -> Change) -> Element<'a, Msg> {
    text_input(hint, value)
        .on_input(move |value| Msg::Edit(change(value)))
        .padding(12)
        .into()
}
impl App {
    pub fn shell(&self) -> Element<'_, Msg> {
        let mut side = column![
            row![text("◆").color(LILAC).size(24), bold("LolyMC", 23)].spacing(10),
            space::vertical().height(22)
        ]
        .spacing(9);
        if self.store.is_none() && !self.demo {
            return container(
                column![
                    bold("Не удалось открыть библиотеку", 28),
                    text(&self.storage_error).color(color!(0xffb388)),
                    note("Закройте другой экземпляр LolyMC и проверьте доступ к папке данных.")
                ]
                .spacing(18),
            )
            .padding(40)
            .width(Fill)
            .height(Fill)
            .style(|_| container::background(BASE))
            .into();
        }
        if self.page != Page::Welcome {
            for (label, page) in [
                ("Библиотека", Page::Library),
                (
                    if self.job.is_some() {
                        "В работе…"
                    } else {
                        "Активность"
                    },
                    Page::Activity,
                ),
                ("Настройки", Page::Settings),
            ] {
                side = side.push(action(label, Msg::Go(page), self.page == page).width(Fill))
            }
            if !self.demo {
                side = side.push(action("Modrinth", Msg::Go(Page::Modrinth), self.page == Page::Modrinth).width(Fill)).push(
                    action(
                        "Импорт и экспорт",
                        Msg::Go(Page::Packs),
                        self.page == Page::Packs,
                    )
                    .width(Fill),
                );
            }
            side = side
                .push(space::vertical())
                .push(note("Локальный профиль"))
                .push(
                    pick_list(
                        self.data.profiles.as_slice(),
                        Some(&self.data.nick),
                        Msg::SwitchProfile,
                    )
                    .width(Fill)
                    .padding(10),
                );
        } else {
            side = side
                .push(space::vertical())
                .push(note("Данные хранятся на этом компьютере"));
        }
        let sidebar = container(side.push(note(if self.demo {
            "Демонстрация"
        } else {
            env!("CARGO_PKG_VERSION")
        })))
        .padding([30, 18])
        .width(200)
        .height(Fill)
        .style(|_| container::background(color!(0x191922)));
        let content = match self.page {
            Page::Library => self.library(),
            Page::Create | Page::Edit | Page::Settings | Page::Welcome => self.editor(),
            Page::Details => self.details(),
            Page::Activity => self.activity(),
            Page::Worlds => self.worlds_view(),
            Page::Diagnostics => self.diagnostics_view(),
            Page::Content => self.content_view(),
            Page::Modrinth => self.modrinth_view(),
            Page::Packs => self.packs_view(),
        };
        container(row![
            sidebar,
            scrollable(
                container(
                    column![
                        (!self.storage_error.is_empty())
                            .then(|| text(&self.storage_error).color(color!(0xffb388))),
                        content
                    ]
                    .spacing(12)
                )
                .padding(30)
                .width(Fill)
            )
            .height(Fill)
            .width(Fill)
        ])
        .height(Fill)
        .width(Fill)
        .style(|_| container::background(BASE))
        .into()
    }
    fn activity(&self) -> Element<'_, Msg> {
        let mut top = column![
            bold("Активность", 29),
            text(if self.status.is_empty() {
                "Здесь появятся загрузки и журнал игры"
            } else {
                &self.status
            })
        ]
        .spacing(16);
        if let Some(value) = self.progress {
            top = top.push(iced::widget::progress_bar(0.0..=1., value))
        }
        if !self.installer.transfer.is_empty() {
            top = top.push(note(&self.installer.transfer));
        }
        if let Some(plan) = &self.installer.preview {
            let count = plan.files().len();
            let vm = match &plan.existing_java {
                Some(path) => format!("Java {}    ·    {}", plan.java_major, path.display()),
                None => format!(
                    "Установить Eclipse Temurin {} x64 из Adoptium в папку данных",
                    plan.java_major
                ),
            };
            top = top
                .push(bold("Minecraft Java Edition", 21))
                .push(text(format!(
                    "{}    ·    Minecraft {}    ·    {} файлов    ·    {}",
                    loader_label(plan.loader()),
                    plan.id(),
                    count,
                    size(plan.bytes())
                )))
                .push(text(vm).color(MUTED))
                .push(
                    text(plan.root().display().to_string())
                        .size(14)
                        .color(MUTED),
                );
            let tools = plan.processors();
            if !tools.is_empty() {
                top = top
                    .push(
                        text("После подтверждения запустятся инструменты загрузчика на Java.")
                            .color(color!(0xffce98)),
                    )
                    .push(text(tools.join("   →   ")).size(14).color(MUTED));
            }
            if self.same_target() {
                top = top.push(
                    row![
                        action(
                            if count > 0 {
                                "Скачать и установить"
                            } else if !tools.is_empty() {
                                "Установить загрузчик"
                            } else if plan.needs_java() {
                                "Установить Java"
                            } else {
                                "Завершить проверку"
                            },
                            Msg::Install(Action::Apply),
                            true
                        ),
                        action("Отмена", Msg::Install(Action::Dismiss), false)
                    ]
                    .spacing(10),
                )
            } else {
                top = top
                    .push(note(
                        "Сборка или параметры изменились. Подготовьте установку заново.",
                    ))
                    .push(action("К сборке", Msg::Install(Action::Dismiss), false));
            }
            if count > 0 {
                const PAGE: usize = 25;
                let from = self.installer.offset.min(count - 1);
                let to = (from + PAGE).min(count);
                let mut controls = row![text(format!(
                    "Недостающие или повреждённые файлы   {}–{} / {}",
                    from + 1,
                    to,
                    count
                ))]
                .align_y(Alignment::Center)
                .spacing(8);
                if from > 0 {
                    controls = controls.push(action(
                        "Назад",
                        Msg::Install(Action::Files(from.saturating_sub(PAGE))),
                        false,
                    ))
                }
                if to < count {
                    controls =
                        controls.push(action("Далее", Msg::Install(Action::Files(to)), false))
                }
                top = top.push(controls);
                for file in &plan.files()[from..to] {
                    top = top.push(
                        row![note(&file.path).width(Fill), text(size(file.size)).size(14)]
                            .spacing(12),
                    );
                }
            } else {
                top = top.push(note("Все необходимые файлы уже на диске."));
            }
        } else if self.job.is_none() && self.installer.target.is_some() {
            if self.same_target() {
                let mut controls =
                    row![action("К сборке", Msg::Go(Page::Details), false)].spacing(10);
                if self.installer.complete {
                    controls = controls.push(action("Играть", Msg::Play, true))
                } else {
                    controls = controls.push(action(
                        "Проверить файлы",
                        Msg::Install(Action::Prepare),
                        false,
                    ))
                }
                top = top.push(controls);
            } else if let Some(index) = self.data.instances.iter().position(|it| {
                self.installer
                    .target
                    .as_ref()
                    .is_some_and(|t| t.id == it.id)
            }) {
                top = top.push(action("Открыть сборку", Msg::Select(index), false))
            }
        }
        if self.job.is_some() && !self.running {
            top = top.push(action("Отменить", Msg::Cancel, false))
        }
        if self.same_target() && self.installer.preview.is_none() {
            top = top.push(action("Журнал и диагностика", Msg::Go(Page::Diagnostics), false));
        }
        if !self.logs.is_empty() {
            let mut lines = column![].spacing(4);
            for line in self.logs.iter().rev() {
                lines = lines.push(text(line).font(Font::MONOSPACE).size(13).color(MUTED));
            }
            top = top
                .push(bold("Журнал запуска", 18))
                .push(scrollable(lines).height(380));
        }
        top.push(action("К библиотеке", Msg::Go(Page::Library), false))
            .into()
    }
    fn editor(&self) -> Element<'_, Msg> {
        let f = &self.form;
        let global = matches!(self.page, Page::Welcome | Page::Settings);
        let mut form = column![].spacing(13).max_width(730);
        if global {
            if self.page == Page::Welcome {
                form = form
                    .push(scene(0, 148))
                    .push(bold("Добро пожаловать в LolyMC", 30))
                    .push(note(
                        "Создайте локальный профиль. Регистрация и интернет не нужны.",
                    ));
            } else {
                form = form.push(bold("Настройки", 29))
            }
            form=form.push(text("Игровой ник"))
             .push(input("Например, Steve",&f.profile,Change::Profile))
             .push(note("Новый ник создаёт отдельный профиль. На серверах у него могут быть другие права и инвентарь."))
             .push(text("Папка для новых сборок"))
             .push(row![input("Полный путь",&f.root,Change::Root),action("Выбрать",Msg::BrowseRoot,false)].spacing(8));
        } else {
            form = form
                .push(bold(
                    if self.page == Page::Create {
                        "Новая сборка"
                    } else {
                        "Параметры сборки"
                    },
                    29,
                ))
                .push(text("Название"))
                .push(input("Например, Мой мир", &f.name, Change::Name));
            if self.page == Page::Create {
                form = form.push(text("Версия Minecraft"));
                let mut selection = row![input(
                    "Введите версию, например 1.21.1",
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
                        pick_list(opts, None::<String>, |v| Msg::Edit(Change::Version(v)))
                            .placeholder("Из списка")
                            .padding(11),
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
                let choose = |kind| Msg::Edit(Change::Loader(kind));
                form = form.push(text("Загрузчик")).push(
                    row![
                        action("Vanilla", choose(None), f.kind.is_none()),
                        action(
                            "Fabric",
                            choose(Some(Kind::Fabric)),
                            f.kind == Some(Kind::Fabric)
                        ),
                        action(
                            "Quilt",
                            choose(Some(Kind::Quilt)),
                            f.kind == Some(Kind::Quilt)
                        ),
                        action(
                            "NeoForge",
                            choose(Some(Kind::NeoForge)),
                            f.kind == Some(Kind::NeoForge)
                        ),
                        action(
                            "Forge",
                            choose(Some(Kind::Forge)),
                            f.kind == Some(Kind::Forge)
                        )
                    ]
                    .spacing(8),
                );
                if let Some(kind) = f.kind {
                    let mut loader = row![input(
                        "Точная версия загрузчика",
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
                            pick_list(list, None::<String>, |v| {
                                Msg::Edit(Change::LoaderVersion(v))
                            })
                            .placeholder("Из списка")
                            .padding(11),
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
            }
            form = form.push(input("Группа (необязательно)", &f.group, Change::Group));
        }
        form = form.push(action(
            if f.advanced {
                "Скрыть дополнительные параметры"
            } else {
                "Дополнительные параметры"
            },
            Msg::Edit(Change::Advanced),
            false,
        ));
        if f.advanced {
            if !global {
                form = form
                    .push(note(
                        "Оставьте поле пустым, чтобы использовать общие настройки.",
                    ))
                    .push(input("Ник для этой сборки", &f.profile, Change::Profile));
                if self.page == Page::Create {
                    form = form.push(
                        row![
                            input("Другая папка данных", &f.root, Change::Root),
                            action("Выбрать", Msg::BrowseRoot, false)
                        ]
                        .spacing(8),
                    )
                }
            }
            if global {
                form = form.push(text("Скорость загрузки, КиБ/с")).push(input(
                    "0 — без ограничения",
                    &f.limit,
                    Change::Limit,
                ));
            }
            form = form
                .push(text("Java x64"))
                .push(
                    row![
                        input("auto или путь к Java", &f.java, Change::Java),
                        action("Выбрать", Msg::BrowseJava, false)
                    ]
                    .spacing(8),
                )
                .push(text("Оперативная память, МиБ"))
                .push(input("По умолчанию", &f.memory, Change::Memory))
                .push(text("Параметры JVM"))
                .push(input("Например, -XX:+UseG1GC", &f.jvm, Change::Jvm));
        }
        let mut actions = row![action(
            match self.page {
                Page::Welcome => "Начать",
                Page::Create => "Создать сборку",
                _ => "Сохранить",
            },
            Msg::Submit,
            true
        )]
        .spacing(12);
        if self.page != Page::Welcome {
            actions = actions.push(action(
                "Отмена",
                Msg::Go(if self.page == Page::Edit {
                    Page::Details
                } else {
                    Page::Library
                }),
                false,
            ));
        }
        form.push(actions).into()
    }
    fn library(&self) -> Element<'_, Msg> {
        if self.data.instances.is_empty() {
            return column![
                bold("Библиотека", 28),
                scene(0, 208),
                bold("Добавьте первую сборку", 24),
                note("Выберите версию Minecraft, проверьте размер загрузки и установите игру."),
                row![
                    action("Создать сборку", Msg::Go(Page::Create), true),
                    action("Настройки запуска", Msg::Go(Page::Settings), false)
                ]
                .spacing(10)
            ]
            .spacing(20)
            .into();
        }
        let item = &self.data.instances[self.selected()];
        let cta = if self.demo {
            action("Открыть сборку", Msg::Select(self.selected()), true)
        } else if self.job.is_some() {
            action("Активность", Msg::Go(Page::Activity), true)
        } else if self.installer.preview.is_some() && self.same_target() {
            action("К установке", Msg::Go(Page::Activity), true)
        } else if self.installed(item) {
            action("Играть", Msg::Play, true)
        } else {
            action("Установить", Msg::Install(Action::Prepare), true)
        };
        let hero = stack![
            scene(self.selected(), 208),
            container(
                column![
                    text(if self.demo {
                        "ДЕМО-СБОРКА".to_string()
                    } else {
                        loader_label(item.loader.as_ref()).to_uppercase()
                    })
                    .size(13)
                    .color(LILAC),
                    bold(&item.name, 31),
                    text(format!(
                        "Minecraft  {}    /    {}",
                        item.version,
                        if self.demo {
                            "Демо".to_string()
                        } else {
                            item.settings(&self.data.defaults()).nick
                        }
                    ))
                    .size(15),
                    space::vertical().height(4),
                    cta
                ]
                .spacing(9)
            )
            .padding(24)
        ]
        .width(Fill);
        let mut page = column![
            row![
                bold("Библиотека", 28),
                space::horizontal(),
                action("Найти на диске", Msg::Rescan, false),
                space::horizontal().width(10),
                action("+   Добавить сборку", Msg::Go(Page::Create), true)
            ]
            .align_y(Alignment::Center),
            hero,
            row![
                text_input("Поиск по названию или версии", &self.query)
                    .on_input(Msg::Search)
                    .padding(11)
                    .width(Fill),
                action("Избранное", Msg::FilterFavorites, self.favorites),
                action("Сетка", Msg::Layout(false), !self.data.compact),
                action("Список", Msg::Layout(true), self.data.compact)
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        ]
        .spacing(20);
        let search = self.query.to_lowercase();
        let found: Vec<_> = self
            .data
            .instances
            .iter()
            .enumerate()
            .filter(|(_, i)| {
                (!self.favorites || i.favorite)
                    && (i.name.to_lowercase().contains(&search)
                        || i.version.to_lowercase().contains(&search)
                        || i.group.to_lowercase().contains(&search)
                        || loader_label(i.loader.as_ref())
                            .to_lowercase()
                            .contains(&search))
            })
            .collect();
        if found.is_empty() {
            page = page.push(note(
                "Таких сборок нет. Попробуйте другую версию или название.",
            ))
        }
        for group in found.chunks(if self.data.compact { 1 } else { 4 }) {
            let mut line = row![].spacing(16);
            for &(idx, it) in group {
                let meta = text(format!(
                    "{}    /    {}",
                    it.version,
                    if self.demo {
                        "Демо"
                    } else if it.favorite {
                        "★"
                    } else if !it.group.is_empty() {
                        it.group.as_str()
                    } else {
                        match it.loader.as_ref().map(|l| l.kind) {
                            Some(Kind::Fabric) => "Fabric",
                            Some(Kind::Quilt) => "Quilt",
                            Some(Kind::NeoForge) => "NeoForge",
                            Some(Kind::Forge) => "Forge",
                            None => "Vanilla",
                        }
                    }
                ))
                .size(14)
                .color(MUTED);
                let face: Element<'_, Msg> = if self.data.compact {
                    row![
                        container(scene(idx, 48)).width(92),
                        bold(&it.name, 17),
                        space::horizontal(),
                        meta
                    ]
                    .spacing(16)
                    .align_y(Alignment::Center)
                    .padding(10)
                    .into()
                } else {
                    column![
                        scene(idx, 104),
                        container(column![bold(&it.name, 18), meta].spacing(6)).padding(14)
                    ]
                    .into()
                };
                line = line.push(
                    button(face)
                        .width(Fill)
                        .on_press(Msg::Select(idx))
                        .padding(0)
                        .style(move |_: &Theme, status| {
                            let bg = if status == button::Status::Hovered {
                                color!(0x343244)
                            } else {
                                PANEL
                            };
                            button::Style {
                                background: Some(bg.into()),
                                border: border::rounded(8),
                                ..Default::default()
                            }
                        }),
                );
            }
            if !self.data.compact {
                for _ in group.len()..4 {
                    line = line.push(space::horizontal())
                }
            }
            page = page.push(line)
        }
        page.into()
    }
    fn details(&self) -> Element<'_, Msg> {
        let Some(it) = self.current() else {
            return self.library();
        };
        let selected = self.selected();
        let mut col = column![
            row![
                action("Назад", Msg::Go(Page::Library), false),
                space::horizontal(),
                action(
                    if it.favorite {
                        "В избранном"
                    } else {
                        "В избранное"
                    },
                    Msg::Favorite,
                    it.favorite
                ),
                action("Параметры", Msg::Go(Page::Edit), false)
            ]
            .spacing(10),
            scene(selected, 168),
            bold(&it.name, 30),
            text(format!(
                "Minecraft  {}    /    {}",
                it.version,
                loader_label(it.loader.as_ref())
            ))
        ]
        .spacing(16);
        if self.demo {
            col = col
                .push(note(
                    "Демонстрационные данные. Для игры откройте обычный режим.",
                ))
                .push(
                    text_input("Найти мод", &self.query)
                        .on_input(Msg::Search)
                        .padding(12),
                );
            let mods: &[&str] = match it.id.as_str() {
                "demo-0" => &["Sodium", "Iris", "Mod Menu", "Lithium"],
                "demo-1" => &["Create", "Flywheel", "JEI"],
                "demo-2" => &["Biomes O’ Plenty", "JourneyMap"],
                "demo-3" => &["Xaero’s Minimap", "AppleSkin"],
                _ => &[],
            };
            let mut count = 0;
            for name in mods {
                if name.to_lowercase().contains(&self.query.to_lowercase()) {
                    col = col.push(text(*name));
                    count += 1
                }
            }
            if count == 0 {
                col = col.push(note("Моды не найдены"))
            }
        } else {
            let settings = it.settings(&self.data.defaults());
            col = col.push(
                text(format!(
                    "{}    /    {} МиБ    /    Java {}",
                    settings.nick, settings.memory_mib, settings.java
                ))
                .color(MUTED),
            );
            if self.job.is_some() {
                col = col.push(action("Активность", Msg::Go(Page::Activity), true))
            } else {
                if self.installer.preview.is_some() && self.same_target() {
                    col = col.push(action("К установке", Msg::Go(Page::Activity), true));
                } else if self.installed(it) {
                    col = col.push(
                        row![
                            action("Играть", Msg::Play, true),
                            action(
                                "Проверить и восстановить",
                                Msg::Install(Action::Prepare),
                                false
                            )
                        ]
                        .spacing(10),
                    );
                } else {
                    if it.loader.as_ref().is_some_and(|l| l.kind.has_processors()) {
                        col=col.push(note("Для проверки понадобится архив установщика из репозитория загрузчика. Инструменты Java запустятся только после подтверждения."));
                    }
                    col=col.push(note("Сначала проверим файлы и подберём Java. Перед загрузкой вы увидите размер и список изменений."))
                        .push(action("Подготовить установку",Msg::Install(Action::Prepare),true));
                }
            }
        }
        if !self.demo {
            col = col.push(
                row![
                    action("Моды и ресурсы", Msg::Go(Page::Content), false),
                    action("Миры и снимки", Msg::Go(Page::Worlds), false),
                    action("Журнал", Msg::Go(Page::Diagnostics), false),
                    action("Импорт и экспорт", Msg::Go(Page::Packs), false)
                ]
                .spacing(10),
            )
        }
        col.into()
    }
}
