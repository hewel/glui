use blitz_dom::LocalName;

use super::*;

fn fixture() -> (BaseDocument, Nodes) {
    let (document, body) = crate::host::document((420, 220), "");
    (document, Nodes::new(body))
}

fn element(id: Id, tag: &'static str) -> Op<'static> {
    Op::Element(id, tag.into())
}

fn append(parent: Id, id: Id) -> Op<'static> {
    Op::Insert(parent, id, None)
}

fn commit(document: &mut BaseDocument, nodes: &mut Nodes, ops: &[Op<'_>]) {
    let projected = nodes.preflight(document, ops).unwrap();
    nodes.replay(document, ops).unwrap();
    assert_eq!(nodes.len(), projected);
}

fn reject(document: &BaseDocument, nodes: &Nodes, ops: &[Op<'_>], index: usize, kind: &str) {
    assert_eq!(
        nodes.preflight(document, ops).unwrap_err().to_string(),
        format!("operation {index}: {kind}"),
    );
}

fn dom_node<'a>(document: &'a BaseDocument, nodes: &Nodes, id: Id) -> &'a Node {
    let native = nodes.native(id).unwrap();
    assert_eq!(nodes.logical(native), Some(id));
    document.get_node(native).unwrap()
}

fn child_ids(document: &BaseDocument, nodes: &Nodes, id: Id) -> Vec<Id> {
    dom_node(document, nodes, id)
        .children
        .iter()
        .map(|&child| {
            assert_eq!(document.get_node(child).unwrap().parent, nodes.native(id));
            nodes.logical(child).unwrap()
        })
        .collect()
}

#[test]
fn updates_text_and_attributes_without_replacing_nodes() {
    let (mut document, mut nodes) = fixture();
    commit(
        &mut document,
        &mut nodes,
        &[
            element(1, "button"),
            Op::Attr(1, "id".into(), Some("first".into())),
            Op::Text(2, "Count: 零 🦊".into()),
            append(1, 2),
            append(ROOT, 1),
        ],
    );
    let button = dom_node(&document, &nodes, 1).id;
    let text = dom_node(&document, &nodes, 2).id;
    assert_eq!(document.get_element_by_id("first"), Some(button));
    assert_eq!(child_ids(&document, &nodes, 1), [2]);
    assert_eq!(
        dom_node(&document, &nodes, 2).text_data().unwrap().content,
        "Count: 零 🦊"
    );

    commit(
        &mut document,
        &mut nodes,
        &[
            Op::SetText(2, "".into()),
            Op::Attr(1, "id".into(), Some("second".into())),
            Op::Attr(1, "data-label".into(), Some("更新 🦊".into())),
        ],
    );
    let element = dom_node(&document, &nodes, 1).element_data().unwrap();
    assert_eq!(element.attr(LocalName::from("data-label")), Some("更新 🦊"));
    assert_eq!(document.get_element_by_id("first"), None);
    assert_eq!(document.get_element_by_id("second"), Some(button));
    assert_eq!(
        dom_node(&document, &nodes, 2).text_data().unwrap().content,
        ""
    );

    commit(
        &mut document,
        &mut nodes,
        &[
            Op::SetText(2, "Count: 一 🦊".into()),
            Op::Attr(1, "id".into(), None),
            Op::Attr(1, "data-label".into(), Some("".into())),
        ],
    );
    let element = dom_node(&document, &nodes, 1).element_data().unwrap();
    assert_eq!(element.attr(LocalName::from("data-label")), Some(""));
    assert_eq!(element.attr(LocalName::from("id")), None);
    assert!(element.id.is_none());
    assert_eq!(document.get_element_by_id("second"), None);
    assert_eq!(nodes.native(1), Some(button));
    assert_eq!(nodes.native(2), Some(text));
    assert_eq!(
        dom_node(&document, &nodes, 2).text_data().unwrap().content,
        "Count: 一 🦊"
    );

    commit(
        &mut document,
        &mut nodes,
        &[Op::Attr(1, "data-label".into(), None)],
    );
    assert_eq!(
        dom_node(&document, &nodes, 1)
            .element_data()
            .unwrap()
            .attr(LocalName::from("data-label")),
        None,
    );
    document.clear_changes();
    commit(&mut document, &mut nodes, &[]);
    assert!(!document.has_changes());
}

