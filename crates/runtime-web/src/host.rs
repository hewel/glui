use crate::{
    canvas::{CpuCanvas, viewport},
    fonts::SiteFonts,
};
use anyhow::{Error, Result};
use glui_runtime_core::{
    Duration, ElementState, InputEvent, Instant, MouseButton, Package, PointerKind, Session,
    Viewport, WakePlan,
};

pub struct WebHost {
    session: Session,
    canvas: CpuCanvas,
    fonts: SiteFonts,
    pub(crate) epoch: u64,
    hidden_since: Option<Instant>,
    paused: Duration,
}

fn stage(bytes: &[u8], view: Viewport) -> Result<Session> {
    let package = Package::decode(bytes).map_err(Error::msg)?;
    Session::stage(package, view, true, None, false)
}

impl WebHost {
    pub fn new(bytes: &[u8], width: f64, height: f64, dpr: f64) -> Result<Self> {
        Ok(Self {
            session: stage(bytes, viewport(width, height, dpr)?)?,
            canvas: CpuCanvas::default(),
            fonts: SiteFonts::default(),
            epoch: 0,
            hidden_since: None,
            paused: Duration::ZERO,
        })
    }

    pub fn replace_package(&mut self, bytes: &[u8]) -> Result<()> {
        let mut candidate = stage(bytes, self.session.viewport())?;
        self.fonts.apply(&mut candidate);
        self.session = candidate;
        self.epoch += 1;
        self.paused = Duration::ZERO;
        self.hidden_since = self.hidden_since.map(|_| Instant::now());
        Ok(())
    }

    pub fn register_font(&mut self, bytes: &[u8]) -> usize {
        self.fonts.register(&mut self.session, bytes)
    }

    pub fn resize(&mut self, width: f64, height: f64, dpr: f64) -> Result<()> {
        let next = viewport(width, height, dpr)?;
        let old = self.session.viewport();
        if next.size != old.size || next.scale != old.scale {
            self.session.set_viewport(next)?;
        }
        Ok(())
    }

    pub fn size(&self) -> (u32, u32) {
        self.session.viewport().size
    }

    pub fn set_visibility(&mut self, visible: bool, now: Instant) {
        match (visible, self.hidden_since) {
            (false, None) => self.hidden_since = Some(now),
            (true, Some(start)) => {
                self.paused += now.saturating_duration_since(start);
                self.hidden_since = None;
            }
            _ => {}
        }
    }

    pub fn wake_plan(&mut self, now: Instant) -> WakePlan {
        // Unhandled window actions would otherwise keep an immediate deadline alive.
        self.session.drain_actions();
        if self.hidden_since.is_some() {
            return WakePlan::default();
        }
        let mut plan = self.session.wake_plan(now);
        if self.size() == (0, 0) {
            plan.redraw = false;
            plan.wants_frame = false;
        }
        plan
    }

    pub fn pointer(&mut self, x: f64, y: f64, state: ElementState) -> Result<()> {
        self.session.handle(InputEvent::PointerButton {
            position: (x, y).into(),
            kind: PointerKind::Mouse,
            button: MouseButton::Left,
            state,
        })?;
        Ok(())
    }

    pub fn pump(&mut self, now: Instant) -> Result<()> {
        self.session.pump(now)?;
        Ok(())
    }

    pub fn paint(&mut self, now: Instant) -> Result<Option<&[u8]>> {
        if self.hidden_since.is_some() || self.size() == (0, 0) {
            return Ok(None);
        }
        let plan = self.session.pump(now)?;
        // Deadlines use wall time, but animation time excludes hidden intervals.
        if plan.wants_frame {
            self.session.frame(now - self.paused)?;
        } else if !plan.redraw {
            return Ok(None);
        }
        Ok(Some(self.canvas.render(self.session.prepare_frame()?)))
    }

    pub fn inspect(&self) -> String {
        self.session.inspect().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glui_bytecode::{AttrSource, Content, Kind, Modifier, Op, Site};
    use glui_runtime_core::app::input::editor_package;

    fn label() -> Package {
        let mut package = editor_package();
        package.template.subs[0].sites.push(Site {
            parent: Some(0),
            content: Content::Element {
                kind: Kind::Text,
                style: 0,
                text: "COAST / 046".into(),
                placeholder: String::new(),
                binding: None,
                click: None,
                input: None,
            },
            // Select the site face even when desktop workspace tests enable system fonts.
            modifiers: vec![Modifier::Attr(AttrSource::Static {
                key: "font".into(),
                value: "Glui Grid".into(),
            })],
        });
        package
    }

    #[test]
    fn font_invalidates_paint_and_survives_replacement() -> Result<()> {
        let bytes = label().encode()?;
        let mut host = WebHost::new(&bytes, 240., 60., 1.)?;
        let before = host.paint(Instant::now())?.unwrap().to_vec();
        assert_eq!(host.wake_plan(Instant::now()), WakePlan::default());
        assert_eq!(
            host.register_font(include_bytes!(
                "../../../examples/priv/assets/glui-grid.ttf"
            )),
            1
        );
        let painted = host.paint(Instant::now())?.unwrap().to_vec();
        assert!(before != painted);
        host.replace_package(&bytes)?;
        assert!(host.paint(Instant::now())?.unwrap() == painted);
        Ok(())
    }

    #[test]
    fn failed_decode_verification_and_init_leave_idle_session_intact() -> Result<()> {
        let mut host = WebHost::new(&label().encode()?, 200., 90., 2.)?;
        host.paint(Instant::now())?;
        assert_eq!(host.wake_plan(Instant::now()), WakePlan::default());
        let before = host.inspect();
        let mut invalid = editor_package();
        invalid.program.init = 99;
        let mut failing = editor_package();
        failing.program.functions[0].code = vec![Op::Panic("init failed".into())];
        for bytes in [vec![0], invalid.encode()?, failing.encode()?] {
            assert!(host.replace_package(&bytes).is_err());
            assert_eq!(host.epoch, 0);
            assert_eq!(host.inspect(), before);
            assert_eq!(host.wake_plan(Instant::now()), WakePlan::default());
        }
        Ok(())
    }

    #[test]
    fn invisible_and_empty_surfaces_defer_paint_until_restored() -> Result<()> {
        let mut host = WebHost::new(&label().encode()?, 0., 80., 2.)?;
        for (w, h) in [(0., 80.), (120., 0.)] {
            host.resize(w, h, 2.)?;
            assert!(!host.wake_plan(Instant::now()).redraw);
            assert!(host.paint(Instant::now())?.is_none());
        }
        host.set_visibility(false, Instant::now());
        host.resize(120., 80., 2.)?;
        assert_eq!(host.wake_plan(Instant::now()), WakePlan::default());
        assert!(host.paint(Instant::now())?.is_none());
        host.set_visibility(true, Instant::now());
        assert_eq!(host.paint(Instant::now())?.unwrap().len(), 240 * 160 * 4);
        assert_eq!(host.wake_plan(Instant::now()), WakePlan::default());
        Ok(())
    }
}
