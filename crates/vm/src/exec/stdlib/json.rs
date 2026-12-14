use super::{Execution, Value, error, ok, pair};
use anyhow::{Context, Result, bail, ensure};
use std::collections::BTreeMap;

// These tags follow the public declaration in glui/json.gleam.
const NULL: u16 = 0;
const BOOL: u16 = 1;
const INT: u16 = 2;
const FLOAT: u16 = 3;
const STRING: u16 = 4;
const ARRAY: u16 = 5;
const OBJECT: u16 = 6;

impl Execution {
    pub(super) fn json_encode(&mut self, value: &Value) -> Result<Value> {
        ensure!(
            value.depth() <= crate::RECURSIVE_DEPTH_LIMIT,
            "JSON nesting limit exceeded"
        );
        let mut output = Vec::new();
        self.write_json(value, &mut output)?;
        Ok(Value::string(
            String::from_utf8(output).expect("JSON is UTF-8"),
        ))
    }

    fn write_json(&mut self, value: &Value, output: &mut Vec<u8>) -> Result<()> {
        self.spend(1)?;
        match value.tag()? {
            NULL => output.extend(b"null"),
            BOOL => serde_json::to_writer(output, &value.field(0)?.bool()?)?,
            INT => serde_json::to_writer(output, &value.field(0)?.int()?)?,
            FLOAT => {
                let value = value.field(0)?.float()?;
                ensure!(value.is_finite(), "cannot encode a non-finite JSON number");
                serde_json::to_writer(output, &value)?;
            }
            STRING => self.write_json_string(value.field(0)?.text()?, output)?,
            ARRAY => {
                output.push(b'[');
                for (index, item) in value.field(0)?.list_iter()?.enumerate() {
                    if index != 0 {
                        output.push(b',');
                    }
                    self.write_json(item, output)?;
                }
                output.push(b']');
            }
            OBJECT => {
                let mut fields = BTreeMap::new();
                for field in value.field(0)?.list_iter()? {
                    let key = field.field(0)?.text()?;
                    self.spend(1 + key.len())?;
                    fields.insert(key, field.field(1)?);
                }
                output.push(b'{');
                for (index, (key, item)) in fields.into_iter().enumerate() {
                    if index != 0 {
                        output.push(b',');
                    }
                    self.write_json_string(key, output)?;
                    output.push(b':');
                    self.write_json(item, output)?;
                }
                output.push(b'}');
            }
            _ => bail!("invalid JSON value tag"),
        }
        Ok(())
    }

    fn write_json_string(&mut self, input: &str, output: &mut Vec<u8>) -> Result<()> {
        self.spend(input.len())?;
        let start = output.len();
        serde_json::to_writer(&mut *output, input)?;
        self.spend(output.len() - start)?;
        Ok(())
    }

    pub(super) fn json_parse(&mut self, text: &str) -> Result<Value> {
        match self.json.decode(text) {
            Ok(result) => Ok(result),
            Err(reason) => error(Value::string(reason.to_string())),
        }
    }
}

const EXHAUSTED: &str = "JSON exceeds the decoding budget";

pub(in crate::exec) struct JsonBudget {
    bytes: usize,
    nodes: usize,
}

impl Default for JsonBudget {
    fn default() -> Self {
        Self {
            bytes: crate::JSON_BYTE_LIMIT,
            nodes: 131_072,
        }
    }
}

impl JsonBudget {
    fn decode(&mut self, text: &str) -> Result<Value> {
        // Unescaping JSON never expands its UTF-8 source, so this also caps
        // decoded key/string bytes. Charge even failed parses across the turn.
        self.bytes = self.bytes.checked_sub(text.len()).context(EXHAUSTED)?;
        let mut parser = Parser {
            rest: text,
            budget: self,
        };
        // The recursive JSON parser has its own input limit, independent of UI values.
        let value = parser.value(crate::RECURSIVE_DEPTH_LIMIT - 1)?;
        parser.whitespace();
        ensure!(
            parser.rest.is_empty(),
            "trailing characters after JSON value"
        );
        ok(value)
    }
}

// Consume container syntax once. Delegate strings and numeric lexemes to
// serde_json without converting out-of-range integers into rounded floats.
struct Parser<'a, 'b> {
    rest: &'a str,
    budget: &'b mut JsonBudget,
}

impl Parser<'_, '_> {
    fn whitespace(&mut self) {
        self.rest = self.rest.trim_start_matches([' ', '\t', '\n', '\r']);
    }

    fn take(&mut self, token: &str) -> bool {
        self.whitespace();
        if let Some(rest) = self.rest.strip_prefix(token) {
            self.rest = rest;
            true
        } else {
            false
        }
    }

    fn string(&mut self) -> Result<String> {
        ensure!(self.rest.starts_with('"'), "expected JSON string");
        let mut stream = serde_json::Deserializer::from_str(self.rest).into_iter::<String>();
        let value = stream.next().context("expected JSON string")??;
        self.rest = &self.rest[stream.byte_offset()..];
        Ok(value)
    }

    fn value(&mut self, depth: usize) -> Result<Value> {
        self.budget.nodes = self.budget.nodes.checked_sub(1).context(EXHAUSTED)?;
        self.whitespace();
        // Arrays add a variant and list; objects also add a key/value pair.
        let first = self.rest.as_bytes().first().copied();
        let cost = match first {
            Some(b'[') => 2,
            Some(b'{') => 3,
            _ => 1,
        };
        let depth = depth
            .checked_sub(cost)
            .context("JSON nesting limit exceeded")?;
        let (tag, field) = match first {
            Some(b'n') if self.take("null") => return Value::variant(NULL, vec![]),
            Some(b't') if self.take("true") => (BOOL, Value::Bool(true)),
            Some(b'f') if self.take("false") => (BOOL, Value::Bool(false)),
            Some(b'"') => (STRING, Value::string(self.string()?)),
            Some(b'[') => {
                self.rest = &self.rest[1..];
                let mut items = Vec::new();
                if !self.take("]") {
                    loop {
                        items.push(self.value(depth)?);
                        if self.take("]") {
                            break;
                        }
                        ensure!(self.take(","), "expected ',' or ']' in JSON array");
                    }
                }
                (ARRAY, Value::sequence(items)?)
            }
            Some(b'{') => {
                self.rest = &self.rest[1..];
                let mut fields = BTreeMap::new();
                if !self.take("}") {
                    loop {
                        self.whitespace();
                        let key = self.string()?;
                        ensure!(self.take(":"), "expected ':' after JSON key");
                        fields.insert(key, self.value(depth)?);
                        if self.take("}") {
                            break;
                        }
                        ensure!(self.take(","), "expected ',' or '}}' in JSON object");
                    }
                }
                let values = fields
                    .into_iter()
                    .map(|(key, value)| pair(Value::string(key), value))
                    .collect::<Result<_>>()?;
                (OBJECT, Value::sequence(values)?)
            }
            Some(b'-' | b'0'..=b'9') => {
                let end = self
                    .rest
                    .bytes()
                    .position(|b| !matches!(b, b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E'))
                    .unwrap_or(self.rest.len());
                let (number, rest) = self.rest.split_at(end);
                self.rest = rest;
                if number.contains(['.', 'e', 'E']) {
                    (FLOAT, Value::Float(serde_json::from_str(number)?))
                } else {
                    (INT, Value::Int(serde_json::from_str(number)?))
                }
            }
            _ => bail!("expected JSON value"),
        };
        Value::variant(tag, vec![field])
    }
}
