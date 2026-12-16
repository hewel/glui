use super::Point;
pub use crate::app::input::protocol::{
    ElementState, Key, KeyCode, Modifiers, MouseButton, PointerId, PointerKind, WheelPhase,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputDisposition {
    Consumed,
    Unhandled,
}
#[derive(Clone, Copy)]
pub enum SurfaceInput<'a> {
    Keyboard(SurfaceKey<'a>),
    Pointer(SurfacePointer),
    Wheel(SurfaceWheel),
    Focus(bool),
}
#[derive(Clone, Copy)]
pub struct SurfaceKey<'a> {
    pub physical_key: KeyCode,
    /// Platform spelling, e.g. DOM `KeyA`, when supplied by the adapter.
    pub code: Option<&'a str>,
    pub logical_key: Key<'a>,
    pub text: Option<&'a str>,
    pub modifiers: Modifiers,
    pub repeat: bool,
    pub state: ElementState,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerAction {
    Down,
    Up,
    Move,
    Enter,
    Leave,
    Cancel,
}
#[derive(Clone, Copy)]
pub struct SurfacePointer {
    pub pointer: PointerKind,
    pub position: Point,
    pub button: Option<MouseButton>,
    /// DOM buttons mask: primary, secondary, auxiliary, back, forward.
    pub buttons: u32,
    pub modifiers: Modifiers,
    pub action: PointerAction,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelUnit {
    Pixel,
    Line,
    Page,
}
#[derive(Clone, Copy)]
pub struct SurfaceWheel {
    pub position: Point,
    pub delta: Point,
    pub unit: WheelUnit,
    pub phase: WheelPhase,
    pub modifiers: Modifiers,
}
