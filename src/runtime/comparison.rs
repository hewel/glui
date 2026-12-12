use ibex_seam::as_str_cow;

use super::*;
use crate::{App, Mount};

// No codec fallback in a live VM: each side runs the same bundle in a fresh realm.
const JSON_ENTRY: &str = include_str!("../../profile/json.js");

pub(super) fn same_tree(left: &Mount, right: &Mount) {
    compare_tree(left, right, true)
}

// Different renderers can create children before or after parents. Compare the
// actual ordered tree, not allocation order. Codec comparisons must match both.
pub(super) fn compare_tree(left: &Mount, right: &Mount, strict: bool) {
    fn visit(a: &Mount, b: &Mount, left_id: Id, right_id: Id, strict: bool) -> usize {
        if strict {
            assert_eq!(left_id, right_id);
        }
        let x = a
            .document
            .get_node(a.nodes.native(left_id).unwrap())
            .unwrap();
        let y = b
            .document
            .get_node(b.nodes.native(right_id).unwrap())
            .unwrap();
        assert_eq!(
            x.element_data().map(|el| &el.name),
            y.element_data().map(|el| &el.name)
        );
        assert_eq!(
            x.text_data().map(|t| &t.content),
            y.text_data().map(|t| &t.content)
        );
        if let (Some(left), Some(right)) = (x.element_data(), y.element_data()) {
            assert_eq!(
                left.checkbox_input_checked(),
                right.checkbox_input_checked()
            );
            assert_eq!(
                left.text_input_data().map(|input| input.editor.raw_text()),
                right.text_input_data().map(|input| input.editor.raw_text()),
            );
        }
        if !strict && let (Some(xs), Some(ys)) = (x.attrs(), y.attrs()) {
            assert!(
                xs.len() == ys.len() && xs.iter().all(|attr| ys.contains(attr)),
                "attribute mismatch at {left_id}/{right_id}: {xs:?} vs {ys:?}"
            );
        } else {
            assert_eq!(x.attrs(), y.attrs());
        }
        assert_eq!(
            x.children.len(),
            y.children.len(),
            "at {left_id}/{right_id} {:?}",
            x.attrs()
        );
        let mut seen = 1;
        for (&u, &v) in x.children.iter().zip(&y.children) {
            seen += visit(
                a,
                b,
                a.nodes.logical(u).unwrap(),
                b.nodes.logical(v).unwrap(),
                strict,
            );
        }
        seen
    }
    assert_eq!(left.nodes.len(), right.nodes.len());
    assert_eq!(visit(left, right, 0, 0, strict), left.nodes.len());
}

#[test]
fn counter_has_identical_commits_and_stable_identity_across_collections() -> Result<()> {
    let bundle = include_str!(env!("IBEX_BLITZ_SOURCE"));
    let mut direct =
        App::from_bytecode(include_bytes!(concat!(env!("OUT_DIR"), "/app.ibc"))).initialize()?;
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
