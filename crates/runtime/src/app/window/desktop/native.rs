use std::collections::{HashMap, HashSet};

use anyhow::{Context, Result, bail, ensure};
use global_hotkey::{GlobalHotKeyManager, hotkey::HotKey};
use serde::Deserialize;
use winit::window::{Window, WindowId};

use super::{Notice, SendNotice};
use crate::app::{effects::WindowFailure, input::valid_key};

#[cfg(any(target_os = "windows", target_os = "macos"))]
use muda::Submenu;

pub(in crate::app::window) struct Native {
    serial: u64,
    sender: SendNotice,
    menus: HashMap<WindowId, Menu>,
    trays: HashMap<WindowId, Tray>,
    shortcuts: Vec<Shortcut>,
    manager: Option<GlobalHotKeyManager>,
    #[cfg(target_os = "macos")]
    menu_owner: Option<WindowId>,
}

struct Menu {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    native: muda::Menu,
    actions: HashMap<String, String>,
}

struct Tray {
    icon: tray_icon::TrayIcon,
    actions: HashMap<String, String>,
}

struct Shortcut {
    owner: WindowId,
    id: String,
    binding: Binding,
}

enum Binding {
    Native(HotKey),
    #[cfg(target_os = "linux")]
    Portal {
        token: u64,
        _session: super::portal::Registration,
    },
}

pub(in crate::app::window) enum Delivery {
    Event {
        owner: WindowId,
        permission: &'static str,
        event: &'static str,
        data: String,
    },
    #[cfg(target_os = "linux")]
    Failure(WindowId, WindowFailure),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    id: String,
    label: String,
    enabled: bool,
}

