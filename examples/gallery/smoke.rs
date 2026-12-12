use std::{collections::BTreeMap, path::Path};

use anyhow::{Context, Result, ensure};
use anyrender::ImageRenderer;
use anyrender_vello_cpu::VelloCpuImageRenderer;
use blitz_dom::{Document, LocalName, NodeId};
use blitz_traits::events::{BlitzImeEvent, BlitzKeyEvent, KeyState, UiEvent, UiEventData};
use ibex_blitz::{App, Mount};
use keyboard_types::{Code, Key, Location, NamedKey};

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

fn search_state(mount: &Mount, search: NodeId, expected: &str, hint: bool) -> Result<()> {
    let input = mount
        .document()
        .get_node(search)
        .and_then(|n| n.element_data())
        .and_then(|e| e.text_input_data())
        .context("search editor missing")?;
    ensure!(
        input.editor.text() == expected,
        "search value diverged: expected {expected:?}"
    );
    ensure!(
        input
            .placeholder
            .as_ref()
            .and_then(|hint| hint.editor.try_layout())
            .is_some()
            == hint,
        "unexpected placeholder layout"
    );
    ensure!(
        mount
            .document()
            .query_selector("#search:placeholder-shown")
            .unwrap()
            .is_some()
            == hint,
        "placeholder selector does not match rendered state"
    );
    Ok(())
}

fn key(mount: &mut Mount, key: Key, code: Code, state: KeyState, composing: bool) -> Result<()> {
    let event = BlitzKeyEvent {
        key,
        code,
        location: Location::Standard,
        modifiers: Default::default(),
        is_auto_repeating: false,
        is_composing: composing,
        state,
        text: None,
    };
    mount.handle_ui_event(UiEvent::untimed(match state {
        KeyState::Pressed => UiEventData::KeyDown(event),
        KeyState::Released => UiEventData::KeyUp(event),
    }));
    settle(mount)
}

fn escape(mount: &mut Mount, composing: bool) -> Result<()> {
    key(
        mount,
        Key::Named(NamedKey::Escape),
        Code::Escape,
        KeyState::Pressed,
        composing,
    )
}

