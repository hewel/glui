use crate::{
    canvas::{CpuCanvas, viewport},
    fonts::SiteFonts,
};
use anyhow::{Error, Result};
use glui_runtime_core::{
    Cursor, Duration, EventOutcome, HostAction, InputEvent, Instant, Package, Session, Viewport,
    WakePlan,
};

pub struct WebHost {
    session: Session,
    cursor: Cursor,
    pub(crate) text_input: Option<HostAction>,
    active: bool,
    mac: bool,
    canvas: CpuCanvas,
    fonts: SiteFonts,
    pub(crate) epoch: u64,
    hidden_since: Option<Instant>,
    paused: Duration,
}

fn mac_platform() -> bool {
    #[cfg(target_arch = "wasm32")]
    let mac = web_sys::window().is_some_and(|window| {
        let nav = window.navigator();
        let platform = nav.platform().unwrap_or_default();
        platform.starts_with("Mac")
            || platform.starts_with("iP")
            || (platform.is_empty() && nav.user_agent().is_ok_and(|ua| ua.contains("Mac OS")))
    });
    #[cfg(not(target_arch = "wasm32"))]
    let mac = false;
    mac
}

impl WebHost {
    pub fn new(bytes: &[u8], width: f64, height: f64, dpr: f64) -> Result<Self> {
        Self::stage(bytes, width, height, dpr, mac_platform())
    }

    pub(crate) fn stage(
        bytes: &[u8],
        width: f64,
        height: f64,
        dpr: f64,
        mac: bool,
    ) -> Result<Self> {
        Ok(Self {
            session: Session::stage(
                Package::decode(bytes).map_err(Error::msg)?,
                viewport(width, height, dpr)?,
                true,
                None,
                mac,
            )?,
            cursor: Cursor::Default,
            text_input: None,
            active: true,
            mac,
            canvas: CpuCanvas::default(),
            fonts: SiteFonts::default(),
            epoch: 0,
            hidden_since: None,
            paused: Duration::ZERO,
        })
    }

    pub fn replace_package(&mut self, bytes: &[u8]) -> Result<()> {
        let mut candidate = Session::stage(
            Package::decode(bytes).map_err(Error::msg)?,
            self.session.viewport(),
            self.active,
            None,
            self.mac,
        )?;
        self.fonts.apply(&mut candidate);
        self.session.cancel_pointer()?;
        self.session = candidate;
        self.text_input = Some(HostAction::DisableTextInput);
        self.cursor = Cursor::Default;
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
            self.drain_actions();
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
        self.drain_actions();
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

    pub fn viewport(&self) -> Viewport {
        self.session.viewport()
    }

    pub fn cursor(&self) -> Cursor {
        self.cursor
    }

    fn drain_actions(&mut self) {
        drain_actions(&mut self.session, &mut self.cursor, &mut self.text_input);
    }

    #[cfg(any(target_arch = "wasm32", test))]
    pub(crate) fn selected_text(&self) -> Option<&str> {
        self.session.selected_text()
    }

    pub fn handle(&mut self, event: InputEvent<'_>) -> Result<EventOutcome> {
        if let InputEvent::Focused(active) = event {
            self.active = active;
        }
        let outcome = self.session.handle(event);
        self.drain_actions();
        outcome
    }

    pub fn cancel_pointer(&mut self) -> Result<()> {
        let result = self.session.cancel_pointer();
        self.drain_actions();
        result
    }

    pub fn pump(&mut self, now: Instant) -> Result<()> {
        self.session.pump(now)?;
        self.drain_actions();
        Ok(())
    }

    pub fn paint(&mut self, now: Instant) -> Result<Option<&[u8]>> {
        if self.hidden_since.is_some() || self.size() == (0, 0) {
            return Ok(None);
        }
        let plan = self.session.pump(now)?;
        self.drain_actions();
        // Deadlines use wall time, but animation time excludes hidden intervals.
        if plan.wants_frame {
            self.session.frame(now - self.paused)?;
            self.drain_actions();
        } else if !plan.redraw {
            return Ok(None);
        }
        let pixels = self.canvas.render(self.session.prepare_frame()?);
        drain_actions(&mut self.session, &mut self.cursor, &mut self.text_input);
        Ok(Some(pixels))
    }

    pub fn inspect(&self) -> String {
        self.session.inspect().to_string()
    }
}

fn drain_actions(session: &mut Session, cursor: &mut Cursor, text: &mut Option<HostAction>) {
    for action in session.drain_actions() {
        match action {
            HostAction::SetCursor(next) => *cursor = next,
            // Several settles can precede a DOM update. Merge deltas, never across fields.
            HostAction::SyncTextInput(mut next) => {
                if next.enable.is_none()
                    && let Some(HostAction::SyncTextInput(previous)) = text.take()
                {
                    next.enable = previous.enable;
                    next.area = next.area.or(previous.area);
                    next.surrounding = next.surrounding.or(previous.surrounding);
                }
                *text = Some(HostAction::SyncTextInput(next));
            }
            HostAction::DisableTextInput => *text = Some(action),
            HostAction::Window { .. } => {}
        }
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