#[cfg(any(test, target_os = "windows", target_os = "macos"))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Section {
    label: String,
    items: Vec<Item>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TraySpec {
    title: String,
    items: Vec<Item>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShortcutSpec {
    id: String,
    description: String,
    accelerator: String,
}

impl Native {
    pub(in crate::app::window) fn new(sender: SendNotice) -> Self {
        Self {
            sender,
            serial: 0,
            menus: HashMap::new(),
            trays: HashMap::new(),
            shortcuts: Vec::new(),
            manager: None,
            #[cfg(target_os = "macos")]
            menu_owner: None,
        }
    }

    pub(in crate::app::window) fn set_menu(
        &mut self,
        window: &dyn Window,
        data: &str,
    ) -> Result<()> {
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            let _ = (window, data);
            bail!(
                "this desktop does not provide a window menu bar; use a tray menu or an in-window menu"
            );
        }
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        {
            let sections: Vec<Section> = parse(data)?;
            ensure!(
                !sections.is_empty() && sections.len() <= 16,
                "menu must contain 1–16 sections"
            );
            let native = muda::Menu::new();
            let mut actions = HashMap::new();
            let mut seen = HashSet::new();
            for section in sections {
                label(&section.label)?;
                let submenu = Submenu::new(section.label, true);
                self.items(
                    section.items,
                    |item| submenu.append(item),
                    &mut actions,
                    &mut seen,
                )?;
                native.append(&submenu)?;
            }
            self.clear_menu(window)?;
            #[cfg(target_os = "windows")]
            // The window lives on this thread and outlives its attached menu.
            unsafe {
                native.init_for_hwnd(hwnd(window)?)?;
            }
            #[cfg(target_os = "macos")]
            if window.has_focus() || self.menu_owner.is_none() {
                native.init_for_nsapp();
                self.menu_owner = Some(window.id());
            }
            self.menus.insert(window.id(), Menu { native, actions });
            Ok(())
        }
    }

    pub(in crate::app::window) fn clear_menu(&mut self, window: &dyn Window) -> Result<()> {
        if let Some(menu) = self.menus.remove(&window.id()) {
            #[cfg(target_os = "windows")]
            // Remove the native binding before releasing the menu or closing its HWND.
            unsafe {
                menu.native.remove_for_hwnd(hwnd(window)?)?;
            }
            #[cfg(target_os = "macos")]
            if self.menu_owner == Some(window.id()) {
                menu.native.remove_for_nsapp();
                self.menu_owner = None;
            }
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            drop(menu);
        }
        Ok(())
    }

    pub(in crate::app::window) fn focused(&mut self, owner: WindowId) {
        #[cfg(target_os = "macos")]
        if self.menu_owner != Some(owner) {
            if let Some(menu) = self.menus.get(&owner) {
                menu.native.init_for_nsapp();
                self.menu_owner = Some(owner);
            } else if let Some(old) = self.menu_owner.take().and_then(|old| self.menus.get(&old)) {
                old.native.remove_for_nsapp();
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = owner;
    }

    pub(in crate::app::window) fn set_tray(&mut self, window: WindowId, data: &str) -> Result<()> {
        let spec: TraySpec = parse(data)?;
        label(&spec.title)?;
        let menu = muda::Menu::new();
        let mut actions = HashMap::new();
        self.items(
            spec.items,
            |item| menu.append(item),
            &mut actions,
            &mut HashSet::new(),
        )?;
        if let Some(tray) = self.trays.get_mut(&window) {
            tray.icon.set_tooltip(Some(&spec.title))?;
            tray.icon.set_title(Some(&spec.title));
            tray.icon.set_menu(Some(Box::new(menu)));
            tray.actions = actions;
        } else {
            #[cfg(target_os = "linux")]
            super::portal::require_tray_host()?;
            let icon = tray_icon::TrayIconBuilder::new()
                .with_icon(desktop_icon()?)
                .with_tooltip(&spec.title)
                .with_title(&spec.title)
                .with_menu(Box::new(menu))
                .build()
                .context("creating the system tray icon")?;
            self.trays.insert(window, Tray { icon, actions });
        }
        Ok(())
    }

    pub(in crate::app::window) fn clear_tray(&mut self, window: WindowId) {
        self.trays.remove(&window);
    }

    fn items(
        &mut self,
        items: Vec<Item>,
        append: impl Fn(&muda::MenuItem) -> muda::Result<()>,
        actions: &mut HashMap<String, String>,
        seen: &mut HashSet<String>,
    ) -> Result<()> {
        ensure!(
            !items.is_empty() && items.len() <= 64,
            "menu must contain 1–64 items per section"
        );
        for item in items {
            ensure!(valid_key(&item.id), "invalid menu action ID");
            ensure!(
                seen.insert(item.id.clone()),
                "duplicate menu action ID: {}",
                item.id
            );
            label(&item.label)?;
            let id = format!("glui-{}", self.next_serial());
            append(&muda::MenuItem::with_id(
                id.as_str(),
                item.label,
                item.enabled,
                None,
            ))?;
            if item.enabled {
                actions.insert(id, item.id);
            }
        }
        Ok(())
    }

    fn shortcut_request(data: &str) -> Result<(ShortcutSpec, HotKey), WindowFailure> {
        Self::validate_shortcut(data).map_err(|error| {
            WindowFailure::command(
                "shortcut.register",
                data,
                "invalid_request",
                format!("{error:#}"),
            )
        })
    }

    fn validate_shortcut(data: &str) -> Result<(ShortcutSpec, HotKey)> {
        let spec: ShortcutSpec = parse(data)?;
        ensure!(valid_key(&spec.id), "invalid shortcut ID");
        label(&spec.description)?;
        ensure!(
            spec.accelerator.len() <= 128,
            "shortcut accelerator is too long"
        );
        let key: HotKey = spec
            .accelerator
            .parse()
            .context("invalid global shortcut")?;
        ensure!(
            !key.mods.is_empty(),
            "a global shortcut needs at least one modifier"
        );
        Ok((spec, key))
    }

    pub(in crate::app::window) fn register(
        &mut self,
        owner: WindowId,
        data: &str,
        wayland: bool,
    ) -> Result<Option<String>, WindowFailure> {
        let (spec, key) = Self::shortcut_request(data)?;
        let failure = |code, message| WindowFailure::shortcut(&spec.id, code, message);
        let mut count = 0;
        for shortcut in self.shortcuts.iter().filter(|s| s.owner == owner) {
            if shortcut.id == spec.id {
                return Err(failure(
                    "already_registered",
                    "shortcut ID is already registered".into(),
                ));
            }
            count += 1;
        }
        if count >= 16 {
            return Err(failure(
                "invalid_request",
                "too many shortcuts for this window".into(),
            ));
        }
        #[cfg(target_os = "linux")]
        if wayland {
            let token = self.next_serial();
            let session = super::portal::register(
                token,
                self.sender.clone(),
                &spec.id,
                spec.description,
                key,
            )
            .map_err(|error| failure("failed", format!("{error:#}")))?;
            self.shortcuts.push(Shortcut {
                owner,
                id: spec.id,
                binding: Binding::Portal {
                    token,
                    _session: session,
                },
            });
            return Ok(None);
        }
        #[cfg(not(target_os = "linux"))]
        let _ = (&self.sender, wayland);
        if self.manager.is_none() {
            self.manager = Some(GlobalHotKeyManager::new().map_err(|error| {
                failure(
                    "unavailable",
                    format!("starting the system shortcut manager: {error}"),
                )
            })?);
        }
        let manager = self.manager.as_ref().expect("shortcut manager initialized");
        manager.register(key).map_err(|error| {
            let code = match error {
                global_hotkey::Error::AlreadyRegistered(_) => "already_registered",
                _ => "failed",
            };
            failure(code, format!("registering the system shortcut: {error}"))
        })?;
        let result = shortcut_status(&spec.id, &spec.accelerator);
        self.shortcuts.push(Shortcut {
            owner,
            id: spec.id,
            binding: Binding::Native(key),
        });
        Ok(Some(result))
    }

    pub(in crate::app::window) fn unregister(&mut self, owner: WindowId, id: &str) -> Result<()> {
        let index = self
            .shortcuts
            .iter()
            .position(|entry| entry.owner == owner && entry.id == id)
            .context("shortcut ID is not registered in this window")?;
        self.release(index)
    }

    fn release(&mut self, index: usize) -> Result<()> {
        if let Binding::Native(key) = &self.shortcuts[index].binding {
            self.manager
                .as_ref()
                .expect("native shortcut has a manager")
                .unregister(*key)
                .context("releasing the system shortcut")?;
        }
        self.shortcuts.swap_remove(index);
        Ok(())
    }

    pub(in crate::app::window) fn clear(&mut self, window: &dyn Window) -> Result<()> {
        let mut result = self.clear_menu(window);
        self.clear_tray(window.id());
        for index in (0..self.shortcuts.len()).rev() {
            if self.shortcuts[index].owner == window.id()
                && let Err(error) = self.release(index)
            {
                // Keep a failed registration from routing callbacks to a closed/reloaded VM.
                self.shortcuts.swap_remove(index);
                result = Err(error);
            }
        }
        result
    }

    pub(in crate::app::window) fn notice(&mut self, notice: Notice) -> Option<Delivery> {
        match notice {
            Notice::Preferences(_) => None, // Broadcast by the driver, not owner-routed.
            Notice::Menu(id) => self
                .menus
                .iter()
                .find_map(|(&owner, menu)| {
                    menu.actions
                        .get(&id)
                        .map(|action| delivery(owner, "menu", "menu", action.clone()))
                })
                .or_else(|| {
                    self.trays.iter().find_map(|(&owner, tray)| {
                        tray.actions
                            .get(&id)
                            .map(|action| delivery(owner, "tray", "tray", action.clone()))
                    })
                }),
            Notice::Hotkey(id) => {
                let shortcut = self.shortcuts.iter().find(
                    |entry| matches!(entry.binding, Binding::Native(key) if key.id() == id),
                )?;
                Some(delivery(
                    shortcut.owner,
                    "global-shortcut",
                    "global_shortcut",
                    shortcut.id.clone(),
                ))
            }
            #[cfg(target_os = "linux")]
            Notice::Portal(token, event) => {
                use super::portal::Event;
                let index = self.shortcuts.iter().position(|entry| matches!(entry.binding, Binding::Portal { token: current, .. } if current == token))?;
                let shortcut = &self.shortcuts[index];
                let owner = shortcut.owner;
                let (name, data) = match event {
                    Event::Active => ("global_shortcut", shortcut.id.clone()),
                    Event::Registered(trigger) => (
                        "shortcut_registered",
                        shortcut_status(&shortcut.id, &trigger),
                    ),
                    Event::Failed(error) => {
                        let shortcut = self.shortcuts.swap_remove(index);
                        return Some(Delivery::Failure(
                            owner,
                            WindowFailure::shortcut(&shortcut.id, "failed", error),
                        ));
                    }
                };
                Some(delivery(owner, "global-shortcut", name, data))
            }
        }
    }

    fn next_serial(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }
}

fn parse<T: for<'a> Deserialize<'a>>(data: &str) -> Result<T> {
    ensure!(data.len() <= 64 * 1024, "desktop command exceeds 64 KiB");
    serde_json::from_str(data).context("invalid desktop command data")
}

fn label(text: &str) -> Result<()> {
    ensure!(
        !text.trim().is_empty() && text.len() <= 256 && !text.contains('\0'),
        "invalid desktop label (expected 1–256 UTF-8 bytes and no NUL)"
    );
    Ok(())
}

fn delivery(
    owner: WindowId,
    permission: &'static str,
    event: &'static str,
    data: String,
) -> Delivery {
    Delivery::Event {
        owner,
        permission,
        event,
        data,
    }
}

fn shortcut_status(id: &str, trigger: &str) -> String {
    serde_json::json!({ "id": id, "trigger": trigger }).to_string()
}

#[cfg(target_os = "windows")]
fn hwnd(window: &dyn Window) -> Result<isize> {
    use winit::raw_window_handle::RawWindowHandle;
    match window.rwh_06_window_handle().window_handle()?.as_raw() {
        RawWindowHandle::Win32(handle) => Ok(handle.hwnd.get()),
        _ => bail!("the native menu requires a Win32 window"),
    }
}

fn desktop_icon() -> Result<tray_icon::Icon> {
    let mut pixels = vec![0; 24 * 24 * 4];
    for y in 0..24 {
        for x in 0..24 {
            let frame = (2..22).contains(&x)
                && (3..17).contains(&y)
                && (!(4..20).contains(&x) || !(5..15).contains(&y));
            let stand = ((11..13).contains(&x) && (17..21).contains(&y))
                || ((7..17).contains(&x) && (20..22).contains(&y));
            if frame || stand {
                pixels[(y * 24 + x) * 4..(y * 24 + x + 1) * 4]
                    .copy_from_slice(&[67, 143, 126, 255]);
            }
        }
    }
    Ok(tray_icon::Icon::from_rgba(pixels, 24, 24)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sdk_commands_and_shortcut_acknowledgement_match() {
        let golden = super::super::contract();
        let menu: Vec<Section> = parse(&golden["menu.set"]).unwrap();
        assert_eq!(menu[0].label, "File");
        assert!(menu[0].items[0].enabled);
        let tray: TraySpec = parse(&golden["tray.set"]).unwrap();
        assert!(!tray.items[0].enabled);
        let (spec, _) = Native::shortcut_request(&golden["shortcut.register"]).unwrap();
        assert_eq!(
            shortcut_status(&spec.id, &spec.accelerator),
            golden["shortcut_registered"]
        );
    }

    #[test]
    fn desktop_commands_reject_unknown_fields_even_on_items() {
        let golden = super::super::contract();
        let extra = |name: &str| golden[name].replacen('{', r#"{"typo":0,"#, 1);
        assert!(parse::<Vec<Section>>(&extra("menu.set")).is_err());
        assert!(parse::<TraySpec>(&extra("tray.set")).is_err());
        assert!(parse::<ShortcutSpec>(&extra("shortcut.register")).is_err());
        let typo = golden["menu.set"].replace("\"enabled\"", r#""enabeld":false,"enabled""#);
        assert!(parse::<Vec<Section>>(&typo).is_err());
    }

    #[test]
    fn invalid_requests_preserve_available_ids_for_both_listeners() {
        for (request, id) in [
            (r#"{"id":"a","description":"Show","accelerator":"D"}"#, "a"),
            (
                r#"{"id":"b","description":"Hide","accelerator":"not-a-key"}"#,
                "b",
            ),
            (r#"{"id":"c","typo":true}"#, "c"),
            (r#"{"id":"broken""#, ""),
        ] {
            let Err(failure) = Native::shortcut_request(request) else {
                panic!("accepted {request}");
            };
            let mut events = failure.events();
            let ("shortcut_error", data) = events.next().unwrap() else {
                panic!()
            };
            let error: serde_json::Value = serde_json::from_str(data).unwrap();
            assert_eq!(error["id"], id);
            assert_eq!(error["code"], "invalid_request");
            let ("window_error", text) = events.next().unwrap() else {
                panic!()
            };
            assert!(text.contains(id) && text.contains(error["message"].as_str().unwrap()));
        }
    }
}
