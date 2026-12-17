import gleam/list
import glui.{Attribute, Column, Decorated, Handle, Row, Styled, Text}
import glui/motion as m
import glui/style as s
import glui_shadcn/badge
import glui_shadcn/button as b
import glui_shadcn/card
import glui_shadcn/internal/control
import glui_shadcn/label
import glui_shadcn/layout
import glui_shadcn/separator as sep
import glui_shadcn/tokens as t
import glui_shadcn/typography as typeface

pub fn run() {
  buttons()
  badges()
  cards()
  labels()
  separators()
  headings()
  let assert Styled(_, column) = layout.column([Text("Body")])
  assert list.contains(column, s.stretch())
  assert list.contains(column, s.start())
  let assert Styled(_, text) = typeface.text("Body")
  assert list.contains(text, s.align_left())
  assert list.contains(text, s.text_wrap())
  let assert Styled(_, container) = layout.container(513, [Text("Body")])
  assert list.contains(container, s.w_percent(100))
  assert list.contains(container, s.Property("max_width", 513, 0, 0, 0))
}

pub fn assert_corners(node: glui.Node(msg), expected: List(s.Style)) {
  case node {
    glui.WithLifecycle(child, _)
    | Decorated(child, _)
    | Handle(child, _, _, _) -> assert_corners(child, expected)
    Styled(_, styles) -> {
      let shapes = [s.corners_continuous(), s.corners_round()]
      assert list.filter(styles, list.contains(shapes, _)) == expected
    }
    _ -> panic as "Expected a styled component"
  }
}

fn buttons() {
  let config =
    b.Config("save", b.Default, b.DefaultSize(t.Md), False, 42, [Text("Save")])
  assert t.feedback == m.Tween(100, m.EaseOut)
  assert t.enter == m.Tween(200, m.CubicBezier(0.16, 1.0, 0.3, 1.0))
  assert t.exit == m.Tween(150, m.EaseOut)
  assert t.toggle == m.Spring(200)
  assert t.press == m.Spring(180)
  let assert Styled(_, default_btn) = b.button_with(config, b.styles())
  assert list.contains(default_btn, control.feedback())
  assert list.contains(default_btn, s.transition(m.Scale, over: t.press))
  assert list.contains(default_btn, s.active([s.scale(97)]))
  let assert Styled(_, animated) = b.button_with(config, b.motion_styles())
  assert list.contains(animated, control.feedback())
  assert list.contains(animated, s.transition(m.Scale, over: t.press))
  assert list.contains(animated, s.active([s.scale(96)]))
  let variants = [
    #(b.Default, t.bg(t.Primary)),
    #(b.Secondary, t.bg(t.Secondary)),
    #(b.Destructive, t.text(t.Destructive)),
    #(b.Outline, t.inner_border(t.Input)),
    #(b.Ghost, t.text(t.Foreground)),
    #(b.Link, t.text(t.Primary)),
  ]
  list.each(variants, fn(pair) {
    let #(variant, color) = pair
    list.each([t.Xs, t.Sm, t.Md, t.Lg], fn(size) {
      let normal =
        b.Config(..config, variant: variant, size: b.DefaultSize(size))
      let assert Styled(Handle(_, "click", False, press), root) =
        b.button_with(normal, b.styles())
      assert press("") == #(42, False)
      assert list.contains(root, color)
      assert list.contains(root, s.h_px(t.control_height(size)))
      let assert Styled(_, square) =
        b.button_with(b.Config(..normal, size: b.IconSize(size)), b.styles())
      assert list.contains(square, s.w_px(t.control_height(size)))
      assert list.contains(square, s.h_px(t.control_height(size)))
    })
  })
  let override = s.disabled([t.bg(t.WarningSurface)])
  let slots = b.Styles([s.h_px(50), override, s.corners_round()], [s.bold()])
  let assert Styled(
    Decorated(
      Decorated(
        Decorated(
          Decorated(
            Decorated(
              Row([Styled(Text("Save"), label)]),
              Attribute("role", "button"),
            ),
            Attribute("disabled", "true"),
          ),
          Attribute("id", "save"),
        ),
        Attribute("label", "Save"),
      ),
      Attribute("tab_index", "-1"),
    ),
    root,
  ) = b.button_with(b.Config(..config, disabled: True), slots)
  assert label == [s.bold()]
  let ordered = [
    t.rounded(t.RadiusMd),
    s.corners_continuous(),
    t.bg(t.Primary),
    s.h_px(40),
    s.hover([t.bg(t.PrimaryHover)]),
    t.focus_visible(),
    control.disabled(),
    s.h_px(50),
    override,
    s.corners_round(),
  ]
  assert list.filter(root, list.contains(ordered, _)) == ordered
  let assert Decorated(
    Styled(Handle(_, "click", False, click), _),
    Attribute("label", "Close"),
  ) = b.icon_button("close", "x", "Close", b.Ghost, False, 5)
  assert click("") == #(5, False)
  let assert Styled(
    Decorated(
      Row([Styled(_, left), Styled(_, right)]),
      Attribute("role", "group"),
    ),
    group,
  ) = b.button_group([b.outline("One", 1), b.outline("Two", 2)])
  assert list.contains(group, s.gap(0))
  assert list.contains(left, s.rounded_left(t.radius_px(t.RadiusMd)))
  assert list.contains(right, s.border_left(0, 0))
  assert list.contains(right, s.inner_border_left(0, 0))
  assert_corners(b.button("Go", 3), [s.corners_continuous()])
  let assert Styled(glui.OnClick(glui.Button("Go"), 3), _) = b.button("Go", 3)
  let assert Styled(_, destructive_root) = b.destructive("Delete", 4)
  assert list.contains(
    destructive_root,
    s.hover([t.inner_border(t.Destructive)]),
  )
  Nil
}

