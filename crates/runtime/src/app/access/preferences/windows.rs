use std::{
    cell::{OnceCell, RefCell},
    ffi::c_void,
    ptr::{null, null_mut},
    sync::{Arc, Mutex},
    thread,
};

use super::{PreferenceTracker, SystemPreferences, windows_preferences};

type Handle = *mut c_void;
const HWND_MESSAGE: Handle = -3isize as Handle;
const WM_DESTROY: u32 = 0x0002;
const WM_CLOSE: u32 = 0x0010;
const WM_SYSCOLORCHANGE: u32 = 0x0015;
const WM_SETTINGCHANGE: u32 = 0x001a;
const WM_DWMCOLORIZATIONCOLORCHANGED: u32 = 0x0320;

#[repr(C)]
struct HighContrast {
    size: u32,
    flags: u32,
    scheme: *mut u16,
}

#[repr(C)]
struct WindowClass {
    style: u32,
    proc: unsafe extern "system" fn(Handle, u32, usize, isize) -> isize,
    class_extra: i32,
    window_extra: i32,
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    background: Handle,
    menu: *const u16,
    name: *const u16,
}

#[repr(C)]
#[derive(Default)]
struct Message {
    hwnd: Handle,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    point: [i32; 2],
    private: u32,
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(size_of::<HighContrast>() == 16);
    assert!(size_of::<WindowClass>() == 72);
    assert!(size_of::<Message>() == 48);
};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Handle;
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmGetColorizationColor(argb: *mut u32, opaque: *mut i32) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn SystemParametersInfoW(action: u32, param: u32, value: Handle, flags: u32) -> i32;
    fn RegisterClassW(class: *const WindowClass) -> u16;
    fn UnregisterClassW(name: *const u16, instance: Handle) -> i32;
    fn CreateWindowExW(
        ex_style: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Handle,
        menu: Handle,
        instance: Handle,
        param: *const c_void,
    ) -> Handle;
    fn DefWindowProcW(hwnd: Handle, message: u32, wparam: usize, lparam: isize) -> isize;
    fn GetMessageW(message: *mut Message, hwnd: Handle, min: u32, max: u32) -> i32;
    fn DispatchMessageW(message: *const Message) -> isize;
    fn PostMessageW(hwnd: Handle, message: u32, wparam: usize, lparam: isize) -> i32;
    fn DestroyWindow(hwnd: Handle) -> i32;
    fn PostQuitMessage(code: i32);
}

pub(super) fn platform_preferences(locale: String) -> SystemPreferences {
    const SPI_GETHIGHCONTRAST: u32 = 0x0042;
    const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
    let mut contrast = HighContrast {
        size: size_of::<HighContrast>() as u32,
        flags: 0,
        scheme: null_mut(),
    };
    let mut enabled = 0i32;
    let mut argb = 0;
    let mut opaque = 0;
    // SAFETY: Outputs match HIGHCONTRASTW, BOOL, DWORD and BOOL respectively.
    // The OS owns the returned scheme pointer; we only read the flags.
    unsafe {
        let hc = SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.size,
            (&raw mut contrast).cast(),
            0,
        );
        let motion =
            SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0);
        let hr = DwmGetColorizationColor(&mut argb, &mut opaque);
        windows_preferences(
            locale,
            (hc != 0).then_some(contrast.flags),
            (motion != 0).then_some(enabled),
            (hr == 0).then_some(argb),
        )
    }
}

#[derive(Default)]
struct Windows {
    message: usize,
    broadcast: usize,
    stopped: bool,
}

