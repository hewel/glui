use glui::{
    DeliveryPolicy, EndpointLimits, ExecutionPolicy, HostRegistry, HostSender, MailboxLimits,
    StreamLease,
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering::SeqCst},
};

struct Live(HostSender, Arc<AtomicUsize>);
impl StreamLease for Live {}
impl Drop for Live {
    fn drop(&mut self) {
        assert!(self.0.closed());
        self.1.fetch_add(1, SeqCst);
    }
}

pub fn services() -> (HostRegistry, Arc<AtomicUsize>) {
    let mut registry = HostRegistry::default();
    let closed = Arc::new(AtomicUsize::new(0));
    registry
        .register_bytes(
            "bytes",
            "echo",
            EndpointLimits {
                max_request_bytes: 1024,
                max_reply_bytes: 1024,
                max_in_flight: 16,
                max_queued_bytes: 16 * 1024,
            },
            ExecutionPolicy::Service,
            |bytes, _| Ok(bytes.to_vec()),
        )
        .unwrap();
    for (name, policy) in [
        ("ordered", DeliveryPolicy::Ordered),
        ("latest", DeliveryPolicy::Latest),
        ("lossy", DeliveryPolicy::Lossy),
    ] {
        let counter = closed.clone();
        let limits = MailboxLimits {
            max_items: if policy == DeliveryPolicy::Ordered {
                3
            } else {
                1
            },
            max_bytes: 8,
            max_event_bytes: 1,
        };
        registry
            .register_stream(name, limits, policy, move |config, tx| {
                for &byte in config {
                    tx.try_send(vec![byte]).unwrap();
                }
                if policy != DeliveryPolicy::Ordered {
                    tx.end();
                }
                Ok(Box::new(Live(tx, counter.clone())))
            })
            .unwrap();
    }
    registry.register_surface("pixels", Demo).unwrap();
    registry.register_surface("grid", Demo).unwrap();
    (registry, closed)
}

use glui::{
    AlphaMode, Color, HostedSurface, Line, MountContext, Outcome, PixelFrame, Point,
    PrepareContext, PrepareError, Rect, SurfaceDraw, SurfaceFactory, SurfaceFrame, SurfaceGeometry,
    SurfacePort,
};

use glui::{
    ElementState, InputDisposition, Key, Mode, Preedit, SemanticsAction, SemanticsActionKind,
    SemanticsNode, SemanticsRole, SemanticsTree, SurfaceInput, SurfaceSemantics, SurfaceSession,
    TextClient, TextSnapshot,
};
#[derive(Default)]
struct Grid {
    text: String,
    row: i32,
}