#[test]
fn repeated_inline_styles_are_independent_before_and_after_layout() {
    let (mut document, mut nodes) = fixture();
    let style = |id| Op::Attr(id, "style".into(), Some("width: 32px".into()));
    commit(
        &mut document,
        &mut nodes,
        &[
            element(1, "div"),
            style(1),
            append(ROOT, 1),
            element(2, "div"),
            Op::Attr(2, "class".into(), Some("cell".into())),
            style(2),
            append(ROOT, 2),
            element(3, "div"),
            style(3),
            append(ROOT, 3),
        ],
    );
    let [first, second, third] = [1, 2, 3].map(|id| nodes.native(id).unwrap());
    document.set_style_property(first, "width", "64px");
    document.resolve_at_time_origin();
    assert_eq!(document.resolved_style_value(first, "width"), "64px");
    assert_eq!(document.resolved_style_value(second, "width"), "32px");
    assert_eq!(
        document
            .get_node(second)
            .unwrap()
            .element_data()
            .unwrap()
            .attr(local_name!("style")),
        Some("width: 32px")
    );

    document.set_style_property(second, "width", "48px");
    document.resolve_at_time_origin();
    assert_eq!(document.resolved_style_value(second, "width"), "48px");
    assert_eq!(document.resolved_style_value(third, "width"), "32px");

    commit(
        &mut document,
        &mut nodes,
        &[
            Op::Attr(3, "style".into(), None),
            style(3),
            Op::Attr(3, "style".into(), Some("width: 16px".into())),
        ],
    );
    document.resolve_at_time_origin();
    assert_eq!(document.resolved_style_value(second, "width"), "48px");
    assert_eq!(document.resolved_style_value(third, "width"), "16px");
}

#[test]
fn malformed_commands_cannot_publish_a_control_or_a_layout_prefix() {
    let (mut document, mut nodes) = fixture();
    commit(
        &mut document,
        &mut nodes,
        &[element(1, "input"), append(ROOT, 1)],
    );
    let focus = document.get_focussed_node_id();
    for (op, reason) in [
        (
            Op::Prop(1, "checked".into(), Some("true".into())),
            "invalid property for control",
        ),
        (
            Op::Prop(1, "checked".into(), Some("True".into())),
            "unsupported property or invalid value",
        ),
        (
            Op::Prop(1, "innerHTML".into(), None),
            "unsupported property or invalid value",
        ),
        (Op::Decide(1, 1), "decision outside synchronous event"),
        (Op::Listen(1, u32::MAX), "invalid listener mask"),
        (Op::ScrollTo(2, 0, 0), "unknown node reference"),
    ] {
        let ops = [
            Op::Focus(1),
            Op::Prop(1, "value".into(), Some("bad".into())),
            op,
        ];
        let error = crate::host::publish(&mut nodes, &mut document, &ops, false).unwrap_err();
        assert!(format!("{error:#}").contains(reason));
        assert_eq!(document.get_focussed_node_id(), focus);
        assert!(
            dom_node(&document, &nodes, 1)
                .element_data()
                .unwrap()
                .text_input_data()
                .is_none()
        );
    }
}

#[test]
fn invalid_suffix_leaves_the_entire_prefix_unpublished() {
    let (mut document, mut nodes) = fixture();
    commit(
        &mut document,
        &mut nodes,
        &[
            element(1, "div"),
            Op::Attr(1, "id".into(), Some("kept".into())),
            Op::Text(2, "original".into()),
            append(1, 2),
            append(ROOT, 1),
        ],
    );
    let original = dom_node(&document, &nodes, 1).id;
    document.clear_changes();
    reject(
        &document,
        &nodes,
        &[
            Op::SetText(2, "not published".into()),
            Op::Attr(1, "id".into(), None),
            Op::Remove(1),
            element(3, "p"),
            append(ROOT, 3),
            Op::SetText(3, "not logged".into()),
        ],
        5,
        "text update requires a text node",
    );
    assert!(!document.has_changes());
    assert_eq!(document.get_element_by_id("kept"), Some(original));
    assert_eq!(child_ids(&document, &nodes, ROOT), [1]);
    assert_eq!(child_ids(&document, &nodes, 1), [2]);
    assert_eq!(
        dom_node(&document, &nodes, 2).text_data().unwrap().content,
        "original"
    );
    assert!(nodes.native(3).is_none());
    commit(
        &mut document,
        &mut nodes,
        &[element(3, "p"), append(ROOT, 3)],
    );
    assert_eq!(child_ids(&document, &nodes, ROOT), [1, 3]);
}

