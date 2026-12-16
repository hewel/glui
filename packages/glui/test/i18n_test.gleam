import gleam/list
import gleam/option.{None, Some}
import gleam/string
import glui
import glui/i18n as i
import glui/internal/sub

pub fn run() {
  locales()
  lookup()
  plurals()
  numbers()
  catalogs()
  translation()
}

fn loc(tag) {
  let assert Ok(value) = i.parse(tag)
  value
}

fn locales() {
  let assert sub.Platform("locale", receive) =
    i.system_locale(fn(value) { value })
  assert receive("ar_EG.UTF-8") == loc("ar-EG")
  assert receive("und-US") == i.en()
  assert receive("bad!") == i.en()
  let value = loc("ZH-hANT-tw-1901-ABCDE-T-EN-us-U-ca-gregory-NU-LATN-X-a-BC")
  assert i.tag(value)
    == "zh-Hant-TW-1901-abcde-t-en-us-u-ca-gregory-nu-latn-x-a-bc"
  assert i.language(value) == "zh"
  assert i.script(value) == Some("Hant")
  assert i.region(value) == Some("TW")
  assert i.variants(value) == ["1901", "abcde"]
  assert i.extension(value, "T") == Some(["en", "us"])
  assert i.numbering_system(value) == Some("latn")
  assert i.region(loc("es-419")) == Some("419")
  assert i.script(loc("ar-1234")) == None
  assert i.variants(loc("ar-1234")) == ["1234"]
  assert i.tag(loc("abcde-123")) == "abcde-123"
  assert i.parse("") == Error(i.EmptyTag)
  list.each(
    [
      " en",
      "en-",
      "en--US",
      "en_US",
      "en_US.UTF-8",
      "en.UTF-8",
      "a",
      "abcd",
      "abcdefghi",
      "éé",
      "Ka",
      "en-US-GB",
      "en-a12b",
      "en-abcde-ABCDE",
      "en-u",
      "en-t-u-nu",
      "en-u-ca-U-nu",
      "en-x",
      "en-x-123456789",
      "en-12",
      "ar-١٢٣",
    ],
    fn(tag) {
      let assert Error(_) = i.parse(tag)
    },
  )
  assert i.from_host(" fr_CA.UTF-8@euro:en_US ") == Ok(loc("fr-CA"))
  assert i.from_host("fr_CA:en_US") == Ok(loc("fr-CA"))
  list.each(["", " C ", "C.UTF-8", "POSIX"], fn(s) {
    assert i.from_host(s) == Error(i.EmptyTag)
  })
  assert i.from_host_list("LANGUAGE=fr_CA:C:de_DE:_:en_US")
    == [loc("fr-CA"), loc("de-DE"), loc("en-US")]
  list.each(
    [
      "und-Arab",
      "az-Arab",
      "und-Hebr",
      "en-Thaa",
      "en-Nkoo",
      "en-Adlm",
      "en-Syrc",
      "ar",
      "fa",
      "he",
      "iw",
      "ur",
      "ps",
      "dv",
      "yi",
      "ckb",
      "sd",
      "ug",
    ],
    fn(tag) {
      assert i.direction(loc(tag)) == i.RightToLeft
    },
  )
  assert i.direction(loc("ar-Latn")) == i.LeftToRight
  let node = glui.text("a")
  assert i.with_direction(node, i.Auto) == glui.attr(node, "direction", "auto")
  assert i.with_locale(node, i.en())
    == node |> glui.attr("locale", "en") |> glui.attr("direction", "ltr")
}

fn lookup() {
  let chain = fn(tag) { list.map(i.fallbacks(loc(tag)), i.tag) }
  assert chain("zh-Hant-TW-1901-abcde-u-nu-latn-x-a")
    == [
      "zh-Hant-TW-1901-abcde",
      "zh-Hant-TW-1901",
      "zh-Hant-TW",
      "zh-Hant",
      "zh",
    ]
  list.each(["zh-TW", "zh-HK", "zh-MO"], fn(tag) {
    assert chain(tag) == [tag, "zh-Hant", "zh"]
  })
  list.each(["zh-CN", "zh-SG"], fn(tag) {
    assert chain(tag) == [tag, "zh-Hans", "zh"]
  })
  assert chain("zh-Hans-TW") == ["zh-Hans-TW", "zh-Hans", "zh"]
  assert i.negotiate([loc("pt-BR")], [loc("pt-PT")]) == None
  assert i.negotiate([loc("zh-HK"), i.en()], [i.en(), loc("zh"), loc("zh-Hant")])
    == Some(loc("zh-Hant"))
  let supported = loc("ar-EG-u-nu-arab")
  assert i.negotiate([loc("ar-EG-u-nu-latn")], [loc("ar"), supported])
    == Some(supported)
}

