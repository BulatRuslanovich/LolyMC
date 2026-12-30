use crate::{
    App, Change, Msg, Page, art,
    icons::{self, Glyph, Tint},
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
        .style(move |_, status| button_style(active, status))
}
fn nav<'a>(label: &'a str, icon: Glyph, msg: Option<Msg>, selected: bool) -> Element<'a, Msg> {
    let tint = if selected { Tint::Accent } else { Tint::Muted };
    button(
        row![icon.draw(tint, 21), text(label).size(16)]
            .spacing(12)
            .align_y(Alignment::Center),
    )
    .padding([12, 12])
    .width(Fill)
    .on_press_maybe(msg)
    .style(move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: if selected {
                Some(color!(0x342b49).into())
            } else if hovered {
                Some(PANEL.into())
            } else {
                None
            },
            text_color: if selected {
                color!(0xd8c6ff)
            } else if hovered {
                INK
            } else if status == button::Status::Disabled {
                color!(0x928fa5)
            } else {
                MUTED
            },
            border: border::rounded(10),
            ..Default::default()
        }
    })
    .into()
}
fn icon_button<'a>(
    icon: Glyph,
    label: &'a str,
    msg: Msg,
    primary: bool,
) -> button::Button<'a, Msg> {
    let tint = if primary { Tint::Ink } else { Tint::Muted };
    button(
        row![
            icon.draw(tint, 19),
            (!label.is_empty()).then(|| text(label).size(15))
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .on_press(msg)
    .padding(if label.is_empty() { [11, 12] } else { [11, 16] })
    .style(move |_, status| button_style(primary, status))
}
fn button_style(active: bool, status: button::Status) -> button::Style {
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
}
const PAGE_SIZE: usize = 24;
fn short(value: &str, max: usize) -> String {
    if value.chars().count() > max {
        format!(
            "{}…",
            value.chars().take(max - 1).collect::<String>().trim_end()
        )
    } else {
        value.to_owned()
    }
}
fn heavy<'a>(value: String, size: u32) -> iced::widget::Text<'a> {
    text(value).size(size).color(INK).font(Font {
        weight: font::Weight::Bold,
        ..Font::DEFAULT
    })
}

pub fn corners(h: u32) -> border::Radius {
    if h > 120 {
        border::radius(16)
    } else if h == 104 {
        border::top(10)
    } else {
        border::radius(7)
    }
}
pub(crate) fn scene<'a>(i: usize, h: u32) -> Element<'a, Msg> {
    image(art::scene(i, h > 120))
        .filter_method(image::FilterMethod::Nearest)
        .content_fit(iced::ContentFit::Fill)
        .width(Fill)
        .height(h)
        .border_radius(corners(h))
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
        if self.store.is_none() && !self.demo {
            return container(
                column![
                    icons::mark(52),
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
        let mut side = column![
            container(
                row![icons::mark(40), bold("LolyMC", 23)]
                    .align_y(Alignment::Center)
                    .spacing(10)
            )
            .padding([0, 8]),
            space::vertical().height(22)
        ]
        .spacing(5);
        if self.page != Page::Welcome {
            for (label, icon, page, target, demo) in [
                (
                    "Библиотека",
                    Glyph::Library,
                    Page::Library,
                    Msg::Go(Page::Library),
                    true,
                ),
                (
                    "Каталог",
                    Glyph::Catalog,
                    Page::Modrinth,
                    Msg::Go(Page::Modrinth),
                    false,
                ),
                (
                    "Пакеты",
                    Glyph::Packs,
                    Page::Packs,
                    Msg::Go(Page::Packs),
                    false,
                ),
                (
                    "Перенос",
                    Glyph::Import,
                    Page::Transfer,
                    if self.transfer.active() {
                        Msg::Go(Page::Transfer)
                    } else {
                        Msg::StartTransfer(false)
                    },
                    false,
                ),
                (
                    if self.job.is_some() {
                        "В работе…"
                    } else {
                        "Активность"
                    },
                    Glyph::Activity,
                    Page::Activity,
                    Msg::Go(Page::Activity),
                    true,
                ),
            ] {
                let active = self.page == page
                    || page == Page::Library
                        && matches!(
                            self.page,
                            Page::Details
                                | Page::Create
                                | Page::Edit
                                | Page::Worlds
                                | Page::Content
                                | Page::Diagnostics
                        );
                side = side.push(nav(
                    label,
                    icon,
                    (demo || !self.demo).then_some(target),
                    active,
                ))
            }
            side = side
                .push(space::vertical())
                .push(nav(
                    "Корзина",
                    Glyph::Trash,
                    (!self.demo).then_some(Msg::StartRelocate(true)),
                    self.page == Page::Relocate,
                ))
                .push(nav(
                    "Настройки",
                    Glyph::Settings,
                    Some(Msg::Go(Page::Settings)),
                    self.page == Page::Settings,
                ));
        } else {
            side = side
                .push(space::vertical())
                .push(note("Данные хранятся на этом компьютере"));
        }
        let sidebar = container(
            side.push(
                container(note(if self.demo {
                    "Демонстрация"
                } else {
                    env!("CARGO_PKG_VERSION")
                }))
                .padding([8, 12]),
            ),
        )
        .padding([24, 14])
        .width(202)
        .height(Fill)
        .style(|_| container::background(color!(0x181820)));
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
            Page::Transfer => self.transfer_view(),
            Page::Relocate => self.relocate_view(),
            Page::Profiles => self.profiles_view(),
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
                .padding([24, 28])
                .width(Fill)
            )
            .id("page")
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
        if self.transfer.active() {
            top = top.push(action(
                "Вернуться к переносу",
                Msg::Go(Page::Transfer),
                false,
            ));
        }
        if self.job.is_none() && self.pending_modrinth_review() {
            top = top.push(action(
                "Проверить файлы Modrinth",
                Msg::Modrinth(crate::modrinth::Action::Resume),
                true,
            ));
        }
        if self.job.is_some() && !self.running {
            top = top.push(action("Отменить", Msg::Cancel, false))
        }
        if self.same_target() && self.installer.preview.is_none() {
            top = top.push(action(
                "Журнал и диагностика",
                Msg::Go(Page::Diagnostics),
                false,
            ));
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
                    .push(
                        row![
                            input("Ник для этой сборки", &f.profile, Change::Profile),
                            pick_list(
                                self.data.profiles.as_slice(),
                                self.data.profiles.iter().find(|p| **p == f.profile),
                                |v| Msg::Edit(Change::Profile(v))
                            )
                            .placeholder("Из профилей")
                            .padding(11),
                            action(
                                "По умолчанию",
                                Msg::Edit(Change::Profile(String::new())),
                                false
                            )
                        ]
                        .spacing(8),
                    )
                    .push(note(
                        "Ник, заданный здесь, сохранится при смене активного профиля.",
                    ));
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
    pub fn visible_entries(&self) -> (Vec<usize>, usize) {
        let search = self.query.to_lowercase();
        let found: Vec<_> = self
            .data
            .instances
            .iter()
            .enumerate()
            .filter(|(_, i)| {
                (!self.favorites || i.favorite)
                    && (search.is_empty()
                        || i.name.to_lowercase().contains(&search)
                        || i.version.to_lowercase().contains(&search)
                        || i.group.to_lowercase().contains(&search)
                        || loader_label(i.loader.as_ref())
                            .to_lowercase()
                            .contains(&search))
            })
            .map(|(index, _)| index)
            .collect();
        let start = self.offset.min(found.len().saturating_sub(1)) / PAGE_SIZE * PAGE_SIZE;
        (
            found[start..(start + PAGE_SIZE).min(found.len())].to_vec(),
            found.len(),
        )
    }
    fn library(&self) -> Element<'_, Msg> {
        let header = row![
            bold("Библиотека", 29),
            space::horizontal(),
            button(
                row![
                    self.avatar(&self.data.nick, 34),
                    text(&self.data.nick).size(16),
                    Glyph::Arrow.draw(Tint::Muted, 16)
                ]
                .spacing(10)
                .align_y(Alignment::Center)
            )
            .on_press(Msg::Go(Page::Profiles))
            .padding([4, 10])
            .style(|_, status| button::Style {
                background: (status == button::Status::Hovered).then_some(PANEL.into()),
                text_color: INK,
                border: border::rounded(12),
                ..Default::default()
            })
        ]
        .align_y(Alignment::Center);
        let Some(item) = self.current() else {
            return column![
                header,
                scene(0, 220),
                bold("Создайте первую сборку", 24),
                note("Выберите версию Minecraft и загрузчик. Перед установкой можно проверить список файлов и размер загрузки."),
                row![icon_button(Glyph::Plus,"Создать сборку",Msg::Go(Page::Create),true),
                    action("Найти на диске",Msg::Rescan,false),
                    action("Из другого лаунчера",Msg::StartTransfer(false),false)
                ].spacing(10)
            ].spacing(20).into();
        };
        let open = Msg::Select(self.selected());
        let cta = if self.demo {
            icon_button(Glyph::Arrow, "Открыть сборку", open.clone(), true)
        } else if self.job.is_some() {
            icon_button(Glyph::Activity, "Активность", Msg::Go(Page::Activity), true)
        } else if self.installer.preview.is_some() && self.same_target() {
            icon_button(
                Glyph::Activity,
                "К установке",
                Msg::Go(Page::Activity),
                true,
            )
        } else if self.installed(item) {
            icon_button(Glyph::Play, "Играть", Msg::Play, true)
        } else {
            icon_button(
                Glyph::Activity,
                "Установить",
                Msg::Install(Action::Prepare),
                true,
            )
        };
        let label = if self.demo {
            "Демонстрационная сборка"
        } else if self.installed(item) {
            "Готово к запуску"
        } else {
            "Выбранная сборка"
        };
        let binding = if !item.overrides.profile.is_empty() {
            format!("    ·    {}", item.overrides.profile)
        } else {
            String::new()
        };
        let title = short(&item.name, if self.width < 1040. { 18 } else { 26 });
        let intro = column![
            text(label).size(14).color(color!(0xddcaff)),
            heavy(title, 32),
            text(format!(
                "Minecraft {}    ·    {}{}",
                short(&item.version, 15),
                short(&loader_label(item.loader.as_ref()), 20),
                binding
            ))
            .size(15)
            .color(INK),
            space::vertical().height(9),
            row![
                cta,
                (!self.demo).then(|| action("Открыть сборку", open, false))
            ]
            .spacing(10)
        ]
        .spacing(8);
        let hero = stack![
            self.cover(self.selected(), 208),
            container(intro)
                .padding([27, 26])
                .width(Fill)
                .height(208)
                .style(|_| container::background(
                    iced::gradient::Linear::new(iced::Radians(std::f32::consts::FRAC_PI_2))
                        .add_stop(0., color!(0x0d0a1a, 0.93))
                        .add_stop(0.30, color!(0x100d22, 0.77))
                        .add_stop(0.67, color!(0x130c20, 0.08))
                        .add_stop(1., color!(0x100d20, 0.07))
                )
                .border(border::rounded(16)))
        ]
        .width(Fill);
        let search = container(
            row![
                Glyph::Search.draw(Tint::Muted, 19),
                text_input(
                    if self.width < 1020. {
                        "Поиск"
                    } else {
                        "Найти сборку, версию или группу"
                    },
                    &self.query
                )
                .size(15)
                .id("library-search")
                .on_input(Msg::Search)
                .on_submit(Msg::OpenFirst)
                .padding(0)
                .style(|theme, status| text_input::Style {
                    background: Color::TRANSPARENT.into(),
                    border: border::rounded(0),
                    placeholder: MUTED,
                    value: INK,
                    ..text_input::default(theme, status)
                })
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .style(|_| container::background(PANEL).border(border::rounded(9)))
        .padding([11, 14])
        .width(Fill);
        let (found, total) = self.visible_entries();
        let start = self.offset.min(total.saturating_sub(1)) / PAGE_SIZE * PAGE_SIZE;
        let mut page = column![
            header,
            hero,
            row![
                search,
                icon_button(
                    Glyph::Star,
                    if self.width < 1090. {
                        ""
                    } else {
                        "Избранное"
                    },
                    Msg::FilterFavorites,
                    self.favorites
                ),
                row![
                    icon_button(Glyph::Grid, "", Msg::Layout(false), !self.data.compact),
                    icon_button(Glyph::List, "", Msg::Layout(true), self.data.compact)
                ]
                .spacing(3),
                icon_button(
                    Glyph::Plus,
                    if self.width < 1040. {
                        "Добавить"
                    } else {
                        "Новая сборка"
                    },
                    Msg::Go(Page::Create),
                    true
                )
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ]
        .spacing(20);
        let mut heading = row![
            bold(
                if self.favorites {
                    "Избранное"
                } else if self.query.is_empty() {
                    "Мои сборки"
                } else {
                    "Результаты"
                },
                20
            ),
            text(total.to_string()).size(16).color(MUTED),
            space::horizontal()
        ]
        .align_y(Alignment::Center)
        .spacing(10);
        if total > PAGE_SIZE {
            heading = heading.push(
                text(format!("{}–{} / {}", start + 1, start + found.len(), total))
                    .color(MUTED)
                    .size(14),
            );
            if start > 0 {
                heading = heading.push(action("Назад", Msg::LibraryPage(start - PAGE_SIZE), false));
            }
            if start + found.len() < total {
                heading = heading.push(action("Далее", Msg::LibraryPage(start + PAGE_SIZE), false));
            }
        }
        if !self.demo {
            heading = heading.push(iced::widget::tooltip(
                icon_button(Glyph::Refresh, "", Msg::Rescan, false).padding(6),
                container(note("Найти на диске  ·  F5"))
                    .padding(8)
                    .style(|_| container::background(PANEL)),
                iced::widget::tooltip::Position::Left,
            ));
        }
        page = page.push(heading);
        if found.is_empty() {
            return page
                .push(note(if self.favorites && self.query.is_empty() {
                    "Откройте сборку и нажмите «В избранное», чтобы она появилась здесь."
                } else {
                    "Нет подходящих сборок. Попробуйте другое название или снимите фильтр."
                }))
                .into();
        }
        let cols = if self.data.compact {
            1
        } else {
            (((self.width - 242.) / 222.) as usize).clamp(2, 6)
        };
        let max_chars = (((self.width - 255.) / cols as f32 - 40.) / 11.) as usize;
        let mut cards = column![].spacing(14);
        for group in found.chunks(cols) {
            let mut line = row![].spacing(14);
            for &idx in group {
                let it = &self.data.instances[idx];
                let kind = match it.loader.as_ref().map(|l| l.kind) {
                    Some(Kind::Fabric) => "Fabric",
                    Some(Kind::Quilt) => "Quilt",
                    Some(Kind::NeoForge) => "NeoForge",
                    Some(Kind::Forge) => "Forge",
                    None => "Vanilla",
                };
                let meta = text(format!("{}   ·   {}", short(&it.version, 12), kind))
                    .size(14)
                    .color(MUTED);
                let current = idx == self.selected();
                let title = heavy(
                    short(
                        &it.name,
                        if self.data.compact {
                            29
                        } else {
                            max_chars.max(12)
                        },
                    ),
                    17,
                );
                let star = it.favorite.then(|| Glyph::Star.draw(Tint::Accent, 17));
                let face: Element<'_, Msg> = if self.data.compact {
                    row![
                        container(self.cover(idx, 48)).width(92),
                        title,
                        star,
                        space::horizontal(),
                        meta,
                        Glyph::Arrow.draw(Tint::Muted, 16)
                    ]
                    .spacing(14)
                    .align_y(Alignment::Center)
                    .padding([8, 12])
                    .into()
                } else {
                    column![
                        self.cover(idx, 104),
                        container(
                            column![
                                row![title, space::horizontal(), star].align_y(Alignment::Center),
                                meta
                            ]
                            .spacing(6)
                        )
                        .padding([12, 14])
                    ]
                    .into()
                };
                line = line.push(
                    button(face)
                        .width(Fill)
                        .on_press(Msg::Select(idx))
                        .padding(2)
                        .style(move |_: &Theme, status| {
                            let hover = status == button::Status::Hovered;
                            let bg = if hover {
                                color!(0x343244)
                            } else if current {
                                color!(0x2a2539)
                            } else {
                                PANEL
                            };
                            let outline = if hover {
                                LILAC
                            } else if current {
                                color!(0x8266bf)
                            } else {
                                Color::TRANSPARENT
                            };
                            button::Style {
                                background: Some(bg.into()),
                                border: border::rounded(12).width(1.5).color(outline),
                                ..Default::default()
                            }
                        }),
                );
            }
            for _ in group.len()..cols {
                line = line.push(space::horizontal())
            }
            cards = cards.push(line)
        }
        page.push(cards).into()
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
            self.cover(selected, 168),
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
                    text_input("Найти мод", &self.mod_query)
                        .on_input(Msg::SearchMods)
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
                if name.to_lowercase().contains(&self.mod_query.to_lowercase()) {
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
        if !self.demo {
            col = col
                .push(
                    row![
                        action("Сделать копию", Msg::StartTransfer(true), false),
                        action("Переместить или удалить", Msg::StartRelocate(false), false)
                    ]
                    .spacing(10),
                )
                .push(self.cover_controls());
        }
        col.into()
    }
}