fn badges() {
  let variants = [
    #(badge.Default, t.bg(t.Primary)),
    #(badge.Secondary, t.bg(t.Secondary)),
    #(badge.Destructive, t.text(t.Destructive)),
    #(badge.Outline, t.inner_border(t.Border)),
    #(badge.Success, t.text(t.SuccessInk)),
    #(badge.Warning, t.text(t.WarningInk)),
  ]
  let slots = badge.Styles([s.h_px(30)], [s.bold()])
  list.each(variants, fn(pair) {
    let #(variant, paint) = pair
    let assert Styled(Row([Styled(Text("State"), label)]), root) =
      badge.badge_with(variant, "State", slots)
    assert list.contains(root, paint)
    assert !list.contains(root, s.corners_continuous())
    assert list.last(root) == Ok(s.h_px(30))
    assert label == [s.bold()]
  })
  let assert Styled(Row([Column([]), Styled(Text("New"), _)]), _) =
    badge.badge_content(badge.Success, [Column([]), Text("New")], slots)
  Nil
}

fn cards() {
  let slots = card.Styles(..card.styles(), title: [s.bold()], footer: [s.end()])
  let node =
    card.card([
      card.header([
        card.title_with("Account", slots),
        card.description("Settings"),
      ]),
      card.content([Text("Profile")]),
      card.footer_with([Text("Done")], slots),
    ])
  let assert Styled(
    Column([
      Styled(
        Column([
          Styled(Text("Account"), title),
          Styled(Text("Settings"), description),
        ]),
        _,
      ),
      Styled(Column([Text("Profile")]), _),
      Styled(Row([Text("Done")]), footer),
    ]),
    root,
  ) = node
  assert list.contains(root, t.bg(t.Card))
  assert_corners(node, [s.corners_continuous()])
  assert_corners(
    card.card_with([], card.Styles(..slots, root: [s.corners_round()])),
    [s.corners_continuous(), s.corners_round()],
  )
  assert list.last(title) == Ok(s.bold())
  assert list.contains(description, t.text(t.MutedForeground))
  assert list.last(footer) == Ok(s.end())
}

fn labels() {
  let assert Styled(
    Decorated(
      Decorated(
        Decorated(
          Decorated(Text("Email *"), Attribute("label", "Email, required")),
          Attribute("id", "email-label"),
        ),
        Attribute("role", "label"),
      ),
      Attribute("disabled", "true"),
    ),
    root,
  ) = label.label_with("email-label", "Email", True, True, label.styles())
  assert list.contains(root, s.disabled([t.text(t.DisabledInk)]))
  let assert Styled(
    Decorated(
      Decorated(Text("Email"), Attribute("role", "label")),
      Attribute("disabled", "false"),
    ),
    _,
  ) = label.label("Email")
  Nil
}

fn separators() {
  let assert Styled(Decorated(_, Attribute("role", "separator")), horizontal) =
    sep.separator()
  assert list.contains(horizontal, s.w_percent(100))
  assert list.contains(horizontal, s.h_px(1))
  let assert Styled(Decorated(_, Attribute("role", "separator")), vertical) =
    sep.vertical()
  assert list.contains(vertical, s.h_percent(100))
  assert list.contains(vertical, s.w_px(1))
  let assert Styled(
    Decorated(Row([]), Attribute("a11y_hidden", "true")),
    custom,
  ) = sep.separator_with(sep.Vertical, True, sep.Styles([s.w_px(2)]))
  assert list.last(custom) == Ok(s.w_px(2))
}

fn headings() {
  list.each(
    [
      #(0, "1", 36),
      #(1, "1", 36),
      #(2, "2", 30),
      #(3, "3", 24),
      #(4, "4", 20),
      #(5, "5", 20),
      #(7, "6", 20),
    ],
    fn(item) {
      let #(level, expected, size) = item
      let assert Styled(
        Decorated(
          Decorated(
            Decorated(Text("Title"), Attribute("role", "heading")),
            Attribute("a11y_level", actual),
          ),
          _,
        ),
        root,
      ) = typeface.heading(level, "Title")
      assert actual == expected
      assert list.contains(root, s.text_px(size))
    },
  )
}