fn plurals() {
  let card = fn(tag, counts) {
    list.map(counts, i.plural_cardinal(loc(tag), _))
  }
  let ord = fn(tag, counts) { list.map(counts, i.plural_ordinal(loc(tag), _)) }
  list.each(["zh", "ja", "ko", "vi", "id", "th", "ms"], fn(tag) {
    assert card(tag, [1]) == [i.Other]
  })
  list.each(
    ["tr", "en", "de", "nl", "sv", "da", "nb", "nn", "fi", "el", "he"],
    fn(tag) {
      assert card(tag, [0, -1, 2]) == [i.Other, i.One, i.Other]
    },
  )
  assert card("ar", [0, -1, 2, 3, 10, 11, 99, 100, 102, -103])
    == [
      i.Zero,
      i.One,
      i.Two,
      i.Few,
      i.Few,
      i.Many,
      i.Many,
      i.Other,
      i.Other,
      i.Few,
    ]
  list.each(["ru", "uk", "be"], fn(tag) {
    assert card(tag, [1, -11, 12, 14, 21, -24, 25, -9_223_372_036_854_775_808])
      == [i.One, i.Many, i.Many, i.Many, i.One, i.Few, i.Many, i.Many]
  })
  assert card("pl", [-1, 2, 14, 21, 24])
    == [i.One, i.Few, i.Many, i.Many, i.Few]
  list.each(["cs", "sk"], fn(tag) {
    assert card(tag, [1, -2, 4, 22]) == [i.One, i.Few, i.Few, i.Other]
  })
  list.each(["pt", "pt-BR", "fr"], fn(tag) {
    assert card(tag, [0, 1, 2, -1_000_000]) == [i.One, i.One, i.Other, i.Many]
  })
  list.each(["pt-PT", "es", "it", "ca"], fn(tag) {
    assert card(tag, [0, -1, 2, 2_000_000]) == [i.Other, i.One, i.Other, i.Many]
  })
  list.each(["fa", "hi"], fn(tag) {
    assert card(tag, [0, 1, 1_000_000]) == [i.One, i.One, i.Other]
  })
  assert card("ro", [0, 1, 19, 20, 101, 102])
    == [i.Few, i.One, i.Few, i.Other, i.Other, i.Few]
  assert ord("en", [1, 2, 3, 11, 12, -13, 21, 102, 103])
    == [i.One, i.Two, i.Few, i.Other, i.Other, i.Other, i.One, i.Two, i.Few]
  assert ord("fr", [-1, 2]) == [i.One, i.Other]
  assert ord("it", [8, 11, -80, 800, 81])
    == [i.Many, i.Many, i.Many, i.Many, i.Other]
  assert ord("sv", [11, 12, 21, -22]) == [i.Other, i.Other, i.One, i.One]
  assert ord("uk", [13, 23]) == [i.Other, i.Few]
  assert ord("hi", [1, -2, 3, 4, 5, 6])
    == [i.One, i.Two, i.Two, i.Few, i.Other, i.Many]
  list.each(["zh", "ja", "ko", "de", "es", "pt", "ru", "ar", "pl"], fn(tag) {
    assert ord(tag, [1]) == [i.Other]
  })
}

