use std::{
    cell::RefCell,
    sync::{Arc, Mutex, mpsc::Receiver},
};

use crate::app::{
    App, AppBackend, SystemPreferences, TURN_BUDGET, WindowGroup,
    effects::{Effects, backend::*},
    input::Input,
};
use crate::{EventOutcome, Host, HostAction, InputEvent, Instant, Package, PaintList, Viewport};
use anyhow::{Result, bail, ensure};
use glui_bytecode::abi::StreamFormat;

#[cfg(test)]
mod tests;

/// One mounted package. Its app owns the shared resource bundle and all paint caches.
pub struct Session {
    app: App<Portable>,
    input: Input,
    host: Surface,
    origin: Instant,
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

/// Schedule a paint for `redraw`, animation callbacks for `wants_frame`, and
/// pump at `deadline` even when no animation is running.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WakePlan {
    pub redraw: bool,
    pub wants_frame: bool,
    pub deadline: Option<Instant>,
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
    pub fn new(package: Package, viewport: Viewport) -> Result<Self> {
        Self::stage(package, viewport, true, SystemPreferences::default(), false)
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
        let services = Portable {
            wakeup: backend.wakeup().clone(),
            backend: Some(Box::new(backend)),
            files,
        };
        Self::mount(package, viewport, active, preferences, mac, services)
    }

    fn mount(
        package: Package,
        viewport: Viewport,
        active: bool,
        preferences: SystemPreferences,
        mac: bool,
        services: Portable,
    ) -> Result<Self> {
        validate(viewport)?;
        let origin = Instant::now();
        let mut app = App::new_in(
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
            origin,
            dirty: true,
        })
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
        self.dirty |= self.app.painter.poll_assets();
        self.dirty |= self
            .app
            .poll_effects_at(now, Instant::now() + TURN_BUDGET)?;
        self.dirty |= self.input.tick(&mut self.app, Some(&self.host), now)?;
        self.dirty |= self.input.settle(&mut self.app, &self.host)?;
        Ok(self.wake_plan(now))
    }

    /// Deliver one subscribed animation tick, using elapsed time since mount.
    pub fn frame(&mut self, now: Instant) -> Result<bool> {
        if !self.app.wants_frame() {
            return Ok(false);
        }
        self.app.frame(now.saturating_duration_since(self.origin))?;
        self.dirty = true;
        self.input.settle(&mut self.app, &self.host)?;
        Ok(true)
    }

    pub fn prepare_frame(&mut self) -> Result<PreparedFrame<'_>> {
        self.input.prepare_frame(&mut self.app, &self.host)?;
        self.dirty = false;
        let Viewport { size, scale } = self.host.viewport;
        Ok(PreparedFrame {
            app: RefCell::new(&mut self.app),
            active: self.input.active,
            size,
            scale,
        })
    }

    pub fn wake_plan(&self, now: Instant) -> WakePlan {
        WakePlan {
            redraw: self.dirty || self.app.effects.has_scrolls(),
            wants_frame: self.app.wants_frame(),
            deadline: self
                .app
                .deadline()
                .into_iter()
                .chain(self.input.deadline())
                .min()
                .map(|at| at.max(now)),
        }
    }

    /// Borrow the selection before handling a host copy/cut. Private subtrees,
    /// password controls and inactive selections never leave the session.
    pub fn selected_text(&self) -> Option<&str> {
        let id = self.app.focused?;
        if !self.input.active || self.app.scene.blocked(id) {
            return None;
        }
        let (a, b) = self.input.selection(&self.app, id)?;
        let node = self.app.scene.node(id)?;
        (a != b).then(|| &node.text[a.min(b)..a.max(b)])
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
    fn replacement(&self, _: &str) -> Result<Self> {
        Ok(Self::default())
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
