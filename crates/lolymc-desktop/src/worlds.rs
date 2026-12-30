use crate::{App,Msg};
use iced::{Element,Task};
#[derive(Default)]
pub struct State;
#[derive(Clone,Debug)]
pub enum Action{}
impl App {
    pub fn worlds_action(&mut self,action:Action)->Task<Msg>{match action{}}
    pub fn worlds_view(&self)->Element<'_,Msg>{ iced::widget::text("Worlds").into() }
    pub fn open_worlds(&mut self)->Task<Msg>{Task::none()}
    
}