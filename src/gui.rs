use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use blitz_dom::{BaseDocument, Document, NodeId};
use blitz_traits::events::{
    BlitzPointerEvent, BlitzPointerId, MouseEventButton, PointerCoords, UiEvent, UiEventData,
};
use blitz_traits::time::Timestamp;
use ibex_blitz::Mount;

pub fn smoke(mut mount: Mount) -> Result<()> {
    let (button, text) = smoke_click(&mut mount)?;
    mount.dispose()?;
    let dom = mount.document();
    let body = dom.find_body_node().context("missing Blitz body")?;
    ensure!(
        body.children.is_empty() && dom.get_node(button).is_none() && dom.get_node(text).is_none(),
        "disposing the Effect scope did not remove the mounted Blitz subtree"
    );
    println!(
        "Smoke passed: Blitz pointer click updated Count: 0 → Count: 1 in place; dispose removed the subtree."
    );
    Ok(())
}

fn counter(document: &BaseDocument, expected: &str) -> Result<(NodeId, NodeId)> {
    let button = document
        .get_element_by_id("increment")
        .context("missing increment button")?;
    let node = document
        .get_node(button)
        .context("missing increment node")?;
    ensure!(
        node.element_data()
            .is_some_and(|element| &*element.name.local == "button"),
        "increment is not a button"
    );
    let &[text] = node.children.as_slice() else {
        bail!("expected one button text child");
    };
    let label = document
        .get_node(text)
        .and_then(|node| node.text_data())
        .context("missing button text")?;
    ensure!(
        label.content == expected,
        "expected {expected:?}, got {:?}",
        label.content
    );
    Ok((button, text))
}

fn smoke_click(document: &mut Mount) -> Result<(NodeId, NodeId)> {
    let (identity, rect) = {
        let mut dom = document.inner_mut();
        dom.resolve_at_time_origin();
        let identity = counter(&dom, "Count: 0")?;
        let rect = dom
            .get_client_bounding_rect(identity.0)
            .context("button has no layout")?;
        ensure!(
            rect.width > 0.0 && rect.height > 0.0,
            "button has empty layout"
        );
        (identity, rect)
    };

    let x = (rect.x + rect.width / 2.0) as f32;
    let y = (rect.y + rect.height / 2.0) as f32;
    let mut pointer = BlitzPointerEvent {
        id: BlitzPointerId::mouse(),
        is_primary: true,
        coords: PointerCoords {
            page_x: x,
            page_y: y,
            screen_x: x,
            screen_y: y,
            client_x: x,
            client_y: y,
        },
        button: MouseEventButton::Main,
        buttons: MouseEventButton::Main.into(),
        mods: Default::default(),
        details: Default::default(),
        element: Default::default(),
        active_pointers: Default::default(),
    };
    document.handle_ui_event(UiEvent::new(
        UiEventData::PointerDown(pointer.clone()),
        Timestamp::ZERO,
    ));
    pointer.buttons = Default::default();
    document.handle_ui_event(UiEvent::new(
        UiEventData::PointerUp(pointer),
        Timestamp::ZERO + Duration::from_millis(1),
    ));

    if let Some(error) = document.take_error() {
        return Err(error);
    }
    ensure!(
        counter(document.document(), "Count: 1")? == identity,
        "click replaced the native button or text node"
    );
    Ok(identity)
}
