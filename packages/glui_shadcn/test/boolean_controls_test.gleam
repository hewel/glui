import gleam/list
import glui.{type Node, Attribute, Column, Decorated, Handle, Row, Styled, Text}
import glui/motion as m
import glui/style as s
import glui_shadcn/checkbox as c
import glui_shadcn/collapsible as panel
import glui_shadcn/switch as sw
import glui_shadcn/toggle
import glui_shadcn/tokens as t

pub fn run() {
  checkboxes()
  switches()
  toggles()
  collapsibles()
}

fn identity(value: a) -> a {
  value
}

fn attr(node: Node(msg), key: String) -> String {
  case node {
    Handle(child, _, _, _) | Styled(child, _) -> attr(child, key)
    Decorated(_, Attribute(name, value)) if name == key -> value
    Decorated(child, _) -> attr(child, key)
    _ -> panic as { "Missing attribute: " <> key }
  }
}

fn visual(node: Node(msg)) -> Node(msg) {
  case node {
    Decorated(child, _) -> visual(child)
    _ -> node
  }
}

fn disabled(node: Node(msg)) {
  assert attr(node, "disabled") == "true"
  let assert Styled(Row(_), _) = visual(node)
  Nil
}

fn checkboxes() {
  let assert Handle(on, "click", False, clear) =
    c.checkbox("all", "All", True, False, identity)
  assert clear("") == #(False, True)
  assert attr(on, "role") == "checkbox"
  assert attr(on, "checked") == "true"
  let assert Styled(Row([Styled(Column([icon]), box), ..]), _) = visual(on)
  assert attr(icon, "image") == "icon:check"
  assert list.contains(box, s.w_px(16))
  assert list.contains(box, s.h_px(16))

  let assert Handle(mixed, "click", False, select) =
    c.checkbox_state("all", "All", glui.Mixed, False, identity)
  assert attr(mixed, "checked") == "mixed"
  assert select("") == #(glui.Checked, True)
  let assert Styled(Row([Styled(Column([Styled(Column([]), dash)]), _), ..]), _) =
    visual(mixed)
  assert list.contains(dash, s.w_px(10))
  assert list.contains(dash, s.h_px(2))
  assert list.contains(dash, t.bg(t.PrimaryForeground))

  let card = Column([Text("All"), Text("Include archived items")])
  let slots = c.Styles(..c.styles(), root: [t.bg(t.Card)])
  let off =
    c.checkbox_content("all", glui.Unchecked, True, identity, [card], slots)
  disabled(off)
  assert attr(off, "checked") == "false"
  let assert Styled(Row([Styled(Column([]), empty), custom]), root) =
    visual(off)
  assert list.contains(empty, t.border(t.Input))
  assert custom == card
  assert list.last(root) == Ok(t.bg(t.Card))
  disabled(c.checkbox("all", "All", True, True, identity))
}

