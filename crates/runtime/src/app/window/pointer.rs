use crate::time::{Duration, Instant};

use kurbo::Vec2;
use winit::cursor::CursorIcon;
use winit::dpi::PhysicalPosition;
use winit::event::{FingerId, MouseButton};

use super::super::{Kind, NodeId, Scene};
use super::focus;

pub(super) type Position = PhysicalPosition<f64>;

const DRAG_DISTANCE: f64 = 4.0;
const DOUBLE_CLICK_TIME: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Drag {
    Pending,
    Started,
    Prevented,
}

#[derive(Clone, Copy)]
pub(super) struct Press {
    physical_button: MouseButton,
    pub(super) finger: Option<FingerId>,
    pub(super) button: MouseButton,
    pub(super) target: NodeId,
    pub(super) drag_target: NodeId,
    pub(super) start: Position,
    pub(super) point: Position,
    pub(super) origin: (f64, f64),
    pub(super) drop_target: Option<NodeId>,
    pub(super) drag: Drag,
    pub(super) default: bool,
}

impl Press {
    pub(super) fn new(
        button: MouseButton,
        finger: Option<FingerId>,
        target: NodeId,
        drag_target: NodeId,
        start: Position,
        origin: (f64, f64),
    ) -> Self {
        Self {
            physical_button: button,
            finger,
            button,
            target,
            drag_target,
            start,
            point: start,
            origin,
            drop_target: None,
            drag: Drag::Pending,
            default: true,
        }
    }

    pub(super) fn is_button(self, button: MouseButton, finger: Option<FingerId>) -> bool {
        self.physical_button == button && self.finger == finger
    }

    pub(super) fn moved(self, position: Position, scale: f64) -> bool {
        !near(self.start, position, scale)
    }
}

#[derive(Default)]
struct WheelAxis {
    remainder: f64,
    negative: bool,
}

impl WheelAxis {
    fn step(&mut self, delta: f64, pending: &mut f64) -> i64 {
        if delta == 0.0 {
            return 0;
        }
        // Rounding can leave a remainder opposite to the direction of travel.
        if self.negative != delta.is_sign_negative() {
            self.remainder = 0.0;
            *pending = 0.0;
            self.negative = delta.is_sign_negative();
        }
        let total = self.remainder + delta;
        let pixels = total.round();
        self.remainder = total - pixels;
        pixels as i64
    }
}

#[derive(Default)]
pub(super) struct Wheel {
    pub(super) target: NodeId,
    x: WheelAxis,
    y: WheelAxis,
    pub(super) pending: Vec2,
    pub(super) bubbling: bool,
}

impl Wheel {
    pub(super) fn new(target: NodeId) -> Self {
        Self {
            target,
            ..Self::default()
        }
    }

    pub(super) fn step(&mut self, delta: Vec2) -> (i64, i64) {
        (
            self.x.step(delta.x, &mut self.pending.x),
            self.y.step(delta.y, &mut self.pending.y),
        )
    }
}

#[derive(Default)]
pub(super) struct Pointer {
    pub(super) wheel: Option<Wheel>,
    pub(super) position: Option<Position>,
    pub(super) hit: Option<NodeId>,
    pub(super) hover: Option<NodeId>,
    pub(super) pressed: Vec<Press>,
    last_click: Option<(NodeId, Position, Instant)>,
}

impl Pointer {
    pub(super) fn prune(&mut self, scene: &Scene) {
        let live = |id: &NodeId| scene.index.contains_key(id);
        self.hit = self.hit.filter(live);
        self.hover = self.hover.filter(live);
        self.wheel = self.wheel.take().filter(|wheel| live(&wheel.target));
        self.last_click = self.last_click.filter(|(id, ..)| live(id));
    }