pub(in crate::app) struct Watcher {
    windows: Arc<Mutex<Windows>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        {
            let mut windows = self.windows.lock().unwrap();
            // If startup hasn't published an HWND yet, the worker skips the loop.
            // A full queue also wakes GetMessageW, so check stopped after dispatch.
            windows.stopped = windows.message == 0
                || unsafe { PostMessageW(windows.message as Handle, WM_CLOSE, 0, 0) == 0 };
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Context {
    windows: Arc<Mutex<Windows>>,
    refresh: Box<dyn Fn()>,
}

// One class and message pump per worker. No borrowed Rust pointers in Win32 userdata.
thread_local! {
    static CONTEXT: OnceCell<Context> = const { OnceCell::new() };
}

unsafe extern "system" fn wnd_proc(hwnd: Handle, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED | WM_SYSCOLORCHANGE => {
            CONTEXT.with(|slot| (slot.get().unwrap().refresh)());
        }
        WM_CLOSE => unsafe {
            DestroyWindow(hwnd);
        },
        WM_DESTROY => {
            CONTEXT.with(|slot| {
                let mut windows = slot.get().unwrap().windows.lock().unwrap();
                if windows.message == hwnd as usize {
                    windows.message = 0;
                }
                if windows.broadcast == hwnd as usize {
                    windows.broadcast = 0;
                }
                windows.stopped = true;
            });
            unsafe { PostQuitMessage(0) };
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
    0
}

pub(in crate::app) fn start_watcher(
    initial: SystemPreferences,
    emit: impl Fn(SystemPreferences) + Send + 'static,
) -> Option<Watcher> {
    let windows = Arc::new(Mutex::new(Windows::default()));
    let worker = windows.clone();
    let thread = thread::Builder::new()
        .name("glui-preferences".into())
        .spawn(move || {
            let tracker = RefCell::new(PreferenceTracker::new(initial));
            let refresh = move || {
                let locale = tracker.borrow().last_emitted.locale.clone();
                let raw = platform_preferences(locale);
                let next = tracker.borrow_mut().update(raw);
                if let Some(next) = next {
                    emit(next);
                }
            };
            CONTEXT.with(|slot| {
                let context = slot.get_or_init(|| Context {
                    windows: worker,
                    refresh: Box::new(refresh),
                });
                run(context);
            });
        })
        .ok()?;
    Some(Watcher {
        windows,
        thread: Some(thread),
    })
}

fn run(context: &Context) {
    let name: Vec<u16> = format!("glui-preferences-{:?}\0", thread::current().id())
        .encode_utf16()
        .collect();
    // SAFETY: The class name outlives registration, and the callback context is
    // installed on this thread before creation and retained through destruction.
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = WindowClass {
            style: 0,
            proc: wnd_proc,
            class_extra: 0,
            window_extra: 0,
            instance,
            icon: null_mut(),
            cursor: null_mut(),
            background: null_mut(),
            menu: null(),
            name: name.as_ptr(),
        };
        if instance.is_null() || RegisterClassW(&class) == 0 {
            return;
        }
        let create = |parent| {
            CreateWindowExW(
                0,
                class.name,
                null(),
                0,
                0,
                0,
                0,
                0,
                parent,
                null_mut(),
                instance,
                null(),
            )
        };
        let message = create(HWND_MESSAGE);
        if !message.is_null() {
            // HWND_MESSAGE is excluded from HWND_BROADCAST. An invisible top-level
            // window on the same pump receives the system's preference broadcasts.
            let broadcast = create(null_mut());
            {
                let mut windows = context.windows.lock().unwrap();
                windows.message = message as usize;
                windows.broadcast = broadcast as usize;
                windows.stopped |= broadcast.is_null();
            }
            if !context.windows.lock().unwrap().stopped {
                (context.refresh)();
                let mut msg = Message::default();
                while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                    DispatchMessageW(&msg);
                    if context.windows.lock().unwrap().stopped {
                        break;
                    }
                }
            }
            // Never hold the lock across DestroyWindow: it calls wnd_proc inline.
            let (message, broadcast) = {
                let mut windows = context.windows.lock().unwrap();
                windows.stopped = true;
                (std::mem::take(&mut windows.message), windows.broadcast)
            };
            for hwnd in [message, broadcast] {
                if hwnd != 0 {
                    DestroyWindow(hwnd as Handle);
                }
            }
        }
        UnregisterClassW(class.name, instance);
    }
}
