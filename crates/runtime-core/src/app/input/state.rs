use crate::time::{Duration, Instant};

use kurbo::Vec2;

use super::super::{Kind, NodeId, Scene};
use super::{Cursor, MouseButton, PointerId, focus};

pub type Position = kurbo::Point;

const DRAG_DISTANCE: f64 = 4.0;
const DOUBLE_CLICK_TIME: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Drag {
    Pending,
    Started,
    Prevented,
}

#[derive(Clone, Copy)]
pub struct Press {
    physical_button: MouseButton,
    pub finger: Option<PointerId>,
    pub button: MouseButton,
    pub target: NodeId,
    pub drag_target: NodeId,
    pub start: Position,
    pub point: Position,
    pub origin: (f64, f64),
    pub drop_target: Option<NodeId>,
    pub drag: Drag,
    pub default: bool,
}

impl Press {
    pub fn new(
        button: MouseButton,
        finger: Option<PointerId>,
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

    pub fn is_button(self, button: MouseButton, finger: Option<PointerId>) -> bool {
        self.physical_button == button && self.finger == finger
    }

    pub fn moved(self, position: Position, scale: f64) -> bool {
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
pub struct Wheel {
    pub target: NodeId,
    x: WheelAxis,
    y: WheelAxis,
    pub pending: Vec2,
    pub bubbling: bool,
}

impl Wheel {
    pub fn new(target: NodeId) -> Self {
        Self {
            target,
            ..Self::default()
        }
    }

    pub fn step(&mut self, delta: Vec2) -> (i64, i64) {
        (
            self.x.step(delta.x, &mut self.pending.x),
            self.y.step(delta.y, &mut self.pending.y),
        )
    }
}

#[derive(Default)]
pub struct Pointer {
    pub wheel: Option<Wheel>,
    pub position: Option<Position>,
    pub hit: Option<NodeId>,
    pub hover: Option<NodeId>,
    pub pressed: Vec<Press>,
    pub(super) consumed: Vec<(MouseButton, Option<PointerId>)>,
    last_click: Option<(NodeId, Position, Instant)>,
}

impl Pointer {
    pub fn prune(&mut self, scene: &Scene) {
        let live = |id: &NodeId| scene.index.get(id).is_some_and(|&i| !scene.layers.inert(i));
        self.hit = self.hit.filter(live);
        self.hover = self.hover.filter(live);
        self.wheel = self.wheel.take().filter(|wheel| live(&wheel.target));
        self.last_click = self.last_click.filter(|(id, ..)| live(id));
    }

    pub fn cursor(&self, scene: &Scene) -> Cursor {
        let capture = self
            .pressed
            .iter()
            .find(|press| press.finger.is_none() && press.button == MouseButton::Left);
        let Some(id) = capture.map(|press| press.drag_target).or(self.hit) else {
            return Cursor::Default;
        };
        Self::node_cursor(scene, id, capture.is_some())
    }

    pub(super) fn node_cursor(scene: &Scene, id: NodeId, grabbing: bool) -> Cursor {
        if scene.blocked(id) {
            return Cursor::Default;
        }
        for node in focus::ancestors(scene, id) {
            if let Some(icon) = node.attrs.cursor {
                return if icon == Cursor::Grab && grabbing {
                    Cursor::Grabbing
                } else {
                    icon
                };
            }
            if node.kind == Kind::Input || node.selectable() {
                return Cursor::Text;
            }
            if node.click.is_some() || node.pointer_control() {
                return Cursor::Pointer;
            }
            if node.attrs.modal {
                break;
            }
        }
        Cursor::Default
    }

    pub fn press(&mut self, press: Press) {
        self.release(press.physical_button, press.finger);
        self.pressed.push(press);
    }

    pub fn release(&mut self, button: MouseButton, finger: Option<PointerId>) -> Option<Press> {
        let index = self
            .pressed
            .iter()
            .position(|press| press.is_button(button, finger))?;
        Some(self.pressed.remove(index))
    }

    pub fn double_click(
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

    pub fn reset_click(&mut self) {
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
        let finger = PointerId(7);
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
