use glui_runtime_core::{Instant, WakePlan};
use wasm_bindgen::prelude::*;
use web_sys::Window;

// Dropping a wasm-bindgen Closure makes its JS function throw before Rust can
// check the epoch. Disconnect retained JS callbacks before releasing the Closure.
#[wasm_bindgen(inline_js = "
export function guard(callback) {
    const invoke = () => callback?.();
    invoke.disconnect = () => { callback = null; };
    return invoke;
}
")]
extern "C" {
    type Guarded;
    fn guard(callback: &Closure<dyn Fn()>) -> Guarded;
    #[wasm_bindgen(method)]
    fn disconnect(this: &Guarded);
}

struct Callback {
    invoke: Guarded,
    _closure: Closure<dyn Fn()>,
}

impl Callback {
    fn new(f: impl Fn() + 'static) -> Self {
        let closure = Closure::own_aborting(f);
        Self {
            invoke: guard(&closure),
            _closure: closure,
        }
    }
}

impl Drop for Callback {
    fn drop(&mut self) {
        self.invoke.disconnect();
    }
}

pub(crate) struct Scheduler {
    window: Window,
    frame: Option<i32>,
    timer: Option<(Instant, i32)>,
    on_frame: Callback,
    on_timeout: Callback,
}

impl Scheduler {
    pub fn new(window: Window, frame: impl Fn() + 'static, timeout: impl Fn() + 'static) -> Self {
        Self {
            window,
            frame: None,
            timer: None,
            on_frame: Callback::new(frame),
            on_timeout: Callback::new(timeout),
        }
    }

    pub fn take_frame(&mut self) -> bool {
        self.frame.take().is_some()
    }

    pub fn take_timeout(&mut self) -> bool {
        self.timer.take().is_some()
    }

    pub fn sync(&mut self, plan: WakePlan) -> Result<(), JsValue> {
        if plan.redraw || plan.wants_frame {
            if self.frame.is_none() {
                self.frame = Some(
                    self.window
                        .request_animation_frame(self.on_frame.invoke.unchecked_ref())?,
                );
            }
        } else if let Some(id) = self.frame.take() {
            self.window.cancel_animation_frame(id)?;
        }
        if self.timer.map(|(at, _)| at) != plan.deadline {
            if let Some((_, id)) = self.timer.take() {
                self.window.clear_timeout_with_handle(id);
            }
            if let Some(at) = plan.deadline {
                let delay = at.saturating_duration_since(Instant::now());
                let ms = (delay.as_secs_f64() * 1000.).ceil() as i32;
                let id = self
                    .window
                    .set_timeout_with_callback_and_timeout_and_arguments_0(
                        self.on_timeout.invoke.unchecked_ref(),
                        ms,
                    )?;
                self.timer = Some((at, id));
            }
        }
        Ok(())
    }
}

impl Drop for Scheduler {
    fn drop(&mut self) {
        if let Some(id) = self.frame.take() {
            let _ = self.window.cancel_animation_frame(id);
        }
        if let Some((_, id)) = self.timer.take() {
            self.window.clear_timeout_with_handle(id);
        }
    }
}
