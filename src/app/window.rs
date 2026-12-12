use std::{
    collections::HashMap,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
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

use super::{App, access, renderer::Renderer};
use desktop::{Display, DropTransfer, Native, Notice, Placement};

mod desktop;
mod editor;
pub(super) mod focus;
pub(super) mod input;
mod pointer;

const PRIMARY: &str = "main";
const CLOSE_LIMIT: Duration = Duration::from_secs(5);

pub(super) fn run(app: App) -> Result<()> {
    let mut event_loop = EventLoop::new().context("creating native event loop")?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let (notices, receiver) = desktop::SendNotice::install(event_loop.create_proxy());
    let mut driver = Driver {
        initial: Some(app),
        windows: HashMap::new(),
        ready: Vec::new(),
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
    initial: Option<App>,
    windows: HashMap<WindowId, Surface>,
    ready: Vec<WindowId>,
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

struct Surface {
    key: String,
    app: App,
    // Release native accessibility and graphics objects before dropping the window.
    access: access::Bridge,
    renderer: Renderer,
    handle: Arc<Box<dyn Window>>,
    surface_size: Option<PhysicalSize<u32>>,
    input: input::Input,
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
            if let Err(error) = self.create(event_loop, PRIMARY.to_owned(), app) {
                self.fatal(event_loop, error);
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

    fn proxy_wake_up(&mut self, _: &dyn ActiveEventLoop) {
        while let Ok(notice) = self.receiver.try_recv() {
            let Some(delivery) = self.native.notice(notice) else {
                continue;
            };
            if let Some(surface) = self.windows.get_mut(&delivery.owner)
                && surface.closing.is_none()
                && permitted(&surface.app, delivery.permission)
            {
                let result = surface.app.platform(delivery.event, &delivery.data);
                surface.recover(result);
                surface.redraw();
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
        for (&id, surface) in &mut self.windows {
            if surface.closing.is_some() {
                if surface.close_ready() {
                    complete.push(id);
                }
                continue;
            }
            let result = surface.tick(&mut self.native, wayland);
            surface.recover(result);
            let result = surface.placement.flush(false);
            surface.report_result(result);
            ready.push(id);
        }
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
        let deadline = self.windows.values().filter_map(Surface::deadline).min();
        event_loop.set_control_flow(deadline.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

impl Driver {
    fn create(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        key: String,
        mut app: App,
    ) -> Result<()> {
        let chrome = Chrome::read(&app);
        let mut placement = Placement::new(chrome.persist.then(|| app.effects.storage()), &key);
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
        let window = handle.as_ref().as_ref();
        let proxy = event_loop.create_proxy();
        let mut access = access::Bridge::new(window, move || proxy.wake_up());
        let mut input = input::Input::default();
        window.set_visible(true);
        let opened = input.open(&mut app, window);
        access.focused(input.active);
        let mut surface = Surface {
            key,
            app,
            access,
            renderer: Renderer::new(chrome.transparent),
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
        Ok(())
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
            "open" => {
                ensure!(
                    desktop::valid_key(data),
                    "window ID must contain 1–64 ASCII letters, digits, hyphens or underscores"
                );
                if let Some(surface) = self.windows.values().find(|surface| surface.key == data) {
                    surface.focus(wayland)?;
                } else {
                    ensure!(self.windows.len() < 32, "too many open windows");
                    let app = self.windows[&from].app.secondary(data)?;
                    if let Err(error) = self.create(event_loop, data.to_owned(), app) {
                        self.fatal(event_loop, error);
                        return Ok(());
                    }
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
                require(&surface.app, "global-shortcut")?;
                if let Some(status) = self.native.register(from, data, wayland)? {
                    surface.app.platform("shortcut_registered", &status)?;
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

    fn report(&mut self, error: anyhow::Error) {
        eprintln!("{}: {error:#}", self.key);
        let result = self.app.platform("window_error", &format!("{error:#}"));
        self.recover(result);
        self.redraw();
    }

    fn event(&mut self, event_loop: &dyn ActiveEventLoop, event: WindowEvent) -> Result<()> {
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
        let changed = self.input.event(&mut self.app, window, event)?;
        if geometry {
            self.publish_display(desktop::is_wayland(event_loop))?;
        }
        if changed {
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
                        || node.input.is_some()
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
        if self.surface_size.is_none() {
            self.renderer
                .resume(self.handle.clone(), size.width, size.height, || {})?;
            self.surface_size = Some(size);
        }
        if !self.renderer.complete_resume() {
            return Ok(());
        }
        if self.surface_size != Some(size) {
            self.renderer.set_size(size.width, size.height);
            self.surface_size = Some(size);
        }
        let started = Instant::now();
        if let Err(error) = self.input.prepare_frame(&mut self.app, window) {
            self.app.handle_error(error);
        }
        let app = &mut self.app;
        let scale = window.scale_factor();
        let focused = app.focused.filter(|_| self.input.active);
        let pressed = app.pressed.filter(|&id| app.hovered == Some(id));
        self.renderer.show_damage(app.show_damage());
        self.renderer.render(|target| {
            app.painter.paint(
                &app.scene,
                target,
                (size.width, size.height),
                scale,
                app.hovered,
                focused,
                pressed,
            );
            app.overlay(target, scale);
            window.pre_present_notify();
        })?;
        app.frame_elapsed(started.elapsed());
        self.access.sync(app, window);
        if self.chrome.transparent && !self.renderer.is_gpu() && !self.reported_transparency {
            self.reported_transparency = true;
            self.report(anyhow::anyhow!(
                "window transparency is unavailable with the CPU renderer"
            ));
        }
        Ok(())
    }

    fn suspend_renderer(&mut self) {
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
            self.input.window_focus(&mut self.app, window, false)?;
            self.app.event("background", "true")?;
        } else {
            self.app.event("background", "false")?;
            self.input.window_focus(&mut self.app, window, focused)?;
        }
        self.input.settle(&mut self.app, window)?;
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
            let result = self.input.window_focus(&mut self.app, window, false);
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
            .window_focus(&mut self.app, window, active)
            .map(|_| ());
        self.recover(result);
        self.redraw();
    }

    fn close_ready(&mut self) -> bool {
        let closing = self.closing.as_ref().expect("close in progress");
        let (limit, destroyed) = (closing.deadline, closing.destroyed);
        if let Err(error) = self.app.poll_effects() {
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

    fn tick(&mut self, native: &mut Native, wayland: bool) -> Result<()> {
        let changed = self.app.tick()?;
        let window = self.handle.as_ref().as_ref();
        let remount = self.app.remount.take();
        let reopened = matches!(remount, Some(super::Remount::Reopen));
        if let Some(reason) = remount {
            self.input.remount(&mut self.app, window, reason);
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
            self.sync_chrome(wayland);
        }
        if reopened || changed {
            let window = self.handle.as_ref().as_ref();
            if reopened {
                self.input.open(&mut self.app, window)?;
            } else {
                self.input.settle(&mut self.app, window)?;
            }
            window.set_title(&self.app.title);
            self.redraw();
        }
        if reopened || changed || (self.display.is_none() && !self.app.tools.paused()) {
            self.publish_display(wayland)?;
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
            .chain(self.placement.deadline())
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
