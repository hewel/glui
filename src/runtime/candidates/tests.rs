use super::*;
use crate::{Mount, pointer, runtime::comparison::same_tree};
use blitz_dom::{LocalName, NodeId};

#[test]
fn mixed_artifacts_cannot_mount() -> Result<()> {
    for bundle in [
        Bundle {
            code: APP_FRAME.code,
            ..APP_NUMERIC
        },
        Bundle {
            codec: Codec::Direct,
            ..APP_NUMERIC
        },
        Bundle {
            digest: "other vocabulary",
            ..APP_FRAME
        },
        Bundle {
            css: "body {}",
            ..DISCLOSURE
        },
        Bundle {
            classes: &["wrong class"],
            ..DISCLOSURE_COMPACT
        },
    ] {
        assert!(Program::prepare(bundle, None, false, false, false).is_err());
    }
    let program = Program::disclosure(true)?;
    let mut app = program.app();
    app.css = "body {}";
    assert!(app.mount().is_err());
    Ok(())
}

#[test]
fn numeric_fields_are_typed_and_unknown_style_ids_are_atomic() -> Result<()> {
    use schema::*;
    let script = |ops: &str| Runtime::new(&format!("globalThis.blitzTurn=()=>[{ops}];"), 100_000);
    let mut r = script(&format!(
        "[{EL},4294967295,'custom-tag'],[{ATTR},4294967295,'data-foo',''],[{ATTR},4294967295,0,null],[{INSERT},0,4294967295,null]"
    ))?;
    let result = r.call(&[])?;
    assert_eq!(
        direct::decode_numeric(&r.vm, result)?,
        [
            Op::Element(u32::MAX, "custom-tag".into()),
            Op::Attr(u32::MAX, "data-foo".into(), Some("".into())),
            Op::Attr(u32::MAX, "class".into(), None),
            Op::Insert(0, u32::MAX, None),
        ]
    );
    for bad in [
        "[99,1]",
        "[-1,1]",
        "[1.5,1,'x']",
        "['remove',1]",
        "[0,1,4294967296]",
        "[0,1,99]",
        "[0,1,1.5]",
        "[3,1,99,null]",
        "[3,1,'data x',null]",
        "[3,1,0,undefined]",
        "[3,1,0,3]",
        "[4,1,2,undefined]",
        "[4,1,2,]",
        "[5,1,2]",
        "[5,4294967296]",
        "[5,,]",
        "[1,1,null]",
    ] {
        let mut r = script(&format!("[{REMOVE},1],{bad}"))?;
        let result = r.call(&[])?;
        let err = direct::decode_numeric(&r.vm, result).unwrap_err();
        assert!(
            err.to_string().starts_with("operation 1:"),
            "{bad}: {err:#}"
        );
    }
    for bad in [
        "['styleId',1,1]",
        "['styleId',1,-1]",
        "['styleId',1,'0']",
        "['var',1,'color',null]",
        "['var',1,'--x',undefined]",
    ] {
        let mut r = script(&format!("['styleId',1,0],{bad}"))?;
        let result = r.call(&[])?;
        let err = direct::decode_styles(&r.vm, result, &["one"]).unwrap_err();
        assert!(
            err.to_string().starts_with("operation 1:"),
            "{bad}: {err:#}"
        );
    }
    Ok(())
}

#[test]
fn dashboard_data_is_literal_and_local_to_each_mount() -> Result<()> {
    use crate::{cli::Scenario, scene};

    let mut data = scene::data(Scenario::App { count: 3 });
    let title = "订单 \"A\"\\B\n${1 + 1}";
    data["texts"]["appName"] = title.into();
    let first = Program::dashboard("direct", &data)?;
    data["texts"]["appName"] = "Reports".into();
    let second = Program::dashboard("direct", &data)?;
    for (program, expected) in [(&first, title), (&second, "Reports"), (&first, title)] {
        let mut mount = scene::app(program).mount()?;
        let brand = mount
            .document
            .query_selector(".brand__name")
            .unwrap()
            .unwrap();
        assert_eq!(
            mount.document.get_node(brand).unwrap().text_content(),
            expected
        );
        mount.dispose()?;
    }
    Ok(())
}