#[test]
fn moves_keep_native_identity_and_only_delete_projected_descendants() {
    let (mut document, mut nodes) = fixture();
    commit(
        &mut document,
        &mut nodes,
        &[
            element(1, "section"),
            element(2, "section"),
            element(3, "p"),
            element(4, "p"),
            Op::Text(5, "moving".into()),
            Op::Text(6, "anchor".into()),
            Op::Attr(3, "id".into(), Some("duplicate".into())),
            Op::Attr(4, "id".into(), Some("duplicate".into())),
            append(ROOT, 1),
            append(ROOT, 2),
            append(1, 3),
            append(1, 4),
            append(3, 5),
            append(2, 6),
        ],
    );
    let [left, moved, sibling, text] = [1, 3, 4, 5].map(|id| nodes.native(id).unwrap());
    assert_eq!(document.get_element_by_id("duplicate"), Some(moved));
    commit(
        &mut document,
        &mut nodes,
        &[Op::Insert(1, 4, Some(3)), Op::Insert(1, 4, Some(4))],
    );
    assert_eq!(child_ids(&document, &nodes, 1), [4, 3]);
    assert_eq!(document.get_element_by_id("duplicate"), Some(sibling));

    commit(&mut document, &mut nodes, &[append(1, 4)]);
    assert_eq!(child_ids(&document, &nodes, 1), [3, 4]);
    commit(
        &mut document,
        &mut nodes,
        &[
            Op::Insert(2, 3, Some(6)),
            append(1, 3),
            Op::Insert(2, 3, Some(6)),
            append(1, 6),
            Op::Remove(1),
            Op::SetText(5, "moved".into()),
        ],
    );
    assert_eq!(child_ids(&document, &nodes, ROOT), [2]);
    assert_eq!(child_ids(&document, &nodes, 2), [3]);
    assert_eq!(child_ids(&document, &nodes, 3), [5]);
    assert_eq!(nodes.native(3), Some(moved));
    assert_eq!(nodes.native(5), Some(text));
    assert_eq!(document.get_element_by_id("duplicate"), Some(moved));
    for (logical, native) in [(1, left), (4, sibling)] {
        assert!(document.get_node(native).is_none());
        assert!(nodes.logical(native).is_none());
        assert!(nodes.native(logical).is_none());
    }
    assert!(nodes.native(6).is_none());
    reject(
        &document,
        &nodes,
        &[Op::Remove(4)],
        0,
        "stale node reference",
    );
    reject(
        &document,
        &nodes,
        &[element(4, "p")],
        0,
        "non-monotonic logical ID",
    );
}

#[test]
fn rejects_invalid_relationships_and_references_against_the_projected_tree() {
    let (mut document, mut nodes) = fixture();
    commit(
        &mut document,
        &mut nodes,
        &[
            element(1, "div"),
            Op::Text(2, "text".into()),
            append(ROOT, 1),
            append(1, 2),
        ],
    );
    for (op, kind) in [
        (element(ROOT, "div"), "immutable logical root"),
        (Op::Attr(ROOT, "id".into(), None), "immutable logical root"),
        (Op::SetText(ROOT, "".into()), "immutable logical root"),
        (append(1, ROOT), "immutable logical root"),
        (Op::Remove(ROOT), "immutable logical root"),
        (element(1, "div"), "duplicate logical ID"),
        (Op::Remove(42), "unknown node reference"),
        (
            Op::Attr(2, "id".into(), None),
            "attribute update requires an element",
        ),
        (append(2, 1), "insert parent requires an element"),
        (
            Op::Insert(ROOT, 1, Some(2)),
            "anchor is not a child of insert parent",
        ),
        (Op::Insert(ROOT, 1, Some(42)), "unknown node reference"),
        (
            element(3, "TITLE"),
            "document-level element is not supported",
        ),
    ] {
        reject(&document, &nodes, &[op], 0, kind);
    }
    reject(
        &document,
        &nodes,
        &[element(3, "div"), append(1, 3), append(3, 1)],
        2,
        "insert would create a cycle",
    );
    reject(
        &document,
        &nodes,
        &[Op::Remove(1), Op::SetText(2, "stale".into())],
        1,
        "stale node reference",
    );
    reject(
        &document,
        &nodes,
        &[Op::Remove(1), Op::Text(2, "reuse".into())],
        1,
        "non-monotonic logical ID",
    );
    reject(
        &document,
        &nodes,
        &[
            element(3, "div"),
            Op::Text(4, "detached".into()),
            append(3, 4),
        ],
        0,
        "detached node at batch end",
    );
    assert_eq!(child_ids(&document, &nodes, ROOT), [1]);
    assert_eq!(child_ids(&document, &nodes, 1), [2]);
}

