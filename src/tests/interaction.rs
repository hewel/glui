use super::*;
use crate::pointer;
use anyrender::ImageRenderer;
use anyrender_vello_cpu::VelloCpuImageRenderer;
use blitz_dom::{Document, node::TextInputData};
use blitz_traits::events::{BlitzImeEvent, BlitzKeyEvent, KeyState, UiEvent, UiEventData};
use keyboard_types::{Code, Key, Location, Modifiers, NamedKey};

fn dispatch(mount: &mut Mount, data: UiEventData) -> Result<()> {
    mount.handle_ui_event(UiEvent::untimed(data));
    if let Some(err) = mount.take_error() {
        return Err(err);
    }
    mount.document.resolve_at_time_origin();
    Ok(())
}

fn input(mount: &Mount, id: NodeId) -> &TextInputData {
    mount
        .document
        .get_node(id)
        .unwrap()
        .element_data()
        .unwrap()
        .text_input_data()
        .unwrap()
}

#[test]
fn rejected_edits_restore_the_model_including_deselected_radio_peers() -> Result<()> {
    let mut ui = App::new(r#"
        globalThis.blitzTurn = (kind, id, value) => {
            if (kind === 'mount') return [
                ['el',1,'input'],['prop',1,'value','原文'],['insert',0,1,null],['focus',1],
                ['el',2,'input'],['prop',2,'checked','false'],['attr',2,'type','checkbox'],['attr',2,'name','pair'],['insert',0,2,null],
                ['el',3,'input'],['attr',3,'type','radio'],['attr',3,'name','pair'],['prop',3,'checked','true'],['insert',0,3,null],
                ['el',4,'input'],['attr',4,'type','radio'],['attr',4,'name','pair'],['prop',4,'value','second'],['prop',4,'checked','false'],['insert',0,4,null]
            ];
            if (kind === 'dispose') return [['remove',1],['remove',2],['remove',3],['remove',4]];
            if (kind === 'change') return [['attr',id,'data-change',String(value.checked) + ':' + value.value]];
            if (kind === 'click' && id === 1) return [['prop',1,'value',null],['prop',2,'checked',null],['focus',1]];
            return [];
        }"#).mount()?;
    let [edit, check, first, second] = [1, 2, 3, 4].map(|id| ui.nodes.native(id).unwrap());
    dispatch(
        &mut ui,
        UiEventData::Ime(BlitzImeEvent::Commit("拒绝".into())),
    )?;
    assert_eq!(input(&ui, edit).editor.text(), "原文");
    for id in [check, second] {
        pointer::click(&mut ui, id)?;
    }
    if let Some(err) = ui.take_error() {
        return Err(err);
    }
    assert_eq!(
        ui.document
            .query_selector_all(":checked")
            .unwrap()
            .as_slice(),
        [first]
    );
    assert_eq!(
        ui.document
            .query_selector("[data-change='true:second']")
            .unwrap(),
        Some(second)
    );
    assert_eq!(
        ui.document
            .query_selector("[data-change='true:on']")
            .unwrap(),
        Some(check)
    );
    ui.send(ui.target(edit).unwrap(), Event::Click)?;
    assert_eq!(input(&ui, edit).editor.text(), "");
    dispatch(
        &mut ui,
        UiEventData::Ime(BlitzImeEvent::Commit("自由".into())),
    )?;
    assert_eq!(input(&ui, edit).editor.text(), "自由");
    pointer::click(&mut ui, check)?;
    pointer::click(&mut ui, second)?;
    if let Some(err) = ui.take_error() {
        return Err(err);
    }
    assert_eq!(
        ui.document
            .query_selector_all(":checked")
            .unwrap()
            .as_slice(),
        [check, first]
    );
    ui.dispose()
}

#[test]
fn textarea_updates_preserve_preedit_and_never_overwrite_defaults() -> Result<()> {
    let mut ui = App::new(
        r#"
        globalThis.blitzTurn = kind => {
            if (kind === 'mount') return [
                ['el',1,'textarea'],['prop',1,'value',''],['text',2,'default'],['insert',1,2,null],
                ['insert',0,1,null],['focus',1]
            ];
            if (kind === 'dispose') return [['remove',1]];
            if (kind === 'click') return [['prop',1,'value','']];
            if (kind === 'input') return [['prop',1,'value','new\nvalue']];
            return [];
        }"#,
    )
    .mount()?;
    let node = ui.nodes.native(1).unwrap();
    dispatch(
        &mut ui,
        UiEventData::Ime(BlitzImeEvent::Preedit("新".into(), Some((3, 3)))),
    )?;
    ui.send(ui.target(node).unwrap(), Event::Click)?;
    assert_eq!(input(&ui, node).editor.raw_text(), "新");
    dispatch(
        &mut ui,
        UiEventData::Ime(BlitzImeEvent::Commit("新".into())),
    )?;
    assert_eq!(input(&ui, node).editor.text(), "new\nvalue");
    assert_eq!(
        ui.document.get_node(node).unwrap().text_content(),
        "default"
    );
    ui.dispose()
}

#[test]
fn key_decision_precedes_tab_and_pointer_capture_survives_leaving_the_target() -> Result<()> {
    let mut ui = App::new(r#"
        globalThis.blitzTurn = (kind,id,payload,sync) => {
            if (kind === 'mount') return [
                ['el',1,'button'],['attr',1,'style','width:90px;height:48px'],['insert',0,1,null],
                ['el',2,'button'],['attr',2,'style','width:90px;height:48px'],['insert',0,2,null],
                ['listen',1, (10 << 16) | 2 | 8 | 16 | 32 | 128 | 256 | 1024],['focus',1]
            ];
            if (kind === 'dispose') return [['remove',1],['remove',2]];
            if (kind === 'keydown' && sync && payload.key === 'Tab' && payload.code === 'Tab' && payload.shiftKey)
                return [['attr',1,'data-key','blocked'],['decide',1,1]];
            if (kind === 'pointerdown' && sync && payload.pointerType === 'mouse' && payload.buttons === 1)
                return [['attr',1,'data-down',String(payload.offsetX)],['decide',1,2]];
            if (kind === 'pointermove') return [['attr',1,'data-move',String(payload.clientX)]];
            if (kind === 'blur' || kind === 'lostpointercapture' || kind === 'gotpointercapture' || kind === 'pointerup')
                return [['attr',1,'data-'+kind,String(id)]];
            return [];
        }"#).mount()?;
    let [first, second] = [1, 2].map(|id| ui.nodes.native(id).unwrap());
    for (mods, expected) in [(Modifiers::SHIFT, first), (Modifiers::empty(), second)] {
        dispatch(
            &mut ui,
            UiEventData::KeyDown(BlitzKeyEvent {
                key: Key::Named(NamedKey::Tab),
                code: Code::Tab,
                modifiers: mods,
                location: Location::Standard,
                state: KeyState::Pressed,
                is_auto_repeating: false,
                is_composing: false,
                text: None,
            }),
        )?;
        assert_eq!(ui.document.get_focussed_node_id(), Some(expected));
    }
    assert_eq!(
        ui.document
            .query_selector("[data-key=blocked][data-blur]")
            .unwrap(),
        Some(first)
    );
    let down = pointer::at_center(&mut ui, first)?;
    let mut moved = pointer::at_center(&mut ui, second)?;
    let pid = down.id;
    dispatch(&mut ui, UiEventData::PointerDown(down))?;
    assert!(ui.document.has_pointer_capture(first, pid));
    dispatch(&mut ui, UiEventData::PointerMove(moved.clone()))?;
    let x = moved.client_x();
    moved.buttons = Default::default();
    dispatch(&mut ui, UiEventData::PointerUp(moved))?;
    assert!(!ui.document.has_pointer_capture(first, pid));
    assert_eq!(ui.document.query_selector(&format!("[data-down][data-move='{x}'][data-pointerup][data-gotpointercapture][data-lostpointercapture]")).unwrap(), Some(first));
    ui.dispose()
}

#[test]
fn invalid_decision_cannot_capture_a_sibling_or_publish_staged_changes() -> Result<()> {
    let mut ui = App::new(
        r#"
        globalThis.blitzTurn = kind => {
            if (kind === 'mount') return [
                ['el',1,'button'],['attr',1,'style','width:90px;height:48px'],['insert',0,1,null],
                ['el',2,'button'],['insert',0,2,null],['listen',1,8 << 16],['listen',2,8 << 16]
            ];
            if (kind === 'pointerdown') return [['attr',1,'data-invalid',''],['decide',2,2]];
            return [];
        }"#,
    )
    .mount()?;
    let [first, sibling] = [1, 2].map(|id| ui.nodes.native(id).unwrap());
    let pointer = pointer::at_center(&mut ui, first)?;
    let id = pointer.id;
    let err = dispatch(&mut ui, UiEventData::PointerDown(pointer)).unwrap_err();
    assert!(format!("{err:#}").contains("decision does not belong to this event"));
    assert!(!ui.document.has_pointer_capture(sibling, id));
    assert!(
        ui.document
            .query_selector("[data-invalid]")
            .unwrap()
            .is_none()
    );
    assert!(ui.target(first).is_none());
    Ok(())
}

#[test]
fn scroll_commands_use_final_layout_and_ignore_retired_targets() -> Result<()> {
    let mut ui = App::new(r#"
        globalThis.blitzTurn = (kind) => {
            if (kind === 'mount') return [
                ['el',1,'div'],['attr',1,'style','height:80px;overflow:auto'],['scrollTo',1,0,30],
                ['el',2,'div'],['attr',2,'style','height:250px'],['insert',1,2,null],
                ['el',3,'button'],['attr',3,'style','height:40px'],['insert',1,3,null],['insert',0,1,null],
                ['el',4,'button'],['insert',0,4,null],['focus',4],['remove',4]
            ];
            if (kind === 'click') return [['scrollIntoView',3],['focus',3]];
            if (kind === 'dispose') return [['remove',1]];
            return [];
        }"#).mount()?;
    let parent = ui.nodes.native(1).unwrap();
    let button = ui.nodes.native(3).unwrap();
    assert_eq!(
        ui.document.get_node(parent).unwrap().scroll_offset().y,
        30.0
    );
    assert_eq!(
        ui.document.get_focussed_node_id(),
        Some(ui.document.root_element().id)
    );
    let outer = ui.document.get_client_bounding_rect(parent).unwrap();
    let reveal = ui.target(button).unwrap();
    ui.send(reveal, Event::Click)?;
    let inner = ui.document.get_client_bounding_rect(button).unwrap();
    assert_eq!(
        ui.document.get_client_bounding_rect(parent).unwrap().y,
        outer.y
    );
    assert!(
        inner.y >= outer.y && inner.y + inner.height <= outer.y + outer.height,
        "button at {}..{} outside {}..{}",
        inner.y,
        inner.y + inner.height,
        outer.y,
        outer.y + outer.height
    );
    ui.send(reveal, Event::Click)?;
    assert_eq!(
        ui.document.get_client_bounding_rect(button).unwrap().y,
        inner.y
    );
    assert_eq!(ui.document.get_focussed_node_id(), Some(button));
    ui.dispose()
}

#[test]
fn fractional_scale_preserves_one_device_pixel_on_every_input_edge() -> Result<()> {
    use blitz_traits::shell::{ColorScheme, Viewport};

    let mut ui = App::new(
        r#"
        globalThis.blitzTurn = kind => kind === 'mount' ? [
            ['el',1,'input'],['insert',0,1,null]
        ] : kind === 'dispose' ? [['remove',1]] : [];"#,
    )
    .mount()?;
    let field = ui.nodes.native(1).unwrap();
    // The native input's 1 CSS px border snaps to 1 device pixel at these scales.
    for scale in [1.25, 1.5, 1.75] {
        ui.document
            .set_viewport(Viewport::new(640, 180, scale, ColorScheme::Light));
        ui.document.resolve_at_time_origin();
        let border = ui.document.get_node(field).unwrap().final_layout().border;
        let px = border.map(|width| width * scale);
        assert!(
            [px.top, px.right, px.bottom, px.left]
                .iter()
                .all(|width| (width - 1.).abs() < 1e-5),
            "input border at {scale}x: {border:?}"
        );
    }
    ui.dispose()
}

#[test]
fn changed_value_places_the_next_ime_commit_after_the_replacement() -> Result<()> {
    let mut ui = App::new(
        r#"
        globalThis.blitzTurn = (kind, id, value) => {
            if (kind === 'mount') return [['el',1,'input'],['insert',0,1,null],['focus',1]];
            if (kind === 'click') return [['prop',1,'value','新标题']];
            if (kind === 'input') return [['prop',1,'value',value]];
            if (kind === 'dispose') return [['remove',1]];
            return [];
        }"#,
    )
    .mount()?;
    let field = ui.nodes.native(1).unwrap();
    ui.send(ui.target(field).unwrap(), Event::Click)?;
    dispatch(
        &mut ui,
        UiEventData::Ime(BlitzImeEvent::Commit("！".into())),
    )?;
    assert_eq!(input(&ui, field).editor.text(), "新标题！");
    ui.dispose()
}

#[test]
fn placeholder_reflows_and_returns_after_composition_loses_focus() -> Result<()> {
    let mut ui = App::new(
        r#"
        globalThis.blitzTurn = kind => {
            if (kind === 'mount') return [
                ['el',1,'input'],['attr',1,'placeholder','A\r\nB'],['insert',0,1,null],
                ['el',2,'textarea'],['attr',2,'placeholder','A\nB'],['insert',0,2,null],['focus',1]
            ];
            if (kind === 'click') return [['attr',1,'placeholder','C'],['focus',2]];
            if (kind === 'dispose') return [['remove',1],['remove',2]];
            return [];
        }"#,
    )
    .mount()?;
    let [field, area] = [1, 2].map(|id| ui.nodes.native(id).unwrap());
    let hint = |id| input(&ui, id).placeholder.as_ref().unwrap().editor.as_ref();
    assert_eq!(hint(field).raw_text(), "AB");
    assert_eq!(hint(area).try_layout().unwrap().lines().count(), 2);
    dispatch(
        &mut ui,
        UiEventData::Ime(BlitzImeEvent::Preedit("新".into(), Some((3, 3)))),
    )?;
    assert!(
        ui.document
            .query_selector("input:placeholder-shown")
            .unwrap()
            .is_none()
    );
    ui.send(ui.target(field).unwrap(), Event::Click)?;
    ui.document.resolve_at_time_origin();
    assert_eq!(input(&ui, field).editor.raw_text(), "");
    let restored = input(&ui, field).placeholder.as_ref().unwrap();
    assert_eq!(restored.editor.raw_text(), "C");
    assert!(restored.editor.try_layout().is_some());
    assert_eq!(
        ui.document
            .query_selector("input:placeholder-shown")
            .unwrap(),
        Some(field)
    );
    ui.dispose()
}

#[test]
fn placeholder_paints_author_color_but_never_enters_the_editor() -> Result<()> {
    let mut app = App::new(
        r#"
        globalThis.blitzTurn = kind => kind === 'mount' ? [
            ['el',1,'input'],['attr',1,'placeholder','Example'],['insert',0,1,null]
        ] : kind === 'dispose' ? [['remove',1]] : [['attr',1,'placeholder',null]];"#,
    );
    app.css = "input { width:180px; height:34px; font:18px sans-serif; color:black; background:white } input::placeholder {color:#e10022;}";
    let mut ui = app.mount()?;
    let editor = ui.nodes.native(1).unwrap();
    let draw = |ui: &mut Mount| {
        ui.document.resolve_at_time_origin();
        let mut pixels = Vec::new();
        VelloCpuImageRenderer::new(240, 60).render_to_vec(
            |scene| blitz_paint::paint_scene(scene, &mut ui.document, 1., 240, 60, 0, 0),
            &mut pixels,
        );
        pixels
            .chunks_exact(4)
            .any(|p| p[0] > 175 && p[1] < 80 && p[2] < 100 && p[3] > 200)
    };
    assert!(draw(&mut ui));
    assert_eq!(input(&ui, editor).editor.text(), "");
    ui.send(ui.target(editor).unwrap(), Event::Click)?;
    assert!(!draw(&mut ui));
    assert!(
        ui.document
            .query_selector("input:placeholder-shown")
            .unwrap()
            .is_none()
    );
    ui.dispose()
}
