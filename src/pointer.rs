use std::time::Duration;

use anyhow::{Context, Result, ensure};
use blitz_dom::{Document, NodeId};
use blitz_traits::events::{
    BlitzPointerEvent, BlitzPointerId, MouseEventButton, PointerCoords, UiEvent, UiEventData,
};
use blitz_traits::time::Timestamp;

pub fn at_center(document: &mut impl Document, node: NodeId) -> Result<BlitzPointerEvent> {
    let rect = {
        let mut dom = document.inner_mut();
        dom.resolve_at_time_origin();
        dom.get_client_bounding_rect(node)
            .context("button has no layout")?
    };
    ensure!(
        rect.width > 0.0 && rect.height > 0.0,
        "button has empty layout"
    );
    let x = (rect.x + rect.width / 2.0) as f32;
    let y = (rect.y + rect.height / 2.0) as f32;
    Ok(BlitzPointerEvent {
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
    })
}

pub fn click(document: &mut impl Document, node: NodeId) -> Result<()> {
    let mut pointer = at_center(document, node)?;
    document.handle_ui_event(UiEvent::new(
        UiEventData::PointerDown(pointer.clone()),
        Timestamp::ZERO,
    ));
    pointer.buttons = Default::default();
    document.handle_ui_event(UiEvent::new(
        UiEventData::PointerUp(pointer),
        Timestamp::ZERO + Duration::from_millis(1),
    ));
    Ok(())
}
