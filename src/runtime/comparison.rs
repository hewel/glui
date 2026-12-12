use ibex_seam::as_str_cow;

use super::*;
use crate::{App, Mount};

// No codec fallback in a live VM: each side runs the same bundle in a fresh realm.
const JSON_ENTRY: &str = r#"
{
    const turn = globalThis.blitzTurn;
    globalThis.blitzTurn = function (encoded) {
        const r = JSON.parse(encoded);
        return JSON.stringify(r.type === 'scroll'
            ? turn(r.type, r.id, r.value.top, r.value.height)
            : turn(r.type, r.id, r.value));
    };
}"#;

pub(super) fn same_tree(left: &Mount, right: &Mount) {
    fn visit(a: &Mount, b: &Mount, id: Id) -> usize {
        let x = a.document.get_node(a.nodes.native(id).unwrap()).unwrap();
        let y = b.document.get_node(b.nodes.native(id).unwrap()).unwrap();
        assert_eq!(
            x.element_data().map(|el| &el.name),
            y.element_data().map(|el| &el.name)
        );
        assert_eq!(
            x.text_data().map(|t| &t.content),
            y.text_data().map(|t| &t.content)
        );
        assert_eq!(x.attrs(), y.attrs());
        assert_eq!(x.children.len(), y.children.len());
        let mut seen = 1;
        for (&u, &v) in x.children.iter().zip(&y.children) {
            let child = a.nodes.logical(u).unwrap();
            assert_eq!(b.nodes.logical(v), Some(child));
            seen += visit(a, b, child);
        }
        seen
    }
    assert_eq!(left.nodes.len(), right.nodes.len());
    assert_eq!(visit(left, right, 0), left.nodes.len());
}

#[test]
fn counter_has_identical_commits_and_stable_identity_across_collections() -> Result<()> {
    let bundle = include_str!("../../build/app.js");
    let mut direct = App::new(bundle).initialize()?;
    let mut json = App::new(&format!("{bundle}\n{JSON_ENTRY}")).initialize()?;
    let mut a = direct.runtime.take().unwrap();
    let mut b = json.runtime.take().unwrap();
    let mut identities = None;
    let mut click = 0;
    for step in 0..5 {
        let request = match step {
            0 => Request::Mount,
            4 => Request::Dispose,
            _ => Request::Event(click, &Event::Click),
        };
        if step != 0 {
            a.vm.collect_major()?;
            b.vm.collect_major()?;
        }
        let arg = b.json_argument(request)?;
        let result = b.call(&[arg])?;
        let expected = protocol::decode_json(&as_str_cow(&b.vm, result).unwrap())?;
        let actual = a.turn(request)?;
        assert_eq!(actual, expected);
        for (mount, ops) in [(&mut direct, &actual), (&mut json, &expected)] {
            mount.nodes.preflight(&mount.document, ops)?;
            mount.nodes.replay(&mut mount.document, ops)?;
        }
        same_tree(&direct, &json);
        if step != 4 {
            let pair = [&direct, &json].map(|mount| {
                let button = mount.document.get_element_by_id("increment").unwrap();
                let node = mount.document.get_node(button).unwrap();
                assert_eq!(node.text_content(), format!("Count: {step}"));
                (button, node.children[0])
            });
            // Dispatch from the text descendant, not the element that owns the handler.
            click = direct.nodes.logical(pair[0].1).unwrap();
            assert_eq!(pair, *identities.get_or_insert(pair));
        }
    }
    assert_eq!(direct.nodes.len(), 1);
    Ok(())
}
