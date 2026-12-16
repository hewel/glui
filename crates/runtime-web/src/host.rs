use crate::{
    WebCapabilities, WebEffects,
    canvas::{CpuCanvas, viewport},
    fonts::SiteFonts,
};
use anyhow::{Error, Result};
use glui_runtime_core::{
    Cursor, EventOutcome, HostAction, InputEvent, Instant, Package, Session, Viewport, WakePlan,
    app::SystemPreferences,
};
use std::sync::Arc;

pub struct WebHost {
    session: Session,
    pub(crate) effects: WebEffects,
    cursor: Cursor,
    pub(crate) text_input: Option<HostAction>,
    active: bool,
    mac: bool,
    canvas: CpuCanvas,
    fonts: SiteFonts,
    pub(crate) epoch: u64,
    hidden: bool,
}

pub(crate) fn mac_platform() -> bool {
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
        Self::mount(
            bytes,
            viewport(width, height, dpr)?,
            mac,
            SystemPreferences::default(),
        )
    }

    pub(crate) fn mount(
        bytes: &[u8],
        viewport: Viewport,
        mac: bool,
        preferences: SystemPreferences,
    ) -> Result<Self> {
        Self::configured(bytes, viewport, mac, preferences, Default::default())
    }

    pub fn configured(
        bytes: &[u8],
        viewport: Viewport,
        mac: bool,
        preferences: SystemPreferences,
        catalog: glui_runtime_core::SurfaceCatalog,
    ) -> Result<Self> {
        let mut effects = WebEffects::default();
        effects.catalog = catalog;
        let mut session = Session::stage_configured(
            Package::decode(bytes).map_err(Error::msg)?,
            viewport,
            true,
            preferences,
            mac,
            effects.clone(),
            Some(Arc::new(effects.clone())),
            effects.catalog.clone(),
        )?;
        session.activate()?;
        if viewport.size == (0, 0) {
            session.set_occluded(true);
        }
        Ok(Self {
            session,
            effects,
            cursor: Cursor::Default,
            text_input: None,
            active: true,
            mac,
            canvas: CpuCanvas::default(),
            fonts: SiteFonts::default(),
            epoch: 0,
            hidden: false,
        })
    }

    pub fn replace_package(&mut self, bytes: &[u8]) -> Result<()> {
        self.replace_package_with_storage(bytes, false)
    }

    pub fn set_capabilities(&self, capabilities: WebCapabilities) {
        self.effects.set_capabilities(capabilities);
    }

    pub fn reset_storage(&self) {
        self.effects.reset_storage();
    }

    /// Opt in to retaining data only for trusted reloads of the same project.
    pub fn replace_package_with_storage(
        &mut self,
        bytes: &[u8],
        preserve_storage: bool,
    ) -> Result<()> {
        let package = Package::decode(bytes).map_err(Error::msg)?;
        let effects = self
            .effects
            .replacement(preserve_storage && package.namespace == self.session.namespace());
        let mut candidate = Session::stage_configured(
            package,
            self.session.viewport(),
            self.active,
            self.session.preferences().clone(),
            self.mac,
            effects.clone(),
            Some(Arc::new(effects.clone())),
            effects.catalog.clone(),
        )?;
        self.fonts.apply(&mut candidate);
        self.session.replace(candidate, preserve_storage)?;
        self.epoch += 1;
        self.effects = effects;
        self.text_input = Some(HostAction::DisableTextInput);
        self.cursor = Cursor::Default;
        if self.hidden || self.size() == (0, 0) {
            self.session.set_occluded(true);
        }
        Ok(())
    }

    pub fn set_preferences(&mut self, preferences: SystemPreferences) -> Result<()> {
        self.session.set_preferences(preferences)?;
        self.drain_actions();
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
            self.session
                .set_occluded(next.size == (0, 0) || self.hidden);
            self.drain_actions();
        }
        Ok(())
    }

    pub fn size(&self) -> (u32, u32) {
        self.session.viewport().size
    }

    pub fn set_visibility(&mut self, visible: bool, now: Instant) {
        self.hidden = !visible;
        self.session
            .set_occluded_at(self.hidden || self.size() == (0, 0), now);
    }

    pub fn wake_plan(&mut self, now: Instant) -> WakePlan {
        self.drain_actions();
        if self.hidden {
            return WakePlan::default();
        }
        let mut plan = self.session.wake_plan(now);
        if self.size() == (0, 0) {
            plan.redraw = false;
            plan.wants_frame = false;
            plan.is_animating = false;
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
    pub(crate) fn selected_text(&self) -> Option<std::borrow::Cow<'_, str>> {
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
        if self.hidden || self.size() == (0, 0) {
            return Ok(None);
        }
        let plan = self.session.pump(now)?;
        self.drain_actions();
        if !plan.needs_frame() {
            return Ok(None);
        }
        let pixels = self.canvas.render(self.session.advance_frame(now)?);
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
                    && previous.client == next.client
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
    use glui_bytecode::abi::{self, Effect, Error as ErrorTag};
    use glui_bytecode::{
        AttrSource, Content, Function, Kind, Modifier, Op, Site, Style, abi::Subscription,
    };
    use glui_runtime_core::Duration;
    use glui_runtime_core::app::input::editor_package;

    #[test]
    fn hosted_canvas_repaints_and_replacement_discards_old_wakes() -> Result<()> {
        use glui_runtime_core::app::input::surface_fixture::{Probe, surface_package};
        let probe = Probe::default();
        let bytes = surface_package().encode()?;
        let mut host = WebHost::configured(
            &bytes,
            viewport(96., 96., 1.)?,
            false,
            Default::default(),
            probe.catalog(),
        )?;
        let first = host.paint(Instant::now())?.unwrap().to_vec();
        let port = probe.0.lock().unwrap().ports[0].clone();
        port.invalidate();
        assert_ne!(host.paint(Instant::now())?.unwrap(), first);
        host.set_visibility(false, Instant::now());
        port.invalidate();
        assert!(host.paint(Instant::now())?.is_none());
        host.set_visibility(true, Instant::now());
        assert!(host.paint(Instant::now())?.is_some());
        host.replace_package(&bytes)?;
        host.paint(Instant::now())?;
        port.invalidate();
        assert!(host.paint(Instant::now())?.is_none());
        assert_eq!(probe.0.lock().unwrap().unmounts, 1);
        Ok(())
    }

    #[test]
    fn only_trusted_compatible_candidates_attach_sessions() -> Result<()> {
        use glui_runtime_core::app::input::surface_fixture::{Probe, surface_package};
        let probe = Probe::default();
        probe.0.lock().unwrap().version = Some(1);
        let mut p = surface_package();
        p.program.model_schema = "same".into();
        let bytes = p.encode()?;
        let mut host = WebHost::configured(
            &bytes,
            viewport(100., 100., 1.)?,
            false,
            Default::default(),
            probe.catalog(),
        )?;
        host.paint(Instant::now())?;
        probe.0.lock().unwrap().commits.push("kept".into());
        assert!(host.replace_package_with_storage(b"bad", true).is_err());
        assert_eq!(host.epoch, 0);
        host.replace_package_with_storage(&bytes, true)?;
        host.replace_package(&bytes)?;
        assert_eq!(
            probe.0.lock().unwrap().restored,
            [None, Some("kept".into()), None]
        );
        Ok(())
    }

    // Run one startup effect. The callback compares text replies in the VM
    // (inspect redacts strings), and distinguishes denials from missing files.
    fn effect_package(
        effect: Effect,
        key: &str,
        value: Option<&str>,
        expected: Option<&str>,
    ) -> Package {
        let mut package = editor_package();
        package.permissions.push("filesystem".into());
        package.program.subscriptions = None;
        let functions = &mut package.program.functions;
        let mut init = vec![Op::Text(0, key.into()), Op::Closure(1, 3, vec![])];
        let args = if let Some(value) = value {
            init.push(Op::Text(2, value.into()));
            vec![0, 2, 1]
        } else {
            vec![0, 1]
        };
        init.extend([
            Op::MakeVariant(2, effect as u16, args),
            Op::MakeVariant(3, 0, vec![0, 2]),
            Op::Return(3),
        ]);
        functions[0].code = init;
        let mut callback = vec![
            Op::Field(1, 0, 0),
            Op::SwitchTag(0, vec![(abi::OK, 9)], Some(2)),
            Op::SwitchTag(
                1,
                vec![
                    (ErrorTag::PermissionDenied as u16, 3),
                    (ErrorTag::NotFound as u16, 5),
                ],
                Some(7),
            ),
            Op::Int(0, -1),
            Op::Return(0),
            Op::Int(0, -2),
            Op::Return(0),
            Op::Int(0, -3),
            Op::Return(0),
        ];
        if let Some(expected) = expected {
            callback.extend([Op::Text(2, expected.into()), Op::Eq(0, 1, 2)]);
        } else {
            callback.push(Op::Int(0, 1));
        }
        callback.push(Op::Return(0));
        functions[3].code = callback;
        package
    }

    fn delivered(host: &mut WebHost, expected: &str) -> Result<()> {
        host.pump(Instant::now())?;
        assert_eq!(host.session.inspect()["model"], expected);
        Ok(())
    }

    #[test]
    fn host_services_check_grants_before_availability_and_discard_old_callbacks() -> Result<()> {
        for stream in [false, true] {
            for bytes in [false, true] {
                let mut p = effect_package(Effect::Read, "demo", None, None);
                let f = &mut p.program.functions;
                let data = if bytes || stream {
                    Op::BitArray(2, vec![])
                } else {
                    Op::Text(2, "text".into())
                };
                let mut code = vec![Op::Text(0, "demo".into()), Op::Closure(1, 3, vec![]), data];
                if stream {
                    p.program.subscriptions = Some(2);
                    code.extend([
                        Op::MakeVariant(3, Subscription::Host as u16, vec![0, 0, 2, 1]),
                        Op::Return(3),
                    ]);
                    f[2].code = code;
                    f[0].code = vec![
                        Op::Int(0, 0),
                        Op::MakeVariant(1, 0, vec![]),
                        Op::MakeVariant(2, 0, vec![0, 1]),
                        Op::Return(2),
                    ];
                } else {
                    let tag = if bytes {
                        Effect::HostBytes
                    } else {
                        Effect::Host
                    };
                    code.extend([
                        Op::MakeVariant(2, tag as u16, vec![0, 0, 2, 1]),
                        Op::MakeVariant(3, 0, vec![0, 2]),
                        Op::Return(3),
                    ]);
                    f[0].code = code;
                }
                f[3].code = vec![
                    Op::Field(1, 0, 0),
                    Op::SwitchTag(
                        1,
                        vec![
                            (ErrorTag::PermissionDenied as u16, 2),
                            (ErrorTag::Platform as u16, 4),
                        ],
                        Some(6),
                    ),
                    Op::Int(0, -1),
                    Op::Return(0),
                    Op::Int(0, -3),
                    Op::Return(0),
                    Op::Int(0, 99),
                    Op::Return(0),
                ];
                let denied = p.encode()?;
                let mut host = WebHost::new(&denied, 80., 40., 1.)?;
                delivered(&mut host, "-1")?;
                p.permissions.push("host".into());
                host.replace_package(&p.encode()?)?;
                delivered(&mut host, "-3")?;
                host.replace_package(&denied)?;
                host.replace_package(&editor_package().encode()?)?;
                let initial = host.session.inspect()["model"].clone();
                host.pump(Instant::now())?;
                assert_eq!(host.session.inspect()["model"], initial);
            }
        }
        Ok(())
    }

    #[test]
    fn hover_repaints_continuous_shoulders_on_canvas() -> Result<()> {
        use glui_bytecode::StyleRule;
        use glui_runtime_core::PointerKind;

        let mut package = editor_package();
        let style = &mut package.template.styles[0];
        let base = StyleRule::default();
        style.property(base, "background", [0; 4]).unwrap();
        style.property(base, "radius", [24, 0, 0, 0]).unwrap();
        style.property(base, "corner_shape", [0; 4]).unwrap();
        style
            .property(base.and("hover", 0).unwrap(), "corner_shape", [1, 0, 0, 0])
            .unwrap();

        let mut host = WebHost::new(&package.encode()?, 100., 100., 1.)?;
        let shoulder = |host: &mut WebHost| -> Result<_> {
            let rgba = host.paint(Instant::now())?.expect("expected repaint");
            // A continuous black panel exposes more white canvas near the tangent.
            let strip = &rgba[16 * 4..32 * 4];
            Ok(strip.iter().copied().map(u32::from).sum::<u32>())
        };
        let round = shoulder(&mut host)?;
        host.handle(InputEvent::PointerMoved {
            position: (50., 50.).into(),
            kind: PointerKind::Mouse,
        })?;
        let continuous = shoulder(&mut host)?;
        assert!(continuous > round);
        host.handle(InputEvent::PointerLeft {
            position: None,
            kind: PointerKind::Mouse,
        })?;
        assert_eq!(shoulder(&mut host)?, round);
        Ok(())
    }

    #[test]
    fn sandbox_reload_reset_and_project_isolation() -> Result<()> {
        let path = "review/preview.txt";
        let write = effect_package(Effect::WriteFile, path, Some("preview"), None).encode()?;
        let mut reader = effect_package(Effect::ReadFile, path, None, Some("preview"));
        let read = reader.encode()?;
        let mut host = WebHost::new(&write, 80., 40., 1.)?;
        delivered(&mut host, "1")?;
        assert!(host.replace_package(b"invalid").is_err());
        host.replace_package_with_storage(&read, true)?;
        delivered(&mut host, "true")?;
        host.reset_storage();
        host.replace_package_with_storage(&read, true)?;
        delivered(&mut host, "-2")?;
        host.replace_package(&write)?;
        host.replace_package(&read)?;
        delivered(&mut host, "-2")?;
        host.replace_package(&write)?;
        reader.namespace = "other".into();
        host.replace_package_with_storage(&reader.encode()?, true)?;
        delivered(&mut host, "-2")
    }

    #[test]
    fn local_effects_do_not_alias_sandbox_files() -> Result<()> {
        let persist = effect_package(Effect::Persist, "key", Some("local"), None).encode()?;
        let mut host = WebHost::new(&persist, 80., 40., 1.)?;
        delivered(&mut host, "1")?;
        for (effect, value, expected, result) in [
            (Effect::WriteFile, Some("file"), None, "1"),
            (Effect::Read, None, Some("local"), "true"),
            (Effect::Remove, None, None, "1"),
            (Effect::Read, None, None, "-2"),
            (Effect::ReadFile, None, Some("file"), "true"),
        ] {
            host.replace_package_with_storage(
                &effect_package(effect, "key", value, expected).encode()?,
                true,
            )?;
            delivered(&mut host, result)?;
        }
        Ok(())
    }

    #[test]
    fn both_package_and_host_must_grant_filesystem() -> Result<()> {
        let mut package = effect_package(Effect::WriteFile, "review/preview.txt", Some("x"), None);
        let declared = package.encode()?;
        package.permissions.clear();
        let mut host = WebHost::new(&package.encode()?, 80., 40., 1.)?;
        delivered(&mut host, "-1")?;
        host.set_capabilities(WebCapabilities {
            memory_files: false,
            clipboard_write: false,
        });
        host.replace_package(&declared)?;
        delivered(&mut host, "-1")
    }

    #[test]
    fn markdown_is_pure_and_delivers_the_parsed_document() -> Result<()> {
        let mut package = effect_package(
            Effect::Markdown,
            "# Hi",
            None,
            Some(r#"[["heading","1",[["text","Hi",[]]]]]"#),
        );
        package.permissions.clear();
        let mut host = WebHost::new(&package.encode()?, 80., 40., 1.)?;
        delivered(&mut host, "true")
    }

    const GRID: &[u8] = include_bytes!("../../../examples/priv/assets/glui-grid.ttf");

    // The model is elapsed milliseconds. Like design, finish on reduced motion
    // and unsubscribe from frames once the track reaches its end.
    fn animation() -> Package {
        let mut package = editor_package();
        let functions = &mut package.program.functions;
        functions[0].code = vec![
            Op::Int(0, 0),
            Op::MakeVariant(1, 0, vec![]),
            Op::MakeVariant(2, 0, vec![0, 1]),
            Op::Return(2),
        ];
        functions[2].registers = 6;
        functions[2].code = vec![
            Op::Text(1, "motion".into()),
            Op::Closure(2, 4, vec![]),
            Op::MakeVariant(3, Subscription::Platform as u16, vec![1, 2]),
            Op::Int(1, 60_000),
            Op::Lt(2, 0, 1),
            Op::SwitchTag(2, vec![(0, 10)], Some(6)),
            Op::Closure(2, 3, vec![]),
            Op::MakeVariant(4, Subscription::Frame as u16, vec![2]),
            Op::List(5, vec![3, 4], None),
            Op::MakeVariant(3, Subscription::Batch as u16, vec![5]),
            Op::Return(3),
        ];
        functions.push(Function {
            name: "motion".into(),
            arity: 1,
            registers: 3,
            locations: vec![],
            code: vec![
                Op::Text(1, "reduced".into()),
                Op::Eq(2, 0, 1),
                Op::SwitchTag(2, vec![(1, 5)], Some(3)),
                Op::Int(0, 0),
                Op::Return(0),
                Op::Int(0, 60_000),
                Op::Return(0),
            ],
        });
        package
    }

    #[test]
    fn frames_exclude_hidden_time_and_stop_on_completion_or_reduced_motion() -> Result<()> {
        let bytes = animation().encode()?;
        let mut host = WebHost::new(&bytes, 80., 40., 1.)?;
        let start = Instant::now();
        let elapsed = |host: &WebHost| {
            host.session.inspect()["model"]
                .as_str()
                .unwrap()
                .parse::<u64>()
                .unwrap()
        };
        assert!(host.wake_plan(start).wants_frame);
        host.paint(start)?;
        let first = elapsed(&host);
        assert!(!host.wake_plan(start).is_animating);
        host.set_visibility(false, start);
        let resume = start + Duration::from_secs(90);
        host.set_visibility(false, resume);
        assert!(host.paint(resume)?.is_none());
        assert_eq!(host.wake_plan(resume), WakePlan::default());
        host.set_visibility(true, resume);
        host.paint(resume + Duration::from_millis(16))?;
        assert_eq!(elapsed(&host), first + 16);
        assert!(!host.wake_plan(resume).is_animating);
        let end = resume + Duration::from_secs(60);
        host.paint(end)?;
        assert_eq!(elapsed(&host), first + 60_000);
        assert_eq!(host.wake_plan(end), WakePlan::default());
        assert!(host.paint(end)?.is_none());

        host.replace_package(&bytes)?;
        assert!(host.wake_plan(end).wants_frame);
        let reduced = SystemPreferences {
            reduced_motion: true,
            color_scheme: Some(true),
            high_contrast: true,
            locale: "ar".into(),
            ..Default::default()
        };
        host.set_preferences(reduced.clone())?;
        assert!(!host.wake_plan(end).wants_frame);
        assert!(host.paint(end)?.is_some());
        assert_eq!(elapsed(&host), 60_000);
        host.set_preferences(reduced.clone())?;
        assert_eq!(host.wake_plan(end), WakePlan::default());
        host.replace_package(&bytes)?;
        assert_eq!(host.session.preferences(), &reduced);
        assert!(!host.wake_plan(end).wants_frame);
        host.set_preferences(SystemPreferences::default())?;
        assert!(host.wake_plan(end).wants_frame);
        Ok(())
    }

    fn add_image(package: &mut Package, path: &str, data: &[u8]) {
        package.assets.insert(path.into(), data.to_vec());
        let mut style = Style::default();
        for (name, value) in [("width", 128), ("height", 48)] {
            style
                .property(Default::default(), name, [value, 0, 0, 0])
                .unwrap();
        }
        package.template.styles.push(style);
        package.template.subs[0].sites.push(Site {
            parent: Some(0),
            content: Content::Element {
                kind: Kind::Column,
                style: 1,
                text: String::new(),
                placeholder: String::new(),
                binding: None,
                click: None,
                input: None,
            },
            modifiers: vec![Modifier::Attr(AttrSource::Static {
                key: "image".into(),
                value: format!("asset:{path}"),
            })],
        });
    }

    fn settled_pixels(host: &mut WebHost) -> Result<Vec<u8>> {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut pixels = Vec::new();
        loop {
            let now = Instant::now();
            assert!(now < deadline, "asset decode timed out");
            if let Some(frame) = host.paint(now)? {
                pixels.clear();
                pixels.extend_from_slice(frame);
            }
            if host.wake_plan(now) == WakePlan::default() {
                return Ok(pixels);
            }
            std::thread::yield_now();
        }
    }

    #[test]
    fn bundled_formats_paint_chart_pixels() -> Result<()> {
        for (path, data) in [
            (
                "chart.png",
                include_bytes!("../../../examples/priv/assets/tidal-chart.png").as_slice(),
            ),
            (
                "chart.jpg",
                include_bytes!("../../../examples/priv/assets/tidal-chart.jpg").as_slice(),
            ),
            (
                "chart.webp",
                include_bytes!("../../../examples/priv/assets/tidal-chart.webp").as_slice(),
            ),
            (
                "chart.svg",
                include_bytes!("../../../examples/priv/assets/tidal-chart.svg").as_slice(),
            ),
        ] {
            let mut package = editor_package();
            add_image(&mut package, path, data);
            let mut host = WebHost::new(&package.encode()?, 128., 48., 1.)?;
            assert!(
                settled_pixels(&mut host)?
                    .chunks_exact(4)
                    .any(|p| i16::from(p[1]) - i16::from(p[0]) > 20),
                "{path}"
            );
        }
        Ok(())
    }

    #[test]
    fn site_font_rerasterizes_cached_svg_text() -> Result<()> {
        let mut package = editor_package();
        add_image(&mut package, "label.svg", br#"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="48"><text x="4" y="36" font-family="Glui Grid" font-size="32">COAST</text></svg>"#);
        let mut host = WebHost::new(&package.encode()?, 128., 48., 1.)?;
        let before = settled_pixels(&mut host)?;
        assert_eq!(host.register_font(GRID), 1);
        let after = settled_pixels(&mut host)?;
        assert!(after != before && after.chunks_exact(4).any(|p| p[0] < 128));
        host.replace_package(&package.encode()?)?;
        assert!(settled_pixels(&mut host)? == after);
        Ok(())
    }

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
        let mut package = label();
        if let Content::Element { kind, .. } = &mut package.template.subs[0].sites[0].content {
            *kind = Kind::Row;
        }
        let bytes = package.encode()?;
        let mut host = WebHost::new(&bytes, 240., 60., 1.)?;
        let before = host.paint(Instant::now())?.unwrap().to_vec();
        let bounds = host.session.inspect()["nodes"][1]["bounds"].clone();
        assert_eq!(host.wake_plan(Instant::now()), WakePlan::default());
        assert_eq!(host.register_font(GRID), 1);
        let painted = host.paint(Instant::now())?.unwrap().to_vec();
        assert_ne!(bounds, host.session.inspect()["nodes"][1]["bounds"]);
        assert!(before != painted);
        host.replace_package(&bytes)?;
        assert!(host.paint(Instant::now())?.unwrap() == painted);
        Ok(())
    }

    #[test]
    fn hundred_switches_isolate_assets_fonts_and_pending_frames() -> Result<()> {
        let mut a = label();
        a.template.subs[0].sites[1].modifiers = vec![Modifier::Attr(AttrSource::Static {
            key: "font".into(),
            value: "asset:grid.ttf".into(),
        })];
        // Give text its own half of the surface even when no fallback face is installed.
        a.template.styles[0]
            .property(Default::default(), "height", [48, 0, 0, 0])
            .unwrap();
        let mut b = a.clone();
        a.assets.insert("grid.ttf".into(), GRID.to_vec());
        add_image(&mut a, "logo.svg", br#"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="48"><rect width="128" height="48" fill="red"/></svg>"#);
        add_image(&mut b, "logo.svg", br#"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="48"><rect width="128" height="48" fill="blue"/></svg>"#);
        a.program = animation().program;
        let packages = [a.encode()?, b.encode()?];
        let mut host = WebHost::new(&packages[0], 128., 96., 1.)?;
        let mut reference = [Vec::new(), Vec::new()];
        for epoch in 0..=100 {
            let i = epoch as usize % 2;
            if epoch != 0 {
                host.replace_package(&packages[i])?;
            }
            assert_eq!(host.epoch, epoch);
            let now = Instant::now();
            assert_eq!(host.wake_plan(now).wants_frame, i == 0);
            if i == 0 {
                assert_eq!(host.session.inspect()["model"], "0");
                assert!(host.session.frame(now + Duration::from_secs(61))?);
                assert!(!host.wake_plan(now).wants_frame);
            }
            let pixels = settled_pixels(&mut host)?;
            let color = if i == 0 {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 255]
            };
            assert!(pixels.chunks_exact(4).any(|p| p == color));
            if epoch < 2 {
                reference[i] = pixels;
            } else {
                assert!(pixels == reference[i], "stale pixels at switch {epoch}");
            }
            assert!(host.paint(now + Duration::from_secs(120))?.is_none());
            if i == 0 {
                host.set_preferences(SystemPreferences {
                    reduced_motion: true,
                    ..Default::default()
                })?;
                host.set_preferences(SystemPreferences::default())?;
                assert!(host.wake_plan(now).wants_frame);
            }
        }
        let text_end = 128 * 4 * 48;
        assert!(reference[0][..text_end] != reference[1][..text_end]);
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
            assert_eq!(host.wake_plan(Instant::now()), WakePlan::default());
            assert!(host.paint(Instant::now())?.is_none());
        }
        host.set_visibility(false, Instant::now());
        host.resize(120., 80., 2.)?;
        assert_eq!(host.wake_plan(Instant::now()), WakePlan::default());
        assert!(host.paint(Instant::now())?.is_none());
        host.set_visibility(true, Instant::now());
        assert_eq!(host.paint(Instant::now())?.unwrap().len(), 240 * 160 * 4);
        assert_eq!(host.wake_plan(Instant::now()), WakePlan::default());
        host.resize(0., 0., 1.)?;
        host.replace_package(&animation().encode()?)?;
        assert_eq!(host.wake_plan(Instant::now()), WakePlan::default());
        host.resize(120., 80., 1.)?;
        assert!(host.paint(Instant::now())?.is_some());
        let plan = host.wake_plan(Instant::now());
        assert!(plan.wants_frame && !plan.is_animating && !plan.redraw);
        Ok(())
    }
}