    pub(super) fn cursor(&self, scene: &Scene) -> CursorIcon {
        let capture = self
            .pressed
            .iter()
            .find(|press| press.finger.is_none() && press.button == MouseButton::Left);
        let Some(id) = capture.map(|press| press.drag_target).or(self.hit) else {
            return CursorIcon::Default;
        };
        if scene.blocked(id) {
            return CursorIcon::Default;
        }
        for node in focus::ancestors(scene, id) {
            if let Some(icon) = node.attrs.cursor {
                return if icon == CursorIcon::Grab && capture.is_some() {
                    CursorIcon::Grabbing
                } else {
                    icon
                };
            }
            if node.kind == Kind::Input || node.selectable() {
                return CursorIcon::Text;
            }
            if node.click.is_some() || node.pointer_control() {
                return CursorIcon::Pointer;
            }
            if node.attrs.modal {
                break;
            }
        }
        CursorIcon::Default
    }

    pub(super) fn press(&mut self, press: Press) {
        self.release(press.physical_button, press.finger);
        self.pressed.push(press);
    }

    pub(super) fn release(
        &mut self,
        button: MouseButton,
        finger: Option<FingerId>,
    ) -> Option<Press> {
        let index = self
            .pressed
            .iter()
            .position(|press| press.is_button(button, finger))?;
        Some(self.pressed.remove(index))
    }

    pub(super) fn double_click(
        &mut self,
        id: NodeId,
        position: Position,
        scale: f64,
        now: Instant,
    ) -> bool {
        if self
            .last_click
            .take()
            .is_some_and(|(previous, point, time)| {
                previous == id
                    && now.saturating_duration_since(time) <= DOUBLE_CLICK_TIME
                    && near(point, position, scale)
            })
        {
            true
        } else {
            self.last_click = Some((id, position, now));
            false
        }
    }

    pub(super) fn reset_click(&mut self) {
        self.last_click = None;
    }
}

fn near(a: Position, b: Position, scale: f64) -> bool {
    let dx = a.x - b.x;
    let dy = a.y - b.y;
    dx * dx + dy * dy <= (DRAG_DISTANCE * scale).powi(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_click_is_target_time_and_logical_distance_sensitive() {
        let mut pointer = Pointer::default();
        let first = Instant::now();
        let p = Position::new(4.0, 0.0);
        let nearby = Position::new(10.0, 0.0);
        assert!(!pointer.double_click(1, p, 2.0, first));
        assert!(pointer.double_click(1, nearby, 2.0, first + Duration::from_millis(250)));
        assert!(!pointer.double_click(1, p, 2.0, first + Duration::from_millis(300)));
        assert!(!pointer.double_click(2, p, 2.0, first + Duration::from_millis(310)));
        assert!(!pointer.double_click(2, p, 2.0, first + Duration::from_millis(950)));
    }

    #[test]
    fn releasing_mouse_does_not_end_touch_capture() {
        let mut pointer = Pointer::default();
        let origin = Position::new(0.0, 0.0);
        let finger = FingerId::from_raw(7);
        pointer.press(Press::new(
            MouseButton::Left,
            Some(finger),
            8,
            8,
            origin,
            (0.0, 0.0),
        ));
        pointer.press(Press::new(
            MouseButton::Left,
            None,
            3,
            3,
            origin,
            (0.0, 0.0),
        ));
        assert_eq!(pointer.release(MouseButton::Left, None).unwrap().target, 3);
        assert_eq!(
            pointer
                .release(MouseButton::Left, Some(finger))
                .unwrap()
                .target,
            8
        );
    }

    #[test]
    fn releasing_secondary_button_does_not_end_primary_capture() {
        let mut pointer = Pointer::default();
        let origin = Position::new(0.0, 0.0);
        pointer.press(Press::new(
            MouseButton::Left,
            None,
            8,
            8,
            origin,
            (0.0, 0.0),
        ));
        pointer.press(Press::new(
            MouseButton::Right,
            None,
            3,
            3,
            origin,
            (0.0, 0.0),
        ));
        assert_eq!(pointer.release(MouseButton::Right, None).unwrap().target, 3);
        let primary = pointer.release(MouseButton::Left, None).unwrap();
        assert_eq!(primary.target, 8);
        assert!(primary.moved(Position::new(20.0, 20.0), 2.0));
    }
}
