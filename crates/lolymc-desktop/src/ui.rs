use crate::{
    App, Change, Msg, Page, artwork,
    control::{Control, PanelFade, Style},
    icons::{self, Glyph, Tint},
    installer::{Action, Job, Primary, size},
    library::PAGE_SIZE,
};
use iced::{
    Alignment, Color, Element, Fill, Font, Length, border, color, font,
    widget::{column, container, pick_list, row, scrollable, space, stack, text, text_input},
};
use lolymc_core::loader::{Kind, Loader};
use lolymc_runtime::storage::Entry;

pub fn loader_label(value: Option<&Loader>) -> String {
    value
        .map(ToString::to_string)
        .unwrap_or_else(|| "Vanilla".into())
}
pub const REGULAR: Font = Font::with_name("Inter Variable");
pub const MEDIUM: Font = Font {
    weight: font::Weight::Medium,
    ..REGULAR
};
pub const SEMIBOLD: Font = Font {
    weight: font::Weight::Semibold,
    ..REGULAR
};
pub const INK: Color = color!(0xf6f5fc);
pub const MUTED: Color = color!(0xb7b6c8);
pub const LILAC: Color = color!(0xc6aaff);
pub const OUTLINE: Color = color!(0x747288);
pub const PANEL: Color = color!(0x20202b);
pub const BASE: Color = color!(0x0f0f15);
const GREEN: Color = color!(0x83e4bb);
const WARN: Color = color!(0xffbd9c);

pub fn bold(s: &str, n: u32) -> iced::widget::Text<'_> {
    text(s)
        .size(n)
        .font(SEMIBOLD)
        .color(INK)
        .wrapping(text::Wrapping::WordOrGlyph)
}
pub fn note(s: &str) -> iced::widget::Text<'_> {
    text(s)
        .size(14)
        .color(MUTED)
        .wrapping(text::Wrapping::WordOrGlyph)
}
pub use crate::label::line;
pub fn summary(s: &str) -> Element<'_, Msg> {
    container(note(s).line_height(iced::Pixels(19.)))
        .height(38)
        .width(Fill)
        .clip(true)
        .into()
}

pub fn action(label: &str, msg: Msg, active: bool) -> Control<'_> {
    Control::new(
        label,
        container(text(label).size(15).font(MEDIUM))
            .padding([0, 16])
            .center_y(40),
        Some(msg),
        Style::Action(active),
    )
}
fn icon_button(icon: Glyph, label: &str, msg: Msg, style: Style) -> Control<'_> {
    let tint = match style {
        Style::Action(true) => Tint::Ink,
        Style::Switch(true) | Style::Link => Tint::Accent,
        _ => Tint::Muted,
    };
    let face = row![icon.draw(tint, 20), text(label).size(15).font(MEDIUM)]
        .spacing(8)
        .align_y(Alignment::Center);
    Control::new(
        label,
        container(face).padding([0, 16]).center_y(40),
        Some(msg),
        style,
    )
}
fn square(icon: Glyph, label: &str, msg: Msg, selected: bool) -> Control<'_> {
    let tint = if selected { Tint::Accent } else { Tint::Muted };
    Control::new(
        label,
        container(icon.draw(tint, 20)).center(40),
        Some(msg),
        Style::Switch(selected),
    )
    .tip()
}
pub fn input<'a>(hint: &str, value: &str, change: fn(String) -> Change) -> Element<'a, Msg> {
    text_input(hint, value)
        .on_input(move |value| Msg::Edit(change(value)))
        .padding(10)
        .into()
}

pub fn skeleton<'a>(rows: usize) -> Element<'a, Msg> {
    let block = |w: Length, h| {
        container(space::horizontal())
            .width(w)
            .height(h)
            .style(|_| container::background(color!(0x333340)).border(border::rounded(8)))
    };
    let mut group = column![].spacing(12);
    for _ in 0..rows {
        group = group.push(
            container(
                row![
                    block(40.into(), 40),
                    column![
                        block(200.into(), 16),
                        block(Fill, 14),
                        block(320.into(), 14)
                    ]
                    .spacing(8)
                ]
                .spacing(16)
                .align_y(Alignment::Center),
            )
            .padding(16)
            .width(Fill)
            .style(|_| container::background(PANEL).border(border::rounded(12))),
        );
    }
    group.into()
}

