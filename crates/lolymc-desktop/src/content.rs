use crate::{App,Msg};
use iced::{Element,Task};
#[derive(Default)]
pub struct State;
#[derive(Clone,Debug)]
pub enum Action{}
impl App {
    pub fn content_action(&mut self,action:Action)->Task<Msg>{match action{}}
    pub fn content_view(&self)->Element<'_,Msg>{ iced::widget::text("Content").into() }
    pub fn open_content(&mut self)->Task<Msg>{Task::none()}
    pub fn drop_content(&mut self, _paths:Vec<std::path::PathBuf>)->Task<Msg>{Task::none()}
}