fn numbers() {
  list.each(["hi", "en-IN"], fn(tag) {
    assert i.format_int(loc(tag), 1_234_567) == "12,34,567"
  })
  assert i.format_int(i.en(), -9_223_372_036_854_775_808)
    == "-9,223,372,036,854,775,808"
  list.each(
    ["ar-DZ", "ar-MA", "ar-TN", "ar-LY", "ar-EG-u-nu-latn", "fa-u-nu-latn"],
    fn(tag) {
      assert i.format_decimal(loc(tag), "1234.00") == "1,234.00"
    },
  )
  list.each(["ar", "ar-EG", "ar-MA-u-nu-arab", "fa-u-nu-arab"], fn(tag) {
    assert i.format_decimal(loc(tag), "-1234.50") == "-١٬٢٣٤٫٥٠"
  })
  assert i.format_int(loc("fa"), 1234) == "۱٬۲۳۴"
  assert i.format_decimal(loc("ar-u-nu-arabext"), "-0.10") == "-۰٫۱۰"
  assert i.format_decimal(loc("fr"), "1234.00") == "1\u{202F}234,00"
  list.each(["ru", "uk", "be", "pl", "cs", "sk", "fi", "sv"], fn(tag) {
    assert i.format_decimal(loc(tag), "1234.00") == "1\u{00A0}234,00"
  })
  list.each(["de", "es", "it", "pt", "nl", "id", "tr", "vi"], fn(tag) {
    assert i.format_decimal(loc(tag), "1234.00") == "1.234,00"
  })
  list.each(
    ["", "-", ".5", "1.", "1..0", "1.2.3", "--1", " 1", "1e3", "+1", "12,34"],
    fn(s) {
      assert i.format_decimal(loc("ar"), s) == s
    },
  )
}

