import base_test
import gleam/list
import gleam/option.{None, Some}
import glui.{
  type Node, Attribute, Column, Decorated, Handle, Input, Row, Styled, Text,
}
import glui/motion as m
import glui/style as s
import glui_shadcn/alert
import glui_shadcn/avatar
import glui_shadcn/breadcrumb as bc
import glui_shadcn/field
import glui_shadcn/input
import glui_shadcn/progress
import glui_shadcn/scroll_area
import glui_shadcn/sidebar
import glui_shadcn/skeleton
import glui_shadcn/textarea
import glui_shadcn/tokens as t

pub fn run() {
  editors()
  fields()
  ranges()
  notices()
  surfaces()
  navigation()
}

// Inspect only this node: attributes on parents or descendants do not count.
fn attr(node: Node(msg), key: String) {
  case node {
    Decorated(_, Attribute(name, value)) if name == key -> Some(value)
    Decorated(n, _) | Styled(n, _) | Handle(n, _, _, _) -> attr(n, key)
    _ -> None
  }
}

fn base(node: Node(msg)) -> Node(msg) {
  case node {
    Decorated(n, _) | Styled(n, _) -> base(n)
    _ -> node
  }
}

fn changed(value: String) {
  "change:" <> value
}

fn editors() {
  let password = input.password("pw", "Password", "secret", changed)
  base_test.assert_corners(password, [s.corners_continuous()])
  base_test.assert_corners(
    input.input_with(
      input.config("email", "Email", "", changed),
      input.Styles(..input.styles(), input: [s.corners_round()]),
    ),
    [s.corners_continuous(), s.corners_round()],
  )
  assert attr(password, "mode") == Some("password")
  assert attr(password, "a11y_value") == None
  let area =
    textarea.Config(
      ..textarea.config("bio", "Bio", "", changed),
      rows: 2,
      min_height: 110,
      disabled: True,
      invalid: True,
    )
  let node = textarea.textarea_with(area, textarea.styles())
  assert attr(node, "mode") == Some("multiline")
  assert attr(node, "disabled") == Some("true")
  assert attr(node, "invalid") == Some("true")
  let assert Styled(_, dimensions) = node
  assert list.contains(dimensions, s.h_px(110))
  let c =
    input.Config(
      ..input.config("qty", "Quantity", "6", changed),
      mode: input.Number,
      min: Some(2),
      max: Some(10),
      step: Some(3),
      on_submit: Some("save"),
    )
  let node = input.input_with(c, input.styles())
  assert attr(node, "mode") == Some("number")
  assert attr(node, "role") == Some("spinbutton")
  assert attr(node, "a11y_min") == Some("2")
  assert attr(node, "a11y_max") == Some("10")
  let assert Handle(editor, "key_down", False, step) = node
  let assert Input(_, _, change, "save") = base(editor)
  assert change("8") == "change:8"
  assert step("ArrowUp") == #("change:9", True)
  assert step("ArrowDown") == #("change:3", True)
  assert step("Tab") == #("change:6", False)
  let assert Handle(_, _, _, up) =
    input.input_with(input.Config(..c, value: "9"), input.styles())
  let assert Handle(_, _, _, down) =
    input.input_with(input.Config(..c, value: "3"), input.styles())
  assert up("ArrowUp") == #("change:10", True)
  assert down("ArrowDown") == #("change:2", True)
  let disabled =
    input.input_with(
      input.Config(..c, disabled: True, invalid: True),
      input.styles(),
    )
  assert attr(disabled, "disabled") == Some("true")
  assert attr(disabled, "invalid") == Some("true")
  let assert Input(_, _, _, _) = base(disabled)
  Nil
}

fn assert_column(node: Node(msg)) {
  let assert Styled(_, styles) = node
  assert list.contains(styles, s.stretch())
  assert list.contains(styles, s.start())
}

fn assert_left(node: Node(msg)) {
  let assert Styled(_, styles) = node
  assert list.contains(styles, s.align_left())
}

fn fields() {
  let editor = input.input("email", "Email", "", changed)
  let node =
    field.field(
      "email",
      "Email",
      Some("Work address"),
      Some("Required"),
      True,
      editor,
    )
  let assert Column([caption, control, hint, error]) = base(node)
  assert_column(node)
  assert_left(caption)
  assert_left(hint)
  assert_left(error)
  assert attr(caption, "id") == Some("email-label")
  assert attr(hint, "id") == Some("email-description")
  assert attr(error, "id") == Some("email-error")
  assert attr(control, "a11y_labelled_by") == Some("email-label")
  assert attr(control, "a11y_described_by")
    == Some("email-description email-error")
  assert attr(control, "invalid") == Some("true")
  let assert Input(_, _, _, _) = base(control)
  let assert Column([_, plain]) =
    base(field.field("email", "Email", None, None, False, editor))
  assert attr(plain, "a11y_described_by") == None
  assert attr(plain, "invalid") == Some("false")
  let assert Column([_, bad, _]) =
    base(field.field("email", "Email", None, Some("Invalid"), False, editor))
  assert attr(bad, "a11y_described_by") == Some("email-error")
}

