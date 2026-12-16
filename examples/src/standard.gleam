import gleam/bit_array
import gleam/dict
import gleam/float
import gleam/int
import gleam/io
import gleam/list
import gleam/option.{None, Some}
import gleam/result
import gleam/set
import gleam/string
import glui/style as s
import glui
import glui/iterator
import glui/json
import lui_theme

pub const window = #("Glui · Standard library", 680, 520)

pub type Model {
  Model(lines: List(String), runs: Int)
}

pub type Msg {
  RunAgain
}

/// Run with the official compiler (`gleam run -m standard` from the app
/// directory). The native build displays exactly these same report lines.
pub fn main() -> Nil {
  list.each(report(), io.println)
}

pub fn report() -> List(String) {
  [
    line("List: sort, map, fold, zip", list_checks()),
    line("Dict: structural keys, persistence, callbacks", dict_checks()),
    line("Set: duplicates, difference, intersection", set_checks()),
    line("String: graphemes, codepoints, split, trim", string_checks()),
    line("Int and Float: strict parsing, arithmetic, rounding", number_checks()),
    line("Bitwise and BitArray: shifts, partial bytes, UTF-8", bit_checks()),
    line("Result and Option: success, fallback, short-circuit", result_checks()),
    line("Iterator: lazy, bounded, reusable", iterator_checks()),
  ]
}

pub fn init() -> Model {
  run(1)
}

pub fn update(model: Model, message: Msg) -> Model {
  case message {
    RunAgain -> run(model.runs + 1)
  }
}

pub fn view(model: Model) -> glui.Node(Msg) {
  glui.column([
    glui.column([
      glui.row([
        glui.text("Standard library probe")
          |> glui.style([
            s.text_px(20),
            s.weight(600),
            s.tracking(-15),
            s.text_color(lui_theme.ink_dark_fg),
          ]),
        glui.text("Runs: " <> int.to_string(model.runs))
          |> glui.attr("font", "monospace")
          |> glui.style([
            s.px(3),
            s.py(1),
            s.rounded_px(4),
            s.text_px(12),
            s.weight(500),
            s.tabular_nums(),
            s.bg(lui_theme.elevated_dark),
            s.border_rgba(1, 255, 255, 255, 28),
            s.text_color(lui_theme.muted_dark),
          ]),
      ])
        |> glui.style([s.w_percent(100), s.between(), s.items_center()]),
      glui.column(
        list.map(model.lines, fn(entry) {
          glui.text(entry)
          |> glui.attr("font", "monospace")
          |> glui.style([
            s.text_px(13),
            s.align_left(),
            s.text_color(lui_theme.ink_dark_fg),
          ])
        }),
      )
        |> glui.style([
          s.w_percent(100),
          s.p(4),
          s.gap(2),
          s.items_start(),
          s.rounded_px(8),
          s.corners_continuous(),
          s.bg(lui_theme.code_bg),
          s.border_rgba(1, 255, 255, 255, 24),
        ]),
      glui.button("Run again")
        |> glui.on_click(RunAgain)
        |> glui.style([
          s.h(9),
          s.px(4),
          s.rounded_px(6),
          s.text_px(13),
          s.weight(600),
          s.text_color(lui_theme.bg_dark),
          s.bg(lui_theme.ink_dark_fg),
          s.hover([s.bg(0xffffff)]),
        ]),
    ])
      |> glui.style([
        s.w_percent(100),
        s.p(6),
        s.gap(4),
        s.items_start(),
        s.rounded_px(8),
        s.corners_continuous(),
        s.bg(lui_theme.panel_dark),
        s.border_rgba(1, 255, 255, 255, 24),
      ]),
  ])
  |> glui.style([
    s.w_percent(100),
    s.h_percent(100),
    s.p(6),
    s.bg(lui_theme.bg_dark),
    s.text_color(lui_theme.ink_dark_fg),
  ])
}

fn run(runs: Int) -> Model {
  Model(
    list.append(report(), [
      line("JSON: escaping, round-trip, errors", json_checks()),
    ]),
    runs,
  )
}

fn line(name: String, passed: Bool) -> String {
  case passed {
    True -> name <> " — PASS"
    False -> name <> " — FAIL"
  }
}

