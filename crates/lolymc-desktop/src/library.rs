use crate::{App, Msg, Page, ui::loader_label};
use iced::{
    Task,
    widget::operation::{self, AbsoluteOffset},
};
use std::time::Duration;

pub const PAGE_SIZE: usize = 24;
pub const SCROLLBAR_GAP: f32 = 12.;

#[derive(Default)]
pub struct State {
    pub revision: u64,
    pub scanning: bool,
    fields: Vec<String>,
    results: Vec<usize>,
}
impl State {
    pub fn contains(&self, index: usize) -> bool {
        self.results.binary_search(&index).is_ok()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Screen {
    pub page: Page,
    pub level: u8,
}

#[derive(Default)]
pub struct Navigation {
    pub y: f32,
    from_library: bool,
    positions: Vec<(Screen, f32, Option<String>)>,
}

impl Navigation {
    pub fn instance_parent(&self) -> Page {
        if self.from_library {
            Page::Library
        } else {
            Page::Details
        }
    }
    pub fn navigate(
        &mut self,
        before: Screen,
        after: Screen,
        clicked: Option<String>,
        page_turn: bool,
    ) -> Task<Msg> {
        if before.page != after.page
            && matches!(
                after.page,
                Page::Edit | Page::Content | Page::Worlds | Page::Diagnostics
            )
            && !matches!((before.page, after.page), (Page::Modrinth, Page::Content))
        {
            self.from_library = before.page == Page::Library;
        }
        if !page_turn
            && matches!(
                before.page,
                Page::Library | Page::Content | Page::Modrinth | Page::Details
            )
        {
            self.positions.retain(|(screen, ..)| *screen != before);
            self.positions.push((before, self.y, clicked));
        }
        let (y, id) = self
            .positions
            .iter()
            .position(|(screen, ..)| *screen == after)
            .map(|index| {
                let (_, y, id) = self.positions.remove(index);
                (y, id)
            })
            .unwrap_or_default();
        self.y = y;
        let scroll = operation::scroll_to("page", AbsoluteOffset { x: 0., y });
        if let Some(id) = id {
            Task::batch([scroll, operation::focus(id)])
        } else {
            scroll
        }
    }
}

#[derive(Default)]
pub struct Loading {
    generation: u64,
    busy: bool,
    pub visible: bool,
}
impl Loading {
    pub fn show(&mut self, id: u64) {
        if self.busy && self.generation == id {
            self.visible = true
        }
    }
}

#[derive(Clone, Copy)]
pub struct Layout {
    pub rail: bool,
    pub sidebar: u32,
    pub gutter: u32,
    pub width: f32,
    pub short: bool,
}
impl Layout {
    pub fn new(width: f32, height: f32) -> Self {
        let rail = width < 1100.;
        let sidebar = if rail { 64 } else { 192 };
        let gutter = if rail {
            16
        } else if width < 1320. {
            24
        } else {
            32
        };
        Self {
            rail,
            sidebar,
            gutter,
            width: (width - (sidebar + 2 * gutter) as f32).clamp(0., 1440.),
            short: height < 720.,
        }
    }
    pub fn columns(self) -> usize {
        ((self.width - SCROLLBAR_GAP + 16.) / 236.).floor().max(1.) as usize
    }
}

impl App {
    pub fn layout(&self) -> Layout {
        Layout::new(self.width, self.height)
    }
    pub fn apply_motion(&self) {
        crate::control::enable_motion(
            !self.system_reduced_motion
                && !self.data.reduced_motion
                && !lolymc_runtime::visuals::reduced_motion(),
        );
    }
    pub fn screen(&self) -> Screen {
        Screen {
            page: self.page,
            level: match self.page {
                Page::Content => u8::from(self.content.expanded.is_some()),
                Page::Modrinth => self.modrinth.detail_level(),
                _ => 0,
            },
        }
    }
    pub fn update_loading(&mut self) -> Task<Msg> {
        let busy = match self.page {
            Page::Library => self.library.scanning,
            Page::Content => self.content.loading(),
            Page::Modrinth => self.modrinth.loading(),
            Page::Create => self.installer.loading || self.installer.loader_busy,
            _ => false,
        };
        if busy == self.loading.busy {
            return Task::none();
        }
        self.loading.busy = busy;
        self.loading.visible = false;
        self.loading.generation += 1;
        if !busy {
            return Task::none();
        }
        let id = self.loading.generation;
        let (tx, rx) = iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            let _ = tx.send(());
        });
        Task::perform(rx, move |_| Msg::Placeholder(id))
    }
    pub fn reindex(&mut self) {
        self.library.revision = self.library.revision.wrapping_add(1);
        self.library.fields = self
            .data
            .instances
            .iter()
            .map(|it| {
                format!(
                    "{}\n{}\n{}\n{}",
                    it.name,
                    it.version,
                    it.group,
                    loader_label(it.loader.as_ref())
                )
                .to_lowercase()
            })
            .collect();
        if self.data.instances.len() < 2 {
            self.reset_filter()
        } else {
            self.refilter()
        }
    }
    pub fn reset_filter(&mut self) {
        self.query.clear();
        self.favorites = false;
        self.offset = 0;
        self.refilter();
    }
    pub fn refilter(&mut self) {
        let q = self.query.trim().to_lowercase();
        self.library.results.clear();
        self.library.results.extend(
            self.library
                .fields
                .iter()
                .enumerate()
                .filter(|(index, fields)| {
                    (!self.favorites || self.data.instances[*index].favorite) && fields.contains(&q)
                })
                .map(|(index, _)| index),
        );
        self.offset = self
            .offset
            .min(self.library.results.len().saturating_sub(1))
            / PAGE_SIZE
            * PAGE_SIZE;
    }
    pub fn visible_entries(&self) -> (&[usize], usize) {
        let len = self.library.results.len();
        let start = self.offset.min(len.saturating_sub(1)) / PAGE_SIZE * PAGE_SIZE;
        (
            &self.library.results[start..(start + PAGE_SIZE).min(len)],
            len,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Entry, Library,
        installer::{Job, Primary},
    };
    #[test]
    fn columns_respect_actual_gutters_and_break_points() {
        for width in 920..=2400 {
            let layout = Layout::new(width as f32, 719.);
            assert_eq!(layout.rail, width < 1100);
            let columns = layout.columns() as f32;
            assert!(layout.width <= 1440.);
            assert!((layout.width - SCROLLBAR_GAP + 16.) / columns - 16. >= 220.);
            assert!(layout.short);
        }
        assert_eq!(Layout::new(920., 620.).columns(), 3);
        assert_eq!(Layout::new(1862., 677.).columns(), 6);
        assert!(!Layout::new(1160., 720.).short);
    }
    #[test]
    fn filtering_preserves_identity_and_invalidates_on_edits() {
        let mut app = App::demo();
        let _ = app.update(Msg::Search("лес".into()));
        let target = app.current().unwrap().id.clone();
        assert!(!app.library.contains(app.selected()));
        assert_eq!(app.visible_entries().0, [1]);
        assert_eq!(app.current().unwrap().id, target);
        let mut renamed = app.data.clone();
        renamed.instances[1].name = "Остров".into();
        app.persist(renamed).unwrap();
        assert!(app.visible_entries().0.is_empty());
        let mut imported = app.data.clone();
        imported
            .instances
            .push(Entry::new("new".into(), "Лес".into(), "1.21".into()));
        app.persist(imported).unwrap();
        assert_eq!(app.visible_entries().0, [4]);
        let _ = app.update(Msg::FilterFavorites);
        assert!(app.visible_entries().0.is_empty());
        let mut favorite = app.data.clone();
        favorite.instances[4].favorite = true;
        app.persist(favorite).unwrap();
        assert_eq!(app.visible_entries().0, [4]);
        let mut deleted = app.data.clone();
        deleted.instances.remove(4);
        app.persist(deleted).unwrap();
        assert!(app.visible_entries().0.is_empty());
        let _ = app.update(Msg::ResetFilter);
        assert_eq!(app.visible_entries().1, 4);
    }
    #[test]
    fn return_restores_scroll_and_focus_target_and_turning_pages_resets_it() {
        let mut app = App::demo();
        let _ = app.update(Msg::Scrolled(238.));
        let _ = app.update(Msg::Select(2));
        assert_eq!(
            app.view_state.positions[0].2.as_deref(),
            Some("card-demo-2")
        );
        assert_eq!(app.view_state.y, 0.);
        let _ = app.update(Msg::Back);
        assert_eq!(app.view_state.y, 238.);
        assert_eq!(app.current().unwrap().id, "demo-2");
        let _ = app.update(Msg::LibraryPage(0));
        assert_eq!(app.view_state.y, 0.);
        let _ = app.update(Msg::OpenFirst);
        assert_eq!(
            app.view_state.positions.last().unwrap().2.as_deref(),
            Some("library-search")
        );
        assert!(app.job.is_none());
    }
    #[test]
    fn new_results_start_at_the_top_even_if_the_previous_list_was_scrolled() {
        let mut app = App::demo();
        for change in [
            Msg::Search("лес".into()),
            Msg::EscapeInput,
            Msg::FilterFavorites,
            Msg::ResetFilter,
            Msg::Layout(true),
        ] {
            let _ = app.update(Msg::Scrolled(400.));
            let _ = app.update(change);
            assert_eq!(app.view_state.y, 0.);
            assert_eq!(app.current().unwrap().id, "demo-0");
        }
    }

    #[test]
    fn primary_is_bound_to_runtime_permissions_and_original_target() {
        let mut lib = Library::new("test".into());
        let one = Entry::new("one".into(), "One".into(), "1.21.1".into());
        let two = Entry::new("two".into(), "Two".into(), "1.21.1".into());
        lib.instances = vec![one.clone(), two.clone()];
        let mut app = App::empty(lib);
        assert_eq!(app.primary(&one), Primary::Install);
        app.installer
            .installed
            .push(("test".into(), one.version.clone(), None));
        assert_eq!(app.primary(&one), Primary::Play);
        app.start_job(&one, "checking".into());
        app.installer.job = Job::Prepare;
        assert_eq!(app.primary(&one), Primary::Installing);
        assert_eq!(app.primary(&two), Primary::Locked);
        assert!(app.can_cancel());
        app.finish_job(Err("offline".into()), "", "");
        assert_eq!(app.primary(&one), Primary::Repair);
        app.start_job(&one, "launch".into());
        app.installer.job = Job::Launch;
        assert_eq!(app.primary(&one), Primary::Starting);
        app.report(crate::Progress::Running);
        assert_eq!(app.primary(&one), Primary::Running);
        assert!(!app.can_cancel());
        assert_eq!(app.primary(&two), Primary::Locked);
        app.finish_job(Err("crash".into()), "", "");
        assert_eq!(app.primary(&one), Primary::Retry);
        assert_eq!(app.primary(&two), Primary::Play);
    }
    #[test]
    fn fast_and_superseded_loads_never_show_placeholders() {
        let mut loading = Loading {
            generation: 3,
            busy: true,
            visible: false,
        };
        loading.show(2);
        assert!(!loading.visible);
        loading.busy = false;
        loading.show(3);
        assert!(!loading.visible);
        loading.busy = true;
        loading.show(3);
        assert!(loading.visible);
    }
}

#[test]
#[ignore = "release microbenchmark, run with --release --ignored --nocapture"]
fn profile_library() {
    use crate::{Entry, Library};
    use std::{hint::black_box, time::Instant};
    let mut app = App::empty(Library::new(String::new()));
    app.demo = true;
    app.data.instances = (0..500)
        .map(|id| Entry::new(id.to_string(), format!("Valley {id}"), "1.21".into()))
        .collect();
    app.reindex();
    let mut measure = |name: &str, count: u32, work: fn(&mut App)| {
        let now = Instant::now();
        for _ in 0..count {
            work(black_box(&mut app));
        }
        eprintln!(
            "{name} {:?} per call ({count} iterations)",
            now.elapsed() / count
        );
    };
    measure("visible_entries", 1_000_000, |app| {
        black_box(app.visible_entries());
    });
    measure("filter", 10_000, |app| {
        app.query = "valley 1".into();
        app.refilter();
    });
    measure("task progress", 20_000, |app| {
        app.report(lolymc_runtime::launch::Progress::Assets(3, 10));
    });
    measure("view construction without drawing", 1000, |app| {
        black_box(app.view());
    });
}
