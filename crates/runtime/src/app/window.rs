use crate::app::NativeExt;
use crate::time::{Duration, Instant};
use std::{
    collections::HashMap,
    sync::{Arc, mpsc},
};

use anyhow::{Context, Result, bail, ensure};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalPosition, LogicalSize, PhysicalSize},
    event::{ButtonSource, ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    monitor::Fullscreen,
    window::{ResizeDirection, Window, WindowAttributes, WindowId},
};

#[cfg(not(test))]
use super::input;
#[cfg(test)]
pub(super) use super::input;
use super::{
    App, Stage, access,
    effects::{MAX_EVENT_DATA, WindowFailure, WindowMessage},
    inspector,
    renderer::{PresentStatus, Renderer},
};
use adapter::Desktop;
use desktop::{Display, DropTransfer, Native, Notice, Placement};
use input::{focus, valid_key};

pub(super) mod adapter;
mod desktop;
pub(super) mod perf;

const PRIMARY: &str = "main";
const CLOSE_LIMIT: Duration = Duration::from_secs(5);

pub(super) fn run(
    app: App,
    dev: Option<crate::dev::Updates>,
    options: crate::RunOptions,
) -> Result<()> {
    let mut event_loop = EventLoop::new().context("creating native event loop")?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let (notices, receiver) = desktop::SendNotice::install(event_loop.create_proxy());
    let sender = notices.clone();
    let _watcher = access::preferences::start_watcher(app.preferences.clone(), move |prefs| {
        sender.send(Notice::Preferences(prefs));
    });
    let mut driver = Driver {
        dev,
        secondary_incarnation: 0,
        inspector: options
            .inspector
            .map(|config| {
                let proxy = event_loop.create_proxy();
                inspector::InspectorHost::start(config, move || proxy.wake_up())
            })
            .transpose()?,
        initial: Some(app),
        windows: HashMap::new(),
        ready: Vec::new(),
        next_window: None,
        native: Native::new(notices),
        receiver,
        error: None,
    };
    let result = event_loop
        .run_on_demand_ext()
        .context("native event loop cannot return to caller")?
        .run_app_on_demand(&mut driver);
    match driver.error {
        Some(error) => Err(error),
        None => result.context("running native event loop"),
    }
}

struct Driver {
    dev: Option<crate::dev::Updates>,
    secondary_incarnation: u64,
    inspector: Option<inspector::InspectorHost>,
    initial: Option<App>,
    windows: HashMap<WindowId, Surface>,
    ready: Vec<WindowId>,
    next_window: Option<WindowId>,
    native: Native,
    receiver: mpsc::Receiver<Notice>,
    error: Option<anyhow::Error>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Chrome {
    decorations: bool,
    transparent: bool,
    persist: bool,
}

impl Chrome {
    fn read(app: &App) -> Self {
        app.scene.nodes.first().map_or(
            Self {
                decorations: true,
                transparent: false,
                persist: false,
            },
            |root| Self {
                decorations: root.attrs.decorations,
                transparent: root.attrs.transparent,
                persist: root.attrs.window_persist,
            },
        )
    }
}

struct Closing {
    deadline: Instant,
    destroyed: bool,
}

struct NativeWindow {
    handle: Arc<Box<dyn Window>>,
    chrome: Chrome,
    placement: Placement,
    placement_result: Result<()>,
}

#[derive(Default)]
struct Presentation {
    deadline: Option<Instant>,
    #[cfg(feature = "gpu")]
    skips: u32,
}

impl Presentation {
    fn finish(
        &mut self,
        status: PresentStatus,
        perf: Option<&mut perf::Metrics>,
        backend: &'static str,
        started: Instant,
        finished: Instant,
    ) -> bool {
        match status {
            PresentStatus::Presented => {
                *self = Self::default();
                if let Some(perf) = perf {
                    perf.presented(backend, started, finished);
                }
                true
            }
            #[cfg(feature = "gpu")]
            PresentStatus::SkippedRetry => {
                if let Some(perf) = perf {
                    perf.skipped(finished - started);
                }
                // Keep the last update pending even through prolonged occlusion.
                self.deadline = Some(finished + Duration::from_millis(16 << self.skips));
                self.skips = (self.skips + 1).min(5);
                false
            }
            #[cfg(feature = "gpu")]
            PresentStatus::DeviceLost => unreachable!("renderer handles CPU fallback"),
        }
    }

    fn retry_due(&mut self, now: Instant) -> bool {
        self.deadline.take_if(|deadline| *deadline <= now).is_some()
    }
}

struct Surface {
    dev: Option<crate::dev::Updates>,
    key: String,
    app: App,
    // Release native accessibility and graphics objects before dropping the window.
    access: access::Bridge,
    renderer: Renderer,
    handle: Arc<Box<dyn Window>>,
    surface_size: Option<PhysicalSize<u32>>,
    input: input::Input,
    perf: Option<perf::Metrics>,
    presentation: Presentation,
    chrome: Chrome,
    placement: Placement,
    display: Option<Display>,
    drop: DropTransfer,
    closing: Option<Closing>,
    title_press: Option<(Instant, LogicalPosition<f64>)>,
    reported_transparency: bool,
}

impl ApplicationHandler for Driver {
    fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        if let Some(app) = self.initial.take() {
            match NativeWindow::create(event_loop, PRIMARY, &app) {
                Ok(window) => self.attach(event_loop, PRIMARY.to_owned(), app, window),
                Err(error) => self.fatal(event_loop, error),
            }
        } else {
            for surface in self.windows.values() {
                surface.redraw();
            }
        }
    }

    fn suspended(&mut self, _: &dyn ActiveEventLoop) {
        for surface in self
            .windows
            .values_mut()
            .filter(|surface| surface.closing.is_none())
        {
            let result = surface.background(true);
            surface.recover(result);
            let result = surface.placement.flush(true);
            surface.report_result(result);
        }
    }

    fn resumed(&mut self, _: &dyn ActiveEventLoop) {
        for surface in self
            .windows
            .values_mut()
            .filter(|surface| surface.closing.is_none())
        {
            let result = surface.background(false);
            surface.recover(result);
        }
    }

    fn destroy_surfaces(&mut self, _: &dyn ActiveEventLoop) {
        for surface in self.windows.values_mut() {
            surface.suspend_renderer();
        }
    }

