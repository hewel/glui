import gleam/int
import glui
import glui/style as s
import glui_shadcn/badge
import glui_shadcn/button
import glui_shadcn/card
import glui_shadcn/layout.{column, grid, row, spacer}
import glui_shadcn/progress
import glui_shadcn/separator.{separator}
import glui_shadcn/skeleton
import glui_shadcn/toast
import glui_shadcn/tokens as t
import glui_shadcn/typography.{
  blockquote, code, heading, lead, muted, small, text,
}
import showcase/state.{Progress}

fn example(name, variant, size) {
  button.button_with(
    button.Config(
      "button-" <> name,
      variant,
      button.DefaultSize(size),
      False,
      state.notify("button", name <> " button pressed", toast.Default),
      [glui.text(name)],
    ),
    button.styles(),
  )
}

fn strip(children) {
  row(children) |> glui.style([s.gap(3), s.wrap()])
}

fn tag(name, variant) {
  badge.badge_with(variant, name, badge.styles())
}

pub fn view(value: Int) {
  column([
    heading(3, "Buttons"),
    strip([
      example("Default", button.Default, t.Md),
      example("Secondary", button.Secondary, t.Md),
      example("Destructive", button.Destructive, t.Md),
      example("Outline", button.Outline, t.Md),
      example("Ghost", button.Ghost, t.Md),
      example("Link", button.Link, t.Md),
    ]),
    strip([
      example("Extra small", button.Outline, t.Xs),
      example("Small", button.Outline, t.Sm),
      example("Medium", button.Outline, t.Md),
      example("Large", button.Outline, t.Lg),
      button.icon_button(
        "check",
        "check",
        "Confirm",
        button.Secondary,
        False,
        state.notify("check", "Confirmed", toast.Success),
      ),
    ]),
    heading(3, "Badges"),
    strip([
      tag("Default", badge.Default),
      tag("Secondary", badge.Secondary),
      tag("Destructive", badge.Destructive),
      tag("Outline", badge.Outline),
      tag("Success", badge.Success),
      tag("Warning", badge.Warning),
    ]),
    separator(),
    grid(2, [
      card.card([
        card.header([
          card.title("Progress"),
          card.description("Adjust the value in steps of 10%."),
        ]),
        card.content([progress.progress(value, 100, "Completion")]),
        card.footer([
          small(int.to_string(value) <> "%"),
          spacer(),
          button.button_group([
            button.outline("−", Progress(value - 10))
              |> glui.id("decrease")
              |> glui.label("Decrease"),
            button.outline("+", Progress(value + 10))
              |> glui.id("increase")
              |> glui.label("Increase"),
          ]),
        ]),
      ]),
      column([
        heading(3, "Skeleton"),
        muted("Profile placeholder"),
        row([
          skeleton.circle(44),
          column([skeleton.line(80), skeleton.line(55)])
            |> glui.style([s.gap(2), s.grow()]),
        ])
          |> glui.style([s.gap(4)]),
        skeleton.line(95),
        skeleton.line(70),
      ])
        |> glui.style([s.gap(3), s.p(4)]),
    ])
      |> glui.style([s.gap(6), s.at_max_width(850, [s.grid(1)])]),
    separator(),
    heading(2, "Typography"),
    grid(2, [
      column([
        heading(1, "Page title"),
        heading(2, "Section heading"),
        heading(3, "Subheading"),
        heading(4, "Group label"),
      ])
        |> glui.style([s.gap(3)]),
      column([
        lead("Lead paragraph"),
        text("Body text for longer passages."),
        muted("Supporting text"),
        small("Small print"),
        code("heading(2, \"Typography\")"),
        blockquote("A short quotation."),
      ])
        |> glui.style([s.gap(3)]),
    ])
      |> glui.style([s.gap(6), s.at_max_width(850, [s.grid(1)])]),
  ])
  |> glui.style([s.gap(5)])
}
