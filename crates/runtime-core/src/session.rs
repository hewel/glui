use std::{
    cell::RefCell,
    sync::{Arc, Mutex, mpsc::Receiver},
};

use crate::app::{
    App, AppBackend, SystemPreferences, TURN_BUDGET, WindowGroup,
    effects::{Effects, backend::*},
    input::Input,
};
use crate::{
    Duration, EventOutcome, Host, HostAction, InputEvent, Instant, Package, PaintList, Viewport,
};
use anyhow::{Result, bail, ensure};
use glui_bytecode::abi::StreamFormat;

#[cfg(test)]
mod tests;

/// One mounted package. Its app owns the shared resource bundle and all paint caches.
pub struct Session {
    app: App<Portable>,
    input: Input,
    host: Surface,
    dirty: bool,
}

struct Surface {
    viewport: Viewport,
    actions: RefCell<Vec<HostAction>>,
}
impl Host for Surface {
    fn viewport(&self) -> Viewport {
        self.viewport
    }
    fn emit(&self, action: HostAction) {
        self.actions.borrow_mut().push(action);
    }
}

/// Schedule a paint for `redraw`, Gleam subscriptions (`wants_frame`) or
/// runtime motion (`is_animating`). Pump at `deadline` even without a paint.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WakePlan {
    pub redraw: bool,
    pub wants_frame: bool,
    pub is_animating: bool,
    pub deadline: Option<Instant>,
}

impl WakePlan {
    pub fn needs_frame(&self) -> bool {
        self.redraw || self.wants_frame || self.is_animating
    }
}

/// A settled view, borrowed until the host has finished painting or recording.
pub struct PreparedFrame<'a> {
    app: RefCell<&'a mut App<Portable>>,
    active: bool,
    pub size: (u32, u32),
    pub scale: f64,
}
impl PreparedFrame<'_> {
    pub fn paint_into(&self, target: &mut impl anyrender::PaintScene) {
        let app = &mut **self.app.borrow_mut();
        app.painter.paint(
            &app.scene,
            target,
            self.size,
            self.scale,
            app.hovered,
            app.focused.filter(|_| self.active),
            app.pressed,
        );
    }
    /// Replace the previous contents, retaining the list's allocations.
    pub fn record_into(&self, list: &mut PaintList) {
        let app = &mut **self.app.borrow_mut();
        app.painter.paint_list(
            &app.scene,
            list,
            self.size,
            self.scale,
            app.hovered,
            app.focused.filter(|_| self.active),
            app.pressed,
        );
    }
}

impl Session {
    /// Stage with a Rust surface catalog and no ambient platform services.
    pub fn stage_with_surfaces(
        package: Package,
        viewport: Viewport,
        catalog: crate::SurfaceCatalog,
    ) -> Result<Self> {
        Self::mount(
            package,
            viewport,
            true,
            SystemPreferences::default(),
            false,
            Portable {
                catalog,
                ..Default::default()
            },
        )
    }
    pub fn set_wakeup(&self, wake: impl Fn() + Send + Sync + 'static) {
        self.app.effects.set_wakeup(wake)
    }
    pub fn new(package: Package, viewport: Viewport) -> Result<Self> {
        let mut session =
            Self::stage(package, viewport, true, SystemPreferences::default(), false)?;
        session.activate()?;
        Ok(session)
    }

    /// Build and open a candidate independently, so a failed mount never
    /// disturbs the host's currently displayed session.
    pub fn stage(
        package: Package,
        viewport: Viewport,
        active: bool,
        preferences: SystemPreferences,
        mac: bool,
    ) -> Result<Self> {
        Self::mount(
            package,
            viewport,
            active,
            preferences,
            mac,
            Portable::default(),
        )
    }

