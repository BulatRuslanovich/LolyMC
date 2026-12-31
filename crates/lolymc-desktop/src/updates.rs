use crate::{
    App, Msg,
    ui::{action, note},
};
use iced::{
    Element, Task,
    widget::{column, row},
};
use lolymc_core::releases::Update;

#[derive(Default)]
pub enum State {
    #[default]
    Idle,
    Checking,
    Done(Result<Update, String>),
}

impl App {
    pub fn check_update(&mut self) -> Task<Msg> {
        if self.demo || matches!(self.updates, State::Checking) {
            return Task::none();
        }
        self.updates = State::Checking;
        let (tx, rx) = iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let _ = tx.send(
                lolymc_runtime::updates::check(env!("CARGO_PKG_VERSION"))
                    .map_err(|e| e.to_string()),
            );
        });
        Task::perform(rx, |r| {
            Msg::Checked(r.unwrap_or_else(|e| Err(e.to_string())))
        })
    }
    pub fn update_panel(&self) -> Element<'_, Msg> {
        let mut controls = row![].spacing(10);
        if !matches!(self.updates, State::Checking) {
            controls = controls.push(action(tr!(updates_check_now), Msg::CheckUpdate, false));
        }
        let status = match &self.updates {
            State::Idle => tr!(updates_checks_github_only_nothing_is).to_owned(),
            State::Checking => tr!(updates_checking_for_updates).into(),
            State::Done(Ok(Update::Unpublished)) => tr!(updates_no_public_releases_yet).into(),
            State::Done(Ok(Update::Current)) => tr!(updates_you_have_the_latest_version).into(),
            State::Done(Ok(Update::Available(v))) => {
                controls =
                    controls.push(action(tr!(updates_open_releases), Msg::OpenReleases, true));
                tr!(updates_version_available, [v])
            }
            State::Done(Err(error)) => tr!(updates_could_not_check_for_updates, [error]),
        };
        column![
            note(concat!("LolyMC ", env!("CARGO_PKG_VERSION"))),
            iced::widget::text(status).size(14),
            controls
        ]
        .spacing(8)
        .into()
    }
}