fn catalogs() {
  let en = i.en()
  let entry = #("a", i.Pattern("OK"))
  assert i.catalog(en, [entry, entry]) == Error(i.DuplicateKey("a"))
  list.each(["{", "}", "{}", "a {x{y}", "{ }", "{{}"], fn(s) {
    let assert Error(i.InvalidPattern("a", _)) =
      i.catalog(en, [#("a", i.Pattern(s))])
  })
  let wrap = fn(m) { i.SelectMessage("x", [], m) }
  let eight =
    list.fold(list.repeat(Nil, 8), i.Pattern("ok"), fn(m, _) { wrap(m) })
  let assert Ok(nested) = i.catalog(en, [#("x", eight)])
  assert i.text(i.with_overlay(i.default(), nested), "x", [
      #("x", i.Select("a")),
    ])
    == "ok"
  assert i.catalog(en, [#("x", wrap(eight))]) == Error(i.NestingTooDeep("x"))
  let deep =
    "{\"x\":"
    <> string.repeat("{\"ordinal\":\"n\",\"other\":", 9)
    <> "\"end\""
    <> string.repeat("}", 10)
  assert i.from_json(en, deep) == Error(i.NestingTooDeep("x"))
  list.each(["[]", "null", "{"], fn(s) {
    let assert Error(i.InvalidJson(_)) = i.from_json(en, s)
  })
  list.each(
    [
      "1",
      "null",
      "[]",
      "{}",
      "{\"plural\":\"n\"}",
      "{\"plural\":\"n\",\"bad\":\"x\",\"other\":\"y\"}",
      "{\"plural\":\"n\",\"=oops\":\"x\",\"other\":\"y\"}",
      "{\"select\":1,\"other\":\"x\"}",
      "{\"ordinal\":\"n\",\"other\":false}",
      "{\"plural\":\"n\",\"ordinal\":\"n\",\"other\":\"x\"}",
    ],
    fn(s) {
      let assert Error(i.InvalidEntry("a", _)) =
        i.from_json(en, "{\"a\":" <> s <> "}")
    },
  )
  let assert Ok(base) = i.catalog(en, [entry, #("b", i.Pattern("{{{v}}} {v}"))])
  let assert Ok(extra) = i.from_json(loc("en-u-nu-latn"), "{\"a\":\"new\"}")
  assert i.bundle(base, [extra]) == Error(i.DuplicateLocale("en"))
  assert i.overlay(base, i.empty_catalog(loc("de")))
    == Error(i.LocaleMismatch("en", "de"))
  let assert Ok(merged) = i.overlay(base, extra)
  assert i.catalog_locale(merged) == en
  let t = i.with_overlay(i.default(), merged)
  assert i.text(t, "a", []) == "new"
  assert i.text(t, "b", [#("v", i.Text("{x}")), #("x", i.Text("wrong"))])
    == "{{x}} {x}"
  assert i.render(t, "b", []) == Error(i.MissingArg("b", "v"))
  assert i.text_or(t, "b", "fallback", []) == "⟦b⟧"
  assert i.render(t, "z", []) == Error(i.MissingKey("z"))
  assert i.text(t, "z", []) == "⟦z⟧"
  assert i.text_or(t, "z", "{", []) == "{"
  assert i.text_or(i.for_locale(loc("ar")), "z", "{{{n}}}", [
      #("n", i.Integer(12)),
    ])
    == "{١٢}"
}

fn translation() {
  let assert Ok(en) =
    i.from_json(
      i.en(),
      "{\"items\":{\"plural\":\"n\",\"one\":\"one item\",\"other\":\"{n} items\"},\"rank\":{\"select\":\"kind\",\"admin\":{\"ordinal\":\"n\",\"=0\":\"none\",\"two\":\"{n}nd\",\"other\":\"{n}th\"},\"other\":\"guest\"}}",
    )
  let assert Ok(fr) =
    i.from_json(
      loc("fr"),
      "{\"count\":{\"plural\":\"n\",\"=0\":\"vide\",\"one\":\"{n} chose\",\"other\":\"{n} choses\"}}",
    )
  let assert Ok(ar) = i.from_json(loc("ar"), "{\"count\":\"{n}\"}")
  let assert Ok(bundle) =
    i.bundle_with_supported(en, [i.en(), loc("ar"), loc("fr-CA")], [fr])
  let loaded = i.bundle_with_catalog(bundle, ar)
  assert i.supported(loaded) == [i.en(), loc("ar"), loc("fr-CA")]
  assert i.default_locale(loaded) == i.en()
  let t = i.translator(loaded, [loc("pt"), loc("fr-CA")])
  let zero = [#("n", i.Integer(0))]
  assert i.render(t, "items", zero) == Ok(i.Resolved("0 items", i.en()))
  assert i.render(t, "count", zero) == Ok(i.Resolved("vide", loc("fr")))
  assert i.text(t, "count", [#("n", i.Decimal("1.00"))]) == "1,00 chose"
  assert i.text(t, "count", [#("n", i.Decimal("0.50"))]) == "0,50 chose"
  let assert Error(i.InvalidArg("count", "n", _)) =
    i.render(t, "count", [#("n", i.Text("1"))])
  let assert Error(i.InvalidArg("count", "n", _)) =
    i.render(t, "count", [#("n", i.Decimal("1x"))])
  let assert Error(i.InvalidArg("rank", "kind", _)) =
    i.render(t, "rank", [#("kind", i.Integer(1))])
  assert i.text(t, "rank", [#("kind", i.Select("user"))]) == "guest"
  let rank = fn(n) {
    i.text(t, "rank", [#("kind", i.Select("admin")), #("n", i.Integer(n))])
  }
  assert rank(0) == "none"
  assert rank(22) == "22nd"
  assert rank(12) == "12th"
  let arabic = i.reselect(t, [loc("ar-EG")])
  let args = [#("n", i.Integer(1234))]
  assert i.active_locale(arabic) == loc("ar")
  assert i.active_direction(arabic) == i.RightToLeft
  assert i.text(arabic, "count", args) == "١٬٢٣٤"
  assert i.text(arabic, "items", args) == "1,234 items"
  let node = glui.text("x")
  assert i.apply(node, arabic)
    == node |> glui.attr("locale", "ar") |> glui.attr("direction", "rtl")
  let wanted = loc("ar-EG-u-nu-latn")
  let latin = i.reselect(arabic, [loc("it"), wanted])
  assert i.formatting_locale(latin) == wanted
  assert i.text(latin, "count", args) == "1,234"
  let assert Ok(patch) = i.from_json(loc("fr"), "{\"count\":\"modifié\"}")
  let patched = i.with_overlay(latin, patch)
  assert i.text(patched, "count", args) == "1,234"
  assert i.text(i.reselect(patched, [loc("fr-CA")]), "count", []) == "modifié"
  let fallback = i.reselect(patched, [loc("de")])
  assert i.active_locale(fallback) == i.en()
  assert i.formatting_locale(fallback) == i.en()
}
