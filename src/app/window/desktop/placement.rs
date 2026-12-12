use std::{
    fmt::Write as _,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use winit::{
    dpi::{LogicalSize, PhysicalPosition},
    event_loop::ActiveEventLoop,
    monitor::{Fullscreen, MonitorHandle},
    window::{Window, WindowAttributes},
};

use crate::app::effects::Storage;

const SAVE_DELAY: Duration = Duration::from_millis(300);
const STATE_LIMIT: usize = 1024;

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    #[default]
    Normal,
    Maximized,
    Fullscreen,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Geometry {
    width: u32,
    height: u32,
    position: Option<(i32, i32)>,
    mode: Mode,
}

#[derive(Default)]
pub(in crate::app::window) struct Placement {
    file: Option<(Arc<Storage>, String)>,
    geometry: Option<Geometry>,
    dirty: Option<Instant>,
}

impl Placement {
    pub(in crate::app::window) fn new(storage: Option<Arc<Storage>>, key: &str) -> Self {
        let file = storage.map(|storage| {
            // Encode the ID so case-insensitive filesystems still distinguish keys.
            let mut name = String::with_capacity(key.len() * 2 + 7);
            name.push_str("w-");
            for byte in key.bytes() {
                write!(name, "{byte:02x}").expect("formatting into a string");
            }
            name.push_str(".json");
            (storage, name)
        });
        Self {
            file,
            ..Self::default()
        }
    }

    pub(in crate::app::window) fn rebind(&mut self, storage: Arc<Storage>) {
        if let Some((current, _)) = &mut self.file
            && !Arc::ptr_eq(current, &storage)
        {
            *current = storage;
            // Pending geometry belongs to the old namespace, not the new storage authority.
            self.geometry = None;
            self.dirty = None;
        }
    }

    pub(in crate::app::window) fn restore(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        mut attributes: WindowAttributes,
    ) -> (WindowAttributes, Result<()>) {
        let restored = (|| -> Result<Option<Geometry>> {
            let Some((storage, name)) = &self.file else {
                return Ok(None);
            };
            let Some(bytes) = storage
                .read_host_state(name, STATE_LIMIT)
                .map_err(anyhow::Error::msg)?
            else {
                return Ok(None);
            };
            let geometry: Geometry = serde_json::from_slice(&bytes)?;
            ensure!(
                geometry.width > 0 && geometry.height > 0,
                "stored geometry has an empty window"
            );
            Ok(Some(geometry))
        })()
        .context("reading saved window placement");

        let geometry = match restored {
            Ok(Some(geometry)) => geometry,
            Ok(None) => return (attributes, Ok(())),
            Err(error) => return (attributes, Err(error)),
        };
        self.geometry = Some(geometry);
        let monitor = geometry.position.and_then(|point| {
            event_loop
                .available_monitors()
                .find(|monitor| usable_position(monitor, point))
        });
        let positioned = monitor.is_some() && !super::is_wayland(event_loop);
        let monitor = monitor
            .or_else(|| event_loop.primary_monitor())
            .or_else(|| event_loop.available_monitors().next());
        let (width, height) = monitor
            .as_ref()
            .and_then(|monitor| {
                Some(
                    monitor
                        .current_video_mode()?
                        .size()
                        .to_logical::<u32>(monitor.scale_factor()),
                )
            })
            .map_or((geometry.width, geometry.height), |limit| {
                (
                    geometry.width.min(limit.width),
                    geometry.height.min(limit.height),
                )
            });
        attributes = attributes.with_surface_size(LogicalSize::new(width, height));
        if positioned && let Some((x, y)) = geometry.position {
            attributes = attributes.with_position(PhysicalPosition::new(x, y));
        }
        attributes = match geometry.mode {
            Mode::Normal => attributes,
            Mode::Maximized => attributes.with_maximized(true),
            Mode::Fullscreen => attributes.with_fullscreen(Some(Fullscreen::Borderless(monitor))),
        };
        (attributes, Ok(()))
    }

    pub(in crate::app::window) fn observe(&mut self, window: &dyn Window, fallback: (u32, u32)) {
        if self.file.is_none() || window.is_minimized() == Some(true) {
            return;
        }
        let mode = if window.fullscreen().is_some() {
            Mode::Fullscreen
        } else if window.is_maximized() {
            Mode::Maximized
        } else {
            Mode::Normal
        };
        let mut geometry = self.geometry.unwrap_or(Geometry {
            width: fallback.0,
            height: fallback.1,
            position: None,
            mode,
        });
        geometry.mode = mode;
        // Keep the unmaximized rectangle even while the shell changes the window's mode.
        if mode == Mode::Normal {
            let size = window
                .surface_size()
                .to_logical::<u32>(window.scale_factor());
            if size.width > 0 && size.height > 0 {
                geometry.width = size.width;
                geometry.height = size.height;
                geometry.position = window.outer_position().ok().map(|p| (p.x, p.y));
            }
        }
        if self.geometry != Some(geometry) {
            self.geometry = Some(geometry);
            self.dirty = Some(Instant::now() + SAVE_DELAY);
        }
    }

    pub(in crate::app::window) fn deadline(&self) -> Option<Instant> {
        self.dirty
    }

    pub(in crate::app::window) fn flush(&mut self, force: bool) -> Result<()> {
        if !self
            .dirty
            .is_some_and(|deadline| force || deadline <= Instant::now())
        {
            return Ok(());
        }
        self.dirty = None;
        let (Some((storage, name)), Some(geometry)) = (&self.file, self.geometry) else {
            return Ok(());
        };
        let bytes = serde_json::to_vec(&geometry)?;
        storage
            .write_host_state(name, &bytes)
            .map_err(anyhow::Error::msg)
            .context("saving window placement")
    }
}

fn usable_position(monitor: &MonitorHandle, (x, y): (i32, i32)) -> bool {
    let (Some(origin), Some(mode)) = (monitor.position(), monitor.current_video_mode()) else {
        return false;
    };
    let size = mode.size();
    // A monitor may have disappeared, moved, or become smaller since the last launch.
    let dx = i64::from(x) - i64::from(origin.x);
    let dy = i64::from(y) - i64::from(origin.y);
    (0..i64::from(size.width.saturating_sub(64))).contains(&dx)
        && (0..i64::from(size.height.saturating_sub(64))).contains(&dy)
}