#[test]
fn frame_rebuilds_large_dashboard_after_filtering() -> Result<()> {
    use crate::{Event, cli::Scenario, scene};
    let program = Program::dashboard("frame", &scene::data(Scenario::App { count: 300 }))?;
    let mut mount = scene::app(&program).mount()?;
    let target = |selector: &str| {
        mount
            .target(mount.document.query_selector(selector).unwrap().unwrap())
            .unwrap()
    };
    let (sort, search) = (target(".sort"), target(".search"));
    mount.send(sort, Event::Click)?;
    mount.send(search, Event::Input("z".into()))?;
    assert!(mount.document.query_selector(".order").unwrap().is_none());
    mount.send(search, Event::Input(String::new()))?;
    assert_eq!(
        mount.document.query_selector_all(".order").unwrap().len(),
        300
    );
    mount.dispose()
}

#[test]
fn scroll_viewport_changes_reach_virtual_rows_across_transports_and_renderers() -> Result<()> {
    use crate::{Event, cli::Scenario, scene};
    use blitz_traits::events::BlitzScrollEvent;

    let data = scene::data(Scenario::List { count: 100 });
    let programs = ["direct", "json", "numeric", "frame"]
        .into_iter()
        .map(|codec| Program::dashboard(codec, &data));
    #[cfg(feature = "frontends")]
    let programs = programs.chain(
        ["solid", "lui", "react"]
            .into_iter()
            .map(|name| Program::frontend(name, &data)),
    );
    for program in programs {
        let mut mount = scene::app(&program?).mount()?;
        let target = mount
            .target(
                mount
                    .document
                    .query_selector(".list__rows")
                    .unwrap()
                    .unwrap(),
            )
            .unwrap();
        // A resize at fixed scrollTop must change the visible range, not the first row.
        for (height, last) in [(104, 49), (260, 52)] {
            mount.send(
                target,
                Event::Scroll(BlitzScrollEvent {
                    scroll_top: 40.0 * 52.0,
                    scroll_left: 0.0,
                    scroll_height: 5200,
                    scroll_width: 800,
                    client_height: height,
                    client_width: 800,
                }),
            )?;
            let rows = mount.document.query_selector_all(".order__number").unwrap();
            for (row, index) in [(rows[0], 32), (*rows.last().unwrap(), last)] {
                assert_eq!(
                    mount.document.get_node(row).unwrap().text_content(),
                    scene::dashboard::order(index).number_text()
                );
            }
        }
        mount.dispose()?;
    }
    Ok(())
}

#[test]
fn sorted_virtual_rows_preserve_ties_and_restore_input_order() -> Result<()> {
    use crate::{Event, cli::Scenario, scene};
    // At one million rows every amount occurs twice, including the highest.
    let count = 1_000_000;
    let data = scene::data(Scenario::List { count });
    let sorted = scene::dashboard::list_order(count, true);
    #[cfg(feature = "frontends")]
    let programs = ["effect", "lui", "solid", "react"].map(|name| Program::frontend(name, &data));
    #[cfg(not(feature = "frontends"))]
    let programs = [Program::dashboard("direct", &data)];
    for program in programs {
        let mut mount = scene::app(&program?).mount()?;
        let sort = mount
            .target(mount.document.query_selector(".sort").unwrap().unwrap())
            .unwrap();
        let numbers = |mount: &Mount| {
            mount
                .document
                .query_selector_all(".order__number")
                .unwrap()
                .into_iter()
                .map(|id| mount.document.get_node(id).unwrap().text_content())
                .collect::<Vec<_>>()
        };
        let initial = numbers(&mount);
        mount.send(sort, Event::Click)?;
        let expected: Vec<_> = sorted
            .iter()
            .take(initial.len())
            .map(|&index| scene::dashboard::order(index as usize).number_text())
            .collect();
        assert_ne!(initial, expected);
        assert_eq!(numbers(&mount), expected);
        mount.send(sort, Event::Click)?;
        assert_eq!(numbers(&mount), initial);
        mount.dispose()?;
    }
    Ok(())
}

fn id(mount: &Mount, name: &str) -> NodeId {
    mount
        .document
        .get_element_by_id(name)
        .unwrap_or_else(|| panic!("missing {name}"))
}

fn click(mount: &mut Mount, node: NodeId) -> Result<()> {
    pointer::click(mount, node)?;
    if let Some(err) = mount.take_error() {
        return Err(err);
    }
    mount.document.resolve_at_time_origin();
    Ok(())
}