fn ranges() {
  list.each(
    [
      #(-1, 8, "0", "8", 0),
      #(2, 8, "2", "8", 25),
      #(9, 8, "8", "8", 100),
      #(3, 0, "0", "1", 0),
      #(3, -1, "0", "1", 0),
    ],
    fn(sample) {
      let #(value, max, expected, limit, percent) = sample
      let bar = progress.progress(value, max, "Upload")
      assert attr(bar, "role") == Some("progressbar")
      assert attr(bar, "label") == Some("Upload")
      assert attr(bar, "a11y_value") == Some(expected)
      assert attr(bar, "a11y_min") == Some("0")
      assert attr(bar, "a11y_max") == Some(limit)
      let assert Column([Styled(Row([Styled(_, indicator)]), track)]) =
        base(bar)
      assert list.contains(track, s.clip())
      assert list.contains(indicator, s.w_percent(100))
      assert list.contains(indicator, s.translate_inline_percent(percent - 100))
      assert list.contains(indicator, s.transition(m.Translate, over: t.enter))
      assert list.contains(
        indicator,
        s.transition(m.Background, over: t.feedback),
      )
    },
  )
}

fn notices() {
  list.each([alert.Default, alert.Info, alert.Success], fn(variant) {
    let notice = alert.simple(variant, "Sync", "Complete")
    assert attr(notice, "role") == Some("status")
    assert attr(notice, "a11y_live") == Some("polite")
  })
  list.each([alert.Warning, alert.Destructive], fn(variant) {
    let notice = alert.simple(variant, "Sync", "Failed")
    assert attr(notice, "role") == Some("alert")
    let assert Column([title, description]) = base(notice)
    assert_column(notice)
    assert_left(title)
    assert_left(description)
    assert base(title) == Text("Sync")
    assert base(description) == Text("Failed")
    assert attr(notice, "a11y_live") == Some("assertive")
    assert attr(notice, "a11y_atomic") == Some("true")
  })
}

fn surfaces() {
  base_test.assert_corners(skeleton.circle(36), [])
  base_test.assert_corners(skeleton.skeleton(48, 32), [s.corners_continuous()])
  let photo = avatar.avatar(Some("ada.png"), "AL", "Ada", t.Md)
  assert attr(photo, "label") == Some("Ada")
  let assert Row([image]) = base(photo)
  assert attr(image, "image") == Some("ada.png")
  let assert Row([fallback]) = base(avatar.avatar(None, "AL", "Ada", t.Sm))
  assert base(fallback) == Text("AL")
  list.each(
    [skeleton.skeleton(48, 32), skeleton.circle(36), skeleton.line(75)],
    fn(node) {
      assert attr(node, "a11y_hidden") == Some("true")
      let assert Styled(_, styles) = node
      assert list.contains(
        styles,
        s.animate(t.pulse(), playback: m.DecorativeLoop),
      )
    },
  )
  let area =
    scroll_area.scroll_area_with("log", [Text("Entry")], scroll_area.bordered())
  assert attr(area, "id") == Some("log")
  let assert Styled(_, root) = area
  assert list.contains(root, s.scroll())
  assert list.contains(root, t.border(t.BorderSubtle))
}

fn navigation() {
  let trail =
    bc.breadcrumb("Path", [
      bc.Link("home", "Home", 1),
      bc.Ellipsis,
      bc.Current("Settings"),
    ])
  assert attr(trail, "role") == Some("navigation")
  assert attr(trail, "label") == Some("Path")
  let assert Row([items]) = base(trail)
  let assert Row([first, separator, _, _, last]) = base(items)
  assert attr(separator, "a11y_hidden") == Some("true")
  let assert Row([link]) = base(first)
  assert attr(link, "role") == Some("link")
  let assert Handle(_, "click", False, home) = base(link)
  assert home("") == #(1, False)
  let assert Row([current]) = base(last)
  assert attr(current, "selected") == Some("true")
  assert base(current) == Text("Settings")
  let active = sidebar.item("files", Some("folder"), "Files", True, False, 2)
  let disabled = sidebar.item("team", None, "Team", False, True, 3)
  let nav =
    sidebar.sidebar(
      "nav",
      "Workspace",
      [],
      [sidebar.group("Project", [active, disabled])],
      [],
    )
  assert_column(nav)
  let assert Column([body]) = base(nav)
  assert_column(body)
  let assert Column([group]) = base(body)
  assert_column(group)
  let assert Column([heading, ..]) = base(group)
  assert_left(heading)
  assert attr(nav, "role") == Some("navigation")
  assert attr(nav, "label") == Some("Workspace")
  assert attr(active, "selected") == Some("true")
  let assert Handle(_, "click", False, open) = base(active)
  assert open("") == #(2, False)
  assert attr(disabled, "selected") == Some("false")
  assert attr(disabled, "tab_index") == Some("-1")
  let assert Row(_) = base(disabled)
  Nil
}
