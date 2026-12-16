//! Canvas2D host for portable GLUI packages.
mod canvas;
mod fonts;
mod host;
pub use host::WebHost;

#[cfg(target_arch = "wasm32")]
mod scheduler;
#[cfg(target_arch = "wasm32")]
pub use browser::WebApp;

#[cfg(target_arch = "wasm32")]
mod browser {
    use super::{WebHost, canvas, scheduler::Scheduler};
    use glui_runtime_core::{ElementState, Instant};
    use std::{
        cell::RefCell,
        rc::{Rc, Weak},
        sync::Once,
    };
    use wasm_bindgen::prelude::*;
    use web_sys::{
        CanvasRenderingContext2d, Event, EventTarget, HtmlCanvasElement, PointerEvent, Window,
        console,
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
            target.add_event_listener_with_callback(name, callback.as_ref().unchecked_ref())?;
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
            self.scheduler.sync(self.host.wake_plan(Instant::now()))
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

        fn pointer(&mut self, event: &PointerEvent, state: ElementState) -> Result<(), JsValue> {
            if !event.is_primary() || event.button() != 0 {
                return Ok(());
            }
            let rect = self.canvas.get_bounding_client_rect();
            let (w, h) = self.host.size();
            if rect.width() == 0. || rect.height() == 0. || w == 0 || h == 0 {
                return Ok(());
            }
            let x = (f64::from(event.client_x()) - rect.left()) * f64::from(w) / rect.width();
            let y = (f64::from(event.client_y()) - rect.top()) * f64::from(h) / rect.height();
            self.host.pointer(x, y, state).map_err(error)?;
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
            let app = Rc::new_cyclic(|weak| {
                RefCell::new(Browser {
                    scheduler: Browser::scheduler(&window, weak.clone(), host.epoch),
                    host,
                    window,
                    canvas: canvas.clone(),
                    context,
                    listeners: Vec::new(),
                })
            });
            {
                let mut browser = app.borrow_mut();
                for (name, state) in [
                    ("pointerdown", ElementState::Pressed),
                    ("pointerup", ElementState::Released),
                ] {
                    let weak = Rc::downgrade(&app);
                    browser
                        .listeners
                        .push(Listener::new(&canvas, name, move |event| {
                            dispatch(&weak, |b| b.pointer(event.unchecked_ref(), state));
                        })?);
                }
                let weak = Rc::downgrade(&app);
                let doc = document.clone();
                browser
                    .listeners
                    .push(Listener::new(&document, "visibilitychange", move |_| {
                        dispatch(&weak, |b| b.visibility(!doc.hidden()));
                    })?);
                browser.sync_size()?;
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
                app.borrow_mut().host.epoch += 1;
            }
        }
    }

    impl Drop for WebApp {
        fn drop(&mut self) {
            self.dispose();
        }
    }
}