    fn window_event(&mut self, event_loop: &dyn ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if event_loop.exiting() {
            return;
        }
        let Some(surface) = self.windows.get_mut(&id) else {
            return;
        };
        if matches!(event, WindowEvent::CloseRequested | WindowEvent::Destroyed) {
            surface.close(matches!(event, WindowEvent::Destroyed));
            return;
        }
        if surface.closing.is_some() {
            return;
        }
        if matches!(event, WindowEvent::Focused(true)) {
            self.native.focused(id);
        }
        if matches!(event, WindowEvent::RedrawRequested) {
            if let Err(error) = surface.draw() {
                surface.suspend_renderer();
                surface.app.handle_error(error);
            }
        } else {
            let result = surface.event(event_loop, event);
            surface.recover(result);
        }
    }

    fn proxy_wake_up(&mut self, event_loop: &dyn ActiveEventLoop) {
        while let Ok(notice) = self.receiver.try_recv() {
            if let Notice::Preferences(prefs) = notice {
                if let Some(app) = self.initial.as_mut()
                    && let Err(error) = app.receive_preferences(&prefs)
                {
                    self.fatal(event_loop, error);
                    return;
                }
                for surface in self.windows.values_mut().filter(|s| s.closing.is_none()) {
                    match surface.app.receive_preferences(&prefs) {
                        Ok(true) => surface.redraw(),
                        Ok(false) => (),
                        Err(error) => surface.recover(Err(error)),
                    }
                }
                continue;
            }
            match self.native.notice(notice) {
                Some(desktop::Delivery::Event {
                    owner,
                    permission,
                    event,
                    data,
                }) => {
                    if let Some(surface) = self.windows.get_mut(&owner)
                        && surface.closing.is_none()
                        && permitted(&surface.app, permission)
                    {
                        let result = surface.app.platform(event, &data);
                        surface.recover(result);
                        surface.redraw();
                    }
                }
                #[cfg(target_os = "linux")]
                Some(desktop::Delivery::Failure(owner, failure)) => {
                    if let Some(surface) = self.windows.get_mut(&owner)
                        && surface.closing.is_none()
                    {
                        surface.report_failure(failure);
                    }
                }
                None => {}
            }
        }
        for surface in self
            .windows
            .values_mut()
            .filter(|surface| surface.closing.is_none())
        {
            surface.access_updates();
        }
    }