#[test]
fn all_transports_preserve_counter_identity_through_hits_gc_and_disposal() -> Result<()> {
    for (bundle, json) in [
        (APP_DIRECT, true),
        (APP_DIRECT, false),
        (APP_NUMERIC, false),
        (APP_FRAME, false),
    ] {
        let program = Program::prepare(bundle, None, json, false, false)?;
        let mut mount = program.app().mount()?;
        let button = id(&mount, "increment");
        let text = mount.document.get_node(button).unwrap().children[0];
        for count in 0..=3 {
            if count != 0 {
                mount.runtime.as_mut().unwrap().vm.collect_major()?;
                click(&mut mount, button)?;
            }
            assert_eq!(id(&mount, "increment"), button);
            let node = mount.document.get_node(button).unwrap();
            assert_eq!(node.children.as_slice(), &[text]);
            assert_eq!(node.text_content(), format!("Count: {count}"));
        }
        mount.dispose()?;
        assert_eq!(mount.nodes.len(), 1);
        assert!(mount.document.get_node(text).is_none());
    }
    Ok(())
}

fn attr<'a>(mount: &'a Mount, node: NodeId, name: &str) -> Option<&'a str> {
    mount
        .document
        .get_node(node)
        .unwrap()
        .element_data()
        .unwrap()
        .attr(LocalName::from(name))
}

fn disclosure(compact: bool) -> Result<Mount> {
    let program = Program::disclosure(compact)?;
    let mut app = program.app();
    app.size = (800, 800);
    let mut mount = app.mount()?;
    mount.document.resolve_at_time_origin();
    Ok(mount)
}

#[test]
fn disclosure_has_equivalent_cascade_and_native_interaction() -> Result<()> {
    let mut pair = [disclosure(false)?, disclosure(true)?];
    same_tree(&pair[0], &pair[1]);
    for mount in &mut pair {
        let trigger = id(mount, "style-trigger");
        let panel = id(mount, "style-panel");
        assert_eq!(attr(mount, trigger, "aria-expanded"), Some("false"));
        assert_eq!(
            mount.document.resolved_style_value(panel, "display"),
            "none"
        );
        let rect = mount.document.get_client_bounding_rect(trigger).unwrap();
        click(mount, trigger)?;
        assert_eq!(mount.document.get_focussed_node_id(), Some(trigger));
        assert_eq!(
            mount
                .document
                .resolved_style_value(trigger, "outline-width"),
            "2px"
        );
        assert_eq!(
            mount
                .document
                .resolved_style_value(trigger, "outline-style"),
            "solid"
        );
        assert_eq!(
            mount
                .document
                .get_client_bounding_rect(trigger)
                .unwrap()
                .width,
            rect.width
        );
        assert_eq!(attr(mount, trigger, "aria-expanded"), Some("true"));
        assert_eq!(attr(mount, panel, "hidden"), None);
        assert_ne!(
            mount.document.resolved_style_value(panel, "display"),
            "none"
        );
        assert_eq!(
            mount
                .document
                .resolved_style_value(trigger, "background-color"),
            "rgb(220, 234, 253)"
        );
        let probe = id(mount, "style-probe");
        assert_eq!(mount.document.resolved_style_value(probe, "width"), "224px");
        assert_eq!(
            mount.document.resolved_style_value(probe, "padding-left"),
            "12px"
        );
        assert_eq!(
            mount.document.resolved_style_value(probe, "color"),
            "rgb(23, 43, 66)"
        );
    }
    for (action, property, expected) in [
        ("theme", "color", "rgb(228, 237, 248)"),
        ("padding", "padding-left", "20px"),
        ("grow", "width", "240px"),
        ("width", "width", "192px"),
        ("class", "font-weight", "700"),
        ("unset", "padding-left", "0px"),
        ("width", "width", "240px"),
    ] {
        for mount in &mut pair {
            let target = id(mount, &format!("style-{action}"));
            click(mount, target)?;
            let probe = id(mount, "style-probe");
            assert_eq!(
                mount.document.resolved_style_value(probe, property),
                expected,
                "{action}"
            );
            if action == "unset" {
                assert!(
                    attr(mount, probe, "class")
                        .unwrap()
                        .ends_with(" fixture-emphasis")
                );
                assert!(
                    !attr(mount, probe, "style")
                        .unwrap_or_default()
                        .contains("--")
                );
            }
        }
        same_tree(&pair[0], &pair[1]);
    }
    for mount in &mut pair {
        let trigger = id(mount, "style-trigger");
        click(mount, trigger)?;
        assert_eq!(attr(mount, id(mount, "style-panel"), "hidden"), Some(""));
        mount.dispose()?;
    }
    Ok(())
}
