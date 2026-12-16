use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    path::Path,
};

use anyhow::{Result, anyhow, bail, ensure};

#[derive(Clone, Copy)]
pub(super) struct Position(usize, usize);

impl fmt::Display for Position {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.0, self.1)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Text,
    Integer,
    Select,
}

pub(super) struct Entry {
    pub at: Position,
    pub pattern: Pattern,
    pub variables: Vec<(String, Kind, Position)>,
}

pub(super) type Pattern = Vec<Part>;

pub(super) enum Part {
    Text(String),
    Choice {
        name: String,
        rule: Rule,
        variants: Vec<Variant>,
    },
}

#[derive(PartialEq)]
pub(super) enum Rule {
    Cardinal,
    Ordinal,
    Select,
}

pub(super) struct Variant {
    pub key: String,
    pub default: bool,
    pub pattern: Pattern,
}

pub(super) fn parse(path: &Path, source: &str) -> Result<BTreeMap<String, Entry>> {
    let mut parser = Parser {
        lines: source.lines().collect(),
        line: 0,
        rest: "",
        variables: vec![],
    };
    parser
        .messages()
        .map_err(|e| anyhow!("{}:{e}", path.display()))
}

struct Parser<'a> {
    lines: Vec<&'a str>,
    line: usize,
    rest: &'a str,
    variables: Vec<(String, Kind, Position)>,
}

impl<'a> Parser<'a> {
    fn pos(&self) -> Position {
        let line = self.lines[self.line];
        Position(
            self.line + 1,
            line[..line.len() - self.rest.len()].chars().count() + 1,
        )
    }

    fn spaces(&mut self) {
        self.rest = self.rest.trim_start_matches(' ');
    }

    fn take(&mut self, token: &str) -> bool {
        if let Some(rest) = self.rest.strip_prefix(token) {
            self.rest = rest;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, token: &str) -> Result<()> {
        ensure!(self.take(token), "{}: expected `{token}`", self.pos());
        self.spaces();
        Ok(())
    }

    fn id(&mut self) -> Result<&'a str> {
        let start = self.rest;
        ensure!(
            start.starts_with(|c: char| c.is_ascii_alphabetic()),
            "{}: expected identifier",
            self.pos()
        );
        self.rest =
            start.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
        let id = &start[..start.len() - self.rest.len()];
        self.spaces();
        Ok(id)
    }

    fn messages(&mut self) -> Result<BTreeMap<String, Entry>> {
        let mut entries = BTreeMap::new();
        let mut ids = BTreeSet::new();
        while let Some(&line) = self.lines.get(self.line) {
            self.rest = line;
            if line.starts_with('#') || line.trim().is_empty() {
                self.line += 1;
                continue;
            }
            let at = self.pos();
            ensure!(!line.starts_with('-'), "{at}: Fluent terms are unsupported");
            let id = self.id()?;
            ensure!(ids.insert(id), "{at}: duplicate message `{id}`");
            self.expect("=")?;
            let (pattern, _) = self.pattern(0)?;
            let has_value = !pattern.is_empty();
            if has_value {
                entries.insert(id.to_owned(), self.entry(at, pattern));
            }
            let mut has_attr = false;
            while let Some(line) = self.lines.get(self.line + 1)
                && line.starts_with(' ')
                && line.trim_start_matches(' ').starts_with('.')
            {
                self.line += 1;
                self.rest = line.trim_start_matches(' ');
                let at = self.pos();
                self.take(".");
                let key = format!("{id}.{}", self.id()?);
                ensure!(
                    !entries.contains_key(&key),
                    "{at}: duplicate attribute `{key}`"
                );
                self.expect("=")?;
                let (pattern, _) = self.pattern(0)?;
                ensure!(!pattern.is_empty(), "{at}: empty attribute `{key}`");
                entries.insert(key, self.entry(at, pattern));
                has_attr = true;
            }
            ensure!(
                has_value || has_attr,
                "{at}: message needs a value or attributes"
            );
            self.line += 1;
        }
        Ok(entries)
    }

    fn entry(&mut self, at: Position, pattern: Pattern) -> Entry {
        Entry {
            at,
            pattern,
            variables: std::mem::take(&mut self.variables),
        }
    }