    fn about_to_wait(&mut self, event_loop: &dyn ActiveEventLoop) {
        let mut ready = std::mem::take(&mut self.ready);
        let mut complete = Vec::new();
        let wayland = desktop::is_wayland(event_loop);
        ready.extend(self.windows.keys().copied());
        let until = Instant::now() + super::TURN_BUDGET;
        let served = tick_windows(&mut ready, &mut self.next_window, until, |id| {
            let surface = self.windows.get_mut(&id).unwrap();
            if surface.closing.is_some() {
                if surface.close_ready(until) {
                    complete.push(id);
                }
                return;
            }
            let now = Instant::now();
            let animation_due = surface.app.wake_animation(now);
            if surface.presentation.retry_due(now)
                || animation_due
                || surface.app.drain_surface_wakes(now)
            {
                surface.redraw();
            }
            let result = surface.tick(&mut self.native, wayland, until);
            surface.recover(result);
            let result = surface.placement.flush(false);
            surface.report_result(result);
        });
        let unserved = served < ready.len();
        ready.truncate(served);
        for id in complete {
            if let Some(mut surface) = self.windows.remove(&id) {
                let result = self.native.clear(surface.handle.as_ref().as_ref());
                surface.report_result(result);
                let result = surface.placement.flush(true);
                surface.report_result(result);
            }
        }
        for id in ready.drain(..) {
            for _ in 0..64 {
                // Take one immediately before dispatch so a synchronous callback can
                // cancel a later command. Yield to the next window after bounded work.
                let Some((command, data)) = self
                    .windows
                    .get_mut(&id)
                    .filter(|surface| surface.closing.is_none() && !surface.app.tools.paused())
                    .and_then(|surface| surface.app.effects.take_window())
                else {
                    break;
                };
                if let Err(error) = self.command(event_loop, id, &command, &data, wayland)
                    && let Some(surface) = self.windows.get_mut(&id)
                {
                    surface.report(error.context(command));
                }
                if event_loop.exiting() {
                    return;
                }
            }
        }
        self.ready = ready;
        if self.windows.is_empty() && self.initial.is_none() {
            event_loop.exit();
            return;
        }
        let deadline = if unserved {
            Some(Instant::now())
        } else {
            self.windows.values().filter_map(Surface::deadline).min()
        };
        // Also runs after proxy wakeups, after scene changes and closing windows settle.
        let deadline = if let Some(host) = &mut self.inspector {
            let windows = self
                .windows
                .values()
                .filter(|s| s.closing.is_none())
                .map(|s| {
                    let scale = s.handle.scale_factor();
                    let size = s.handle.surface_size().to_logical::<u32>(scale);
                    inspector::Window {
                        key: &s.key,
                        app: &s.app,
                        scale,
                        size: (size.width, size.height),
                        focused: s.input.active,
                        perf: s.perf.as_ref(),
                    }
                });
            deadline.into_iter().chain(host.tick(windows)).min()
        } else {
            deadline
        };
        event_loop.set_control_flow(deadline.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Route<I> {
    Message(I, WindowMessage),
    Error(I, String),
}

// Choose the recipient before borrowing its App. Only text crosses VM boundaries.
fn route_message<'a, I: Copy>(
    from: I,
    sender: &str,
    data: &str,
    mut windows: impl Iterator<Item = (I, &'a str, bool)>,
) -> Route<I> {
    let mut route = || -> Result<_> {
        let [target, channel, payload]: [String; 3] =
            serde_json::from_str(data).context("expected target, channel and payload")?;
        ensure!(
            valid_key(sender) && valid_key(&target) && valid_key(&channel),
            "invalid window ID or channel"
        );
        let (id, _, _) = windows
            .find(|(_, key, closing)| *key == target && !closing)
            .context("no window with that ID is open")?;
        ensure!(
            payload.len() <= MAX_EVENT_DATA,
            "window message exceeds the size limit"
        );
        Ok(Route::Message(
            id,
            WindowMessage {
                sender: sender.to_owned(),
                channel,
                payload,
            },
        ))
    };
    route().unwrap_or_else(|error| Route::Error(from, format!("send: {error:#}")))
}

fn tick_windows(
    ids: &mut [WindowId],
    next: &mut Option<WindowId>,
    until: Instant,
    mut tick: impl FnMut(WindowId),
) -> usize {
    if let Some(start) = ids.iter().position(|id| Some(*id) == *next) {
        ids.rotate_left(start);
    }
    // Keep identity rather than a HashMap iteration index across opens/closes.
    *next = ids.get(1).or(ids.first()).copied();
    for (index, &id) in ids.iter().enumerate() {
        if index != 0 && Instant::now() >= until {
            *next = Some(id);
            return index;
        }
        tick(id);
    }
    ids.len()
}

impl NativeWindow {
    fn create(event_loop: &dyn ActiveEventLoop, key: &str, app: &App) -> Result<Self> {
        let chrome = Chrome::read(app);
        let mut placement = Placement::new(chrome.persist.then(|| app.effects.storage()), key);
        let (width, height) = app.size;
        let min_width = if width >= 540 { 540 } else { width.min(360) };
        let attributes = WindowAttributes::default()
            .with_title(&app.title)
            .with_min_surface_size(LogicalSize::new(min_width, height.min(256)))
            .with_surface_size(LogicalSize::new(width, height))
            .with_decorations(chrome.decorations)
            .with_transparent(chrome.transparent)
            .with_visible(false);
        let (attributes, placement_result) = placement.restore(event_loop, attributes);
        let handle = Arc::new(
            event_loop
                .create_window(attributes)
                .context("creating native window")?,
        );
        Ok(Self {
            handle,
            chrome,
            placement,
            placement_result,
        })
    }
}

fn open_secondary<T>(
    caller: &mut App,
    key: &str,
    create: impl FnOnce(&App) -> Result<T>,
) -> Option<(App, T)> {
    match caller.secondary(key, create) {
        Ok(child) => Some(child),
        Err(error) => {
            let message = format!("open {key}: {error:#}");
            eprintln!("{message}");
            if let Err(error) = caller.platform("window_error", &message) {
                caller.handle_error(error);
            }
            None
        }
    }
}

impl Driver {
    fn attach(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        key: String,
        mut app: App,
        native: NativeWindow,
    ) {
        let NativeWindow {
            handle,
            chrome,
            placement,
            placement_result,
        } = native;
        let window = handle.as_ref().as_ref();
        let proxy = event_loop.create_proxy();
        let mut access = access::Bridge::new(window, move || proxy.wake_up());
        let proxy = event_loop.create_proxy();
        app.effects.set_wakeup(move || proxy.wake_up());
        let mut input = input::Input::new(
            Box::new(adapter::Clipboard::default()),
            cfg!(target_os = "macos"),
        );
        window.set_visible(true);
        let perf = perf::Metrics::from_env(&key);
        if let Some(metrics) = &perf {
            app.painter.set_profile(metrics.profile.clone());
        }
        // Reopening a secondary key must not revive the old VM's node refs.
        if key != PRIMARY {
            self.secondary_incarnation += 1;
            app.vm_incarnation = self.secondary_incarnation;
        }
        let opened = input.open(
            &mut app,
            &Desktop(window),
            window.has_focus(),
            adapter::theme(window),
        );
        access.focused(input.active);
        app.rebase_clock(Instant::now());
        let mut surface = Surface {
            dev: if key == PRIMARY {
                self.dev.take()
            } else {
                None
            },
            key,
            app,
            access,
            renderer: Renderer::new(chrome.transparent),
            perf,
            presentation: Presentation::default(),
            handle,
            surface_size: None,
            input,
            chrome,
            placement,
            display: None,
            drop: DropTransfer::default(),
            closing: None,
            title_press: None,
            reported_transparency: false,
        };
        surface.recover(opened);
        surface.report_result(placement_result);
        let status = surface.publish_display(desktop::is_wayland(event_loop));
        surface.recover(status);
        surface.redraw();
        self.windows.insert(surface.handle.id(), surface);
    }

    fn fatal(&mut self, event_loop: &dyn ActiveEventLoop, error: anyhow::Error) {
        for surface in self.windows.values_mut() {
            let result = self.native.clear(surface.handle.as_ref().as_ref());
            surface.report_result(result);
            let result = surface.placement.flush(true);
            surface.report_result(result);
        }
        self.error = Some(error);
        event_loop.exit();
    }

    fn command(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        from: WindowId,
        command: &str,
        data: &str,
        wayland: bool,
    ) -> Result<()> {
        match command {
            "send" => {
                let route = route_message(
                    from,
                    &self.windows[&from].key,
                    data,
                    self.windows.iter().map(|(&id, surface)| {
                        (id, surface.key.as_str(), surface.closing.is_some())
                    }),
                );
                let (Route::Message(id, _) | Route::Error(id, _)) = &route;
                let surface = self.windows.get_mut(id).expect("live message recipient");
                let result = match route {
                    Route::Message(_, message) => surface.app.window_message(message),
                    Route::Error(_, error) => surface.app.platform("window_error", &error),
                };
                surface.recover(result);
                surface.redraw();
                return Ok(());
            }
            "open" => {
                ensure!(
                    valid_key(data),
                    "window ID must contain 1–64 ASCII letters, digits, hyphens or underscores"
                );
                if let Some(surface) = self.windows.values().find(|surface| surface.key == data) {
                    surface.focus(wayland)?;
                } else {
                    ensure!(self.windows.len() < 32, "too many open windows");
                    let caller = self.windows.get_mut(&from).expect("live command source");
                    let Some((app, window)) = open_secondary(&mut caller.app, data, |app| {
                        NativeWindow::create(event_loop, data, app)
                    }) else {
                        caller.redraw();
                        return Ok(());
                    };
                    self.attach(event_loop, data.to_owned(), app, window);
                }
                if let Some(surface) = self.windows.get_mut(&from) {
                    let result = surface.app.platform("window_opened", data);
                    surface.recover(result);
                    surface.redraw();
                }
                return Ok(());
            }
            "close" | "focus" if !data.is_empty() => {
                let surface = self
                    .windows
                    .values_mut()
                    .find(|surface| surface.key == data)
                    .context("no window with that ID is open")?;
                if command == "close" {
                    surface.close(false);
                } else {
                    surface.focus(wayland)?;
                }
                return Ok(());
            }
            _ => {}
        }
        let surface = self
            .windows
            .get_mut(&from)
            .expect("command comes from a live window");
        let window = surface.handle.as_ref().as_ref();
        match command {
            "close" => surface.close(false),
            "focus" => surface.focus(wayland)?,
            "minimize" => window.set_minimized(true),
            "maximize" => window.set_maximized(true),
            "toggle_maximize" => window.set_maximized(!window.is_maximized()),
            "restore" => {
                if window.fullscreen().is_some() {
                    window.set_fullscreen(None);
                } else if window.is_maximized() {
                    window.set_maximized(false);
                } else {
                    ensure!(
                        !wayland,
                        "use the desktop shell to restore a minimized Wayland window"
                    );
                    window.set_minimized(false);
                }
            }
            "fullscreen" => {
                let full = data
                    .parse::<bool>()
                    .context("fullscreen expects true or false")?;
                window.set_fullscreen(full.then_some(Fullscreen::Borderless(None)));
            }
            "title" => {
                desktop::validate_title(data)?;
                data.clone_into(&mut surface.app.title);
                window.set_title(data);
            }
            "displays" => surface
                .app
                .platform("displays", &desktop::displays(event_loop)?)?,
            "menu.set" => {
                require(&surface.app, "menu")?;
                self.native.set_menu(window, data)?;
                surface.app.platform("menu_set", "")?;
            }
            "menu.clear" => {
                require(&surface.app, "menu")?;
                self.native.clear_menu(window)?;
            }
            "tray.set" => {
                require(&surface.app, "tray")?;
                self.native.set_tray(from, data)?;
                surface.app.platform("tray_set", "")?;
            }
            "tray.clear" => {
                require(&surface.app, "tray")?;
                self.native.clear_tray(from);
                surface.app.platform("tray_cleared", "")?;
            }
            "shortcut.register" => {
                let registration = require(&surface.app, "global-shortcut")
                    .map_err(|error| {
                        WindowFailure::command(
                            command,
                            data,
                            "permission_denied",
                            error.to_string(),
                        )
                    })
                    .and_then(|()| self.native.register(from, data, wayland));
                match registration {
                    Ok(Some(status)) => surface.app.platform("shortcut_registered", &status)?,
                    Ok(None) => {}
                    Err(failure) => surface.report_failure(failure),
                }
            }
            "shortcut.unregister" => {
                require(&surface.app, "global-shortcut")?;
                self.native.unregister(from, data)?;
                surface.app.platform("shortcut_unregistered", data)?;
            }
            _ => bail!("unknown desktop command"),
        }
        surface.redraw();
        Ok(())
    }
}

impl Surface {
    fn redraw(&self) {
        self.handle.request_redraw();
    }

    fn recover(&mut self, result: Result<()>) {
        if let Err(error) = result {
            self.app.handle_error(error);
            self.redraw();
        }
    }

    fn report_result(&mut self, result: Result<()>) {
        if let Err(error) = result {
            self.report(error);
        }
    }

    fn report_failure(&mut self, failure: WindowFailure) {
        for (name, data) in failure.events() {
            if name == "window_error" {
                eprintln!("{}: {data}", self.key);
            }
            let result = self.app.platform(name, data);
            self.recover(result);
        }
        self.redraw();
    }

    fn report(&mut self, error: anyhow::Error) {
        eprintln!("{}: {error:#}", self.key);
        let result = self.app.platform("window_error", &format!("{error:#}"));
        self.recover(result);
        self.redraw();
    }

    fn event(&mut self, event_loop: &dyn ActiveEventLoop, event: WindowEvent) -> Result<()> {
        let received = self.perf.as_ref().and_then(|perf| perf.received(&event));
        let _input = self.app.painter.profile().enter(Stage::Update);
        let drop = self.drop.handle(
            event_loop,
            &event,
            !self.app.tools.paused() && permitted(&self.app, "file_drop"),
        );
        match drop {
            Ok(Some(paths)) => {
                self.app.platform("file_drop", &paths)?;
                self.redraw();
            }
            Ok(None) => {}
            Err(error) => self.report(error),
        }
        if self.titlebar(&event)? {
            return Ok(());
        }
        let window = self.handle.as_ref().as_ref();
        if let WindowEvent::Occluded(hidden) = event {
            self.app.set_occluded(hidden);
            if hidden {
                self.app.pause_clock(Instant::now());
            } else {
                self.app.resume_clock(Instant::now());
                self.redraw();
            }
        }
        if let WindowEvent::Focused(active) = event {
            self.access.focused(active);
        }
        if matches!(event, WindowEvent::Moved(_)) {
            self.access.position(window);
        }
        let geometry = matches!(
            event,
            WindowEvent::Moved(_)
                | WindowEvent::SurfaceResized(_)
                | WindowEvent::ScaleFactorChanged { .. }
                | WindowEvent::Focused(_)
                | WindowEvent::Occluded(_)
        );
        let changed = adapter::event(&mut self.input, &mut self.app, window, event)?.changed;
        if geometry {
            self.publish_display(desktop::is_wayland(event_loop))?;
        }
        if changed {
            if let (Some(perf), Some(received)) = (&mut self.perf, received) {
                perf.queue_input(received);
            }
            self.redraw();
        }
        Ok(())
    }

    fn titlebar(&mut self, event: &WindowEvent) -> Result<bool> {
        let WindowEvent::PointerButton {
            primary: true,
            button,
            position,
            state: ElementState::Pressed,
            ..
        } = event
        else {
            return Ok(false);
        };
        if self.app.tools.paused()
            || self.chrome.decorations
            || !matches!(
                button,
                ButtonSource::Mouse(MouseButton::Left) | ButtonSource::Touch { .. }
            )
        {
            self.title_press = None;
            return Ok(false);
        }
        let window = self.handle.as_ref().as_ref();
        if window.fullscreen().is_some() {
            return Ok(false);
        }
        let point = position.to_logical::<f64>(window.scale_factor());
        let size = window
            .surface_size()
            .to_logical::<f64>(window.scale_factor());
        if self.app.scene.modal.is_none()
            && !window.is_maximized()
            && window.is_resizable()
            && let Some(edge) = resize_edge(point, size)
        {
            self.title_press = None;
            window.drag_resize_window(edge)?;
            return Ok(true);
        }
        let draggable = self
            .app
            .painter
            .hit_node(point.x, point.y)
            .filter(|&id| !self.app.scene.blocked(id))
            .is_some_and(|id| {
                for node in focus::ancestors(&self.app.scene, id) {
                    if node.click.is_some()
                        || node.supports_selection()
                        || !node.attrs.handlers.is_empty()
                    {
                        return false;
                    }
                    if node.attrs.drag_region {
                        return true;
                    }
                }
                false
            });
        if !draggable {
            self.title_press = None;
            return Ok(false);
        }
        let now = Instant::now();
        let double = self.title_press.take().is_some_and(|(when, old)| {
            now.duration_since(when) <= Duration::from_millis(400)
                && (old.x - point.x).hypot(old.y - point.y) <= 4.0
        });
        if double && window.is_resizable() {
            window.set_maximized(!window.is_maximized());
        } else {
            self.title_press = Some((now, point));
            window.drag_window()?;
        }
        Ok(true)
    }

    fn publish_display(&mut self, wayland: bool) -> Result<()> {
        let window = self.handle.as_ref().as_ref();
        self.placement.observe(window, self.app.size);
        if self.app.tools.paused() {
            self.display = None;
            return Ok(());
        }
        let display = Display::current(window, wayland);
        if self.display.as_ref() != Some(&display) {
            let data = display.encode()?;
            self.display = Some(display);
            self.app.platform("display", &data)?;
            self.redraw();
        }
        Ok(())
    }

    fn draw(&mut self) -> Result<()> {
        let window = self.handle.as_ref().as_ref();
        let size = window.surface_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        let started = Instant::now();
        if let Err(error) = self
            .app
            .begin_frame(started, self.presentation.deadline.is_none())
        {
            self.app.handle_error(error);
        }
        let profile = self.app.painter.profile().clone();
        let mut prepare = || {
            let _prepare = profile.enter(Stage::Update);
            if let Err(error) = self
                .app
                .settle_frame(|app| self.input.prepare_frame(app, &Desktop(window)))
            {
                self.app.handle_error(error);
            }
        };
        if self.surface_size.is_none() {
            self.renderer.resume(
                self.handle.clone(),
                size.width,
                size.height,
                &profile,
                prepare,
            )?;
        } else {
            if self.surface_size != Some(size) {
                self.renderer.set_size(size.width, size.height);
            }
            prepare();
        }
        self.surface_size = Some(size);
        let scale = window.scale_factor();
        if let Some(perf) = &mut self.perf {
            perf.backend(self.renderer.is_gpu());
            perf.surface = (size.width, size.height, scale);
        }
        let app = &mut self.app;
        let status = self.renderer.render(app, scale, self.input.active, || {
            window.pre_present_notify()
        })?;
        let finished = Instant::now();
        if !self.presentation.finish(
            status,
            self.perf.as_mut(),
            self.renderer.backend_name(),
            started,
            finished,
        ) {
            return Ok(());
        }
        app.frame_elapsed(finished - started);
        self.access.sync(app, window);
        if !app.clock_paused() && (app.wants_frame() || app.is_animating()) {
            window.request_redraw();
        }
        if self.chrome.transparent && !self.renderer.is_gpu() && !self.reported_transparency {
            self.reported_transparency = true;
            self.report(anyhow::anyhow!(
                "window transparency is unavailable with the CPU renderer"
            ));
        }
        Ok(())
    }

    fn suspend_renderer(&mut self) {
        self.presentation = Presentation::default();
        if self.surface_size.take().is_some() {
            self.renderer.suspend();
        }
    }

    fn access_updates(&mut self) {
        let window = self.handle.as_ref().as_ref();
        if self.access.needs_sync() {
            self.redraw();
        }
        for request in self.access.requests() {
            if self.app.tools.paused() {
                continue;
            }
            match access::apply(&mut self.app, &mut self.input, window, request) {
                Ok(true) => window.request_redraw(),
                Ok(false) => {}
                Err(error) => {
                    self.app.handle_error(error);
                    window.request_redraw();
                }
            }
        }
    }

    fn background(&mut self, background: bool) -> Result<()> {
        let window = self.handle.as_ref().as_ref();
        let focused = !background && window.has_focus();
        self.access.focused(focused);
        if background {
            self.input
                .window_focus(&mut self.app, &Desktop(window), false)?;
            self.app.event("background", "true")?;
        } else {
            self.app.event("background", "false")?;
            self.input
                .window_focus(&mut self.app, &Desktop(window), focused)?;
        }
        self.input.settle(&mut self.app, &Desktop(window))?;
        if !background {
            self.redraw();
        }
        Ok(())
    }

    fn focus(&self, wayland: bool) -> Result<()> {
        ensure!(self.closing.is_none(), "that window is still closing");
        let window = self.handle.as_ref().as_ref();
        if !window.has_focus() {
            ensure!(
                !wayland,
                "the Wayland compositor manages focus; switch windows through the desktop shell"
            );
            window.set_minimized(false);
            window.focus_window();
        }
        Ok(())
    }

    fn close(&mut self, destroyed: bool) {
        self.title_press = None;
        if let Some(closing) = &mut self.closing {
            closing.destroyed |= destroyed;
            return;
        }
        if !destroyed {
            let window = self.handle.as_ref().as_ref();
            self.placement.observe(window, self.app.size);
            let result = self
                .input
                .window_focus(&mut self.app, &Desktop(window), false);
            if result.is_err() {
                self.recover(result.map(|_| ()));
                self.restore_focus();
                return;
            }
        }
        self.access.focused(false);
        // Ask the model to save/veto before dropping the window or cancelling effects.
        let result = self.app.event("close", "");
        if destroyed || result.is_ok() {
            self.closing = Some(Closing {
                deadline: Instant::now() + CLOSE_LIMIT,
                destroyed,
            });
        } else {
            self.restore_focus();
        }
        self.recover(result);
    }

    fn restore_focus(&mut self) {
        let window = self.handle.as_ref().as_ref();
        let active = window.has_focus();
        self.access.focused(active);
        let result = self
            .input
            .window_focus(&mut self.app, &Desktop(window), active)
            .map(|_| ());
        self.recover(result);
        self.redraw();
    }

    fn close_ready(&mut self, until: Instant) -> bool {
        let closing = self.closing.as_ref().expect("close in progress");
        let (limit, destroyed) = (closing.deadline, closing.destroyed);
        if let Err(error) = self.app.poll_effects(until) {
            self.app.handle_error(error);
            if !destroyed {
                self.closing = None;
                self.restore_focus();
                return false;
            }
        }
        if self.app.effects.pending_io() && Instant::now() < limit {
            return false;
        }
        if !destroyed && self.app.scene.prevent_close() {
            self.closing = None;
            self.restore_focus();
            return false;
        }
        true
    }

    fn tick(&mut self, native: &mut Native, wayland: bool, until: Instant) -> Result<()> {
        let mut changed = self.app.tick_until(until)?;
        if !self.app.tools.paused()
            && let Some(result) = self
                .dev
                .as_mut()
                .and_then(|dev| dev.poll(self.app.effects.pending_io()))
        {
            match result {
                Ok(package) => {
                    if let Err(error) = self.app.reload(package) {
                        self.app.handle_error(error);
                    }
                }
                Err(error) => {
                    eprintln!("{error:#}");
                    self.app.compiler_error(error);
                }
            }
            changed = true;
        }
        let window = self.handle.as_ref().as_ref();
        let remount = self.app.remount.take();
        let reopened = matches!(remount, Some(super::Remount::Reopen));
        if let Some(reason) = remount {
            self.access.remount();
            self.input.remount(
                &mut self.app,
                &Desktop(window),
                reason,
                adapter::theme(window),
            );
        }
        if reopened {
            let cleared = native.clear(window);
            self.report_result(cleared);
            if self.chrome.persist {
                self.placement.rebind(self.app.effects.storage());
            }
            self.display = None;
            self.drop = DropTransfer::default();
        }
        if !self.app.tools.paused() {
            changed |= self.input.tick(
                &mut self.app,
                Some(&Desktop(self.handle.as_ref().as_ref())),
                Instant::now(),
            )?;
            self.sync_chrome(wayland);
        }
        if reopened || changed {
            let window = self.handle.as_ref().as_ref();
            if reopened {
                self.input.open(
                    &mut self.app,
                    &Desktop(window),
                    window.has_focus(),
                    adapter::theme(window),
                )?;
            } else {
                self.input.settle(&mut self.app, &Desktop(window))?;
            }
            window.set_title(&self.app.title);
            self.redraw();
        }
        if reopened || changed || (self.display.is_none() && !self.app.tools.paused()) {
            self.publish_display(wayland)?;
        }
        if self
            .access
            .deadline()
            .is_some_and(|at| at <= Instant::now())
        {
            // Rebuild from the current scene even if no more frames are requested.
            let window = self.handle.as_ref().as_ref();
            input::prepare(&mut self.app, &Desktop(window), self.input.active);
            self.access.sync(&self.app, window);
        }
        Ok(())
    }

    fn sync_chrome(&mut self, wayland: bool) {
        let requested = Chrome::read(&self.app);
        if requested == self.chrome {
            return;
        }
        let window = self.handle.as_ref().as_ref();
        if requested.decorations != self.chrome.decorations {
            window.set_decorations(requested.decorations);
        }
        if requested.persist != self.chrome.persist {
            self.placement = Placement::new(
                requested.persist.then(|| self.app.effects.storage()),
                &self.key,
            );
        }
        let transparency_changed = requested.transparent != self.chrome.transparent;
        self.chrome = requested;
        if transparency_changed {
            if cfg!(target_os = "linux") && !wayland {
                self.report(anyhow::anyhow!(
                    "reopen the window to change transparency on X11"
                ));
            } else {
                window.set_transparent(requested.transparent);
                self.suspend_renderer();
                self.renderer = Renderer::new(requested.transparent);
                self.reported_transparency = false;
            }
        }
    }

    fn deadline(&self) -> Option<Instant> {
        if let Some(closing) = &self.closing {
            return Some(
                self.app
                    .effects
                    .deadline()
                    .unwrap_or(closing.deadline)
                    .min(closing.deadline),
            );
        }
        self.app
            .deadline()
            .into_iter()
            .chain(
                self.dev
                    .as_ref()
                    .filter(|_| !self.app.tools.paused())
                    .map(|dev| dev.deadline()),
            )
            .chain(self.input.deadline().filter(|_| !self.app.tools.paused()))
            .chain(self.access.deadline())
            .chain(self.placement.deadline())
            .chain(self.presentation.deadline)
            .min()
    }
}

fn resize_edge(
    point: winit::dpi::LogicalPosition<f64>,
    size: LogicalSize<f64>,
) -> Option<ResizeDirection> {
    const EDGE: f64 = 5.0;
    let horizontal = if point.x < EDGE {
        -1
    } else if point.x >= size.width - EDGE {
        1
    } else {
        0
    };
    let vertical = if point.y < EDGE {
        -1
    } else if point.y >= size.height - EDGE {
        1
    } else {
        0
    };
    use ResizeDirection::*;
    match (horizontal, vertical) {
        (-1, -1) => Some(NorthWest),
        (0, -1) => Some(North),
        (1, -1) => Some(NorthEast),
        (-1, 0) => Some(West),
        (1, 0) => Some(East),
        (-1, 1) => Some(SouthWest),
        (0, 1) => Some(South),
        (1, 1) => Some(SouthEast),
        _ => None,
    }
}

fn permitted(app: &App, permission: &str) -> bool {
    app.permissions.iter().any(|grant| grant == permission)
}

fn require(app: &App, permission: &str) -> Result<()> {
    ensure!(
        permitted(app, permission),
        "permission denied: {permission}"
    );
    Ok(())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::app::Effects;
    use glui_bytecode::Op;
    pub(in crate::app) use input::editor_package;

    #[test]
    fn reload_retires_host_leases_only_after_successful_staging() -> Result<()> {
        use crate::{DeliveryPolicy, HostRegistry, HostSender};
        use std::sync::{Arc, Mutex};
        let active = Arc::new(Mutex::new(Vec::<HostSender>::new()));
        let opened = active.clone();
        let mut hosts = HostRegistry::default();
        hosts
            .register_stream(
                "updates",
                Default::default(),
                DeliveryPolicy::Ordered,
                move |_, sender| {
                    let mut all = opened.lock().unwrap();
                    assert!(all.iter().all(HostSender::closed));
                    all.push(sender);
                    Ok(Box::new(()))
                },
            )
            .unwrap();
        let package = || {
            let mut p = editor_package();
            p.permissions.push("host".into());
            p.program.functions[2].code = vec![
                Op::Text(0, "updates".into()),
                Op::BitArray(1, vec![]),
                Op::Closure(2, 3, vec![]),
                Op::MakeVariant(3, 17, vec![0, 0, 1, 2]),
                Op::Return(3),
            ];
            p
        };
        let dir = tempfile::tempdir()?;
        let effects = Effects::at("isolation", dir.path())?.with_hosts(hosts);
        let mut app = App::new(package(), None, 1, effects, "main", None)?;
        let mut bad = package();
        bad.program.functions[0].code = vec![Op::Return(99)];
        assert!(app.reload(bad).is_err());
        assert!(!active.lock().unwrap()[0].closed());
        app.reload(package())?;
        let all = active.lock().unwrap();
        assert!(all[0].closed());
        assert!(!all[1].closed());
        Ok(())
    }

    #[test]
    fn window_order_rotates_and_survives_removals() {
        let [a, b, c] = [1, 2, 3].map(WindowId::from_raw);
        let mut next = None;
        let until = Instant::now() + Duration::from_secs(60);
        for expected in [[a, b, c], [b, c, a], [c, a, b], [a, b, c]] {
            let mut ids = [a, b, c];
            assert_eq!(tick_windows(&mut ids, &mut next, until, |_| {}), 3);
            assert_eq!(ids, expected);
        }
        tick_windows(&mut [], &mut next, until, |_| {});
        let mut ids = [c];
        tick_windows(&mut ids, &mut next, until, |_| {});
        assert_eq!(ids, [c]);
        assert_eq!(next, Some(c));
    }

    #[test]
    fn expired_turn_serves_one_window_then_resumes_at_first_unserved() {
        let [a, b, c] = [1, 2, 3].map(WindowId::from_raw);
        let mut next = None;
        let expired = Instant::now();
        let mut seen = Vec::new();
        for _ in 0..4 {
            let served = tick_windows(&mut [a, b, c], &mut next, expired, |id| seen.push(id));
            assert_eq!(served, 1);
        }
        assert_eq!(seen, [a, b, c, a]);
    }

    fn preference_app(dir: &std::path::Path) -> Result<App> {
        let mut package = editor_package();
        // Collect subscription payloads in order, so duplicate deliveries are observable.
        package.program.functions[1]
            .code
            .insert(0, Op::Concat(1, 0, 1));
        let subscriptions = &mut package.program.functions[2];
        subscriptions.registers = 7;
        subscriptions.code = vec![
            Op::Closure(1, 3, vec![]),
            Op::Text(2, "motion".into()),
            Op::MakeVariant(3, 12, vec![2, 1]),
            Op::Text(2, "contrast".into()),
            Op::MakeVariant(4, 12, vec![2, 1]),
            Op::Text(2, "accent".into()),
            Op::MakeVariant(5, 12, vec![2, 1]),
            Op::MakeVariant(6, 11, vec![1]),
            Op::List(2, vec![3, 4, 5, 6], None),
            Op::MakeVariant(3, 1, vec![2]),
            Op::Return(3),
        ];
        let effects = Effects::at(&package.namespace, dir)?;
        let initial = super::super::SystemPreferences {
            high_contrast: false,
            reduced_motion: false,
            accent: None,
            color_scheme: None,
            locale: "en".into(),
        };
        App::new_in(
            package,
            None,
            1,
            effects,
            "main",
            None,
            crate::app::WindowGroup {
                windows: std::rc::Rc::new(std::cell::RefCell::new(initial)),
                ..Default::default()
            },
        )
    }

    #[test]
    fn preferences_reach_live_and_future_windows_without_duplicate_events() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut parent = preference_app(dir.path())?;
        let (mut child, ()) = parent.secondary("second", |_| Ok(()))?;
        let mut next = parent.preferences.clone();
        next.high_contrast = true;
        next.color_scheme = Some(true);
        next.accent = Some(0x00abcd);
        parent.apply_theme(true)?;
        for app in [&mut parent, &mut child] {
            app.painter.prepare(&app.scene, app.size, 1.);
            assert!(app.receive_preferences(&next)?);
            assert!(app.painter.hover_affects_paint(app.scene.nodes[0].id));
            app.painter.prepare(&app.scene, app.size, 1.);
            assert!(!app.receive_preferences(&next)?);
            assert!(!app.painter.hover_affects_paint(app.scene.nodes[0].id));
            assert!(!app.apply_theme(true)?);
        }
        assert_eq!(parent.model.text()?, "unsavedfullnormaldarkhigh#00abcd");
        assert_eq!(child.model.text()?, "unsavedfullnormalhigh#00abcddark");
        let (late, ()) = child.secondary("third", |_| Ok(()))?;
        assert_eq!(late.model.text()?, "unsavedfullhigh#00abcddark");
        assert_eq!(late.preferences, next);
        Ok(())
    }

    #[test]
    fn playback_coalesces_preferences_and_resumes_live_subscriptions() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut app = preference_app(dir.path())?;
        app.enable_tools();
        app.apply_theme(false)?;
        app.rewind(1)?;
        let mut next = app.preferences.clone();
        for i in 0..101 {
            next.high_contrast = i % 2 == 0;
            next.reduced_motion = next.high_contrast;
            next.accent = Some(i);
            assert!(!app.receive_preferences(&next)?);
        }
        assert_eq!(app.model.text()?, "unsavedfullnormal");
        assert!(app.tools.deferred.is_empty());
        app.resume_live()?;
        assert_eq!(
            app.model.text()?,
            "unsavedfullnormallightreducedhigh#000064"
        );
        assert_eq!(app.preferences, next);
        assert!(!app.apply_preferences(&next)?);
        Ok(())
    }

    #[test]
    fn reduced_motion_can_stop_frames_before_the_next_redraw() -> Result<()> {
        let mut package = editor_package();
        // Subscribe to motion preferences, plus frames unless the model is "reduced".
        package.program.functions[2].code = vec![
            Op::Text(1, "motion".into()),
            Op::Closure(2, 3, vec![]),
            Op::MakeVariant(3, 12, vec![1, 2]),
            Op::Text(1, "reduced".into()),
            Op::Eq(1, 0, 1),
            Op::SwitchTag(1, vec![(1, 9)], Some(6)),
            Op::MakeVariant(2, 13, vec![2]),
            Op::List(2, vec![3, 2], None),
            Op::MakeVariant(3, 1, vec![2]),
            Op::Return(3),
        ];
        let dir = tempfile::tempdir()?;
        let effects = Effects::at(&package.namespace, dir.path())?;
        let mut app = App::new(package, None, 1, effects, "motion", None)?;
        app.effects.take_window();
        app.platform("motion", "full")?;
        assert!(app.wants_frame());
        assert!(!app.system_reduced_motion());
        app.frame(Duration::from_millis(8))?;
        assert_eq!(app.model.int()?, 8);
        app.platform("motion", "reduced")?;
        assert!(app.system_reduced_motion());
        assert_eq!(app.model.text()?, "reduced");
        assert!(!app.wants_frame());
        assert!(app.deadline().is_none());
        Ok(())
    }

    #[test]
    fn expired_tick_commits_one_message_and_wakes_for_the_rest() -> Result<()> {
        use glui_vm::Value;

        let package = editor_package();
        let dir = tempfile::tempdir()?;
        let effects = Effects::at(&package.namespace, dir.path())?;
        let mut app = App::new(package, None, 1, effects, "editor", None)?;
        app.effects.take_window();
        for text in ["first", "second", "third"] {
            let send = Value::variant(5, vec![Value::string(text)])?;
            let job = app.effects.prepare(&send)?;
            app.effects.submit_prepared(job);
        }
        let expired = Instant::now();
        for text in ["first", "second"] {
            assert!(app.tick_until(expired)?);
            assert_eq!(app.model.text()?, text);
            assert!(app.deadline().is_some_and(|at| at <= Instant::now()));
        }
        assert!(app.tick(&mut input::Input::headless())?);
        assert_eq!(app.model.text()?, "third");
        assert!(app.deadline().is_none());
        Ok(())
    }

    #[test]
    fn window_message_limit_counts_only_decoded_payload_bytes() -> Result<()> {
        let sender = "s".repeat(64);
        let mut payload = "\"\\\n\t".repeat(MAX_EVENT_DATA / 4);
        let route = |payload: &str| -> Result<_> {
            Ok(route_message(
                0,
                &sender,
                &serde_json::to_string(&["b", "chat", payload])?,
                [(1, "b", false)].into_iter(),
            ))
        };
        payload.push('x');
        assert!(matches!(route(&payload)?, Route::Error(0, error) if error.contains("size limit")));
        payload.pop();
        assert_eq!(
            route(&payload)?,
            Route::Message(
                1,
                WindowMessage {
                    sender,
                    channel: "chat".into(),
                    payload,
                }
            )
        );
        Ok(())
    }

    #[test]
    fn messages_reach_only_the_addressed_window_and_errors_return_to_sender() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let package = editor_package();
        let effects = Effects::at(&package.namespace, dir.path())?;
        let mut a = App::new(package, None, 1, effects, "a", None)?;
        let mut package = editor_package();
        package.program.functions[2].code = vec![
            Op::Text(1, "chat".into()),
            Op::Closure(2, 3, vec![]),
            Op::MakeVariant(3, 15, vec![1, 2]),
            Op::Return(3),
        ];
        let handler = &mut package.program.functions[3];
        handler.arity = 2;
        handler.code = vec![Op::MakeVariant(2, 0, vec![0, 1]), Op::Return(2)];
        let effects = a.effects.replacement(&package.namespace)?;
        let mut b = App::new(package, None, 1, effects, "b", None)?;
        let route = |target: &str, channel: &str, closing| {
            let data = serde_json::to_string(&[target, channel, "hello\nworld"]).unwrap();
            route_message(
                0,
                "a",
                &data,
                [(0, "a", false), (1, "b", closing), (2, "main", false)].into_iter(),
            )
        };
        assert!(matches!(route("main", "chat", false), Route::Message(2, _)));
        let Route::Message(1, other) = route("b", "other", false) else {
            bail!("expected delivery to b")
        };
        b.window_message(other)?;
        assert_eq!(b.model.text()?, "unsaved");
        let Route::Message(1, chat) = route("b", "chat", false) else {
            bail!("expected delivery to b")
        };
        b.window_message(chat)?;
        assert_eq!(b.model.field(0)?.text()?, "a");
        assert_eq!(b.model.field(1)?.text()?, "hello\nworld");
        assert_eq!(a.model.text()?, "unsaved");
        for (target, channel, closing) in [
            ("missing", "chat", false),
            ("b", "chat", true),
            ("b", "", false),
            ("?", "chat", false),
        ] {
            let Route::Error(0, error) = route(target, channel, closing) else {
                bail!("expected error for sender")
            };
            a.platform("window_error", &error)?;
            assert!(a.model.text()?.starts_with("send: "));
        }
        assert_eq!(b.model.field(0)?.text()?, "a");
        Ok(())
    }

