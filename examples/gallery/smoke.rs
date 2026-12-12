use std::path::Path;

use anyhow::{Context, Result, ensure};
use anyrender::ImageRenderer;
use anyrender_vello_cpu::VelloCpuImageRenderer;
use blitz_dom::{Document, NodeId};
use blitz_traits::events::{BlitzImeEvent, UiEvent, UiEventData};
use ibex_blitz::{App, Mount};

fn id(mount: &Mount, name: &str) -> Result<NodeId> {
    mount
        .document()
        .get_element_by_id(name)
        .with_context(|| format!("missing #{name}"))
}

fn text(mount: &Mount, name: &str) -> Result<String> {
    let node = id(mount, name)?;
    Ok(mount.document().get_node(node).unwrap().text_content())
}

fn settle(mount: &mut Mount) -> Result<()> {
    mount.poll(None);
    if let Some(error) = mount.take_error() {
        return Err(error);
    }
    mount.inner_mut().resolve_at_time_origin();
    Ok(())
}

fn click(mount: &mut Mount, name: &str) -> Result<()> {
    let node = id(mount, name)?;
    crate::pointer::click(mount, node)?;
    settle(mount).with_context(|| format!("clicking #{name}"))
}

fn type_text(mount: &mut Mount, name: &str, value: &str) -> Result<()> {
    let input = id(mount, name)?;
    mount.inner_mut().set_focus_to(input);
    mount.handle_ui_event(UiEvent::untimed(UiEventData::Ime(BlitzImeEvent::Commit(
        value.into(),
    ))));
    settle(mount)?;
    ensure!(
        mount.document().get_focussed_node_id() == Some(input) && id(mount, name)? == input,
        "#{name} lost focus while typing"
    );
    Ok(())
}

fn capture(mount: &mut Mount, (w, h): (u32, u32), name: &str) -> Result<()> {
    let Some(dir) = std::env::var_os("GALLERY_CAPTURE") else {
        return Ok(());
    };
    let mut pixels = Vec::new();
    VelloCpuImageRenderer::new(w, h).render_to_vec(
        |scene| blitz_paint::paint_scene(scene, &mut mount.inner_mut(), 1., w, h, 0, 0),
        &mut pixels,
    );
    std::fs::create_dir_all(&dir)?;
    std::fs::write(Path::new(&dir).join(format!("{name}-{w}x{h}.rgba")), pixels)?;
    Ok(())
}

pub(super) fn run(mut app: App<'_>) -> Result<()> {
    let mut ui = app.mount()?;
    settle(&mut ui)?;
    let poster = id(&ui, "poster")?;
    let initial = text(&ui, "poster")?;
    ensure!(
        ui.document()
            .query_selector("#round[aria-checked=true]")
            .unwrap()
            .is_some(),
        "the initial switch state is not exposed to the native selector"
    );
    capture(&mut ui, app.size, "controls")?;
    click(&mut ui, "peak")?;
    for (button, steps, count) in [("more", 3, 32), ("less", 7, 4)] {
        for _ in 0..steps {
            click(&mut ui, button)?;
        }
        ensure!(
            ui.document().query_selector_all(".bar").unwrap().len() == count
                && text(&ui, "spec")? == format!("山峰 / {count}")
                && ui
                    .document()
                    .query_selector(&format!("#{button}[disabled]"))
                    .unwrap()
                    .is_some(),
            "stepper and poster diverged at {count}"
        );
    }
    click(&mut ui, "round")?;
    click(&mut ui, "options")?;
    click(&mut ui, "invert")?;
    ensure!(
        ui.document()
            .query_selector("#poster[data-inverted=true] #bars[data-round=false]")
            .unwrap()
            .is_some()
    );
    click(&mut ui, "options")?;
    ensure!(ui.document().get_element_by_id("invert").is_none());

    click(&mut ui, "colors")?;
    let blue = id(&ui, "ink-155E75")?;
    click(&mut ui, "reverse")?;
    ensure!(
        ui.document().query_selector(".swatch").unwrap() == Some(id(&ui, "ink-35404C")?)
            && id(&ui, "ink-155E75")? == blue,
        "reversing the palette lost swatch identity or order"
    );
    let palette = id(&ui, "palette")?;
    ui.inner_mut().scroll_node_by(palette, 0., -144.);
    settle(&mut ui)?;
    ensure!(
        text(&ui, "results")?.contains("已滚动"),
        "missing scroll notification"
    );
    type_text(&mut ui, "search", "朱砂")?;
    ensure!(text(&ui, "results")? == "共 1 色");
    click(&mut ui, "ink-B43D36")?;
    type_text(&mut ui, "search", "z")?;
    ensure!(ui.document().get_element_by_id("empty").is_some());
    click(&mut ui, "clear")?;
    type_text(&mut ui, "search", "  #b43d  ")?;
    ensure!(text(&ui, "results")? == "共 1 色" && text(&ui, "ink")?.contains("朱砂红"));
    click(&mut ui, "clear")?;
    ensure!(ui.document().query_selector_all(".swatch").unwrap().len() == 12);
    click(&mut ui, "reverse")?;
    ensure!(ui.document().query_selector(".picked").unwrap().is_some());
    capture(&mut ui, app.size, "colors")?;

    click(&mut ui, "type")?;
    type_text(&mut ui, "title", "风")?;
    click(&mut ui, "size-32")?;
    click(&mut ui, "center")?;
    click(&mut ui, "bold")?;
    click(&mut ui, "theme")?;
    let caption = id(&ui, "caption")?;
    ensure!(text(&ui, "caption")?.contains('风'));
    ensure!(ui.document().resolved_style_value(caption, "font-size") == "32px");
    ensure!(
        ui.document()
            .query_selector("#gallery[data-theme=dark] #caption[data-align=center]")
            .unwrap()
            .is_some()
    );
    capture(&mut ui, app.size, "type")?;
    click(&mut ui, "controls")?;
    ensure!(text(&ui, "count")? == "4" && text(&ui, "ink")?.contains("朱砂红"));
    click(&mut ui, "colors")?;
    type_text(&mut ui, "search", "蓝")?;
    click(&mut ui, "reset")?;
    ensure!(id(&ui, "poster")? == poster && text(&ui, "poster")? == initial);
    ensure!(text(&ui, "count")? == "20");
    click(&mut ui, "colors")?;
    ensure!(ui.document().query_selector_all(".swatch").unwrap().len() == 12);
    ui.dispose()?;
    ensure!(ui.document().find_body_node().unwrap().children.is_empty());

    if std::env::var_os("GALLERY_CAPTURE").is_some() {
        app.size = (420, 920);
        let mut narrow = app.mount()?;
        settle(&mut narrow)?;
        capture(&mut narrow, app.size, "narrow")?;
        narrow.dispose()?;
    }
    println!(
        "Gallery passed: controls, palette, scroll, IME, typography, theme, reset and disposal."
    );
    Ok(())
}
