use super::Rect;
pub use crate::app::input::Mode;

/// All offsets and lengths are UTF-8 bytes. Change revision when text changes.
#[derive(Clone, Copy)]
pub struct TextSnapshot<'a> {
    pub mode: Mode,
    pub revision: u64,
    pub text: &'a str,
    pub anchor: usize,
    pub caret: usize,
    pub private: bool,
}
pub struct Preedit<'a> {
    pub text: &'a str,
    pub cursor: Option<(usize, usize)>,
}
pub trait TextClient {
    fn snapshot(&self) -> TextSnapshot<'_>;
    /// Local physical pixels, relative to the content origin.
    fn caret_rect(&self) -> Rect;
    fn preedit(&mut self, edit: Preedit<'_>);
    fn commit(&mut self, text: &str);
    fn delete_surrounding(&mut self, before: usize, after: usize);
    fn cancel_composition(&mut self);
}