struct Demo;
impl SurfaceFactory for Demo {
    fn session_version(&self) -> Option<u64> {
        Some(1)
    }
    fn validate(&self, _: &[u8]) -> Outcome<()> {
        Ok(())
    }
    fn mount(&self, ctx: MountContext<'_>) -> Box<dyn HostedSurface> {
        let grid = ctx.kind == "grid";
        if grid {
            if let Err(error) = ctx.port.emit(vec![1]) {
                assert!(matches!(error, glui::HostError::NotFound));
            }
        }
        Box::new(Panel {
            state: ctx
                .session
                .and_then(|s| s.downcast::<Grid>().ok())
                .map(|v| *v)
                .unwrap_or_default(),
            preedit: String::new(),
            port: ctx.port,
            grid,
            revision: 0,
        })
    }
}
struct Panel {
    state: Grid,
    preedit: String,
    port: SurfacePort,
    grid: bool,
    revision: u64,
}
impl TextClient for Panel {
    fn snapshot(&self) -> TextSnapshot<'_> {
        let text = &self.state.text;
        TextSnapshot {
            mode: Mode::Text,
            text,
            anchor: text.len(),
            caret: text.len(),
            private: false,
            revision: self.revision,
        }
    }
    fn caret_rect(&self) -> Rect {
        let x = 4. + self.state.text.chars().count() as f64 * 8.;
        Rect::new(x, 4., x + 1., 22.)
    }
    fn preedit(&mut self, edit: Preedit<'_>) {
        self.preedit = edit.text.to_owned();
        self.port.invalidate();
    }
    fn commit(&mut self, text: &str) {
        self.preedit.clear();
        self.state.text.push_str(text);
        self.port.invalidate();
    }
    fn delete_surrounding(&mut self, before: usize, _: usize) {
        let text = &mut self.state.text;
        text.truncate(text.floor_char_boundary(text.len().saturating_sub(before)));
        self.port.invalidate();
    }
    fn cancel_composition(&mut self) {
        self.preedit.clear();
        self.port.invalidate();
    }
}
impl SurfaceSemantics for Panel {
    fn snapshot(&self) -> SemanticsTree {
        SemanticsTree {
            root: 1,
            focused: Some(2),
            nodes: vec![
                SemanticsNode {
                    id: 1,
                    role: SemanticsRole::Grid,
                    label: Some("Grid".into()),
                    value: None,
                    bounds: Rect::new(0., 0., 80., 32.),
                    children: vec![2],
                    actions: vec![],
                },
                SemanticsNode {
                    id: 2,
                    role: SemanticsRole::Cell,
                    label: Some(format!("Row {}", self.state.row)),
                    value: Some(self.state.text.clone()),
                    bounds: Rect::new(0., 0., 80., 32.),
                    children: vec![],
                    actions: vec![SemanticsActionKind::Increment],
                },
            ],
        }
    }
    fn perform(&mut self, action: SemanticsAction) -> InputDisposition {
        if action.id != 2 || action.kind != SemanticsActionKind::Increment {
            return InputDisposition::Unhandled;
        }
        self.state.row += 1;
        self.port.invalidate();
        InputDisposition::Consumed
    }
}
impl HostedSurface for Panel {
    fn focusable(&self) -> bool {
        self.grid
    }
    fn detach_session(&mut self) -> Option<SurfaceSession> {
        self.grid
            .then(|| SurfaceSession::new(std::mem::take(&mut self.state)))
    }
    fn text_client(&mut self) -> Option<&mut dyn TextClient> {
        if self.grid { Some(self) } else { None }
    }
    fn semantics(&mut self) -> Option<&mut dyn SurfaceSemantics> {
        if self.grid { Some(self) } else { None }
    }
    fn input(&mut self, event: SurfaceInput<'_>) -> InputDisposition {
        if !self.grid {
            return InputDisposition::Unhandled;
        }
        match event {
            SurfaceInput::Keyboard(k) if k.state == ElementState::Pressed => {
                if k.modifiers.control && k.logical_key == Key::Character("c") {
                    return InputDisposition::Consumed;
                }
                if let Some(text) = k.text {
                    self.commit(text);
                } else {
                    return InputDisposition::Unhandled;
                }
            }
            SurfaceInput::Wheel(w) => {
                self.state.row -= w.delta.y.signum() as i32;
                self.port.invalidate();
            }
            SurfaceInput::Pointer(_) => (),
            _ => return InputDisposition::Unhandled,
        }
        InputDisposition::Consumed
    }
    fn set_props(&mut self, _: &[u8]) {}
    fn geometry_changed(&mut self, _: &SurfaceGeometry) {}
    fn unmount(&mut self) {
        assert!(self.port.emit(vec![2]).is_err());
    }
    fn prepare(
        &mut self,
        ctx: &mut PrepareContext<'_>,
    ) -> Result<Option<SurfaceFrame>, PrepareError> {
        self.revision += 1;
        let revision = self.revision;
        let (w, h) = ctx.geometry.content_size_px;
        if self.grid {
            let mut draw = SurfaceDraw::builder(revision);
            draw.push_clip(Rect::new(0., 0., w.into(), h.into()))?;
            for x in (0..w).step_by(8) {
                draw.line(
                    Line::new((x as f64, 0.), (x as f64, h as f64)),
                    1.,
                    Color::BLACK,
                )?;
            }
            for y in (0..h).step_by(8) {
                draw.line(
                    Line::new((0., y as f64), (w as f64, y as f64)),
                    1.,
                    Color::BLACK,
                )?;
            }
            draw.monospace_run(
                &mut ctx.text,
                Point::new(3., 3.),
                &format!("{} {}{}", self.state.row, self.state.text, self.preedit),
                14.,
                Color::from_rgb8(30, 120, 200),
            )?;
            draw.pop_clip()?;
            Ok(Some(SurfaceFrame::Draw(draw.finish()?)))
        } else {
            self.port
                .request_frame_at(ctx.now + std::time::Duration::from_millis(16));
            Ok(Some(SurfaceFrame::Pixels(PixelFrame {
                size: (w, h),
                stride: w as usize * 4,
                rgba: [revision as u8, 120, 210, 255]
                    .repeat(w as usize * h as usize)
                    .into(),
                alpha: AlphaMode::Straight,
                revision,
                damage: None,
            })))
        }
    }
}
