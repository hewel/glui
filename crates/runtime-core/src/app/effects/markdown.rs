//! Projections of CommonMark into inert, bounded preview nodes for native UI.

use std::io::{self, Write};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag};
use serde::Serialize;

use super::backend::{Error, Outcome};

const SOURCE_LIMIT: usize = 128 * 1024;
const NODE_LIMIT: usize = 2_000;
pub(super) const OUTPUT_LIMIT: usize = 1024 * 1024;
// glui/json charges 2 for the root array and 2 each for every node tuple
// and its children array (even empty): 2 + 4 * d <= 63.
const DEPTH_LIMIT: usize = 15;

#[derive(Serialize)]
struct Node(&'static str, String, Vec<Node>);

impl Node {
    fn new(kind: &'static str, text: impl Into<String>) -> Self {
        Self(kind, text.into(), Vec::new())
    }
}

/// Parse CommonMark with tables, task lists, and strikethrough. Raw HTML and
/// external resources are never executed or loaded by the preview.
pub(super) fn parse(source: &str) -> Outcome<String> {
    if source.len() > SOURCE_LIMIT {
        return Err(Error::InvalidRequest("source exceeds 128 KiB".into()));
    }
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH;
    let mut stack = vec![Node::new("document", "")];
    let mut count = 0;
    for event in Parser::new_ext(source, options) {
        let node = match event {
            Event::Start(tag) => {
                // Including the document frame, stack length is the new node's depth.
                if stack.len() > DEPTH_LIMIT {
                    return Err(Error::InvalidRequest("Markdown nesting is too deep".into()));
                }
                count += 1;
                stack.push(tag_node(tag));
                continue;
            }
            Event::End(_) => stack.pop().expect("parser emits balanced events"),
            Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => {
                count += 1;
                Node::new("text", text.as_ref())
            }
            Event::Code(text) => {
                count += 1;
                Node::new("code", text.as_ref())
            }
            Event::SoftBreak => {
                count += 1;
                Node::new("text", " ")
            }
            Event::HardBreak => {
                count += 1;
                Node::new("break", "")
            }
            Event::Rule => {
                count += 1;
                Node::new("rule", "")
            }
            Event::TaskListMarker(checked) => {
                count += 1;
                Node::new("task", if checked { "checked" } else { "unchecked" })
            }
            _ => continue,
        };
        if stack.len() > DEPTH_LIMIT {
            return Err(Error::InvalidRequest("Markdown nesting is too deep".into()));
        }
        if count > NODE_LIMIT {
            return Err(Error::InvalidRequest(
                "Markdown has too many elements".into(),
            ));
        }
        let children = &mut stack.last_mut().expect("document frame exists").2;
        // Consecutive ordinary runs occur for escaped punctuation and entities.
        // Coalesce them so the layout engine can break one normal-text run.
        if node.0 == "text"
            && let Some(previous) = children.last_mut().filter(|previous| previous.0 == "text")
        {
            previous.1.push_str(&node.1);
        } else {
            children.push(node);
        }
    }
    let root = stack.pop().expect("document frame exists");
    encode(&root.2)
}

fn encode(nodes: &[Node]) -> Outcome<String> {
    let mut bytes = Vec::new();
    match serde_json::to_writer(Bounded(&mut bytes), nodes) {
        Ok(()) => String::from_utf8(bytes)
            .map_err(|_| Error::Io("could not encode Markdown preview".into())),
        Err(error) if error.io_error_kind() == Some(io::ErrorKind::FileTooLarge) => {
            Err(Error::InvalidRequest("Markdown preview exceeds 1 MiB".into()))
        }
        Err(_) => Err(Error::Io("could not encode Markdown preview".into())),
    }
}

struct Bounded<'a>(&'a mut Vec<u8>);

impl Write for Bounded<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.0.len().saturating_add(buf.len()) > OUTPUT_LIMIT {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn safe_url(url: &str) -> &str {
    if url.len() <= 2048
        && ["https://", "http://", "mailto:", "#"]
            .iter()
            .any(|prefix| url.starts_with(prefix) && url.len() > prefix.len())
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        url
    } else {
        ""
    }
}

fn tag_node(tag: Tag<'_>) -> Node {
    match tag {
        Tag::Heading { level, .. } => Node::new("heading", (level as u8).to_string()),
        Tag::Paragraph => Node::new("paragraph", ""),
        Tag::BlockQuote(_) => Node::new("quote", ""),
        Tag::CodeBlock(CodeBlockKind::Fenced(language)) => Node::new("fence", language.as_ref()),
        Tag::CodeBlock(CodeBlockKind::Indented) => Node::new("fence", ""),
        Tag::HtmlBlock => Node::new("literal", ""),
        Tag::List(Some(first)) => Node::new("ol", first.to_string()),
        Tag::List(None) => Node::new("ul", ""),
        Tag::Item => Node::new("item", ""),
        Tag::Table(_) => Node::new("table", ""),
        Tag::TableHead => Node::new("table_head", ""),
        Tag::TableRow => Node::new("table_row", ""),
        Tag::TableCell => Node::new("cell", ""),
        Tag::Emphasis => Node::new("emphasis", ""),
        Tag::Strong => Node::new("strong", ""),
        Tag::Strikethrough => Node::new("strike", ""),
        Tag::Link { dest_url, .. } => Node::new("link", safe_url(&dest_url)),
        Tag::Image { .. } => Node::new("image", ""),
        _ => Node::new("group", ""),
    }
}