fn sdk_keyboard(ui: &mut Mount) -> Result<()> {
    let focus = |ui: &mut Mount, name| -> Result<()> {
        let node = id(ui, name)?;
        ui.inner_mut().set_focus_to(node);
        settle(ui)
    };
    let selected = |ui: &Mount, selector: &str| -> Result<()> {
        let node = ui.document().query_selector(selector).unwrap();
        ensure!(
            node.is_some() && node == ui.document().get_focussed_node_id(),
            "selection and focus diverged: {selector}"
        );
        Ok(())
    };
    let press =
        |ui: &mut Mount, name, code| key(ui, Key::Named(name), code, KeyState::Pressed, false);
    let space =
        |ui: &mut Mount, state| key(ui, Key::Character(" ".into()), Code::Space, state, false);

    focus(ui, "controls")?;
    key(
        ui,
        Key::Named(NamedKey::ArrowLeft),
        Code::ArrowLeft,
        KeyState::Pressed,
        true,
    )?;
    selected(ui, "#controls[role=tab][aria-selected=true]")?;
    press(ui, NamedKey::ArrowLeft, Code::ArrowLeft)?;
    selected(
        ui,
        "#type[aria-selected=true][tabindex='0'][aria-controls=panel-type]",
    )?;
    ensure!(
        ui.document()
            .query_selector_all("[role=tab][tabindex='0']")
            .unwrap()
            .len()
            == 1
    );
    ensure!(
        ui.document()
            .query_selector("#panel-type[role=tabpanel][aria-labelledby=type]")
            .unwrap()
            .is_some()
    );
    focus(ui, "size-48")?;
    press(ui, NamedKey::ArrowRight, Code::ArrowRight)?;
    selected(ui, "#size-64[role=radio][aria-checked=true][tabindex='0']")?;
    ensure!(
        ui.document()
            .resolved_style_value(id(ui, "caption")?, "font-size")
            == "64px"
    );

    focus(ui, "theme")?;
    space(ui, KeyState::Pressed)?;
    selected(ui, "#theme[role=switch][aria-checked=true]")?;
    space(ui, KeyState::Released)?;
    selected(ui, "#theme[aria-checked=false]:not([data-checked])")?;
    space(ui, KeyState::Pressed)?;
    focus(ui, "type")?;
    focus(ui, "theme")?;
    space(ui, KeyState::Released)?;
    selected(ui, "#theme[aria-checked=false]")?;

    focus(ui, "type")?;
    press(ui, NamedKey::Home, Code::Home)?;
    selected(ui, "#controls[aria-selected=true][tabindex='0']")?;
    focus(ui, "options")?;
    press(ui, NamedKey::Enter, Code::Enter)?;
    selected(ui, "#options[aria-expanded=true][aria-controls=advanced]")?;
    id(ui, "invert")?;
    press(ui, NamedKey::Enter, Code::Enter)?;
    selected(ui, "#options[aria-expanded=false]:not([aria-controls])")?;
    ensure!(ui.document().get_element_by_id("advanced").is_none());
    click(ui, "reset")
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

fn press(ui: &mut Mount, name: &str, key_name: &str) -> Result<()> {
    let target = id(ui, name)?;
    ui.inner_mut().set_focus_to(target);
    settle(ui)?;
    let (named, code) = match key_name {
        "Enter" => (NamedKey::Enter, Code::Enter),
        "ArrowDown" => (NamedKey::ArrowDown, Code::ArrowDown),
        "ArrowUp" => (NamedKey::ArrowUp, Code::ArrowUp),
        "ArrowRight" => (NamedKey::ArrowRight, Code::ArrowRight),
        "Escape" => (NamedKey::Escape, Code::Escape),
        "End" => (NamedKey::End, Code::End),
        _ => anyhow::bail!("unknown scenario key {key_name}"),
    };
    key(ui, Key::Named(named), code, KeyState::Pressed, false)
}

fn step(ui: &mut Mount, fields: &[&str]) -> Result<()> {
    match fields {
        ["click", name] => click(ui, name)?,
        ["key", name, key] => press(ui, name, key)?,
        ["input", name, value] => {
            // OTP and date editors can intentionally advance to the next segment.
            let input = id(ui, name)?;
            ui.inner_mut().set_focus_to(input);
            settle(ui)?;
            ui.handle_ui_event(UiEvent::untimed(UiEventData::Ime(BlitzImeEvent::Commit(
                (*value).into(),
            ))));
            settle(ui)?;
        }
        ["missing", name] => ensure!(
            ui.document().get_element_by_id(name).is_none(),
            "unexpected #{name}"
        ),
        ["expect", name, expected] => {
            let actual = text(ui, name)?;
            ensure!(
                actual.contains(expected),
                "#{name} shows {actual:?}, expected {expected:?}"
            );
        }
        ["computed", name, property, expected] => {
            let actual = ui.document().resolved_style_value(id(ui, name)?, property);
            ensure!(
                actual == *expected,
                "#{name} {property}: {actual:?}, expected {expected:?}"
            );
        }
        ["attr", name, attr, expected] => {
            let node = ui.document().get_node(id(ui, name)?).unwrap();
            let actual = node.element_data().unwrap().attr(LocalName::from(*attr));
            ensure!(
                actual == Some(*expected),
                "#{name} {attr}: {actual:?}, expected {expected:?}"
            );
        }
        _ => anyhow::bail!("unknown scenario step {fields:?}"),
    }
    Ok(())
}

fn drag(ui: &mut Mount, name: &str, x: f32, y: f32) -> Result<()> {
    let before = text(ui, "demo-status")?;
    let node = id(ui, name)?;
    let mut pointer = crate::pointer::at_center(ui, node)?;
    ui.handle_ui_event(UiEvent::untimed(UiEventData::PointerDown(pointer.clone())));
    settle(ui)?;
    ensure!(
        ui.document().has_pointer_capture(node, pointer.id),
        "no capture for #{name}"
    );
    pointer.coords.client_x += x;
    pointer.coords.page_x += x;
    pointer.coords.client_y += y;
    pointer.coords.page_y += y;
    ui.handle_ui_event(UiEvent::untimed(UiEventData::PointerMove(pointer.clone())));
    settle(ui)?;
    pointer.buttons = Default::default();
    let pid = pointer.id;
    ui.handle_ui_event(UiEvent::untimed(UiEventData::PointerUp(pointer)));
    settle(ui)?;
    ensure!(
        !ui.document().has_pointer_capture(node, pid) && text(ui, "demo-status")? != before,
        "drag on #{name} did not change its output and release capture"
    );
    Ok(())
}

fn examples(ui: &mut Mount, size: (u32, u32)) -> Result<()> {
    let mut scenarios = BTreeMap::new();
    for file in [
        include_str!("demos/controls.json"),
        include_str!("demos/collections.json"),
        include_str!("demos/dates.json"),
        include_str!("demos/fields.json"),
        include_str!("demos/overlays.json"),
        include_str!("demos/spatial.json"),
    ] {
        for (name, steps) in serde_json::from_str::<BTreeMap<&str, Vec<Vec<&str>>>>(file)? {
            ensure!(
                scenarios.insert(name, steps).is_none(),
                "duplicate example {name}"
            );
        }
    }
    ensure!(
        scenarios.len()
            == ui
                .document()
                .query_selector_all("#catalog-list > button")
                .unwrap()
                .len()
    );
    let mut previous: Option<String> = None;
    for (name, steps) in scenarios {
        if let Some(row) = previous.as_deref() {
            press(ui, row, "ArrowDown").with_context(|| format!("opening {name}"))?;
        }
        let row = format!("component-{name}");
        id(ui, &format!("example-{name}"))?;
        ensure!(
            ui.document()
                .query_selector("#catalog-list > button[aria-current=true]")
                .unwrap()
                == Some(id(ui, &row)?)
        );
        previous = Some(row);
        if matches!(
            name,
            "calendar"
                | "slider"
                | "scroll-area"
                | "image-cropper"
                | "waterfall"
                | "password-input"
                | "rating"
        ) {
            capture(ui, size, name)?;
        }
        for (index, fields) in steps.iter().enumerate() {
            step(ui, fields).with_context(|| format!("{name}: {fields:?}"))?;
            if index == 0 && matches!(name, "dialog" | "drawer" | "alert-dialog") {
                capture(ui, size, name)?;
            }
        }
        match name {
            "slider" => drag(ui, "demo-volume", -60., 0.)?,
            "image-cropper" => drag(ui, "demo-crop-source", -12., -8.)?,
            "resizable" => drag(ui, "demo-split-divider", 0., -18.)?,
            _ => (),
        }
    }
    click(ui, "demo-reset")?;
    click(ui, "demo-prev")?;
    id(ui, "example-trigger-menu")?;
    click(ui, "demo-next")?;
    id(ui, "example-waterfall")?;
    Ok(())
}

fn catalog(ui: &mut Mount, size: (u32, u32)) -> Result<()> {
    let before = text(ui, "poster")?;
    click(ui, "catalog-toggle")?;
    let input = id(ui, "catalog-search")?;
    let list = id(ui, "catalog-list")?;
    let rows = |ui: &Mount| {
        ui.document()
            .query_selector_all("#catalog-list > button")
            .unwrap()
            .len()
    };
    ensure!(ui.document().get_focussed_node_id() == Some(input));
    ensure!(rows(ui) == 55 && text(ui, "catalog-count")? == "55 项");
    id(ui, "component-accordion")?;
    id(ui, "component-preferences")?;
    id(ui, "component-textarea")?;
    id(ui, "component-waterfall")?;
    capture(ui, size, "catalog")?;

    ui.inner_mut().scroll_node_by(list, 0., -256.);
    settle(ui)?;
    ensure!(ui.document().get_node(list).unwrap().scroll_offset().y > 0.);
    type_text(ui, "catalog-search", "  SeGmEnTeD ")?;
    ensure!(rows(ui) == 1 && text(ui, "demo-summary")?.contains("文字排版"));
    click(ui, "demo-center")?;
    step(ui, &["computed", "demo-alignment", "text-align", "center"])?;
    click(ui, "demo-reset")?;
    step(ui, &["computed", "demo-alignment", "text-align", "left"])?;
    ui.inner_mut().set_focus_to(input);
    ensure!(ui.document().get_node(list).unwrap().scroll_offset().y == 0.);
    escape(ui, true)?;
    ensure!(rows(ui) == 1);
    escape(ui, false)?;
    ensure!(rows(ui) == 55);
    type_text(ui, "catalog-search", "瀑布图")?;
    ensure!(rows(ui) == 1 && text(ui, "demo-title")? == "Waterfall");
    id(ui, "demo-span-select-fonts")?;
    type_text(ui, "catalog-search", "!")?;
    ensure!(rows(ui) == 0);
    id(ui, "catalog-empty")?;
    escape(ui, false)?;
    escape(ui, false)?;
    ensure!(text(ui, "poster")? == before);
    ensure!(ui.document().get_element_by_id("catalog").is_none());
    ensure!(
        ui.document()
            .query_selector("#colors[aria-selected=true][aria-controls=panel-colors]")
            .unwrap()
            .is_some()
    );
    click(ui, "catalog-toggle")?;
    click(ui, "reset")?;
    ensure!(text(ui, "count")? == "20");
    Ok(())
}

pub(super) fn run(mut app: App<'_>) -> Result<()> {
    let mut ui = app.mount()?;
    settle(&mut ui)?;
    capture(&mut ui, app.size, "examples")?;
    examples(&mut ui, app.size).context("interactive component examples")?;
    click(&mut ui, "catalog-toggle")?;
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
    sdk_keyboard(&mut ui).context("UI SDK keyboard navigation")?;
    click(&mut ui, "peak")?;
    ensure!(
        ui.document()
            .query_selector_all("input[type=radio]:checked")
            .unwrap()
            .as_slice()
            == [id(&ui, "peak")?]
    );
    for (button, steps, count) in [("more", 3, 32), ("less", 7, 4)] {
        for _ in 0..steps {
            click(&mut ui, button)?;
        }
        ensure!(
            ui.document()
                .query_selector_all("#bars > span")
                .unwrap()
                .len()
                == count
                && text(&ui, "spec")? == format!("山峰 / {count}")
                && ui
                    .document()
                    .query_selector(&format!("#{button}[disabled]"))
                    .unwrap()
                    .is_some(),
            "stepper and poster diverged at {count}"
        );
        ensure!(
            ui.document()
                .query_selector(&format!("#progress[aria-valuenow='{count}']"))
                .unwrap()
                .is_some(),
            "progress and stepper diverged at {count}"
        );
    }
    click(&mut ui, "round")?;
    ensure!(
        ui.document()
            .query_selector("#round:checked")
            .unwrap()
            .is_none()
    );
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
        ui.document().query_selector("#palette > button").unwrap() == Some(id(&ui, "ink-35404C")?)
            && id(&ui, "ink-155E75")? == blue,
        "reversing the palette lost swatch identity or order"
    );
    let palette = id(&ui, "palette")?;
    let cinnabar = id(&ui, "ink-B43D36")?;
    let search = id(&ui, "search")?;
    search_state(&ui, search, "", true)?;
    ui.inner_mut().set_focus_to(search);
    for preedit in ["朱", ""] {
        ui.handle_ui_event(UiEvent::untimed(UiEventData::Ime(BlitzImeEvent::Preedit(
            preedit.into(),
            Some((preedit.len(), preedit.len())),
        ))));
        settle(&mut ui)?;
        search_state(&ui, search, "", preedit.is_empty())?;
        ensure!(
            ui.document()
                .query_selector_all("#palette > button")
                .unwrap()
                .len()
                == 12
        );
    }
    ui.inner_mut().scroll_node_by(palette, 0., -144.);
    settle(&mut ui)?;
    ensure!(
        text(&ui, "results")?.contains("已滚动"),
        "missing scroll notification"
    );
    // A query matching every row still has to reset the scroll position;
    // shrinking to a single result would also pass through native clamping.
    type_text(&mut ui, "search", "#")?;
    ensure!(id(&ui, "palette")? == palette && id(&ui, "ink-155E75")? == blue);
    ensure!(ui.document().get_node(palette).unwrap().scroll_offset().y == 0.);
    escape(&mut ui, true)?;
    search_state(&ui, search, "#", false)?;
    escape(&mut ui, false)?;
    search_state(&ui, search, "", true)?;
    type_text(&mut ui, "search", "朱砂")?;
    ensure!(text(&ui, "results")? == "共 1 色" && id(&ui, "ink-B43D36")? == cinnabar);
    ensure!(
        ui.document()
            .query_selector("#reverse:disabled[aria-pressed=true]")
            .unwrap()
            .is_some()
    );
    click(&mut ui, "ink-B43D36")?;
    type_text(&mut ui, "search", "z")?;
    ensure!(ui.document().get_element_by_id("empty").is_some());
    click(&mut ui, "clear")?;
    ensure!(ui.document().get_focussed_node_id() == Some(search));
    search_state(&ui, search, "", true)?;
    type_text(&mut ui, "search", "  #b43d  ")?;
    ensure!(text(&ui, "results")? == "共 1 色" && text(&ui, "ink")?.contains("朱砂红"));
    click(&mut ui, "clear")?;
    ensure!(
        ui.document()
            .query_selector_all("#palette > button")
            .unwrap()
            .len()
            == 12
    );
    click(&mut ui, "reverse")?;
    ensure!(
        ui.document()
            .query_selector("#palette > button[aria-pressed=true]")
            .unwrap()
            == Some(id(&ui, "ink-B43D36")?)
    );
    ensure!(text(&ui, "ink-B43D36")?.contains("已选"));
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
            .query_selector("#gallery[data-theme=light] #caption[data-align=center]")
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
    ensure!(
        ui.document()
            .query_selector("#wave:checked")
            .unwrap()
            .is_some()
            && ui
                .document()
                .query_selector("#round:checked")
                .unwrap()
                .is_some()
    );
    click(&mut ui, "colors")?;
    ensure!(
        ui.document()
            .query_selector_all("#palette > button")
            .unwrap()
            .len()
            == 12
    );
    click(&mut ui, "ink-B43D36")?;
    catalog(&mut ui, app.size).context("component catalog")?;
    ui.dispose()?;
    ensure!(ui.document().find_body_node().unwrap().children.is_empty());

    if std::env::var_os("GALLERY_CAPTURE").is_some() {
        app.size = (420, 920);
        let mut narrow = app.mount()?;
        settle(&mut narrow)?;
        capture(&mut narrow, app.size, "catalog-narrow")?;
        type_text(&mut narrow, "catalog-search", "日历")?;
        click(&mut narrow, "demo-calendar-next")?;
        capture(&mut narrow, app.size, "calendar-narrow")?;
        click(&mut narrow, "catalog-toggle")?;
        capture(&mut narrow, app.size, "narrow")?;
        narrow.dispose()?;
    }
    println!(
        "Gallery passed: 55 interactive examples, pointer capture, keyboard, controls, palette identity, scroll, focus, Escape, IME, typography, theme, search, reset and disposal."
    );
    Ok(())
}
