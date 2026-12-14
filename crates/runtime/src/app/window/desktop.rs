use std::sync::{Arc, mpsc};

use anyhow::{Context, Result, ensure};
use serde::Serialize;
use winit::{
    data_transfer::{DataTransferId, TypeHint},
    event::WindowEvent,
    event_loop::{ActiveEventLoop, AsyncRequestSerial, DndAction, EventLoopProxy},
    monitor::MonitorHandle,
    raw_window_handle::RawDisplayHandle,
    window::Window,
};

mod native;
mod placement;
#[cfg(target_os = "linux")]
mod portal;

pub(super) use native::Native;
pub(super) use placement::Placement;

pub(super) enum Notice {
    Preferences(crate::app::SystemPreferences),
    Menu(String),
    Hotkey(u32),
    #[cfg(target_os = "linux")]
    Portal(u64, portal::Event),
}

#[derive(Clone)]
pub(super) struct SendNotice(mpsc::Sender<Notice>, EventLoopProxy);

impl SendNotice {
    pub(super) fn install(proxy: EventLoopProxy) -> (Self, mpsc::Receiver<Notice>) {
        let (tx, rx) = mpsc::channel();
        let sender = Self(tx, proxy);
        let menu = sender.clone();
        muda::MenuEvent::set_event_handler(Some(Arc::new(move |event: muda::MenuEvent| {
            menu.send(Notice::Menu(event.id.0));
        })));
        let shortcut = sender.clone();
        global_hotkey::GlobalHotKeyEvent::set_event_handler(Some(
            move |event: global_hotkey::GlobalHotKeyEvent| {
                if event.state() == global_hotkey::HotKeyState::Pressed {
                    shortcut.send(Notice::Hotkey(event.id()));
                }
            },
        ));
        (sender, rx)
    }

    pub(super) fn send(&self, notice: Notice) {
        if self.0.send(notice).is_ok() {
            self.1.wake_up();
        }
    }
}

pub(in crate::app) fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 64
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

pub(super) fn validate_title(title: &str) -> Result<()> {
    ensure!(
        !title.trim().is_empty() && title.len() <= 256 && !title.contains('\0'),
        "window title must be 1–256 UTF-8 bytes with no NUL"
    );
    Ok(())
}

pub(super) fn is_wayland(event_loop: &dyn ActiveEventLoop) -> bool {
    event_loop
        .rwh_06_handle()
        .display_handle()
        .is_ok_and(|handle| matches!(handle.as_raw(), RawDisplayHandle::Wayland(_)))
}

#[derive(Serialize, PartialEq)]
pub(super) struct Display {
    scale: f64,
    width: u32,
    height: u32,
    x: Option<i32>,
    y: Option<i32>,
    position_supported: bool,
    mode: &'static str,
    monitor: Option<Monitor>,
}

impl Display {
    pub(super) fn current(window: &dyn Window, wayland: bool) -> Self {
        let size = window.surface_size();
        let position = window.outer_position().ok();
        Self {
            scale: window.scale_factor(),
            width: size.width,
            height: size.height,
            x: position.map(|p| p.x),
            y: position.map(|p| p.y),
            position_supported: !wayland,
            mode: if window.is_minimized() == Some(true) {
                "minimized"
            } else if window.fullscreen().is_some() {
                "fullscreen"
            } else if window.is_maximized() {
                "maximized"
            } else {
                "normal"
            },
            monitor: window
                .current_monitor()
                .map(|monitor| Monitor::from(&monitor)),
        }
    }

    pub(super) fn encode(&self) -> Result<String> {
        Ok(serde_json::to_string(self)?)
    }
}

#[derive(Serialize, PartialEq)]
struct Monitor {
    name: Option<String>,
    x: Option<i32>,
    y: Option<i32>,
    width: Option<u32>,
    height: Option<u32>,
    scale: f64,
    refresh_millihertz: Option<u32>,
}

