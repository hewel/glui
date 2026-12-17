import gleam/int
import gleam/list
import gleam/string
import glui_site/docs_data
import glui_site/i18n.{type Locale}
import glui_site/markdown.{type SearchSection}
import glui_site/route.{type GuideMeta}

pub type SearchDoc {
  SearchDoc(
    guide: GuideMeta,
    heading_id: String,
    heading: String,
    body: String,
    haystack_title: String,
    haystack_heading: String,
    haystack_body: String,
  )
}

pub type SearchHit {
  SearchHit(
    guide: GuideMeta,
    heading_id: String,
    heading: String,
    snippet: String,
    score: Int,
  )
}

pub fn build_index() -> List(SearchDoc) {
  route.all_guides()
  |> list.flat_map(fn(guide) {
    let title_hay =
      string.lowercase(
        guide.title_en
        <> " "
        <> guide.title_zh
        <> " "
        <> guide.section_en
        <> " "
        <> guide.section_zh
        <> " "
        <> guide.slug,
      )
    let summary_hay = string.lowercase(guide.summary_en <> " " <> guide.summary_zh)

    let guide_entry =
      SearchDoc(
        guide: guide,
        heading_id: "",
        heading: "",
        body: guide.summary_en,
        haystack_title: title_hay,
        haystack_heading: title_hay,
        haystack_body: summary_hay,
      )

    let section_entries = case docs_data.raw_markdown(guide.slug) {
      Ok(raw) -> {
        let ast = markdown.parse_ast(raw)
        ast.sections
        |> list.filter(fn(sec: SearchSection) { sec.heading_id != "" })
        |> list.map(fn(sec) {
          SearchDoc(
            guide: guide,
            heading_id: sec.heading_id,
            heading: sec.heading,
            body: sec.text,
            haystack_title: title_hay,
            haystack_heading: string.lowercase(sec.heading),
            haystack_body: string.lowercase(sec.text),
          )
        })
      }
      Error(_) -> []
    }

    [guide_entry, ..section_entries]
  })
}

pub fn query(
  index: List(SearchDoc),
  raw_query: String,
  locale: Locale,
) -> List(SearchHit) {
  let trimmed = string.trim(raw_query)
  case trimmed {
    "" ->
      // Empty query shows all 8 guides as quick-jump targets
      route.all_guides()
      |> list.map(fn(guide) {
        SearchHit(
          guide: guide,
          heading_id: "",
          heading: route.guide_title(guide, locale),
          snippet: route.guide_summary(guide, locale),
          score: 100,
        )
      })
    _ -> {
      let terms =
        trimmed
        |> string.lowercase
        |> string.split(" ")
        |> list.filter(fn(t) { t != "" })

      index
      |> list.filter_map(fn(doc) { score_doc(doc, terms, locale) })
      |> list.sort(fn(a, b) { int.compare(b.score, a.score) })
      |> list.take(12)
    }
  }
}

fn score_doc(
  doc: SearchDoc,
  terms: List(String),
  locale: Locale,
) -> Result(SearchHit, Nil) {
  let all_match =
    list.all(terms, fn(term) {
      string.contains(doc.haystack_title, term)
      || string.contains(doc.haystack_heading, term)
      || string.contains(doc.haystack_body, term)
    })

  case all_match {
    False -> Error(Nil)
    True -> {
      let score =
        list.fold(terms, 0, fn(acc, term) {
          let s1 = case doc.heading_id == "" && string.contains(doc.haystack_title, term) {
            True -> 80
            False -> 0
          }
          let s2 = case doc.heading_id != "" && string.contains(doc.haystack_heading, term) {
            True -> 60
            False -> 0
          }
          let s3 = case string.contains(doc.haystack_title, term) {
            True -> 25
            False -> 0
          }
          let s4 = case string.contains(doc.haystack_body, term) {
            True -> 15
            False -> 0
          }
          acc + s1 + s2 + s3 + s4
        })

      let first_term = case terms {
        [t, ..] -> t
        [] -> ""
      }

      let display_heading = case doc.heading_id {
        "" -> route.guide_title(doc.guide, locale)
        _ -> doc.heading
      }

      let display_body = case doc.heading_id {
        "" -> route.guide_summary(doc.guide, locale)
        _ -> doc.body
      }

      let snippet = make_snippet(display_body, first_term)

      Ok(SearchHit(
        guide: doc.guide,
        heading_id: doc.heading_id,
        heading: display_heading,
        snippet: snippet,
        score: score,
      ))
    }
  }
}

fn make_snippet(body: String, term: String) -> String {
  let clean = string.trim(body)
  case string.length(clean) <= 135 {
    True -> clean
    False -> {
      let lower = string.lowercase(clean)
      case term != "" {
        True ->
          case string.split_once(lower, term) {
            Ok(#(before, _)) -> {
              let match_pos = string.length(before)
              let start = int.max(0, match_pos - 42)
              let slice = string.slice(clean, start, 130)
              let prefix = case start > 0 {
                True -> "…"
                False -> ""
              }
              let suffix = case start + 130 < string.length(clean) {
                True -> "…"
                False -> ""
              }
              prefix <> string.trim(slice) <> suffix
            }
            Error(_) -> string.slice(clean, 0, 130) <> "…"
          }
        False -> string.slice(clean, 0, 130) <> "…"
      }
    }
  }
}
