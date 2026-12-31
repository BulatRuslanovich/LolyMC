use std::sync::atomic::{AtomicBool, Ordering};
static ENGLISH: AtomicBool = AtomicBool::new(false);
pub fn set_english(value: bool) {
    ENGLISH.store(value, Ordering::Relaxed);
}
pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}
include!(concat!(env!("OUT_DIR"), "/strings.rs"));