    /// Install host services before startup effects run. Package permissions
    /// still gate both effect dispatch and access to sandbox image bytes.
    pub fn stage_with_backend(
        package: Package,
        viewport: Viewport,
        active: bool,
        preferences: SystemPreferences,
        mac: bool,
        backend: impl EffectBackend + 'static,
        files: Option<Arc<dyn crate::FileReader>>,
    ) -> Result<Self> {
        Self::stage_configured(
            package,
            viewport,
            active,
            preferences,
            mac,
            backend,
            files,
            Default::default(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn stage_configured(
        package: Package,
        viewport: Viewport,
        active: bool,
        preferences: SystemPreferences,
        mac: bool,
        backend: impl EffectBackend + 'static,
        files: Option<Arc<dyn crate::FileReader>>,
        catalog: crate::SurfaceCatalog,
    ) -> Result<Self> {
        let services = Portable {
            wakeup: backend.wakeup().clone(),
            catalog,
            backend: Some(Box::new(backend)),
            files,
        };
        Self::mount(package, viewport, active, preferences, mac, services)
    }

    /// Replace with a staged candidate. Only a trusted, compatible project can inherit sessions.
    pub fn replace(&mut self, mut candidate: Self, trusted: bool) -> Result<()> {
        let old = &mut self.app;
        let next = &mut candidate.app;
        let schema = &old.vm.program().model_schema;
        let compatible = trusted
            && old.same_authority(&next.namespace, &next.permissions)
            && !schema.is_empty()
            && schema == &next.vm.program().model_schema
            && !old.model.contains_closure()
            && old.effects.is_idle();
        if compatible {
            next.effects.inherit_lifecycle(&old.effects);
            if let Some(node) = old.focused.and_then(|id| old.scene.node(id))
                && !node.attrs.id.is_empty()
            {
                next.focused = next
                    .scene
                    .nodes
                    .iter()
                    .find(|n| n.attrs.id == node.attrs.id)
                    .map(|n| n.id);
            }
        }
        next.preflight_replacement(old, compatible)?;
        *self = candidate;
        self.app.start();
        Ok(())
    }

    /// Commit a successfully staged session after retiring its predecessor.
    pub fn activate(&mut self) -> Result<()> {
        self.app.commit_startup()
    }

    fn mount(
        mut package: Package,
        viewport: Viewport,
        active: bool,
        preferences: SystemPreferences,
        mac: bool,
        services: Portable,
    ) -> Result<Self> {
        validate(viewport)?;
        let assets = std::mem::take(&mut package.assets);
        let mut app = App::stage(
            package,
            None,
            1,
            Effects::with_backend(services),
            "main",
            None,
            WindowGroup {
                windows: RefCell::new(preferences).into(),
                resources: crate::resources::ProjectResources::empty(),
            },
        )?;
        app.publish_resources(assets);
        let mut input = Input::host_managed(mac);
        let host = Surface {
            viewport,
            actions: RefCell::default(),
        };
        input.open(&mut app, &host, active, None)?;
        Ok(Self {
            app,
            input,
            host,
            dirty: true,
        })
    }

    pub fn set_occluded(&mut self, hidden: bool) {
        self.set_occluded_at(hidden, Instant::now());
    }

    pub fn set_occluded_at(&mut self, hidden: bool, now: Instant) {
        if hidden {
            self.pause_clock(now);
        } else {
            self.resume_clock(now);
        }
        self.app.set_occluded(hidden);
        self.dirty |= !hidden;
    }
    pub fn surface_status(
        &self,
        kind: &str,
        key: &str,
    ) -> Option<crate::app::surfaces::SurfaceStatus> {
        self.app.surface_status(kind, key)
    }
    pub fn namespace(&self) -> &str {
        &self.app.namespace
    }

    pub fn preferences(&self) -> &SystemPreferences {
        &self.app.preferences
    }

    pub fn set_preferences(&mut self, next: SystemPreferences) -> Result<()> {
        if self.app.receive_preferences(&next)? {
            self.dirty = true;
            self.input.settle(&mut self.app, &self.host)?;
        }
        Ok(())
    }

    pub fn viewport(&self) -> Viewport {
        self.host.viewport
    }

    /// Update physical pixel dimensions and device scale together.
    pub fn set_viewport(&mut self, viewport: Viewport) -> Result<EventOutcome> {
        validate(viewport)?;
        self.host.viewport = viewport;
        self.handle(InputEvent::SurfaceResized(viewport.size))
    }

    pub fn handle(&mut self, event: InputEvent<'_>) -> Result<EventOutcome> {
        if let InputEvent::SurfaceResized(size) = event {
            self.host.viewport.size = size;
        }
        let outcome = self.input.event(&mut self.app, &self.host, event)?;
        self.dirty |= outcome.changed;
        Ok(outcome)
    }

    /// Cancel an interrupted grab without synthesizing a release or changing focus.
    pub fn cancel_pointer(&mut self) -> Result<()> {
        self.input
            .cancel_pointer(&mut self.app, self.host.viewport.scale)?;
        self.dirty = true;
        self.input.settle(&mut self.app, &self.host)?;
        self.input.sync_cursor(&self.app, &self.host);
        Ok(())
    }

    pub fn drain_actions(&mut self) -> Vec<HostAction> {
        let mut actions = self.host.actions.take();
        while let Some((name, data)) = self.app.effects.take_window() {
            actions.push(HostAction::Window { name, data });
        }
        actions
    }

    /// Service timers, completed work and drag scrolling, without advancing animation.
    pub fn pump(&mut self, now: Instant) -> Result<WakePlan> {
        self.dirty |= self.app.wake_animation(now);
        self.dirty |= self.app.painter.poll_assets();
        self.dirty |= self.app.drain_surface_wakes(now);
        self.dirty |= self
            .app
            .poll_effects_at(now, Instant::now() + TURN_BUDGET)?;
        self.dirty |= self.input.tick(&mut self.app, Some(&self.host), now)?;
        self.dirty |= self.input.settle(&mut self.app, &self.host)?;
        Ok(self.wake_plan(now))
    }

    pub fn pause_clock(&mut self, now: Instant) {
        self.app.pause_clock(now);
    }

    pub fn resume_clock(&mut self, now: Instant) {
        self.app.resume_clock(now);
    }

    pub fn tick_clock(&mut self, delta: Duration) -> Result<()> {
        self.app.tick_clock(delta)?;
        self.settle_frame()
    }

    /// Resolve a host frame, delivering at most one Gleam frame event.
    pub fn frame(&mut self, now: Instant) -> Result<bool> {
        if self.app.clock.paused() {
            return Ok(false);
        }
        if !self.wake_plan(now).needs_frame() && !self.app.wake_animation(now) {
            return Ok(false);
        }
        self.app.begin_frame(now, true)?;
        self.settle_frame()?;
        Ok(true)
    }

    fn settle_frame(&mut self) -> Result<()> {
        self.dirty = true;
        self.app.settle_frame(|app| {
            self.input.settle(app, &self.host)?;
            self.input.prepare_frame(app, &self.host)
        })
    }

    /// Resolve and prepare a scheduled paint in one driver bracket.
    pub fn advance_frame(&mut self, now: Instant) -> Result<PreparedFrame<'_>> {
        self.app.begin_frame(now, true)?;
        self.app.settle_frame(|app| {
            self.input.settle(app, &self.host)?;
            self.input.prepare_frame(app, &self.host)
        })?;
        Ok(self.prepared())
    }

    /// Prepare again without ticking subscriptions or sampling a new frame.
    pub fn prepare_frame(&mut self) -> Result<PreparedFrame<'_>> {
        self.input.prepare_frame(&mut self.app, &self.host)?;
        Ok(self.prepared())
    }

    fn prepared(&mut self) -> PreparedFrame<'_> {
        self.dirty = false;
        let Viewport { size, scale } = self.host.viewport;
        PreparedFrame {
            app: RefCell::new(&mut self.app),
            active: self.input.active,
            size,
            scale,
        }
    }