#[test]
fn drops_attached_and_detached_subtrees_created_in_the_same_batch() {
    let (mut document, mut nodes) = fixture();
    commit(
        &mut document,
        &mut nodes,
        &[
            element(1, "div"),
            element(2, "button"),
            Op::Attr(2, "id".into(), Some("transient".into())),
            append(1, 2),
            append(ROOT, 1),
            Op::Remove(1),
            element(3, "div"),
            Op::Text(4, "never attached".into()),
            append(3, 4),
            Op::Remove(3),
            element(5, "style"),
            Op::Text(6, "body { color: red; }".into()),
            append(5, 6),
            append(ROOT, 5),
            Op::Remove(5),
        ],
    );
    assert_eq!(document.get_element_by_id("transient"), None);
    assert!(document.author_stylesheets().next().is_none());
    assert!(child_ids(&document, &nodes, ROOT).is_empty());
    assert_eq!(nodes.len(), 1);
    for id in 1..=6 {
        assert!(nodes.native(id).is_none());
        reject(
            &document,
            &nodes,
            &[element(id, "div")],
            0,
            "non-monotonic logical ID",
        );
    }
    commit(
        &mut document,
        &mut nodes,
        &[Op::Text(Id::MAX, "last ID".into()), append(ROOT, Id::MAX)],
    );
    assert_eq!(child_ids(&document, &nodes, ROOT), [Id::MAX]);
}

#[test]
fn depth_limit_accounts_for_existing_descendants_during_a_move() {
    let (mut document, mut nodes) = fixture();
    let limit = MAX_DEPTH as Id;
    let mut ops = Vec::new();
    for id in 1..=limit {
        ops.extend([element(id, "div"), append(id - 1, id)]);
    }
    let branch = limit + 1;
    let leaf = limit + 2;
    ops.extend([
        element(branch, "div"),
        Op::Text(leaf, "leaf".into()),
        append(branch, leaf),
        append(ROOT, branch),
    ]);
    commit(&mut document, &mut nodes, &ops);
    let native = dom_node(&document, &nodes, branch).id;

    reject(
        &document,
        &nodes,
        &[append(limit - 1, branch)],
        0,
        "tree depth limit exceeded",
    );
    assert_eq!(child_ids(&document, &nodes, ROOT), [1, branch]);
    commit(&mut document, &mut nodes, &[append(limit - 2, branch)]);
    assert_eq!(child_ids(&document, &nodes, limit - 2), [limit - 1, branch]);
    assert_eq!(child_ids(&document, &nodes, branch), [leaf]);
    assert_eq!(nodes.native(branch), Some(native));
}

#[test]
fn caps_batch_length_and_live_nodes_before_allocating_native_nodes() {
    let (document, nodes) = fixture();
    let ops = (0..=MAX_OPS).map(|_| Op::Remove(ROOT)).collect::<Vec<_>>();
    reject(
        &document,
        &nodes,
        &ops,
        MAX_OPS,
        "batch operation limit exceeded",
    );
    let ops = (1..=MAX_NODES as Id)
        .map(|id| Op::Text(id, "".into()))
        .collect::<Vec<_>>();
    reject(
        &document,
        &nodes,
        &ops[..MAX_NODES - 1],
        0,
        "detached node at batch end",
    );
    reject(
        &document,
        &nodes,
        &ops,
        MAX_NODES - 1,
        "live node limit exceeded",
    );
    assert!(child_ids(&document, &nodes, ROOT).is_empty());
}