impl App {
    fn nav(
        &self,
        label: &str,
        icon: Glyph,
        page: Page,
        target: Msg,
        demo: bool,
    ) -> Element<'_, Msg> {
        let rail = self.layout().rail;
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
        let busy = page == Page::Activity && self.job.is_some();
        let symbol = icon.draw(
            if active || busy {
                Tint::Accent
            } else {
                Tint::Muted
            },
            20,
        );
        let count = || {
            container(text("1").size(13).font(SEMIBOLD).color(BASE))
                .center(18)
                .style(|_| container::background(LILAC).border(border::rounded(8)))
        };
        let face: Element<'_, Msg> = if rail {
            let mut item = stack![container(symbol).center(48)];
            if busy {
                item = item.push(container(count()).align_right(48));
            }
            item.into()
        } else {
            container(
                row![
                    symbol,
                    text(label.to_owned()).size(15).font(MEDIUM).width(Fill),
                    busy.then(count)
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .padding([0, 12])
            .center_y(44)
            .width(Fill)
            .into()
        };
        let name = if busy {
            format!("{label} · 1")
        } else {
            label.into()
        };
        let nav = Control::new(
            &name,
            face,
            (demo || !self.demo).then_some(target),
            Style::Nav(active),
        );
        if rail { nav.tip().into() } else { nav.into() }
    }
    pub fn shell(&self) -> Element<'_, Msg> {
        if self.store.is_none() && !self.demo {
            return container(
                column![
                    icons::mark(52),
                    bold("Не удалось открыть библиотеку", 28),
                    text(&self.storage_error).color(WARN),
                    note("Закройте другой экземпляр LolyMC и проверьте доступ к папке данных.")
                ]
                .spacing(16),
            )
            .padding(40)
            .width(Fill)
            .height(Fill)
            .style(|_| container::background(BASE))
            .into();
        }
        let layout = self.layout();
        let rail = layout.rail;
        let logo = row![icons::mark(36), (!rail).then(|| bold("LolyMC", 22))]
            .align_y(Alignment::Center)
            .spacing(8);
        let mut side = column![
            container(logo).padding([0, if rail { 6 } else { 10 }]),
            space::vertical().height(20)
        ]
        .spacing(4);
        if self.page != Page::Welcome {
            side = side
                .push(self.nav(
                    "Библиотека",
                    Glyph::Library,
                    Page::Library,
                    Msg::Go(Page::Library),
                    true,
                ))
                .push(self.nav(
                    "Каталог",
                    Glyph::Catalog,
                    Page::Modrinth,
                    Msg::Go(Page::Modrinth),
                    false,
                ))
                .push(self.nav(
                    "Пакеты",
                    Glyph::Packs,
                    Page::Packs,
                    Msg::Go(Page::Packs),
                    false,
                ))
                .push(container(iced::widget::rule::horizontal(1)).padding(12))
                .push(self.nav(
                    "Перенос",
                    Glyph::Import,
                    Page::Transfer,
                    if self.transfer.active() {
                        Msg::Go(Page::Transfer)
                    } else {
                        Msg::StartTransfer(false)
                    },
                    false,
                ))
                .push(self.nav(
                    "Активность",
                    Glyph::Activity,
                    Page::Activity,
                    Msg::Go(Page::Activity),
                    true,
                ))
                .push(space::vertical())
                .push(self.nav(
                    "Корзина",
                    Glyph::Trash,
                    Page::Relocate,
                    Msg::StartRelocate(true),
                    false,
                ))
                .push(self.nav(
                    "Настройки",
                    Glyph::Settings,
                    Page::Settings,
                    Msg::Go(Page::Settings),
                    true,
                ));
            if !rail {
                side = side.push(
                    container(note(if self.demo {
                        "Демонстрация"
                    } else {
                        env!("CARGO_PKG_VERSION")
                    }))
                    .padding([8, 12]),
                );
            }
        }
        let sidebar = container(side)
            .padding([24, if rail { 8 } else { 12 }])
            .width(layout.sidebar)
            .height(Fill)
            .style(|_| container::background(color!(0x15151d)));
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
        let page = column![
            (!self.storage_error.is_empty()).then(|| text(&self.storage_error).color(WARN)),
            content
        ]
        .spacing(12)
        .max_width(1440)
        .width(Fill);
        let area = scrollable(
            container(page)
                .padding([if layout.short { 16 } else { 24 }, layout.gutter as u16])
                .center_x(Fill),
        )
        .id("page")
        .on_scroll(|v| Msg::Scrolled(v.absolute_offset().y))
        .height(Fill)
        .width(Fill);
        let area = stack![area, Element::new(PanelFade(self.screen()))];
        container(row![sidebar, area])
            .width(Fill)
            .height(Fill)
            .style(|_| container::background(BASE))
            .into()
    }
    pub fn task_info(&self) -> Element<'_, Msg> {
        let mut info = column![
            row![
                text(&self.status).width(Fill),
                note(&self.installer.speed),
                self.can_cancel()
                    .then(|| action("Отменить", Msg::Cancel, false))
            ]
            .spacing(12)
            .align_y(Alignment::Center)
        ]
        .spacing(8);
        if let Some(value) = self.progress {
            info = info.push(iced::widget::progress_bar(0.0..=1., value).girth(6));
        }
        if !self.installer.transfer.is_empty() {
            info = info.push(line(&self.installer.transfer, 14, REGULAR, MUTED));
        }
        info.into()
    }
    fn activity(&self) -> Element<'_, Msg> {
        let mut top = column![bold("Активность", 28)].spacing(16);
        if let Some(instance) = self
            .installer
            .target
            .as_ref()
            .and_then(|target| self.data.instances.iter().find(|it| it.id == target.id))
        {
            top = top.push(bold(&instance.name, 20));
        }
        if self.job.is_some() {
            top = top.push(self.task_info());
        } else if self.status.is_empty() {
            top = top.push(note("Здесь появятся загрузки и журнал игры"));
        } else {
            top = top.push(text(&self.status));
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
                if self
                    .current()
                    .is_some_and(|it| matches!(self.primary(it), Primary::Play | Primary::Retry))
                {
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
        if self.same_target() && self.installer.preview.is_none() {
            top = top.push(action(
                "Журнал и диагностика",
                Msg::Go(Page::Diagnostics),
                false,
            ));
        }
        if !self.logs.is_empty() {
            let mut lines = column![].spacing(4);
            for line in self.logs.iter().rev().take(100) {
                lines = lines.push(text(line).font(Font::MONOSPACE).size(13).color(MUTED));
            }
            top = top
                .push(bold(
                    if self.logs.len() > 100 {
                        "Журнал запуска · последние 100 строк"
                    } else {
                        "Журнал запуска"
                    },
                    18,
                ))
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
                    .push(artwork::cover(0, None, 148))
                    .push(bold("Добро пожаловать в LolyMC", 30))
                    .push(note(
                        "Создайте локальный профиль. Регистрация и интернет не нужны.",
                    ));
            } else {
                form = form.push(bold("Настройки", 28))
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
        if global {
            form = form.push(action(
                if f.reduced_motion {
                    "Анимации выключены"
                } else {
                    "Анимации включены"
                },
                Msg::Edit(Change::Motion(f.reduced_motion)),
                !f.reduced_motion,
            ));
        }
        if self.loading.visible && self.page == Page::Create {
            form = form.push(skeleton(1));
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
            actions = actions.push(action("Отмена", Msg::Back, false));
        }
        if self.job.is_some() && self.page == Page::Create {
            form = form.push(self.task_info());
        }
        form.push(actions).into()
    }
    fn header(&self, populated: bool) -> Element<'_, Msg> {
        let profile = Control::new(
            "Профили",
            container(
                row![
                    self.avatar(&self.data.nick, 32),
                    text(&self.data.nick).font(MEDIUM).size(15),
                    Glyph::Arrow.draw(Tint::Muted, 16)
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([0, 8])
            .center_y(40),
            Some(Msg::Go(Page::Profiles)),
            Style::Plain,
        )
        .id("profile")
        .tip();
        row![
            bold("Библиотека", 28),
            (self.library.scanning && self.loading.visible).then(|| note("Проверка…")),
            space::horizontal(),
            (populated && !self.demo).then(|| icon_button(
                Glyph::Import,
                "Импорт",
                Msg::Go(Page::Packs),
                Style::Plain
            )),
            populated.then(|| icon_button(
                Glyph::Plus,
                "Новая сборка",
                Msg::Go(Page::Create),
                Style::Action(false)
            )
            .id("new-instance")),
            profile
        ]
        .align_y(Alignment::Center)
        .spacing(12)
        .into()
    }
    fn library(&self) -> Element<'_, Msg> {
        let layout = self.layout();
        let mut page = column![self.header(self.current().is_some())].spacing(if layout.short {
            16
        } else {
            24
        });
        let Some(item) = self.current() else {
            return page.push(artwork::cover(0,None,if layout.short{176}else{232}))
                .push(column![bold("Создайте первую сборку",24),note("Выберите версию Minecraft и загрузчик. Перед установкой вы увидите размер загрузки.")].spacing(8))
                .push(row![
                    icon_button(Glyph::Plus,"Создать сборку",Msg::Go(Page::Create),Style::Action(true)).id("new-instance"),
                    icon_button(Glyph::Packs,"Импорт пакета",Msg::Go(Page::Packs),Style::Link),
                    action("Найти на диске",Msg::Rescan,false),
                    action("Из другого лаунчера",Msg::StartTransfer(false),false)
                ].spacing(8)).into();
        };
        if self.data.instances.len() == 1 {
            return page.push(self.featured(item)).push(self.shortcuts()).into();
        }
        let index = self.selected();
        let selected = column![
            text(if self.library.contains(index) {
                "Выбрано"
            } else {
                "Выбрано • вне результатов"
            })
            .size(14)
            .color(LILAC),
            line(&item.name, 20, SEMIBOLD, INK),
            line(self.meta(item), 14, REGULAR, MUTED)
        ]
        .spacing(4)
        .width(Fill);
        let selected = Control::new(
            &format!("{} · {}", item.name, self.meta(item)),
            container(selected).padding(8).width(Fill),
            Some(Msg::Go(Page::Details)),
            Style::Selected,
        )
        .tip();
        let mut current = column![
            row![selected, self.primary_controls(item, false)]
                .align_y(Alignment::Center)
                .spacing(20)
        ]
        .spacing(12);
        if let Some(status) = self.feedback(item) {
            current = current.push(status);
        }
        page = page.push(container(current).padding([8, 12]).width(Fill).style(|_| {
            container::background(color!(0x2a233c))
                .border(border::rounded(12).width(1).color(color!(0x8c74ba)))
        }));
        let search = container(
            row![
                Glyph::Search.draw(Tint::Muted, 20),
                text_input("Поиск по сборкам", &self.query)
                    .size(15)
                    .id("library-search")
                    .on_input(Msg::Search)
                    .on_submit(Msg::OpenFirst)
                    .padding([8, 0])
                    .style(|theme, s| text_input::Style {
                        background: Color::TRANSPARENT.into(),
                        border: border::rounded(4).width(1).color(
                            if matches!(s, text_input::Status::Focused { .. }) {
                                LILAC
                            } else {
                                Color::TRANSPARENT
                            }
                        ),
                        placeholder: MUTED,
                        value: INK,
                        ..text_input::default(theme, s)
                    }),
                (!self.query.is_empty()).then(|| square(
                    Glyph::Close,
                    "Очистить поиск",
                    Msg::Search(String::new()),
                    false
                ))
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([0, 12])
        .center_y(40)
        .width(420)
        .max_width(420)
        .style(|_| container::background(PANEL).border(border::rounded(8).width(1).color(OUTLINE)));
        let (found, total) = self.visible_entries();
        let start = self.offset.min(total.saturating_sub(1)) / PAGE_SIZE * PAGE_SIZE;
        let toolbar = row![
            search,
            space::horizontal(),
            icon_button(
                Glyph::Star,
                "Избранное",
                Msg::FilterFavorites,
                Style::Switch(self.favorites)
            ),
            square(Glyph::Grid, "Сетка", Msg::Layout(false), !self.data.compact),
            square(Glyph::List, "Список", Msg::Layout(true), self.data.compact),
            square(Glyph::Refresh, "Найти на диске · F5", Msg::Rescan, false)
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        let heading = row![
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
            space::horizontal(),
            (total > PAGE_SIZE).then(|| text(format!(
                "{}–{} / {}",
                start + 1,
                start + found.len(),
                total
            ))
            .size(14)
            .color(MUTED)),
            (start > 0).then(|| action("Назад", Msg::LibraryPage(start - PAGE_SIZE), false)),
            (start + found.len() < total).then(|| action(
                "Далее",
                Msg::LibraryPage(start + PAGE_SIZE),
                false
            ))
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        page = page.push(toolbar).push(heading);
        if found.is_empty() {
            return page
                .push(
                    row![
                        note("Здесь нет подходящих сборок."),
                        action("Сбросить фильтры", Msg::ResetFilter, false)
                    ]
                    .align_y(Alignment::Center)
                    .spacing(16),
                )
                .into();
        }
        let cols = if self.data.compact {
            1
        } else {
            layout.columns()
        };
        let mut cards = column![].spacing(if self.data.compact { 8 } else { 16 });
        for group in found.chunks(cols) {
            let mut line = row![].spacing(16);
            for &idx in group {
                line = line.push(self.card(idx));
            }
            for _ in group.len()..cols {
                line = line.push(space::horizontal());
            }
            cards = cards.push(line);
        }
        page.push(cards).into()
    }

    fn card(&self, idx: usize) -> Element<'_, Msg> {
        let it = &self.data.instances[idx];
        let kind = it
            .loader
            .as_ref()
            .map(|l| l.kind.to_string())
            .unwrap_or_else(|| "Vanilla".to_owned());
        let meta = format!("{}   ·   {}", it.version, kind);
        let current = idx == self.selected();
        let title = line(&it.name, 16, SEMIBOLD, INK);
        let star = it.favorite.then(|| Glyph::Star.draw(Tint::Accent, 16));
        let check = current.then(|| Glyph::Check.draw(Tint::Accent, 20));
        let face: Element<'_, Msg> = if self.data.compact {
            row![
                container(self.cover(idx, 44)).width(88),
                title,
                star,
                text(meta).size(14).color(MUTED),
                check,
                Glyph::Arrow.draw(Tint::Muted, 16)
            ]
            .align_y(Alignment::Center)
            .spacing(12)
            .padding([8, 12])
            .width(Fill)
            .into()
        } else {
            column![
                self.cover(idx, 104),
                container(
                    column![
                        row![title, star, check]
                            .spacing(4)
                            .align_y(Alignment::Center),
                        line(meta, 14, REGULAR, MUTED)
                    ]
                    .spacing(4)
                )
                .padding(12)
            ]
            .padding(4)
            .width(Fill)
            .into()
        };
        Control::new(
            &format!(
                "{} · {} · {}",
                it.name,
                it.version,
                loader_label(it.loader.as_ref())
            ),
            face,
            Some(Msg::Select(idx)),
            Style::Card(current),
        )
        .id(format!("card-{}", it.id))
        .tip()
        .into()
    }

    fn meta(&self, it: &Entry) -> String {
        let settings = it.settings(&self.data.defaults());
        let java = if settings.java == "auto" {
            "авто"
        } else {
            &settings.java
        };
        format!(
            "Minecraft {}   ·   {}   ·   {}   ·   Java {}",
            it.version,
            loader_label(it.loader.as_ref()),
            settings.nick,
            java
        )
    }
    fn primary_controls(&self, item: &Entry, featured: bool) -> Element<'_, Msg> {
        use Primary::*;
        let primary = self.primary(item);
        let disabled = |label: &'static str| {
            Control::new(
                label,
                container(text(label).font(MEDIUM).size(15))
                    .padding([0, 16])
                    .center_y(40),
                None,
                Style::Action(false),
            )
        };
        let main = match primary {
            Demo => icon_button(
                Glyph::Arrow,
                "Открыть сборку",
                Msg::Go(Page::Details),
                Style::Action(true),
            ),
            Play | Retry => icon_button(
                Glyph::Play,
                if primary == Retry {
                    "Повторить"
                } else {
                    "Играть"
                },
                Msg::Play,
                Style::Action(true),
            ),
            Install | Repair => icon_button(
                Glyph::Activity,
                if primary == Repair {
                    "Проверить заново"
                } else {
                    "Установить"
                },
                Msg::Install(Action::Prepare),
                Style::Action(true),
            ),
            Review => icon_button(
                Glyph::Activity,
                "Проверить установку",
                Msg::Go(Page::Activity),
                Style::Action(true),
            ),
            Installing => disabled(match self.installer.job {
                Job::Install => "Установка…",
                Job::Prepare => "Проверка…",
                _ => "В процессе",
            }),
            Starting => disabled("Запуск…"),
            Running => disabled("Игра запущена"),
            Locked => disabled("Занято"),
        };
        let mut buttons = row![main.id("primary")]
            .spacing(12)
            .align_y(Alignment::Center);
        if matches!(primary, Starting | Running) {
            buttons = buttons.push(action("Журнал", Msg::Go(Page::Activity), false));
        } else if matches!(primary, Retry | Repair) {
            buttons = buttons.push(action("Диагностика", Msg::Go(Page::Diagnostics), false));
        } else if primary == Locked {
            buttons = buttons.push(action("К задаче", Msg::Go(Page::Activity), false));
        } else if primary == Installing && self.can_cancel() {
            buttons = buttons.push(action("Отменить", Msg::Cancel, false));
        }
        if !self.demo
            && self.page == Page::Library
            && (matches!(primary, Play | Install | Review)
                || (featured && matches!(primary, Locked | Installing | Starting | Running)))
        {
            buttons = buttons.push(action("Открыть сборку", Msg::Go(Page::Details), false));
        }
        buttons.into()
    }
    fn feedback(&self, it: &Entry) -> Option<Element<'_, Msg>> {
        let locked = self.primary(it) == Primary::Locked;
        if self.running && !locked {
            return None;
        }
        if !locked
            && (!self.same_target()
                || self.status.is_empty()
                || (self.job.is_none()
                    && !self.installer.failed
                    && self.installer.preview.is_some()))
        {
            return None;
        }
        let mut info = column![].spacing(8);
        let mut status = if locked {
            let target = self
                .installer
                .target
                .as_ref()
                .and_then(|t| self.data.instances.iter().find(|it| it.id == t.id));
            format!(
                "Запуск доступен после завершения задачи{} · {}",
                target.map(|t| format!(" «{}»", t.name)).unwrap_or_default(),
                self.status
            )
        } else {
            self.status.clone()
        };
        if self.job.is_some() && !self.installer.speed.is_empty() {
            status.push_str(&format!("   ·   {}", self.installer.speed));
        }
        info = info.push(
            text(status)
                .wrapping(text::Wrapping::WordOrGlyph)
                .size(15)
                .color(if self.installer.failed && !locked {
                    WARN
                } else {
                    INK
                }),
        );
        if let Some(value) = self.progress {
            info = info.push(iced::widget::progress_bar(0.0..=1., value).girth(6));
        }
        if !self.installer.transfer.is_empty() {
            info = info.push(line(&self.installer.transfer, 14, REGULAR, MUTED));
        }
        if self.installer.failed && !locked {
            info = info.push(
                row![
                    (self.primary(it) == Primary::Retry).then(|| action(
                        "Проверить файлы",
                        Msg::Install(Action::Prepare),
                        false
                    )),
                    action("Журнал задачи", Msg::Go(Page::Activity), false)
                ]
                .spacing(8),
            );
        }
        Some(info.into())
    }
    fn featured<'a>(&'a self, it: &'a Entry) -> Element<'a, Msg> {
        use Primary::*;
        let short = self.layout().short;
        let (label, color) = match self.primary(it) {
            Demo => ("Демонстрация", LILAC),
            Play => ("Готово к запуску", GREEN),
            Install => ("Требуется установка", LILAC),
            Review => ("План установки готов", LILAC),
            Repair | Retry => ("Нужна проверка", WARN),
            Running => ("В игре", GREEN),
            Starting => ("Подготовка игры", LILAC),
            Installing => ("Выполняется задача", LILAC),
            Locked => ("Другая задача активна", WARN),
        };
        let dot = container(space::horizontal())
            .width(8)
            .height(8)
            .style(move |_| container::background(color).border(border::rounded(8)));
        let mut details = column![
            row![dot, text(label).font(MEDIUM).size(14).color(color)]
                .align_y(Alignment::Center)
                .spacing(8),
            bold(&it.name, if short { 28 } else { 32 }),
            text(self.meta(it))
                .size(15)
                .color(INK)
                .wrapping(text::Wrapping::WordOrGlyph),
            space::vertical().height(if short { 0 } else { 8 }),
            self.primary_controls(it, true)
        ]
        .spacing(if short { 8 } else { 12 })
        .width(Fill)
        .max_width((self.layout().width * 0.59).max(496.));
        if let Some(info) = self.feedback(it) {
            details = details.push(info);
        }
        let panel = container(details)
            .padding([if short { 20 } else { 28 }, 28])
            .width(Fill)
            .style(|_| {
                container::background(
                    iced::gradient::Linear::new(iced::Radians(std::f32::consts::FRAC_PI_2))
                        .add_stop(0., color!(0x191724, 0.99))
                        .add_stop(0.36, color!(0x191724, 0.94))
                        .add_stop(0.60, color!(0x191724, 0.82))
                        .add_stop(0.72, color!(0x191724, 0.06)),
                )
                .border(border::rounded(16))
            });
        stack![panel]
            .push_under(self.cover(self.selected(), 0))
            .width(Fill)
            .into()
    }
    fn shortcuts(&self) -> Element<'_, Msg> {
        let mut links = row![].spacing(16);
        for (symbol, title, page) in [
            (Glyph::Packs, "Моды", Page::Content),
            (Glyph::World, "Миры", Page::Worlds),
            (Glyph::Log, "Журнал", Page::Diagnostics),
            (Glyph::Settings, "Параметры", Page::Edit),
        ] {
            let face = container(
                row![
                    symbol.draw(Tint::Accent, 24),
                    text(title).size(16).font(MEDIUM).width(Fill),
                    Glyph::Arrow.draw(Tint::Muted, 16)
                ]
                .align_y(Alignment::Center)
                .spacing(12),
            )
            .width(Fill)
            .padding(16)
            .center_y(76);
            links = links.push(
                Control::new(title, face, Some(Msg::Go(page)), Style::Card(false))
                    .id(format!("shortcut-{page:?}")),
            );
        }
        column![bold("Управление сборкой", 20), links]
            .spacing(16)
            .into()
    }
    fn details(&self) -> Element<'_, Msg> {
        let Some(it) = self.current() else {
            return self.library();
        };
        let mut col = column![
            row![
                action("К библиотеке", Msg::Go(Page::Library), false),
                space::horizontal(),
                icon_button(
                    Glyph::Star,
                    if it.favorite {
                        "В избранном"
                    } else {
                        "В избранное"
                    },
                    Msg::Favorite,
                    Style::Switch(it.favorite)
                ),
                self.demo
                    .then(|| action("Параметры", Msg::Go(Page::Edit), false))
            ]
            .spacing(12)
        ]
        .spacing(20);
        if self.demo {
            col = col
                .push(bold(&it.name, 28))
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
            col = col.push(self.featured(it)).push(self.shortcuts());
            let settings = it.settings(&self.data.defaults());
            col = col.push(
                text(format!("Память   {} МиБ", settings.memory_mib))
                    .color(MUTED)
                    .size(14),
            );
            if !self.installed(it) {
                col = col.push(note(
                    "Перед загрузкой вы увидите размер, папку установки и список изменений.",
                ));
                if it.loader.as_ref().is_some_and(|l| l.kind.has_processors()) {
                    col = col.push(note(
                        "Инструменты загрузчика на Java запустятся только после подтверждения.",
                    ));
                }
            }
            col = col
                .push(
                    row![
                        action("Импорт и экспорт", Msg::Go(Page::Packs), false),
                        action("Сделать копию", Msg::StartTransfer(true), false),
                        (self.job.is_none() && self.installer.preview.is_none()).then(|| action(
                            "Проверить и восстановить",
                            Msg::Install(Action::Prepare),
                            false
                        ))
                    ]
                    .spacing(12),
                )
                .push(self.cover_controls())
                .push(iced::widget::rule::horizontal(1))
                .push(Control::new(
                    "Переместить или удалить",
                    container(text("Переместить или удалить").size(15))
                        .center_y(40)
                        .padding([0, 16]),
                    Some(Msg::StartRelocate(false)),
                    Style::Danger,
                ));
        }
        col.into()
    }
}
