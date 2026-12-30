use crate::{App, Msg};
use iced::{Element, Task};
#[derive(Default)]
pub struct State {}
#[derive(Debug, Clone)]
pub enum Action { Refresh }
impl App {
    pub fn visuals_action(&mut self, _action: Action) -> Task<Msg> {Task::none()}
    pub fn refresh_visuals(&mut self) -> Task<Msg> {Task::none()}
    pub fn cover(&self, index: usize, height: u32) -> Element<'_, Msg> {crate::ui::scene(index,height)}
    pub fn avatar(&self, nick: &str, edge: u32) -> Element<'_, Msg> {iced::widget::text(nick.chars().take(1).collect::<String>()).size(edge/2).into()}
    pub fn avatar_controls(&self) -> Element<'_, Msg> {crate::ui::action("Аватар", Msg::Visuals(Action::Refresh),false).into()}
    pub fn cover_controls(&self) -> Element<'_, Msg> {crate::ui::action("Обложка", Msg::Visuals(Action::Refresh),false).into()}
}
