import gleam/list
import gleam/option.{None, Some}
import gleam/string
import glui
import glui/markdown as md
import glui_shadcn/markdown as render

pub fn run() {
  let blocks =
    md.Document([
      md.Heading(3, [md.Text("Read "), md.Strong([md.Text("this")])]),
      md.Quote([md.Paragraph([md.Text("quoted")])]),
      md.Fence("gleam", [md.Text("let x = 1\n")]),
      md.Items(Some(4), [
        md.Item([
          md.Text("first"),
          md.Items(None, [md.Item([md.Text("nested")])]),
        ]),
        md.Item([md.Text("second")]),
      ]),
      md.Table([
        md.Row(True, [md.Cell([md.Text("Name")])]),
        md.Row(False, [md.Cell([md.Text("Ada")])]),
      ]),
    ])
  let attrs = copy(render.view(blocks))
  assert values(attrs, "role") == ["heading", "blockquote", "code", "table"]
  assert values(attrs, "a11y_level") == ["3"]
  assert list.contains(attrs, #("label", "Read this"))
  assert values(attrs, "text")
    == [
      "Read this", "quoted", "gleam", "let x = 1", "4.", "first", "•", "nested",
      "5.", "second", "Name", "Ada",
    ]
  let doc =
    md.Document([
      md.Paragraph([md.Strong([md.Text("ab")]), md.Strong([md.Text("cd")])]),
    ])
  let attrs = copy(render.view(doc))
  assert list.contains(attrs, #("spans", "v1;4,b"))
  assert list.contains(attrs, #("selectable", "true"))
  let links =
    md.Document([
      md.Paragraph([
        md.Link("https://example.org", [md.Text("visit")]),
        md.Link("", [md.Text("inert")]),
        md.Link("javascript:x", [md.Text("unsafe")]),
        md.Image([md.Text("alt")]),
      ]),
    ])
  assert clicks(render.view(links)) == []
  let opts =
    render.Options(
      ..render.options(),
      selectable: False,
      on_link: Some(fn(url) { url }),
    )
  let rendered = render.view_with(links, opts)
  assert clicks(rendered) == ["https://example.org"]
  let attrs = copy(rendered)
  assert list.contains(attrs, #("role", "link"))
  assert list.contains(attrs, #("selectable", "false"))
  assert list.contains(attrs, #("text", "inertunsafealt"))
  let huge =
    string.repeat("€", 24_000) <> "a" <> string.repeat("\u{301}", 26_000)
  let styled =
    list.repeat([md.Strong([md.Text("a")]), md.Emphasis([md.Text("b")])], 160)
    |> list.flatten
  let nodes =
    render.view(
      md.Document([md.Paragraph(styled), md.Paragraph([md.Text(huge)])]),
    )
    |> copy
  let spans = values(nodes, "spans")
  let texts = values(nodes, "text")
  assert string.concat(texts) == string.repeat("ab", 160) <> huge
  assert list.length(spans) >= 4
  let assert Ok(chunks) = list.strict_zip(spans, texts)
  list.each(chunks, fn(pair) {
    assert list.length(string.split(pair.0, ";")) - 1 < 256
    assert string.code_unit_size(pair.0) < 32_768
    assert string.code_unit_size(pair.1) < 65_536
  })
}

fn values(attrs, key) {
  list.filter_map(attrs, fn(pair) {
    case pair {
      #(name, value) if name == key -> Ok(value)
      _ -> Error(Nil)
    }
  })
}

fn clicks(node: glui.Node(String)) {
  case node {
    glui.OnClick(_, url) -> [url]
    glui.Styled(child, _)
    | glui.Decorated(child, _)
    | glui.Handle(child, _, _, _) -> clicks(child)
    glui.Column(children) | glui.Row(children) ->
      list.flat_map(children, clicks)
    _ -> []
  }
}

fn copy(node: glui.Node(msg)) -> List(#(String, String)) {
  case node {
    glui.Text(value) -> [#("text", value)]
    glui.Button(value) -> [#("button", value)]
    glui.Input(_, _, _, _) -> []
    glui.Decorated(child, glui.Attribute(key, value)) -> [
      #(key, value),
      ..copy(child)
    ]
    glui.Styled(child, _)
    | glui.WithLifecycle(child, _)
    | glui.OnClick(child, _)
    | glui.Handle(child, _, _, _) -> copy(child)
    glui.Column(children) | glui.Row(children) -> list.flat_map(children, copy)
    glui.Keyed(items) -> list.flat_map(items, fn(item) { copy(item.1()) })
    glui.Surface(_, _, _) -> []
  }
}
