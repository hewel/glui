//! Canvas2D host for portable GLUI packages.
mod canvas;
mod fonts;
mod host;
#[cfg(any(target_arch = "wasm32", test))]
mod input;
pub use host::WebHost;

#[cfg(target_arch = "wasm32")]
mod scheduler;
#[cfg(target_arch = "wasm32")]
pub use browser::WebApp;

#[cfg(target_arch = "wasm32")]
mod browser {
    use super::{WebHost, canvas, input, scheduler::Scheduler};
    use glui_runtime_core::Instant;
    use std::{
        cell::RefCell,
        rc::{Rc, Weak},
        sync::Once,
    };
    use wasm_bindgen::prelude::*;
    use web_sys::{
        AddEventListenerOptions, CanvasRenderingContext2d, Event, EventTarget, HtmlCanvasElement,
        PointerEvent, WheelEvent, Window, console,
    };

    type Shared = Rc<RefCell<Browser>>;
    type WeakApp = Weak<RefCell<Browser>>;

    fn error(err: anyhow::Error) -> JsValue {
        JsError::new(&format!("{err:#}")).into()
    }

    fn dispatch(app: &WeakApp, action: impl FnOnce(&mut Browser) -> Result<(), JsValue>) {
        if let Some(app) = app.upgrade()
            && let Err(err) = action(&mut app.borrow_mut())
        {
            console::error_1(&err);
        }
    }

    struct Listener {
        target: EventTarget,
        name: &'static str,
        callback: Closure<dyn Fn(Event)>,
    }