fn switches() {
  list.each(
    [#(False, "false", t.Input, 0), #(True, "true", t.Primary, 14)],
    fn(item) {
      let #(checked, value, color, offset) = item
      let assert Handle(node, "click", False, flip) =
        sw.switch("sync", "Sync", checked, False, identity)
      assert attr(node, "role") == "switch"
      assert attr(node, "checked") == value
      assert flip("") == #(!checked, True)
      let assert Styled(
        Row([Styled(Row([Styled(Column([]), thumb)]), track), ..]),
        _,
      ) = visual(node)
      assert list.contains(track, t.bg(color))
      assert list.contains(track, s.start())
      assert !list.contains(track, s.end())
      assert list.contains(track, s.transition(m.Background, over: t.feedback))
      assert list.contains(track, s.w_px(32))
      assert list.contains(track, s.h_px(18))
      assert list.contains(track, t.rounded(t.RadiusFull))
      assert list.contains(thumb, t.bg(t.Thumb))
      assert list.contains(thumb, s.w_px(14))
      assert list.contains(thumb, s.h_px(14))
      assert list.contains(thumb, s.translate_inline(offset))
      assert list.contains(thumb, s.transition(m.Translate, over: t.toggle))

      let assert Handle(animated, "click", False, change) =
        sw.switch_animated("sync", checked, False, identity)
      assert change("") == #(!checked, True)
      assert attr(animated, "checked") == value
      let assert Styled(
        Row([Styled(Row([Styled(Column([]), moving)]), fixed)]),
        _,
      ) = visual(animated)
      assert list.contains(fixed, s.start())
      assert !list.contains(fixed, s.end())
      assert list.contains(fixed, s.transition(m.Background, over: t.feedback))
      assert list.contains(moving, s.translate_inline(offset))
      assert list.contains(moving, s.transition(m.Translate, over: t.toggle))
    },
  )
  disabled(sw.switch("sync", "Sync", False, True, identity))
}

fn toggles() {
  let assert Handle(off, "click", False, press) =
    toggle.toggle("bold", "Bold", False, False, identity)
  assert attr(off, "pressed") == "false"
  assert press("") == #(True, True)
  let assert Styled(_, plain) = visual(off)
  assert !list.contains(plain, t.inner_border(t.Input))
  assert !list.contains(plain, t.bg(t.Accent))
  list.each([t.Xs, t.Sm, t.Md, t.Lg], fn(size) {
    let slots = toggle.Styles([s.h_px(48)], [s.bold()])
    let assert Handle(on, "click", False, release) =
      toggle.toggle_with(
        "bold",
        toggle.Outline,
        size,
        True,
        False,
        identity,
        [Text("Bold")],
        slots,
      )
    assert attr(on, "pressed") == "true"
    assert release("") == #(False, True)
    let assert Styled(Row([Styled(Text("Bold"), label)]), root) = visual(on)
    assert label == [s.bold()]
    assert list.contains(root, t.inner_border(t.Input))
    assert list.contains(root, t.bg(t.Accent))
    assert list.contains(root, s.h_px(t.control_height(size)))
    assert list.last(root) == Ok(s.h_px(48))
  })
  disabled(toggle.toggle("bold", "Bold", True, True, identity))
}

fn collapsibles() {
  let body = [Text("Advanced settings")]
  let assert Handle(closed, "click", False, expand) =
    panel.trigger("more", False, False, identity, [Text("Details")])
  assert attr(closed, "a11y_expanded") == "false"
  assert attr(closed, "a11y_controls") == "more-content"
  assert expand("") == #(True, True)
  let assert Styled(Row([_, down]), _) = visual(closed)
  assert attr(down, "image") == "icon:chevron_down"
  let assert Styled(_, down_styles) = visual(down)
  assert list.contains(down_styles, s.rotate(0))
  assert list.contains(down_styles, s.transition(m.Rotate, over: t.toggle))
  let hidden = panel.content("more", False, body)
  assert attr(hidden, "role") == "region"
  assert attr(hidden, "a11y_hidden") == "true"
  assert attr(hidden, "inert") == "true"
  let assert Styled(Column(hidden_children), hidden_styles) = visual(hidden)
  assert hidden_children == body
  assert list.contains(hidden_styles, s.collapse(open: False, over: t.enter))
  let assert Styled(Column([Handle(open, "click", False, collapse), region]), _) =
    panel.collapsible("more", "Details", True, False, identity, body)
  assert attr(open, "a11y_expanded") == "true"
  assert collapse("") == #(False, True)
  let assert Styled(Row([_, up]), _) = visual(open)
  assert attr(up, "image") == "icon:chevron_down"
  let assert Styled(_, up_styles) = visual(up)
  assert list.contains(up_styles, s.rotate(180))
  assert attr(region, "role") == "region"
  assert attr(region, "id") == attr(open, "a11y_controls")
  assert attr(region, "a11y_labelled_by") == attr(open, "id")
  assert attr(region, "inert") == "false"
  let assert Styled(Column(children), open_styles) = visual(region)
  assert children == body
  assert list.contains(open_styles, s.collapse(open: True, over: t.enter))
  disabled(panel.trigger("more", True, True, identity, [Text("Details")]))
}