    // Each selector in a sequence must be lowered inside the preceding one's
    // leaves. Track that effective depth, not just the number of open braces.
    fn pattern(&mut self, mut depth: usize) -> Result<(Pattern, usize)> {
        let mut parts = vec![];
        let mut indents = vec![];
        let mut common = usize::MAX;
        loop {
            while !self.rest.is_empty() {
                let n = self.rest.find(['{', '}']).unwrap_or(self.rest.len());
                if n > 0 {
                    let raw = &self.rest[..n];
                    self.rest = &self.rest[n..];
                    let raw = if self.rest.is_empty() {
                        raw.trim_end_matches(' ')
                    } else {
                        raw
                    };
                    if !raw.is_empty() {
                        parts.push(Part::Text(raw.to_owned()));
                    }
                    continue;
                }
                let at = self.pos();
                ensure!(self.take("{"), "{at}: stray `}}`");
                self.spaces();
                if self.take("\"") {
                    parts.push(Part::Text(self.literal()?));
                    ensure!(self.take("}"), "{}: expected `}}`", self.pos());
                    continue;
                }
                let ordinal = self.take("ORDINAL");
                if ordinal {
                    self.spaces();
                    self.expect("(")?;
                }
                let var_at = self.pos();
                ensure!(
                    self.take("$"),
                    "{var_at}: unsupported Fluent expression; expected variable, string or ORDINAL"
                );
                let name = self.id()?;
                if !ordinal && self.take("}") {
                    self.variables.push((name.into(), Kind::Text, var_at));
                    parts.push(Part::Text(format!("{{{name}}}")));
                    continue;
                }
                if ordinal {
                    self.expect(")")?;
                }
                self.expect("->")?;
                ensure!(
                    self.rest.is_empty(),
                    "{}: expected newline after `->`",
                    self.pos()
                );
                ensure!(depth < 8, "{at}: selector nesting exceeds depth 8");
                let (rule, variants, deepest) = self.variants(at, ordinal, depth + 1)?;
                depth = deepest;
                let kind = if rule == Rule::Select {
                    Kind::Select
                } else {
                    Kind::Integer
                };
                self.variables.push((name.into(), kind, var_at));
                parts.push(Part::Choice {
                    name: name.into(),
                    rule,
                    variants,
                });
            }
            let prev = self.line;
            while self
                .lines
                .get(self.line + 1)
                .is_some_and(|s| s.trim_matches(' ').is_empty())
            {
                self.line += 1;
            }
            let Some(next) = self.lines.get(self.line + 1) else {
                break;
            };
            let content = next.trim_start_matches(' ');
            if !next.starts_with(' ')
                || content.starts_with(['.', '[', '}'])
                || content.starts_with("*[")
            {
                break;
            }
            self.line += 1;
            self.rest = content;
            let indent = next.len() - content.len();
            common = common.min(indent);
            indents.push((parts.len(), indent));
            let breaks = if parts.is_empty() {
                0
            } else {
                self.line - prev
            };
            parts.push(Part::Text("\n".repeat(breaks)));
        }
        for (index, indent) in indents {
            if let Part::Text(text) = &mut parts[index] {
                text.extend(std::iter::repeat_n(' ', indent - common));
            }
        }
        Ok((parts, depth))
    }

    fn literal(&mut self) -> Result<String> {
        let mut text = String::new();
        while !self.take("\"") {
            let c = if self.take("\\") {
                let at = self.pos();
                if self.take("\"") {
                    '"'
                } else if self.take("\\") {
                    '\\'
                } else if self.take("u") {
                    let hex = self
                        .rest
                        .get(..4)
                        .filter(|s| s.bytes().all(|b| b.is_ascii_hexdigit()));
                    let value = hex
                        .and_then(|s| u32::from_str_radix(s, 16).ok())
                        .and_then(char::from_u32)
                        .ok_or_else(|| anyhow!("{at}: invalid Unicode escape"))?;
                    self.rest = &self.rest[4..];
                    value
                } else {
                    bail!("{at}: unsupported string escape");
                }
            } else {
                let c = self
                    .rest
                    .chars()
                    .next()
                    .ok_or_else(|| anyhow!("{}: unterminated string", self.pos()))?;
                self.rest = &self.rest[c.len_utf8()..];
                c
            };
            if matches!(c, '{' | '}') {
                text.push(c);
            }
            text.push(c);
        }
        self.spaces();
        Ok(text)
    }

    fn variants(
        &mut self,
        at: Position,
        ordinal: bool,
        depth: usize,
    ) -> Result<(Rule, Vec<Variant>, usize)> {
        let mut variants = vec![];
        let mut keys = BTreeSet::new();
        let mut fallback = None;
        let mut rule = if ordinal {
            Rule::Ordinal
        } else {
            Rule::Cardinal
        };
        let mut deepest = depth;
        loop {
            let Some(&line) = self.lines.get(self.line + 1) else {
                bail!("{at}: unclosed selector")
            };
            self.line += 1;
            self.rest = line;
            self.spaces();
            if self.take("}") {
                break;
            }
            if self.rest.is_empty() {
                continue;
            }
            let pos = self.pos();
            let default = self.take("*");
            self.expect("[")?;
            let key = if self
                .rest
                .starts_with(|c: char| c.is_ascii_digit() || c == '-')
            {
                let negative = self.take("-");
                let start = self.rest;
                self.rest = start.trim_start_matches(|c: char| c.is_ascii_digit());
                ensure!(start.len() != self.rest.len(), "{pos}: expected integer");
                let digits = start[..start.len() - self.rest.len()].trim_start_matches('0');
                self.spaces();
                if digits.is_empty() {
                    "0".into()
                } else if negative {
                    format!("-{digits}")
                } else {
                    digits.to_owned()
                }
            } else {
                let key = self.id()?;
                if !matches!(key, "zero" | "one" | "two" | "few" | "many" | "other") {
                    ensure!(!ordinal, "{pos}: invalid ORDINAL variant `{key}`");
                    rule = Rule::Select;
                }
                key.to_owned()
            };
            self.expect("]")?;
            ensure!(keys.insert(key.clone()), "{pos}: duplicate variant `{key}`");
            if default {
                ensure!(fallback.is_none(), "{pos}: multiple default variants");
                fallback = Some((pos, key == "other"));
            }
            let (pattern, end) = self.pattern(depth)?;
            ensure!(!pattern.is_empty(), "{pos}: empty variant `{key}`");
            deepest = deepest.max(end);
            variants.push(Variant {
                key,
                default,
                pattern,
            });
        }
        let (pos, other) = fallback.ok_or_else(|| anyhow!("{at}: missing default `*` variant"))?;
        ensure!(
            rule == Rule::Select || other,
            "{pos}: plural default must be `*[other]`"
        );
        Ok((rule, variants, deepest))
    }
}