#[cfg(test)]
mod tests {
    use super::{Error, Node, OUTPUT_LIMIT, encode, parse, safe_url};
    use glui_bytecode::{Function, Native, Op, Program};
    use glui_vm::Vm;
    use serde_json::{Value, json};

    fn document(source: &str) -> Value {
        serde_json::from_str(&parse(source).unwrap()).unwrap()
    }

    #[test]
    fn deepest_previews_decode_in_glui_json() {
        let function = |name: &str, arity, registers, code| Function {
            name: name.into(),
            arity,
            registers,
            code,
            locations: vec![],
        };
        let mut vm = Vm::new(Program {
            functions: vec![
                function("init", 0, 1, vec![Op::Int(0, 0), Op::Return(0)]),
                function(
                    "update",
                    2,
                    2,
                    vec![Op::Native(0, Native::JsonParse, vec![0]), Op::Return(0)],
                ),
            ],
            init: 0,
            update: 1,
            slots: vec![],
            effects: false,
            subscriptions: None,
            model_schema: String::new(),
        })
        .unwrap();

        for source in [format!("{}text", "> ".repeat(13)), "> ".repeat(15)] {
            let preview = glui_vm::Value::string(parse(&source).unwrap());
            let result = vm.call(1, &[&preview, &glui_vm::Value::Int(0)]).unwrap();
            let glui_vm::Value::Variant(reply) = result else {
                panic!("expected a JSON parse result");
            };
            assert_eq!(reply.tag, 0, "{reply:?}");
            let mut children = &reply.fields[0];
            for _ in 0..15 {
                let nodes = children.field(0).unwrap().list().unwrap();
                let tuple = nodes[0].field(0).unwrap().list().unwrap();
                children = &tuple[2];
            }
            assert!(children.field(0).unwrap().list().unwrap().is_empty());
        }
    }

    #[test]
    fn rejects_leaves_and_containers_at_depth_sixteen() {
        for source in [format!("{}text", "> ".repeat(14)), "> ".repeat(16)] {
            assert!(matches!(
                parse(&source),
                Err(Error::InvalidRequest(message)) if message == "Markdown nesting is too deep"
            ));
        }
    }

    #[test]
    fn reply_limit_counts_encoded_bytes_including_json_escapes() {
        let mut nodes = [Node::new("text", "é\"")];
        let remaining = OUTPUT_LIMIT - encode(&nodes).unwrap().len();
        nodes[0].1.extend(std::iter::repeat_n('a', remaining));
        assert_eq!(encode(&nodes).unwrap().len(), OUTPUT_LIMIT);
        nodes[0].1.push('a');
        assert!(matches!(
            encode(&nodes),
            Err(Error::InvalidRequest(message)) if message == "Markdown preview exceeds 1 MiB"
        ));
    }

    #[test]
    fn reference_links_preserve_inert_destination_and_nested_emphasis() {
        assert_eq!(
            document("[**bold _and italic_**][x]\n\n[x]: https://example.test/private\n"),
            json!([[
                "paragraph",
                "",
                [[
                    "link",
                    "https://example.test/private",
                    [[
                        "strong",
                        "",
                        [
                            ["text", "bold ", []],
                            ["emphasis", "", [["text", "and italic", []]]]
                        ]
                    ]]
                ]]
            ]])
        );
    }

    #[test]
    fn only_bounded_link_destinations_survive() {
        for url in [
            "https://example.org",
            "http://example.org",
            "mailto:a@b.org",
            "#section",
        ] {
            assert_eq!(document(&format!("[label]({url})"))[0][2][0][1], url);
            assert_eq!(
                document(&format!("![alt]({url})"))[0][2][0],
                json!(["image", "", [["text", "alt", []]]])
            );
        }
        for url in [
            "javascript:alert(1)",
            "data:text/plain,abc",
            "file:///tmp",
            "vbscript:x",
        ] {
            assert_eq!(
                document(&format!("[label]({url})"))[0][2][0],
                json!(["link", "", [["text", "label", []]]])
            );
        }
        for bad in [" ", "\n", "\r", "\t", "\0", "\u{7f}", "\u{a0}"] {
            assert_eq!(safe_url(&format!("https://example.org/{bad}x")), "");
        }
        let limit = format!("#x{}", "é".repeat(1023));
        assert_eq!(safe_url(&limit), limit);
        assert_eq!(document(&format!("[x]({limit}z)"))[0][2][0][1], "");
    }

    #[test]
    fn fences_and_raw_html_are_literal_but_table_syntax_is_structured() {
        let blocks =
            document("~~~text\n# not a heading\n~~~\n\n<script>ok()</script>\n\nA|B\n-|:-:\n1|2");
        assert_eq!(
            blocks[0],
            json!(["fence", "text", [["text", "# not a heading\n", []]]])
        );
        assert_eq!(blocks[1][1], "");
        assert_eq!(blocks[1][2][0][1], "<script>ok()</script>\n");
        assert_eq!(blocks[2][2][0][2][1][2][0][1], "B");
    }
}
