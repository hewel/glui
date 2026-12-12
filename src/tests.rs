use super::*;

mod interaction;

fn fixture(click: &str) -> String {
    format!(
        r#"
    globalThis.blitzTurn = function (type, id, value) {{
        const ops = [];
        switch (type) {{
            case 'mount':
                ops.push(['el',1,'button'], ['text',2,'initial'], ['insert',1,2,null], ['insert',0,1,null]);
                break;
            case 'click':
                {click}
                break;
            case 'input':
                ops.push(['setText',2,value]);
                break;
            case 'scroll':
                ops.push(['setText',2,[value.top,value.left,value.scrollHeight,value.scrollWidth,value.clientHeight,value.clientWidth].join('/')]);
                break;
            case 'dispose':
                ops.push(['remove',1]);
                break;
        }}
        return ops;
    }};"#
    )
}

fn button(mount: &Mount) -> Target {
    mount.target(mount.nodes.native(1).unwrap()).unwrap()
}

fn text(mount: &Mount) -> &str {
    &mount
        .document
        .get_node(mount.nodes.native(2).unwrap())
        .unwrap()
        .text_data()
        .unwrap()
        .content
}

#[test]
fn bytecode_never_falls_back_to_source_on_bad_input() {
    let script = fixture("");
    let error = App::from_bytecode(script.as_bytes()).mount().err().unwrap();
    assert!(format!("{error:#}").contains("bytecode verification failed"));
}

#[test]
fn stale_events_do_not_reach_a_new_mount_with_the_same_ids() -> Result<()> {
    let script = fixture("ops.push(['setText',2,'clicked']);");
    let app = App::new(&script);
    let mut first = app.mount()?;
    let stale = button(&first);
    first.dispose()?;
    assert_eq!(first.nodes.len(), 1);
    assert!(first.send(stale, Event::Click).is_err());
    let mut second = app.mount()?;
    assert!(second.send(stale, Event::Click).is_err());
    assert_eq!(text(&second), "initial");
    second.send(button(&second), Event::Click)?;
    assert_eq!(text(&second), "clicked");
    second.dispose()
}

#[test]
fn empty_turns_and_gc_preserve_identity_and_event_payloads() -> Result<()> {
    let script = fixture("");
    let mut app = App::new(&script);
    app.css = "button { box-sizing: border-box; width: 178px }";
    let mut mount = app.mount()?;
    let target = button(&mount);
    let native = mount.nodes.native(1).unwrap();
    let child = mount.nodes.native(2);
    mount.document.resolve_at_time_origin();
    let rect = mount.document.get_client_bounding_rect(native).unwrap();
    assert_eq!(rect.width, 178.0);
    assert_eq!(mount.send(target, Event::Click)?, 0);
    assert_eq!(text(&mount), "initial");
    for value in ["mixed 中文 \u{1F680}", "", "café"] {
        mount.runtime.as_mut().unwrap().vm.collect_major()?;
        assert_eq!(mount.send(target, Event::Input(value.into()))?, 1);
        assert_eq!(text(&mount), value);
        assert_eq!(mount.nodes.native(2), child);
    }
    mount.send(
        target,
        Event::Scroll(blitz_traits::events::BlitzScrollEvent {
            scroll_top: 12.5,
            scroll_left: 2.25,
            scroll_height: 2400,
            scroll_width: 720,
            client_height: 800,
            client_width: 360,
        }),
    )?;
    assert_eq!(text(&mount), "12.5/2.25/2400/720/800/360");
    assert_eq!(mount.nodes.native(1), Some(native));
    mount.dispose()?;
    assert_eq!(mount.nodes.len(), 1);
    Ok(())
}

#[test]
fn failure_discards_the_realm_without_replay_or_reentry() -> Result<()> {
    for (fault, stage) in [
        (
            "throw new Error('private-payload');",
            "JavaScript exception",
        ),
        ("while (true) {}", "fuel"),
        ("ops.push(['remove',999]);", "preflight"),
        ("ops.push(['attr',1,'id',false]);", "decode"),
    ] {
        let script = fixture(&format!(
            "ops.push(['setText',2,'private-payload']); {fault}"
        ));
        let mut app = App::new(&script);
        app.fuel = 100_000;
        let mut mount = app.mount()?;
        let target = button(&mount);
        let error = format!("{:#}", mount.send(target, Event::Click).unwrap_err());
        assert!(error.contains(stage) && error.contains("mount "), "{error}");
        assert!(!error.contains("private-payload"));
        assert!(mount.runtime.is_none());
        assert!(mount.send(target, Event::Click).is_err());
        mount.dispose()?;
        assert_eq!(text(&mount), "initial");
        assert_eq!(mount.nodes.len(), 3);
    }
    Ok(())
}

#[test]
fn incomplete_disposal_cannot_publish_a_prefix() -> Result<()> {
    let script = fixture("").replace("['remove',1]", "['remove',2]");
    let mut mount = App::new(&script).mount()?;
    assert!(mount.dispose().is_err());
    assert_eq!(text(&mount), "initial");
    assert!(mount.runtime.is_none());
    Ok(())
}
