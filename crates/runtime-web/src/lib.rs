//! Canvas2D host for portable GLUI packages.
mod canvas;
mod effects;
mod storage;
pub use effects::{WebCapabilities, WebEffects};
pub use storage::MemoryStorage;
mod fonts;
mod host;
#[cfg(any(target_arch = "wasm32", test))]
mod ime;
#[cfg(any(target_arch = "wasm32", test))]
mod input;
pub use host::WebHost;

#[cfg(target_arch = "wasm32")]
mod scheduler;
#[cfg(target_arch = "wasm32")]
pub use browser::WebApp;

#[cfg(target_arch = "wasm32")]
mod browser {
    use super::{WebHost, canvas, ime, input, scheduler::Scheduler};
    use glui_runtime_core::{
        CompositionEvent, EffectBackend, ElementState, HostAction, InputEvent, Instant, Modifiers,
        app::SystemPreferences,
    };
    use std::{
        cell::RefCell,
        rc::{Rc, Weak},
        sync::Once,
    };
    use wasm_bindgen::prelude::*;
    use web_sys::{
        AddEventListenerOptions, CanvasRenderingContext2d, ClipboardEvent, Document, Event,
        EventTarget, FocusEvent, HtmlCanvasElement, KeyboardEvent, MediaQueryList, PointerEvent,
        WheelEvent, Window, console,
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

    // Moving focus off the textarea can synchronously finish its old composition.
    // Those events belong to the client being detached, not the incoming client.
    fn dispatch_ime(app: &WeakApp, action: impl FnOnce(&mut Browser) -> Result<(), JsValue>) {
        if let Some(app) = app.upgrade()
            && let Ok(mut browser) = app.try_borrow_mut()
            && let Err(err) = action(&mut browser)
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

    #[derive(Default)]
    struct Overrides {
        dark: Option<bool>,
        reduced_motion: Option<bool>,
        high_contrast: Option<bool>,
        locale: Option<String>,
    }

    struct Preferences {
        dark: MediaQueryList,
        motion: MediaQueryList,
        contrast: MediaQueryList,
        overrides: Overrides,
    }

    impl Preferences {
        fn new(window: &Window) -> Result<Self, JsValue> {
            let query = |name: &str| {
                window
                    .match_media(name)?
                    .ok_or_else(|| JsValue::from(JsError::new("matchMedia unavailable")))
            };
            Ok(Self {
                dark: query("(prefers-color-scheme: dark)")?,
                motion: query("(prefers-reduced-motion: reduce)")?,
                contrast: query("(prefers-contrast: more)")?,
                overrides: Overrides::default(),
            })
        }

        fn current(&self, window: &Window) -> SystemPreferences {
            let o = &self.overrides;
            SystemPreferences {
                color_scheme: Some(o.dark.unwrap_or_else(|| self.dark.matches())),
                reduced_motion: o.reduced_motion.unwrap_or_else(|| self.motion.matches()),
                high_contrast: o.high_contrast.unwrap_or_else(|| self.contrast.matches()),
                locale: o
                    .locale
                    .clone()
                    .or_else(|| window.navigator().language())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "en".into()),
                accent: None,
            }
        }
    }

    struct Browser {
        host: WebHost,
        preferences: Preferences,
        input: input::Input,
        proxy: ime::Proxy,
        document: Document,
        added_tabindex: bool,
        original_cursor: String,
        original_touch_action: String,
        canvas: HtmlCanvasElement,
        context: CanvasRenderingContext2d,
        window: Window,
        scheduler: Scheduler,
        listeners: Vec<Listener>,
    }

    impl Browser {
        fn connect_effects(host: &WebHost, app: WeakApp) {
            let epoch = host.epoch;
            let queued = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let pending = queued.clone();
            let callback = Closure::<dyn Fn()>::own_aborting(move || {
                pending.store(false, std::sync::atomic::Ordering::Release);
                dispatch(&app, |b| {
                    if epoch != b.host.epoch {
                        return Ok(());
                    }
                    b.host.pump(Instant::now()).map_err(error)?;
                    b.schedule()
                });
            });
            // Wakeup requires Send + Sync; keep the Rc on the browser side.
            let callback: js_sys::Function = callback.into_js_value().unchecked_into();
            host.effects.wakeup().install(move || {
                // Mount and prepare may wake while Browser is already borrowed.
                if !queued.swap(true, std::sync::atomic::Ordering::AcqRel) {
                    web_sys::window().unwrap().queue_microtask(&callback);
                }
            });
        }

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

        fn update_preferences(&mut self) -> Result<(), JsValue> {
            self.host
                .set_preferences(self.preferences.current(&self.window))
                .map_err(error)?;
            self.schedule()
        }

        fn schedule(&mut self) -> Result<(), JsValue> {
            let plan = self.host.wake_plan(Instant::now());
            if let Some(action) = self.host.text_input.take() {
                match action {
                    HostAction::SyncTextInput(state) => {
                        let enable = state.enable.is_some();
                        self.proxy.sync(
                            &self.canvas,
                            &self.document,
                            self.host.viewport().scale,
                            state,
                        )?;
                        if enable {
                            self.host
                                .handle(InputEvent::Composition(CompositionEvent::Enabled))
                                .map_err(error)?;
                        }
                    }
                    HostAction::DisableTextInput => self.proxy.disable(),
                    _ => unreachable!(),
                }
                self.proxy.transfer(&self.canvas, &self.document)?;
            }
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
            self.schedule()?;
            if active && self.proxy.enabled() {
                self.proxy.transfer(&self.canvas, &self.document)?;
            }
            Ok(())
        }

        fn keyboard(&mut self, event: &KeyboardEvent, state: ElementState) -> Result<(), JsValue> {
            let key = event.key();
            // Keyup must close a press owned before composition began.
            if state == ElementState::Pressed
                && self
                    .proxy
                    .phase
                    .suppress_key(&key, event.is_composing(), event.key_code())
            {
                return Ok(());
            }
            if state == ElementState::Pressed {
                self.proxy.phase.expire();
            }
            let keyboard = input::Keyboard {
                key: &key,
                code: &event.code(),
                location: input::location(event.location()),
                details: input::locks(|name| event.get_modifier_state(name)),
                state,
                repeat: event.repeat(),
                modifiers: Modifiers {
                    control: event.ctrl_key(),
                    meta: event.meta_key(),
                    shift: event.shift_key(),
                    alt: event.alt_key(),
                },
                alt_graph: event.get_modifier_state("AltGraph"),
            };
            if keyboard.send(&mut self.host).map_err(error)? {
                event.prevent_default();
            }
            self.schedule()
        }

        fn clipboard(&mut self, name: &str, event: &ClipboardEvent) -> Result<(), JsValue> {
            let Some(data) = event.clipboard_data() else {
                return Ok(());
            };
            if name == "paste" {
                let text = data.get_data("text/plain")?;
                event.prevent_default();
                input::paste(&mut self.host, text).map_err(error)?;
            } else {
                let cut = name == "cut";
                let written = input::copy(&mut self.host, cut, |text| {
                    data.set_data("text/plain", text).is_ok()
                })
                .map_err(error)?;
                if written || !cut {
                    // A refused copy must not fall through to a native selection.
                    event.prevent_default();
                } else if self.host.selected_text().is_none() {
                    // Keep a refused cut uncancelled, but with nothing to export.
                    self.proxy.node.set_selection_range(0, 0)?;
                }
            }
            self.schedule()
        }

        fn text_event(&mut self, event: Option<CompositionEvent>) -> Result<(), JsValue> {
            if let Some(event) = event {
                self.host
                    .handle(InputEvent::Composition(event))
                    .map_err(error)?;
            }
            // Cancellation, rejected edits and passwords may produce no context delta.
            if !matches!(&self.host.text_input, Some(HostAction::SyncTextInput(s)) if s.surrounding.is_some())
            {
                self.proxy.restore()?;
            }
            self.schedule()
        }

        fn dom_input(&mut self, before: bool, event: &web_sys::InputEvent) -> Result<(), JsValue> {
            if !self.proxy.enabled()
                || event.is_composing()
                || self.proxy.phase == ime::Phase::Composing
            {
                return Ok(());
            }
            let kind = event.input_type();
            if before && self.proxy.phase.suppress_beforeinput(&kind) {
                if event.cancelable() {
                    event.prevent_default();
                }
                return Ok(());
            }
            // Mobile keyboards can send editing operations with no usable keydown.
            let key = match kind.as_str() {
                "deleteContentBackward" => Some("Backspace"),
                "deleteContentForward" => Some("Delete"),
                "insertLineBreak" | "insertParagraph" => Some("Enter"),
                _ => None,
            };
            if before {
                if !event.cancelable() {
                    return Ok(());
                }
                // Avoid native storage of password keystrokes. For normal text,
                // wait for input so non-cancellable edits use the same path.
                if key.is_none()
                    && !matches!(kind.as_str(), "deleteByCut" | "insertFromPaste")
                    && !(self.proxy.private()
                        && kind.starts_with("insert")
                        && event.data().is_some())
                {
                    return Ok(());
                }
                event.prevent_default();
            }
            if let Some(key) = key {
                input::Keyboard {
                    key,
                    code: key,
                    location: Default::default(),
                    details: Default::default(),
                    state: ElementState::Pressed,
                    repeat: false,
                    modifiers: Modifiers::default(),
                    alt_graph: false,
                }
                .send(&mut self.host)
                .map_err(error)?;
                return self.text_event(None);
            }
            let text = match event.data() {
                Some(text) => text,
                None if kind.starts_with("insert") => self.proxy.inserted()?,
                None => String::new(),
            };
            let edit = self.proxy.phase.input(&kind, false, text);
            self.text_event(edit)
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
            let preferences = Preferences::new(&window)?;
            let mut host = WebHost::mount(
                bytes,
                canvas::viewport(rect.width(), rect.height(), window.device_pixel_ratio())
                    .map_err(error)?,
                super::host::mac_platform(),
                preferences.current(&window),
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
            let proxy = ime::Proxy::new(&document, &canvas)?;
            let node = proxy.node.clone();
            let added_tabindex = !canvas.has_attribute("tabindex");
            let app = Rc::new_cyclic(|weak| {
                Browser::connect_effects(&host, weak.clone());
                RefCell::new(Browser {
                    scheduler: Browser::scheduler(&window, weak.clone(), host.epoch),
                    host,
                    preferences,
                    input: input::Input::default(),
                    proxy,
                    document: document.clone(),
                    added_tabindex,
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
                    let proxy = node.clone();
                    let doc = document.clone();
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
                                if doc.active_element().as_ref() != Some(proxy.as_ref()) {
                                    let _ = target.focus();
                                }
                                // Native canvas focus would undo a proxy transfer.
                                event.prevent_default();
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
                let Browser {
                    preferences,
                    listeners,
                    ..
                } = &mut *browser;
                let targets: [(&EventTarget, &str); 4] = [
                    (&preferences.dark, "change"),
                    (&preferences.motion, "change"),
                    (&preferences.contrast, "change"),
                    (&window, "languagechange"),
                ];
                for (target, name) in targets {
                    let weak = Rc::downgrade(&app);
                    listeners.push(Listener::new(target, name, move |_| {
                        dispatch(&weak, Browser::update_preferences);
                    })?);
                }
                let elements: [&EventTarget; 2] = [canvas.as_ref(), node.as_ref()];
                for target in elements {
                    for (name, state) in [
                        ("keydown", ElementState::Pressed),
                        ("keyup", ElementState::Released),
                    ] {
                        let weak = Rc::downgrade(&app);
                        browser
                            .listeners
                            .push(Listener::new(target, name, move |e| {
                                dispatch(&weak, |b| b.keyboard(e.unchecked_ref(), state));
                            })?);
                    }
                    for name in ["copy", "cut", "paste"] {
                        let weak = Rc::downgrade(&app);
                        browser
                            .listeners
                            .push(Listener::new(target, name, move |e| {
                                dispatch(&weak, |b| b.clipboard(name, e.unchecked_ref()));
                            })?);
                    }
                }
                for name in ["compositionstart", "compositionupdate", "compositionend"] {
                    let weak = Rc::downgrade(&app);
                    browser.listeners.push(Listener::new(&node, name, move |e| {
                        let event: &web_sys::CompositionEvent = e.unchecked_ref();
                        dispatch_ime(&weak, |b| {
                            if !b.proxy.enabled() {
                                return Ok(());
                            }
                            let edit = b
                                .proxy
                                .phase
                                .composition(name, event.data().unwrap_or_default());
                            if b.proxy.phase == ime::Phase::Committed {
                                // A trailing untagged input belongs only to this browser turn.
                                let app = weak.clone();
                                let expire = Closure::once_into_js(move || {
                                    dispatch(&app, |b| {
                                        b.proxy.phase.expire();
                                        Ok(())
                                    });
                                });
                                b.window
                                    .set_timeout_with_callback_and_timeout_and_arguments_0(
                                        expire.unchecked_ref(),
                                        0,
                                    )?;
                            }
                            b.text_event(edit)
                        });
                    })?);
                }
                for (name, before) in [("beforeinput", true), ("input", false)] {
                    let weak = Rc::downgrade(&app);
                    browser.listeners.push(Listener::new(&node, name, move |e| {
                        dispatch_ime(&weak, |b| b.dom_input(before, e.unchecked_ref()));
                    })?);
                }
                for (name, active) in [("focus", true), ("blur", false)] {
                    for target in [elements[0], elements[1], window.as_ref()] {
                        let weak = Rc::downgrade(&app);
                        let pair = elements.map(Clone::clone);
                        let doc = document.clone();
                        let is_window = target == window.as_ref() as &EventTarget;
                        browser
                            .listeners
                            .push(Listener::new(target, name, move |e| {
                                // focus() fires synchronously: filter internal hops *before*
                                // taking another mutable borrow of Browser.
                                if is_window {
                                    if active
                                        && !doc
                                            .active_element()
                                            .is_some_and(|el| pair.contains(el.unchecked_ref()))
                                    {
                                        return;
                                    }
                                } else if e
                                    .unchecked_ref::<FocusEvent>()
                                    .related_target()
                                    .is_some_and(|el| pair.contains(&el))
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
                if added_tabindex {
                    canvas.set_tab_index(0);
                }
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

        /// Replace all overrides. Omitted fields follow the browser again.
        pub fn set_preferences(
            &self,
            dark: Option<bool>,
            reduced_motion: Option<bool>,
            high_contrast: Option<bool>,
            locale: Option<String>,
        ) -> Result<(), JsValue> {
            let mut b = self.live()?.borrow_mut();
            b.preferences.overrides = Overrides {
                dark,
                reduced_motion,
                high_contrast,
                locale,
            };
            b.update_preferences()
        }

        pub fn register_font(&self, bytes: &[u8]) -> Result<usize, JsValue> {
            let mut b = self.live()?.borrow_mut();
            let count = b.host.register_font(bytes);
            b.schedule()?;
            Ok(count)
        }

        pub fn set_capabilities(
            &self,
            memory_files: bool,
            clipboard_write: bool,
        ) -> Result<(), JsValue> {
            self.live()?
                .borrow()
                .host
                .set_capabilities(super::WebCapabilities {
                    memory_files,
                    clipboard_write,
                });
            Ok(())
        }

        pub fn reset_storage(&self) -> Result<(), JsValue> {
            self.live()?.borrow().host.reset_storage();
            Ok(())
        }

        pub fn replace_package(&mut self, bytes: &[u8]) -> Result<(), JsValue> {
            self.replace_package_with_storage(bytes, false)
        }

        /// Only preserve storage for a trusted same-project reload.
        pub fn replace_package_with_storage(
            &mut self,
            bytes: &[u8],
            preserve_storage: bool,
        ) -> Result<(), JsValue> {
            let app = self.live()?;
            let mut b = app.borrow_mut();
            b.host
                .replace_package_with_storage(bytes, preserve_storage)
                .map_err(error)?;
            Browser::connect_effects(&b.host, Rc::downgrade(app));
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
                b.proxy.disable();
                if b.added_tabindex {
                    let _ = b.canvas.remove_attribute("tabindex");
                }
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