impl From<&MonitorHandle> for Monitor {
    fn from(monitor: &MonitorHandle) -> Self {
        let position = monitor.position();
        let mode = monitor.current_video_mode();
        Self {
            name: monitor.name().map(|name| name.into_owned()),
            x: position.map(|p| p.x),
            y: position.map(|p| p.y),
            width: mode.as_ref().map(|mode| mode.size().width),
            height: mode.as_ref().map(|mode| mode.size().height),
            scale: monitor.scale_factor(),
            refresh_millihertz: mode.and_then(|mode| mode.refresh_rate_millihertz().map(u32::from)),
        }
    }
}

pub(super) fn displays(event_loop: &dyn ActiveEventLoop) -> Result<String> {
    let displays: Vec<_> = event_loop
        .available_monitors()
        .map(|monitor| Monitor::from(&monitor))
        .collect();
    ensure!(
        !displays.is_empty(),
        "the system did not expose any displays"
    );
    Ok(serde_json::to_string(&displays)?)
}

#[derive(Default)]
pub(super) struct DropTransfer {
    entered: Option<DataTransferId>,
    waiting: Vec<(DataTransferId, AsyncRequestSerial)>,
}

impl DropTransfer {
    pub(super) fn handle(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        event: &WindowEvent,
        enabled: bool,
    ) -> Result<Option<String>> {
        match event {
            WindowEvent::DragEntered { id, .. } => {
                self.entered = None;
                if enabled
                    && let Ok(data) = event_loop.data_transfer(*id)
                    && data
                        .available_types()
                        .iter()
                        .any(|kind| kind.hint() == Some(TypeHint::UriList))
                {
                    event_loop.set_valid_dnd_actions(*id, &[DndAction::Copy])?;
                    self.entered = Some(*id);
                } else {
                    // Rejecting is best effort: a local drag may have left the window already.
                    let _ = event_loop.set_valid_dnd_actions(*id, &[]);
                }
            }
            WindowEvent::DragLeft { id } if self.entered == Some(*id) => self.entered = None,
            WindowEvent::DragDropped { id, .. } if self.entered == Some(*id) => {
                self.entered = None;
                if enabled {
                    ensure!(self.waiting.len() < 16, "too many pending file drops");
                    let serial = event_loop
                        .fetch_data_transfer(*id, &TypeHint::UriList)
                        .context("receiving dropped files")?;
                    self.waiting.push((*id, serial));
                }
            }
            WindowEvent::DataTransferReceived { id, serial, value } => {
                let received = self
                    .waiting
                    .iter()
                    .position(|pending| pending == &(*id, *serial));
                if let Some(index) = received {
                    self.waiting.swap_remove(index);
                }
                if enabled && received.is_some() {
                    let uris = value.try_as_uris().context("reading dropped file URIs")?;
                    let paths = local_drop_paths(&uris);
                    ensure!(
                        !paths.is_empty(),
                        "drop contained no local UTF-8 file paths"
                    );
                    return Ok(Some(serde_json::to_string(&paths)?));
                }
            }
            _ => {}
        }
        Ok(None)
    }
}

fn local_drop_paths(uris: &[String]) -> Vec<String> {
    uris.iter()
        .filter_map(|uri| {
            let uri = url::Url::parse(uri).ok()?;
            // A URI drop is not a request to connect to a remote filesystem or read the path.
            if uri.host().is_some() || uri.query().is_some() || uri.fragment().is_some() {
                return None;
            }
            uri.to_file_path().ok()?.into_os_string().into_string().ok()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::local_drop_paths;

    #[test]
    fn file_drop_preserves_path_boundaries_and_rejects_remote_uris() {
        let files = local_drop_paths(&[
            "file:///C:/desk/a%0Ab%20%C3%A9.txt".into(),
            "https://example.com/file.txt".into(),
            "file://remote/C:/desk/link.txt".into(),
            "file:///C:/desk/link.txt?remote=1".into(),
        ]);
        assert_eq!(files.len(), 1);
        assert!(files[0].ends_with("a\nb é.txt"));
    }
}
