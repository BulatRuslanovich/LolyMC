use crate::{App,Msg};
use iced::{Element,Task};
#[derive(Default)]
pub struct State;
#[derive(Clone,Debug)]
pub enum Action{}
impl App {
    pub fn packs_action(&mut self,action:Action)->Task<Msg>{match action{}}
    pub fn packs_view(&self)->Element<'_,Msg>{ iced::widget::text("Packs").into() }
    pub fn open_packs(&mut self)->Task<Msg>{Task::none()}
    pub fn drop_pack(&mut self,_path:std::path::PathBuf)->Task<Msg>{Task::none()}
}