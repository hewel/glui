use super::editor_package;
use crate::{Package, surface::*};
use glui_bytecode::{
    Content, FragmentShape, Function, Modifier, Op, Site, Slot, SlotKind, Style, StyleSource,
    abi::ViewTag,
};
use std::sync::{Arc, Mutex};

pub fn surface_package() -> Package {
    let mut p = editor_package();
    p.permissions = vec!["host".into(), "host:panel".into()];
    p.program.subscriptions = None;
    p.program.functions.push(Function {
        name: "panel".into(),
        arity: 1,
        registers: 4,
        locations: vec![],
        code: vec![
            Op::Text(1, "panel".into()),
            Op::BitArray(2, vec![]),
            Op::MakeVariant(3, ViewTag::Surface as u16, vec![1, 0, 2]),
            Op::Return(3),
        ],
    });
    p.program.slots.push(Slot {
        function: 4,
        reads: None,
        owner: 0,
        inputs: vec![],
        kind: SlotKind::Binding,
    });
    let mut style = Style::default();
    for name in ["width", "height"] {
        style
            .property(Default::default(), name, [48, 0, 0, 0])
            .unwrap()
    }
    p.template.styles.push(style);
    p.template.subs[0].sites.push(Site {
        parent: Some(0),
        content: Content::Fragment {
            slot: 0,
            shape: FragmentShape::Node,
        },
        modifiers: vec![Modifier::Style(StyleSource::Static(1))],
    });
    p
}
pub type Candidate = fn(&mut PrepareContext<'_>, u64) -> Result<Option<SurfaceFrame>, PrepareError>;
#[derive(Default)]
pub struct Observations {
    pub ports: Vec<SurfacePort>,
    pub prepares: u64,
    pub unmounts: usize,
    pub updates: usize,
    pub geometry: Vec<SurfaceGeometry>,
    pub invalidate_during_prepare: bool,
    pub draw: bool,
    pub interactive: bool,
    pub next_caret: Option<Rect>,
    pub caret: Option<Rect>,
    pub next_cursor: Option<Cursor>,
    pub cursor: Option<Cursor>,
    pub version: Option<u64>,
    pub restored: Vec<Option<String>>,
    pub focus: Vec<bool>,
    pub keys: Vec<(String, bool, bool)>,
    pub observe_key: Option<fn(SurfaceKey<'_>)>,
    pub modifiers: Vec<(Modifiers, ModifierDetails)>,
    pub pointers: Vec<SurfacePointer>,
    pub wheels: Vec<SurfaceWheel>,
    pub commits: Vec<String>,
    pub actions: Vec<u64>,
    pub cancellations: usize,
    pub candidate: Option<Candidate>,
    pub observe_text: Option<Box<dyn FnMut(&mut TextService<'_>) + Send>>,
    pub limits: Vec<FrameLimits>,
    pub rejections: Vec<FrameLimit>,
}
#[derive(Default, Clone)]
pub struct Probe(pub Arc<Mutex<Observations>>);
impl Probe {
    pub fn catalog(&self) -> SurfaceCatalog {
        let mut c = SurfaceCatalog::default();
        c.register("panel", self.clone()).unwrap();
        c
    }
}
impl SurfaceFactory for Probe {
    fn session_version(&self) -> Option<u64> {
        self.0.lock().unwrap().version
    }
    fn validate(&self, props: &[u8]) -> Outcome<()> {
        if props == [255] {
            return Err(crate::HostError::InvalidRequest("bad props".into()));
        }
        Ok(())
    }
    fn mount(&self, ctx: MountContext<'_>) -> Box<dyn HostedSurface> {
        let mut state = self.0.lock().unwrap();
        state.ports.push(ctx.port);
        state.restored.push(
            ctx.session
                .map(|session| *session.downcast::<String>().ok().unwrap()),
        );
        Box::new(self.clone())
    }
}
impl HostedSurface for Probe {
    fn detach_session(&mut self) -> Option<SurfaceSession> {
        Some(SurfaceSession::new(self.0.lock().unwrap().commits.concat()))
    }
    fn focusable(&self) -> bool {
        self.0.lock().unwrap().interactive
    }
    fn cursor(&self, local: Point) -> Option<Cursor> {
        if local.x < 16. {
            self.0.lock().unwrap().cursor
        } else {
            None
        }
    }
    fn text_client(&mut self) -> Option<&mut dyn TextClient> {
        if self.focusable() { Some(self) } else { None }
    }
    fn semantics(&mut self) -> Option<&mut dyn SurfaceSemantics> {
        if self.focusable() { Some(self) } else { None }
    }
    fn input(&mut self, event: SurfaceInput<'_>) -> InputDisposition {
        let mut s = self.0.lock().unwrap();
        if !s.interactive {
            return InputDisposition::Unhandled;
        }
        match event {
            SurfaceInput::Focus(value) => s.focus.push(value),
            SurfaceInput::ModifiersChanged(modifiers, details) => {
                s.modifiers.push((modifiers, details))
            }
            SurfaceInput::Keyboard(key) => {
                if let Some(observe) = s.observe_key {
                    observe(key);
                }
                let value = match key.logical_key {
                    Key::Character(value) => value,
                    Key::Dead(_) => "Dead",
                    Key::Named(value) if value.starts_with('F') || value == "Escape" => value,
                    _ => return InputDisposition::Unhandled,
                };
                s.keys
                    .push((value.into(), key.state == ElementState::Pressed, key.repeat));
            }
            SurfaceInput::Pointer(p) => s.pointers.push(p),
            SurfaceInput::Wheel(w) => s.wheels.push(w),
        }
        InputDisposition::Consumed
    }
    fn geometry_changed(&mut self, g: &SurfaceGeometry) {
        self.0.lock().unwrap().geometry.push(*g)
    }
    fn set_props(&mut self, _: &[u8]) {
        self.0.lock().unwrap().updates += 1
    }
    fn unmount(&mut self) {
        self.0.lock().unwrap().unmounts += 1
    }
    fn frame_rejected(&mut self, limit: FrameLimit) {
        self.0.lock().unwrap().rejections.push(limit);
    }
    fn prepare(
        &mut self,
        ctx: &mut PrepareContext<'_>,
    ) -> Result<Option<SurfaceFrame>, PrepareError> {
        let mut state = self.0.lock().unwrap();
        state.prepares += 1;
        let revision = state.prepares;
        state.limits.push(ctx.limits);
        if let Some(observe) = &mut state.observe_text {
            observe(&mut ctx.text);
        }
        if let Some(candidate) = state.candidate {
            drop(state);
            return candidate(ctx, revision);
        }
        state.caret = state.next_caret;
        state.cursor = state.next_cursor;
        if std::mem::take(&mut state.invalidate_during_prepare) {
            state.ports.last().unwrap().invalidate()
        }
        let (w, h) = ctx.geometry.content_size_px;
        let frame = PixelFrame {
            size: (w, h),
            stride: w as usize * 4,
            revision,
            damage: None,
            alpha: AlphaMode::Straight,
            rgba: [(revision * 53) as u8, 30, 100, 255]
                .repeat(w as usize * h as usize)
                .into(),
        };
        if !state.draw {
            return Ok(Some(SurfaceFrame::Pixels(frame)));
        }
        let mut d = SurfaceDraw::builder(revision);
        let bounds = Rect::new(0., 0., w.into(), h.into());
        d.push_clip(bounds)?;
        d.push_clip(bounds.inset(-1.))?;
        d.image(bounds, frame)?;
        d.text(&mut ctx.text, Point::new(2., 3.), "abc", 12., Color::WHITE)?;
        d.pop_clip()?;
        d.pop_clip()?;
        Ok(Some(SurfaceFrame::Draw(d.finish()?)))
    }
}
impl TextClient for Probe {
    fn snapshot(&self) -> TextSnapshot<'_> {
        TextSnapshot {
            mode: Mode::Text,
            revision: 1,
            text: "a文b",
            anchor: 1,
            caret: 4,
            private: false,
        }
    }
    fn caret_rect(&self) -> Rect {
        self.0
            .lock()
            .unwrap()
            .caret
            .unwrap_or(Rect::new(3., 4., 4., 15.))
    }
    fn preedit(&mut self, _: Preedit<'_>) {}
    fn commit(&mut self, text: &str) {
        self.0.lock().unwrap().commits.push(text.into());
    }
    fn delete_surrounding(&mut self, _: usize, _: usize) {}
    fn cancel_composition(&mut self) {
        self.0.lock().unwrap().cancellations += 1;
    }
}
impl SurfaceSemantics for Probe {
    fn snapshot(&self) -> SemanticsTree {
        SemanticsTree {
            root: u64::MAX,
            focused: Some(u64::MAX),
            nodes: vec![SemanticsNode {
                id: u64::MAX,
                role: SemanticsRole::Button,
                label: Some("Virtual".into()),
                value: None,
                bounds: Rect::new(0., 0., 24., 24.),
                children: vec![],
                actions: vec![SemanticsActionKind::Click, SemanticsActionKind::Focus],
            }],
        }
    }
    fn perform(&mut self, action: SemanticsAction) -> InputDisposition {
        self.0.lock().unwrap().actions.push(action.id);
        InputDisposition::Consumed
    }
}