    impl Listener {
        fn new(
            target: &EventTarget,
            name: &'static str,
            handler: impl Fn(Event) + 'static,
        ) -> Result<Self, JsValue> {
            let callback = Closure::<dyn Fn(Event)>::own_aborting(handler);
            let options = AddEventListenerOptions::new();
            if name == "wheel" {
                options.set_passive(false);
            }
            target.add_event_listener_with_callback_and_add_event_listener_options(
                name,
                callback.as_ref().unchecked_ref(),
                &options,
            )?;
            Ok(Self {
                target: target.clone(),
                name,
                callback,
            })
        }
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            let _ = self.target.remove_event_listener_with_callback(
                self.name,
                self.callback.as_ref().unchecked_ref(),
            );
        }
    }

    struct Browser {
        host: WebHost,
        input: input::Input,
        original_cursor: String,
        original_touch_action: String,
        canvas: HtmlCanvasElement,
        context: CanvasRenderingContext2d,
        window: Window,
        scheduler: Scheduler,
        listeners: Vec<Listener>,
    }

    impl Browser {
        fn scheduler(window: &Window, app: WeakApp, epoch: u64) -> Scheduler {
            let timer = app.clone();
            Scheduler::new(
                window.clone(),
                move || {
                    dispatch(&app, |b| {
                        if epoch != b.host.epoch || !b.scheduler.take_frame() {
                            return Ok(());
                        }
                        let size = b.host.size();
                        if let Some(pixels) = b.host.paint(Instant::now()).map_err(error)? {
                            canvas::present(&b.context, size, pixels)?;
                        }
                        b.schedule()
                    })
                },
                move || {
                    dispatch(&timer, |b| {
                        if epoch != b.host.epoch || !b.scheduler.take_timeout() {
                            return Ok(());
                        }
                        b.host.pump(Instant::now()).map_err(error)?;
                        b.schedule()
                    })
                },
            )
        }

        fn schedule(&mut self) -> Result<(), JsValue> {
            let plan = self.host.wake_plan(Instant::now());
            if let Some(name) = self.input.cursor_change(self.host.cursor()) {
                self.canvas.style().set_property("cursor", name)?;
            }
            self.scheduler.sync(plan)
        }

        fn sync_size(&mut self) -> Result<(), JsValue> {
            let (w, h) = self.host.size();
            // Setting either attribute clears the backing store, even if unchanged.
            // Shrink first so rotating a wide surface cannot allocate a huge square.
            let old_width = self.canvas.width();
            if w < old_width {
                self.canvas.set_width(w);
            }
            if self.canvas.height() != h {
                self.canvas.set_height(h);
            }
            if w > old_width {
                self.canvas.set_width(w);
            }
            self.schedule()
        }

        fn visibility(&mut self, visible: bool) -> Result<(), JsValue> {
            self.host.set_visibility(visible, Instant::now());
            self.schedule()
        }

        fn release(&self, pointer: input::Pointer) {
            let _ = self.canvas.release_pointer_capture(pointer.id);
        }

        fn focus(&mut self, active: bool) -> Result<(), JsValue> {
            let previous = self.input.capture;
            let result = self.input.focus(&mut self.host, active);
            if !active && let Some(pointer) = previous {
                self.release(pointer);
            }
            result.map_err(error)?;
            self.schedule()
        }

        fn pointer(&mut self, name: &str, event: &PointerEvent) -> Result<(), JsValue> {
            let pointer = input::Pointer::new(
                event.pointer_id(),
                event.pointer_type() == "touch",
                event.button(),
            );
            let (point, modifiers) = input::sample(&self.host, &self.canvas, event);
            let previous = self.input.capture;
            let result = self
                .input
                .pointer(&mut self.host, name, pointer, point, modifiers);
            match (previous, self.input.capture) {
                (None, Some(p)) => {
                    // Synthetic events need not have a live browser pointer.
                    let _ = self.canvas.set_pointer_capture(p.id);
                }
                (Some(p), None) => self.release(p),
                _ => {}
            }
            if result.map_err(error)?.prevent_default {
                event.prevent_default();
            }
            self.schedule()
        }

        fn wheel(&mut self, event: &WheelEvent) -> Result<(), JsValue> {
            let (point, modifiers) = input::sample(&self.host, &self.canvas, event);
            let Some(point) = point else { return Ok(()) };
            let outcome = input::wheel(
                &mut self.host,
                point,
                modifiers,
                event.delta_mode(),
                event.delta_x(),
                event.delta_y(),
            )
            .map_err(error)?;
            if outcome.prevent_default {
                event.prevent_default();
            }
            self.schedule()
        }
    }

    /// Give the canvas a CSS size independent of its backing store. Call resize
    /// whenever that size or the device pixel ratio changes.
    #[wasm_bindgen]
    pub struct WebApp {
        app: Option<Shared>,
    }

    impl WebApp {
        fn live(&self) -> Result<&Shared, JsValue> {
            self.app
                .as_ref()
                .ok_or_else(|| JsError::new("WebApp is disposed").into())
        }
    }

    #[wasm_bindgen]
    impl WebApp {
        #[wasm_bindgen(constructor)]
        pub fn new(canvas: HtmlCanvasElement, bytes: &[u8]) -> Result<WebApp, JsValue> {
            static HOOK: Once = Once::new();
            HOOK.call_once(|| {
                std::panic::set_hook(Box::new(|info| console::error_1(&info.to_string().into())))
            });
            let window = web_sys::window().ok_or_else(|| JsError::new("missing window"))?;
            let document = window
                .document()
                .ok_or_else(|| JsError::new("missing document"))?;
            let rect = canvas.get_bounding_client_rect();
            let mut host = WebHost::new(
                bytes,
                rect.width(),
                rect.height(),
                window.device_pixel_ratio(),
            )
            .map_err(error)?;
            host.set_visibility(!document.hidden(), Instant::now());
            let context = canvas
                .get_context("2d")?
                .ok_or_else(|| JsError::new("Canvas2D unavailable"))?
                .dyn_into()?;
            let style = canvas.style();
            let original_cursor = style.get_property_value("cursor")?;
            let original_touch_action = style.get_property_value("touch-action")?;
            let app = Rc::new_cyclic(|weak| {
                RefCell::new(Browser {
                    scheduler: Browser::scheduler(&window, weak.clone(), host.epoch),
                    host,
                    input: input::Input::default(),
                    original_cursor,
                    original_touch_action,
                    window,
                    canvas: canvas.clone(),
                    context,
                    listeners: Vec::new(),
                })
            });
            {
                let mut browser = app.borrow_mut();
                for name in [
                    "pointerenter",
                    "pointermove",
                    "pointerdown",
                    "pointerup",
                    "pointerleave",
                    "pointercancel",
                    "lostpointercapture",
                ] {
                    let weak = Rc::downgrade(&app);
                    let target = canvas.clone();
                    browser
                        .listeners
                        .push(Listener::new(&canvas, name, move |event| {
                            let event: &PointerEvent = event.unchecked_ref();
                            if !event.is_primary() && name != "lostpointercapture" {
                                return;
                            }
                            if name == "pointerdown" {
                                // focus() can synchronously invoke our own listener.
                                // Do this before borrowing Browser through dispatch.
                                let _ = target.focus();
                            }
                            dispatch(&weak, |b| b.pointer(name, event));
                        })?);
                }
                let weak = Rc::downgrade(&app);
                browser
                    .listeners
                    .push(Listener::new(&canvas, "wheel", move |event| {
                        dispatch(&weak, |b| b.wheel(event.unchecked_ref()));
                    })?);
                let window = browser.window.clone();
                for (name, active) in [("focus", true), ("blur", false)] {
                    for target in [canvas.as_ref() as &EventTarget, window.as_ref()] {
                        let weak = Rc::downgrade(&app);
                        let canvas = canvas.clone();
                        let doc = document.clone();
                        let is_window = target == window.as_ref() as &EventTarget;
                        browser
                            .listeners
                            .push(Listener::new(target, name, move |_| {
                                if active
                                    && is_window
                                    && doc.active_element().as_ref() != Some(canvas.as_ref())
                                {
                                    return;
                                }
                                dispatch(&weak, |b| b.focus(active));
                            })?);
                    }
                }
                let weak = Rc::downgrade(&app);
                let doc = document.clone();
                browser
                    .listeners
                    .push(Listener::new(&document, "visibilitychange", move |_| {
                        dispatch(&weak, |b| b.visibility(!doc.hidden()));
                    })?);
                browser.sync_size()?;
                // Keep single-finger drags in GLUI, without disabling pinch zoom.
                style.set_property("touch-action", "pinch-zoom")?;
            }
            Ok(Self { app: Some(app) })
        }

        pub fn resize(&self, css_w: f64, css_h: f64, dpr: f64) -> Result<(), JsValue> {
            let mut b = self.live()?.borrow_mut();
            b.host.resize(css_w, css_h, dpr).map_err(error)?;
            b.sync_size()
        }

        pub fn register_font(&self, bytes: &[u8]) -> Result<usize, JsValue> {
            let mut b = self.live()?.borrow_mut();
            let count = b.host.register_font(bytes);
            b.schedule()?;
            Ok(count)
        }

        pub fn replace_package(&mut self, bytes: &[u8]) -> Result<(), JsValue> {
            let app = self.live()?;
            let mut b = app.borrow_mut();
            b.host.replace_package(bytes).map_err(error)?;
            if let Some(pointer) = b.input.capture.take() {
                b.release(pointer);
            }
            b.scheduler = Browser::scheduler(&b.window, Rc::downgrade(app), b.host.epoch);
            b.schedule()
        }

        pub fn set_visibility(&self, visible: bool) -> Result<(), JsValue> {
            self.live()?.borrow_mut().visibility(visible)
        }

        pub fn inspect(&self) -> Result<String, JsValue> {
            Ok(self.live()?.borrow().host.inspect())
        }

        pub fn dispose(&mut self) {
            if let Some(app) = self.app.take() {
                let mut b = app.borrow_mut();
                b.host.epoch += 1;
                b.listeners.clear();
                if let Some(pointer) = b.input.capture.take() {
                    b.release(pointer);
                    if let Err(err) = b.host.cancel_pointer() {
                        console::error_1(&error(err));
                    }
                }
                let style = b.canvas.style();
                let _ = style.set_property("cursor", &b.original_cursor);
                let _ = style.set_property("touch-action", &b.original_touch_action);
            }
        }
    }

    impl Drop for WebApp {
        fn drop(&mut self) {
            self.dispose();
        }
    }
}