    pub fn wake_plan(&self, now: Instant) -> WakePlan {
        WakePlan {
            redraw: self.dirty || self.app.effects.has_scrolls() || self.app.surface_due(now),
            wants_frame: !self.app.clock.paused() && self.app.wants_frame(),
            is_animating: !self.app.clock.paused() && self.app.is_animating(),
            deadline: self
                .app
                .deadline_at(now)
                .into_iter()
                .chain(self.input.deadline())
                .min()
                .map(|at| at.max(now)),
        }
    }

    /// Borrow or collect the active selection before handling a host copy/cut.
    /// Private subtrees, password controls and inactive selections never leave the session.
    pub fn selected_text(&self) -> Option<std::borrow::Cow<'_, str>> {
        self.input.selected_text(&self.app)
    }

    /// Install fallback fonts in priority order and invalidate shaped layouts.
    /// Returns the number of recognized families.
    pub fn register_fonts(&mut self, blobs: impl IntoIterator<Item = peniko::Blob<u8>>) -> usize {
        let count = self.app.painter.register_fonts(blobs);
        self.dirty |= count != 0;
        count
    }

    pub fn inspect(&self) -> serde_json::Value {
        self.app.inspect()
    }
}

fn validate(viewport: Viewport) -> Result<()> {
    ensure!(
        viewport.scale.is_finite() && viewport.scale > 0.,
        "invalid viewport scale"
    );
    Ok(())
}

