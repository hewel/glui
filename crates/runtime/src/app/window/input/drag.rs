use crate::time::{Duration, Instant};

use anyhow::Result;
use kurbo::{Point, Vec2};
use winit::window::Window;

use super::super::pointer::{Drag, Position, Wheel};
use super::pointer::{drop_target, press_blocked, set_drop_target};
use super::{Input, focus, has_handler, prepare_pointer};
use crate::app::App;
use crate::app::paint::DragGhost;

const STEP: Duration = Duration::from_millis(16);

pub(super) struct EdgeScroll {
    point: Position,
    velocity: Vec2,
    last: Instant,
    // Keep fractions across row changes, independently of real wheel gestures.
    wheel: Wheel,
    idle_projection: Option<u64>,
}

impl Input {
    pub(super) fn clear_drag(&mut self, app: &mut App) -> bool {
        self.drag_scroll = None;
        app.painter.drag_ghost.take().is_some()
    }

    // Derive both effects from the live capture, including after a handler has
    // removed a source, changed modal scope, or scrolled a different row into view.
    pub(super) fn sync_drag(&mut self, app: &mut App) -> bool {
        let Some((press, source)) = self.pointer.pressed.iter().find_map(|press| {
            if press.drag != Drag::Started || Some(press.point) != self.pointer.position {
                return None;
            }
            let node = app.scene.node(press.drag_target)?;
            (node.attrs.drag_source && !press_blocked(app, press)).then_some((press, node))
        }) else {
            return self.clear_drag(app);
        };
        let point = press.point;
        let position = Point::new(point.x, point.y);
        let ghost = source.attrs.drag_ghost.then_some(DragGhost {
            source: source.id,
            position,
            origin: press.origin.into(),
        });
        let changed = app.painter.drag_ghost != ghost;
        app.painter.drag_ghost = ghost;
        let edge = Self::raw_target(app, point).and_then(|hit| {
            focus::ancestors(&app.scene, hit).find_map(|node| {
                let wheel = node.attrs.handlers.iter().any(|h| h.name == "wheel");
                let velocity = app.painter.drag_scroll_velocity(node.id, position, wheel)?;
                Some((node.id, velocity))
            })
        });
        let Some((id, velocity)) = edge.filter(|(_, v)| *v != Vec2::ZERO) else {
            self.drag_scroll = None;
            return changed;
        };
        if let Some(scroll) = &mut self.drag_scroll
            && scroll.wheel.target == id
            && (scroll.idle_projection.is_none()
                || (scroll.point == point
                    && scroll.idle_projection == Some(app.painter.projection)))
        {
            scroll.point = point;
            scroll.velocity = velocity;
        } else {
            self.drag_scroll = Some(EdgeScroll {
                point,
                velocity,
                last: Instant::now(),
                wheel: Wheel::new(id),
                idle_projection: None,
            });
        }
        changed
    }

    pub(in crate::app) fn deadline(&self) -> Option<Instant> {
        let scroll = self.drag_scroll.as_ref()?;
        scroll
            .idle_projection
            .is_none()
            .then_some(scroll.last + STEP)
    }

    pub(in crate::app) fn tick(
        &mut self,
        app: &mut App,
        window: Option<&dyn Window>,
        now: Instant,
    ) -> Result<bool> {
        if self.deadline().is_none_or(|at| now < at) || app.tools.paused() {
            return Ok(false);
        }
        let scale = window.map_or(1., Window::scale_factor);
        prepare_pointer(app, window, self.active);
        let changed = self.reconcile_pointer(app, scale)?;
        let Some(scroll) = &mut self.drag_scroll else {
            return Ok(changed);
        };
        let dt = now
            .saturating_duration_since(scroll.last)
            .as_secs_f64()
            .min(0.05);
        scroll.last = now;
        let (x, y) = scroll.wheel.step(scroll.velocity * dt);
        if (x, y) == (0, 0) {
            return Ok(changed);
        }
        let point = scroll.point;
        let target =
            Self::pointer_target(app, point).filter(|&id| has_handler(&app.scene, id, "wheel"));
        let consumed = match target {
            Some(id) => app.dispatch(id, "wheel", &format!("{x},{y}"))?,
            None => false,
        };
        if !consumed
            && !app
                .painter
                .scroll_xy_at(point.x, point.y, x as f64 * scale, y as f64 * scale)
        {
            // A declined wheel can still update the model. Park against the
            // resulting projection, not the one preceding that callback.
            if target.is_some() {
                prepare_pointer(app, window, self.active);
            }
            scroll.idle_projection = Some(app.painter.projection);
            return Ok(self.reconcile_pointer(app, scale)? || changed || target.is_some());
        }
        self.reveal = false;
        prepare_pointer(app, window, self.active);
        self.update_hover(app, Some(point), scale)?;
        prepare_pointer(app, window, self.active);
        for press in &mut self.pointer.pressed {
            if press.drag == Drag::Started && press.point == point && !press_blocked(app, press) {
                let next = drop_target(app, press);
                set_drop_target(app, press, next, scale)?;
            }
        }
        self.reconcile_pointer(app, scale)?;
        Ok(true)
    }
}
