use anyhow::{Context, Result, bail, ensure};
use ashpd::{
    desktop::global_shortcuts::{BindShortcutsOptions, GlobalShortcuts, NewShortcut},
    zbus,
};
use futures_lite::{StreamExt, future};
use global_hotkey::hotkey::{HotKey, Modifiers};

use super::{Notice, SendNotice};

pub(in crate::app::window) enum Event {
    Registered(String),
    Active,
    Failed(String),
}

// Closing the sender cancels pending permission UI as well as an active binding.
pub(super) struct Registration {
    _cancel: async_channel::Sender<()>,
}

pub(super) fn register(
    token: u64,
    notices: SendNotice,
    id: &str,
    description: String,
    hotkey: HotKey,
) -> Result<Registration> {
    let trigger = portal_trigger(hotkey)?;
    let id = id.to_owned();
    let (cancel, canceled) = async_channel::bounded(1);
    std::thread::Builder::new()
        .name("gleam-ui-global-shortcut".into())
        .spawn(move || {
            let emit = |event| notices.send(Notice::Portal(token, event));
            if let Err(error) = future::block_on(run(id, description, trigger, canceled, &emit)) {
                emit(Event::Failed(format!("Wayland global shortcut: {error:#}")));
            }
        })
        .context("starting the Wayland shortcut request")?;
    Ok(Registration { _cancel: cancel })
}

async fn run(
    id: String,
    description: String,
    trigger: String,
    canceled: async_channel::Receiver<()>,
    emit: &impl Fn(Event),
) -> Result<()> {
    let Some((portal, session)) = future::race(
        async {
            let portal = GlobalShortcuts::new()
                .await
                .context("the desktop has no GlobalShortcuts portal")?;
            let session = portal
                .create_session(Default::default())
                .await
                .context("creating a GlobalShortcuts session")?;
            Ok::<_, anyhow::Error>(Some((portal, session)))
        },
        async {
            let _ = canceled.recv().await;
            Ok(None)
        },
    )
    .await?
    else {
        return Ok(());
    };

    let result = future::race(
        async {
            let path = serde_json::to_value(&session)?;
            let path = path
                .as_str()
                .context("invalid GlobalShortcuts session path")?;
            let activated = portal.receive_activated().await?;
            let closed = session.receive_closed().await?;
            let shortcut = NewShortcut::new(&id, description).preferred_trigger(trigger.as_str());
            let response = portal
                .bind_shortcuts(&session, &[shortcut], None, BindShortcutsOptions::default())
                .await
                .context("requesting shortcut permission")?
                .response()?;
            let binding = response
                .shortcuts()
                .iter()
                .find(|shortcut| shortcut.id() == id)
                .context("the user or compositor declined the shortcut")?;
            emit(Event::Registered(binding.trigger_description().to_owned()));
            future::race(
                async {
                    let mut activated = std::pin::pin!(activated);
                    while let Some(signal) = activated.next().await {
                        if signal.session_handle().as_str() == path && signal.shortcut_id() == id {
                            emit(Event::Active);
                        }
                    }
                    bail!("shortcut activation stream ended");
                },
                async {
                    let mut closed = std::pin::pin!(closed);
                    let _ = closed.next().await;
                    bail!("the desktop ended the shortcut session");
                },
            )
            .await
        },
        async {
            let _ = canceled.recv().await;
            Ok(())
        },
    )
    .await;
    // On cancellation also close any outstanding chooser owned by this session.
    let _ = session.close().await;
    result
}

fn portal_trigger(hotkey: HotKey) -> Result<String> {
    let key = hotkey.key.to_string();
    let symbol = match key.as_str() {
        "Escape" | "Tab" | "Home" | "End" | "Delete" | "Insert" => key,
        "Space" => "space".to_owned(),
        "Enter" => "Return".to_owned(),
        "Backspace" => "BackSpace".to_owned(),
        "PageUp" => "Page_Up".to_owned(),
        "PageDown" => "Page_Down".to_owned(),
        "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown" => key[5..].to_owned(),
        _ if key.starts_with("Key") && key.len() == 4 => key[3..].to_ascii_lowercase(),
        _ if key.starts_with("Digit") && key.len() == 6 => key[5..].to_owned(),
        _ if key
            .strip_prefix('F')
            .is_some_and(|suffix| suffix.parse::<u8>().is_ok()) =>
        {
            key
        }
        _ => bail!("this key has no portable Wayland shortcut representation"),
    };
    let mut trigger = String::new();
    for (modifier, name) in [
        (Modifiers::CONTROL, "CTRL+"),
        (Modifiers::ALT, "ALT+"),
        (Modifiers::SHIFT, "SHIFT+"),
        (Modifiers::META, "LOGO+"),
    ] {
        if hotkey.mods.contains(modifier) {
            trigger.push_str(name);
        }
    }
    trigger.push_str(&symbol);
    Ok(trigger)
}

pub(super) fn require_tray_host() -> Result<()> {
    // tray-icon's SNI backend is happy to wait for a future host. Our explicit
    // install command should report that there is nowhere to show it right now.
    future::block_on(async {
        let connection = zbus::Connection::session()
            .await
            .context("opening the system tray session bus")?;
        let bus = zbus::fdo::DBusProxy::new(&connection).await?;
        let name = zbus::names::BusName::try_from("org.kde.StatusNotifierWatcher")?;
        ensure!(
            bus.name_has_owner(name).await?,
            "this desktop has no StatusNotifier system tray host"
        );
        let watcher = zbus::Proxy::new(
            &connection,
            "org.kde.StatusNotifierWatcher",
            "/StatusNotifierWatcher",
            "org.kde.StatusNotifierWatcher",
        )
        .await?;
        let registered: bool = watcher
            .get_property("IsStatusNotifierHostRegistered")
            .await?;
        ensure!(
            registered,
            "this desktop has no StatusNotifier system tray host"
        );
        Ok(())
    })
}
