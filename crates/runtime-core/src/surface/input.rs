use super::Point;
pub use crate::app::input::protocol::{
    Cursor, ElementState, Key, KeyCode, KeyLocation, ModifierDetails, ModifierSides, Modifiers,
    MouseButton, PointerId, PointerKind, WheelPhase,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputDisposition {
    Consumed,
    Unhandled,
}
#[derive(Clone, Copy)]
pub enum SurfaceInput<'a> {
    Keyboard(SurfaceKey<'a>),
    ModifiersChanged(Modifiers, ModifierDetails),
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
    pub key_without_modifiers: Key<'a>,
    pub location: KeyLocation,
    pub text: Option<&'a str>,
    /// Host-provided text including modifier effects, independent of editor insertion.
    pub text_with_all_modifiers: Option<&'a str>,
    pub modifiers: Modifiers,
    pub modifier_details: ModifierDetails,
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
    /// Other(3..=31) uses its index; non-DOM Other(0..=2) shares bits 29..=31.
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
