use accesskit::TreeUpdate;
use winit::{dpi::PhysicalSize, window::Window};

use super::{Activate, Deactivate, Requests};

#[cfg(any(
    target_os = "linux",
    target_os = "dragonfly",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd"
))]
mod native {
    use accesskit::Rect;

    use super::*;

    pub(super) struct Native {
        adapter: accesskit_unix::Adapter,
        size: PhysicalSize<u32>,
    }

    impl Native {
        pub(super) fn new(
            window: &dyn Window,
            activation: Activate,
            actions: Requests,
            deactivation: Deactivate,
        ) -> Option<Self> {
            let mut native = Self {
                adapter: accesskit_unix::Adapter::new(activation, actions, deactivation),
                size: window.surface_size(),
            };
            native.position(window);
            Some(native)
        }

        pub(super) fn position(&mut self, window: &dyn Window) {
            self.size = window.surface_size();
            // Wayland deliberately omits desktop-global coordinates. Surface-
            // relative geometry and the AT-SPI tree still work on Wayland.
            let outer = window.outer_position().unwrap_or_default();
            let inner = window.surface_position();
            let (x, y) = (f64::from(outer.x), f64::from(outer.y));
            let (ix, iy) = (x + f64::from(inner.x), y + f64::from(inner.y));
            let outer_size = window.outer_size();
            self.adapter.set_root_window_bounds(
                Rect::new(
                    x,
                    y,
                    x + f64::from(outer_size.width),
                    y + f64::from(outer_size.height),
                ),
                Rect::new(
                    ix,
                    iy,
                    ix + f64::from(self.size.width),
                    iy + f64::from(self.size.height),
                ),
            );
        }

        pub(super) fn size(&mut self, window: &dyn Window, size: PhysicalSize<u32>) {
            if self.size != size {
                self.position(window);
            }
        }

        pub(super) fn focused(&mut self, focused: bool) {
            self.adapter.update_window_focus_state(focused);
        }

        pub(super) fn update(&mut self, factory: impl FnOnce() -> TreeUpdate) {
            self.adapter.update_if_active(factory);
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod native {
    #[cfg(target_os = "macos")]
    use accesskit_macos::SubclassingAdapter;
    #[cfg(target_os = "windows")]
    use accesskit_windows::{HWND, SubclassingAdapter};
    use raw_window_handle::RawWindowHandle;

    use super::*;

    pub(super) struct Native(SubclassingAdapter);

    impl Native {
        pub(super) fn new(
            window: &dyn Window,
            activation: Activate,
            actions: Requests,
            _: Deactivate,
        ) -> Option<Self> {
            let handle = window.rwh_06_window_handle().window_handle().ok()?.as_raw();
            #[cfg(target_os = "macos")]
            let adapter = match handle {
                // SAFETY: Desktop constructs this on the main thread from
                // winit's live NSView and drops it before dropping the window.
                RawWindowHandle::AppKit(handle) => unsafe {
                    SubclassingAdapter::new(handle.ns_view.as_ptr(), activation, actions)
                },
                _ => return None,
            };
            #[cfg(target_os = "windows")]
            let adapter = match handle {
                RawWindowHandle::Win32(handle) => {
                    SubclassingAdapter::new(HWND(handle.hwnd.get() as *mut _), activation, actions)
                }
                _ => return None,
            };
            Some(Self(adapter))
        }

        // UIA and AppKit derive the view's screen origin from the native handle.
        pub(super) fn position(&mut self, _: &dyn Window) {}
        pub(super) fn size(&mut self, _: &dyn Window, _: PhysicalSize<u32>) {}

        pub(super) fn focused(&mut self, _focused: bool) {
            // Win32 subclassing also receives native focus messages directly.
            #[cfg(target_os = "macos")]
            if let Some(events) = self.0.update_view_focus_state(_focused) {
                events.raise();
            }
        }

        pub(super) fn update(&mut self, factory: impl FnOnce() -> TreeUpdate) {
            if let Some(events) = self.0.update_if_active(factory) {
                events.raise();
            }
        }
    }
}

pub(super) struct Platform {
    #[cfg(any(
        target_os = "linux",
        target_os = "dragonfly",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "macos",
        target_os = "windows"
    ))]
    native: Option<native::Native>,
}

impl Platform {
    pub(super) fn new(
        window: &dyn Window,
        activation: Activate,
        actions: Requests,
        deactivation: Deactivate,
    ) -> Self {
        #[cfg(any(
            target_os = "linux",
            target_os = "dragonfly",
            target_os = "freebsd",
            target_os = "openbsd",
            target_os = "netbsd",
            target_os = "macos",
            target_os = "windows"
        ))]
        {
            let native = native::Native::new(window, activation, actions, deactivation);
            Self { native }
        }
        #[cfg(not(any(
            target_os = "linux",
            target_os = "dragonfly",
            target_os = "freebsd",
            target_os = "openbsd",
            target_os = "netbsd",
            target_os = "macos",
            target_os = "windows"
        )))]
        {
            let _ = (window, activation, actions, deactivation);
            Self {}
        }
    }
}

macro_rules! delegate {
    ($($method:ident($($arg:ident: $ty:ty),*);)*) => {
        impl Platform {
            $(
                pub(super) fn $method(&mut self, $($arg: $ty),*) {
                    #[cfg(any(
                        target_os = "linux", target_os = "dragonfly", target_os = "freebsd",
                        target_os = "openbsd", target_os = "netbsd", target_os = "macos",
                        target_os = "windows"
                    ))]
                    if let Some(native) = self.native.as_mut() {
                        native.$method($($arg),*);
                    }
                    #[cfg(not(any(
                        target_os = "linux", target_os = "dragonfly", target_os = "freebsd",
                        target_os = "openbsd", target_os = "netbsd", target_os = "macos",
                        target_os = "windows"
                    )))]
                    let _ = ($($arg,)*);
                }
            )*
        }
    }
}

delegate! {
    position(window: &dyn Window);
    size(window: &dyn Window, size: PhysicalSize<u32>);
    focused(focused: bool);
    update(factory: impl FnOnce() -> TreeUpdate);
}