    #[test]
    fn failed_secondary_reports_to_caller_and_leaves_startup_unpublished() -> Result<()> {
        let package = editor_package();
        let dir = tempfile::tempdir()?;
        let effects = Effects::at(&package.namespace, dir.path())?;
        let parent = App::new(package, None, 1, effects, "parent", None)?;
        let (mut caller, ()) = parent.secondary("caller", |_| Ok(()))?;
        let failed = open_secondary(&mut caller, "draft", |candidate| -> Result<()> {
            assert!(candidate.effects.is_idle());
            bail!("native allocation failed")
        });
        assert!(failed.is_none());
        assert_eq!(caller.model.text()?, "open draft: native allocation failed");
        assert_eq!(parent.model.text()?, "unsaved");
        assert_eq!(std::rc::Rc::strong_count(&parent.windows), 2);

        for (target, closing) in [("missing", false), ("draft", true)] {
            let Route::Error(0, error) = route_message(
                0,
                "caller",
                &serde_json::to_string(&[target, "chat", "pending"])?,
                [(0, "caller", false), (1, "draft", closing)].into_iter(),
            ) else {
                bail!("expected error for sender")
            };
            caller.platform("window_error", &error)?;
            assert!(caller.model.text()?.starts_with("send: "));
            assert!(
                open_secondary(&mut caller, "retry", |_| -> Result<()> {
                    bail!("surface unavailable")
                })
                .is_none()
            );
            assert_eq!(caller.model.text()?, "open retry: surface unavailable");
            assert_eq!(parent.model.text()?, "unsaved");
            assert_eq!(std::rc::Rc::strong_count(&parent.windows), 2);
        }

        caller.size.0 = 0;
        assert!(
            open_secondary(&mut caller, "draft", |_| -> Result<()> {
                panic!("invalid app must not create a window")
            })
            .is_none()
        );
        assert!(
            caller
                .model
                .text()?
                .contains("window exceeds surface budget")
        );
        caller.size.0 = 640;
        let (mut child, ()) = open_secondary(&mut caller, "draft", |_| Ok(())).unwrap();
        assert_eq!(
            child.effects.take_window(),
            Some(("title".into(), "unsaved".into()))
        );
        assert!(child.effects.take_window().is_none());
        Ok(())
    }
}