/// Portable sessions run pure computation but grant no ambient OS capabilities.
#[derive(Default)]
pub(crate) struct Portable {
    catalog: crate::SurfaceCatalog,
    wakeup: Wakeup,
    backend: Option<Box<dyn EffectBackend>>,
    files: Option<Arc<dyn crate::FileReader>>,
}
struct Computation(Option<Module>);
impl HostPoll for Computation {
    fn poll(&mut self) -> Option<Outcome<HostReply>> {
        self.0.take().map(|module| (module.invoke)())
    }
}
impl EffectBackend for Portable {
    fn wakeup(&self) -> &Wakeup {
        &self.wakeup
    }
    fn pending_io(&self) -> bool {
        self.backend.as_ref().is_some_and(|b| b.pending_io())
    }
    fn host_endpoint(
        &self,
        module: &str,
        operation: &str,
        kind: crate::PayloadKind,
    ) -> Outcome<crate::EndpointSpec> {
        self.backend
            .as_ref()
            .ok_or_else(|| Error::Platform("host commands unavailable".into()))?
            .host_endpoint(module, operation, kind)
    }
    fn host_stream(
        &self,
        source: &str,
        config: &[u8],
        scope: Option<&Arc<Cancellation>>,
    ) -> Outcome<crate::HostStream> {
        self.backend
            .as_ref()
            .ok_or_else(|| Error::Platform("host streams unavailable".into()))?
            .host_stream(source, config, scope)
    }
    fn network_available(&self) -> bool {
        self.backend.as_ref().is_some_and(|b| b.network_available())
    }
    fn post(
        &mut self,
        request: HostRequest,
        scope: Option<&Arc<Cancellation>>,
    ) -> Outcome<RequestId> {
        if let Some(backend) = &mut self.backend {
            return backend.post(request, scope);
        }
        match request {
            HostRequest::Compute(module) => Ok(Box::new(Computation(Some(module)))),
            _ => Err(Error::PermissionDenied),
        }
    }
    fn http(
        &self,
        request: Request,
        deadline: Instant,
        scope: Option<&Arc<Cancellation>>,
    ) -> Outcome<RequestId> {
        self.services()?.http(request, deadline, scope)
    }
    fn receive(
        &self,
        request: Request,
        format: StreamFormat,
        resume: Option<Resume>,
        scope: Option<&Arc<Cancellation>>,
    ) -> Outcome<StreamRx> {
        self.services()?.receive(request, format, resume, scope)
    }
    fn transfer(&self, transfer: Transfer, scope: Option<&Arc<Cancellation>>) -> Outcome<StreamRx> {
        self.services()?.transfer(transfer, scope)
    }
    fn monitor(&self, changes: Arc<Mutex<FileChange>>) -> Outcome<Receiver<Outcome<MonitorLease>>> {
        self.services()?.monitor(changes)
    }
    fn watch(&mut self, path: Arc<str>) -> Outcome<Receiver<Outcome<Option<Stamp>>>> {
        self.backend
            .as_mut()
            .ok_or(Error::PermissionDenied)?
            .watch(path)
    }
}
impl Portable {
    fn services(&self) -> Outcome<&dyn EffectBackend> {
        self.backend.as_deref().ok_or(Error::PermissionDenied)
    }
}
impl AppBackend for Portable {
    fn surface_catalog(&self) -> crate::SurfaceCatalog {
        self.catalog.clone()
    }
    fn replacement(&self, _: &str) -> Result<Self> {
        Ok(Self {
            catalog: self.catalog.clone(),
            wakeup: self.wakeup.clone(),
            ..Self::default()
        })
    }
    fn files(&self) -> Option<Arc<dyn crate::resources::FileReader>> {
        self.files.clone()
    }
    fn preferences() -> SystemPreferences {
        SystemPreferences::default()
    }
    fn report(namespace: &str, error: &str) {
        eprintln!("{namespace}: {error}")
    }
    fn export(_: &App<Self>) -> Result<()> {
        bail!("file export unavailable")
    }
}
