use super::*;
use crate::content::tests::with_preview;

fn start_transfer(app: &mut App) -> u64 {
    let _ = app.open_modrinth();
    let entry = app.current().unwrap().clone();
    app.start_job(&entry, "Загрузка".into());
    let id = app.modrinth.request;
    app.modrinth.transfer = Some(id);
    id
}

#[test]
fn cached_plan_follows_the_original_instance_across_catalog_changes() {
    with_preview(|app, plan| {
        let id = start_transfer(app);
        app.data.selected = Some("two".into());
        let _ = app.open_modrinth();
        let _ = app.modrinth_action(Action::Cached(id, Ok(plan)));
        assert!(app.job.is_none());
        assert!(!app.pending_modrinth_review());
        let _ = app.modrinth_view();
        let _ = app.modrinth_action(Action::Resume);
        assert_eq!(app.page, Page::Modrinth);
        assert!(app.content.can_review());
        app.data.selected = Some("one".into());
        app.go(Page::Activity);
        assert!(app.pending_modrinth_review());
        let _ = app.modrinth_action(Action::Resume);
        assert_eq!(app.page, Page::Content);
        assert!(!app.pending_modrinth_review());
        assert!(!app.content.can_review());
    });
}

#[test]
fn cancellation_wins_over_queued_cache_success_and_duplicate_completions_are_harmless() {
    with_preview(|app, plan| {
        let id = start_transfer(app);
        let _ = app.update(Msg::Cancel);
        let _ = app.modrinth_action(Action::Cached(id, Ok(plan.clone())));
        assert_eq!(app.page, Page::Activity);
        assert_eq!(app.status, "Операция отменена");
        assert!(app.job.is_none());
        assert!(app.modrinth.ready.is_none());
        assert!(app.content.can_review());
        app.job = Some(Cancel::default());
        let _ = app.modrinth_action(Action::Cached(id, Ok(plan)));
        assert!(app.job.is_some());
        assert!(app.modrinth.ready.is_none());
    });
}

#[test]
fn completion_does_not_replace_an_existing_local_review_or_navigate_away() {
    with_preview(|app, plan| {
        app.review_download(plan.clone());
        let id = start_transfer(app);
        let _ = app.modrinth_action(Action::Cached(id, Ok(plan)));
        assert!(app.pending_modrinth_review());
        assert_eq!(app.page, Page::Activity);
        let _ = app.modrinth_action(Action::Resume);
        assert!(app.pending_modrinth_review());
        let _ = app.open_modrinth();
        let _ = app.modrinth_action(Action::Dismiss);
        assert!(!app.pending_modrinth_review());
        assert!(!app.content.can_review());
    });
}

#[test]
fn late_metadata_never_overwrites_a_new_search() {
    let cancel = Cancel::default();
    let mut state = State {
        busy: Some(("Проверка", cancel.clone())),
        ..State::default()
    };
    state.reset();
    assert!(cancel.check().is_err());
    state.busy = Some(("Поиск", Cancel::default()));
    state.receive(0, Err("Устаревший ответ".into()));
    assert!(state.busy.is_some() && state.error.is_empty());
    state.receive(state.request, Err("Текущая ошибка".into()));
    assert_eq!(state.error, "Текущая ошибка");
    assert!(state.busy.is_none());
}

#[test]
fn returning_to_search_during_download_does_not_replace_the_catalog() {
    with_preview(|app, plan| {
        let id = start_transfer(app);
        let _ = app.open_modrinth();
        let _ = app.modrinth_action(Action::Query("other".into()));
        let _ = app.modrinth_action(Action::Cached(id, Ok(plan)));
        assert_eq!(app.page, Page::Modrinth);
        assert!(app.pending_modrinth_review());
        assert_eq!(app.modrinth.query, "other");
        assert!(app.content.can_review());
        let _ = app.modrinth_action(Action::Resume);
        assert_eq!(app.page, Page::Content);
        assert!(!app.pending_modrinth_review());
    });
}

#[test]
fn markdown_limits_depth_and_complexity_and_preserves_normal_formatting() {
    let normal = "# Heading\n\n- **Text**\n- [Site](https://modrinth.com)\n\n`code`";
    assert!(super::description(normal).len() >= 3);
    assert!(super::description(&format!("{}deep", "> ".repeat(24))).is_empty());
    assert!(super::description(&"a\n\n".repeat(900)).is_empty());
}