fn list_checks() -> Bool {
  let ordered = list.sort([3, -2, 1, 3], int.compare)
  let doubled = list.map(ordered, int.multiply(_, 2))
  ordered == [-2, 1, 3, 3]
  && list.fold(doubled, 0, int.add) == 10
  && list.zip(doubled, ["first", "second"]) == [#(-4, "first"), #(2, "second")]
  && list.take(ordered, 0) == []
  && list.first([]) == Error(Nil)
  && list.flatten([[1, 2], [], [3]]) == [1, 2, 3]
}

fn dict_checks() -> Bool {
  let first = #("items", [1, 2])
  let same_key = #("items", list.reverse([2, 1]))
  let other = #("empty", [])
  let original = dict.from_list([#(first, 3), #(other, 4), #(first, 5)])
  let updated = dict.insert(original, same_key, 9)
  let combined =
    dict.combine(updated, dict.from_list([#(same_key, 2)]), int.subtract)
  let mapped =
    dict.map_values(combined, fn(key, value) { list.length(key.1) + value })
  dict.get(original, same_key) == Ok(5)
  && dict.get(updated, first) == Ok(9)
  && dict.get(dict.delete(updated, same_key), first) == Error(Nil)
  && dict.fold(mapped, 0, fn(acc, _, value) { acc + value }) == 13
  && updated == dict.from_list([#(other, 4), #(first, 9)])
  && dict.take(updated, [same_key]) == dict.from_list([#(first, 9)])
  && dict.get(dict.merge(original, updated), same_key) == Ok(9)
  && dict.get(
    dict.from_list([#(original, 17)]),
    dict.from_list([
      #(other, 4),
      #(first, 5),
    ]),
  )
  == Ok(17)
}

fn set_checks() -> Bool {
  let first = set.from_list([3, 1, 3, 2])
  let second = set.from_list([4, 2])
  set.size(first) == 3
  && set.intersection(first, second) == set.from_list([2])
  && set.difference(first, second) == set.from_list([1, 3])
  && set.union(first, second) == set.from_list([4, 3, 2, 1])
  && set.is_disjoint(first, set.new())
}

fn string_checks() -> Bool {
  let accent = "e\u{0301}"
  let decorated = "a👩‍💻" <> accent
  string.length(decorated) == 3
  && string.slice(decorated, -2, 1) == "👩‍💻"
  && string.reverse(decorated) == accent <> "👩‍💻a"
  && string.split(decorated, "") == ["a", "👩‍💻", accent]
  && string.split_once("a/b/c", "/") == Ok(#("a", "b/c"))
  && string.from_utf_codepoints(string.to_utf_codepoints(decorated))
  == decorated
  && string.replace("aa--bb--", "--", "/") == "aa/bb/"
  && string.trim("\n  雪\t") == "雪"
  && string.drop_start(decorated, 2) == accent
}

fn number_checks() -> Bool {
  int.parse("+42") == Ok(42)
  && int.parse("42 ") == Error(Nil)
  && int.base_parse("-2a", 16) == Ok(-42)
  && int.to_base16(-42) == "-2A"
  && int.floor_divide(-7, 3) == Ok(-3)
  && int.modulo(-7, 3) == Ok(2)
  && 5 / 0 == 0
  && float.parse("-1.25e2") == Ok(-125.0)
  && float.parse("15") == Error(Nil)
  && float.to_string(2.0) == "2.0"
  && float.round(-2.5) == -3
  && float.to_precision(2.434, 2) == 2.43
  && float.square_root(-1.0) == Error(Nil)
  && 8.0 /. 0.0 == 0.0
}

fn bit_checks() -> Bool {
  let bytes = <<16, 32, 48>>
  let partial = <<5:size(3)>>
  int.bitwise_shift_left(1, 40) == 1_099_511_627_776
  && int.bitwise_shift_right(-16, 2) == -4
  && int.bitwise_shift_left(8, -1) == 4
  && int.bitwise_exclusive_or(10, 12) == 6
  && int.bitwise_and(int.bitwise_not(0), int.bitwise_or(1, 2)) == 3
  && bit_array.bit_size(partial) == 3
  && bit_array.byte_size(partial) == 1
  && bit_array.base16_encode(partial) == "A0"
  && bit_array.base64_decode(bit_array.base64_encode(bytes, False)) == Ok(bytes)
  && bit_array.slice(bytes, 3, -2) == Ok(<<32, 48>>)
  && bit_array.to_string(bit_array.from_string("雪")) == Ok("雪")
  && bit_array.to_string(<<0xff>>) == Error(Nil)
  && bit_array.concat([partial, <<0:size(5)>>]) == <<0xa0>>
}

fn result_checks() -> Bool {
  let failed: Result(Int, String) = Error("first")
  result.map(Ok(4), int.add(_, 1)) == Ok(5)
  && result.all([Ok(1), failed, Error("second")]) == Error("first")
  && result.lazy_unwrap(Ok(7), fn() { panic as "unneeded result fallback" }) == 7
  && option.all([Some(1), None]) == None
  && option.to_result(option.map(Some(3), int.multiply(_, 2)), "missing")
  == Ok(6)
  && option.lazy_unwrap(None, fn() { 9 }) == 9
}

fn iterator_checks() -> Bool {
  let stream = iterator.unfold(0, fn(i) { Some(#(i, i + 1)) })
  let bounded =
    stream
    |> iterator.filter(fn(i) { int.is_even(i) })
    |> iterator.map(int.multiply(_, 3))
    |> iterator.take(4)
  let unused =
    iterator.unfold(0, fn(_) { panic as "iterator pulled after take(0)" })
  iterator.to_list(bounded) == [0, 6, 12, 18]
  && iterator.fold(bounded, 0, int.add) == 36
  && iterator.to_list(iterator.take(unused, 0)) == []
  && iterator.to_list(iterator.from_list([2, 1])) == [2, 1]
}

fn json_checks() -> Bool {
  let object =
    json.Object([
      #("z", json.Int(1)),
      #("quote", json.String("雪\"\n")),
      #(
        "a",
        json.Array([json.Null, json.Bool(True), json.Int(4), json.Float(1.25)]),
      ),
      #("z", json.Int(2)),
    ])
  let encoded = json.encode(object)
  let decoded = json.parse(encoded)
  encoded == "{\"a\":[null,true,4,1.25],\"quote\":\"雪\\\"\\n\",\"z\":2}"
  && result.map(decoded, fn(value) { json.get(value, "z") })
  == Ok(Ok(json.Int(2)))
  && result.map(decoded, json.encode) == Ok(encoded)
  && json.get(object, "missing") == Error(Nil)
  && json.as_int(json.Float(2.0)) == Error(Nil)
  && json.parse("\"\\ud83d\\udcbb\"") == Ok(json.String("💻"))
  && json.parse("9223372036854775807")
  == Ok(json.Int(9_223_372_036_854_775_807))
  && result.is_error(json.parse("9223372036854775808"))
  && json.parse("{\"$serde_json::private::Number\":42}")
  == Ok(json.Object([#("$serde_json::private::Number", json.Int(42))]))
  && result.is_error(json.parse("{\"x\":1,}"))
  && result.is_error(json.parse("true false"))
}
