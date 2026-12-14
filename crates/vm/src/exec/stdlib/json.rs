use super::{Execution, Value, error, ok, pair};
use anyhow::{Result, bail, ensure};
use serde_json::value::RawValue;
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
        // Bad or unusually deep input must be a recoverable `Error`, leaving
        // the application enough of this turn to display it.
        let reserve = self.remaining / 2;
        if text.len() > reserve {
            return error(Value::string("JSON exceeds the decoding budget"));
        }
        self.spend(text.len())?;
        match self.read_json(
            text.trim_matches([' ', '\t', '\n', '\r']),
            super::super::VALUE_DEPTH_LIMIT - 1,
            reserve,
        ) {
            Ok(parsed) => ok(parsed),
            Err(DecodeError::Invalid(reason)) => error(Value::string(reason)),
            Err(DecodeError::Execution(reason)) => Err(reason),
        }
    }

    fn read_json(
        &mut self,
        text: &str,
        depth: usize,
        reserve: usize,
    ) -> Result<Value, DecodeError> {
        // Use typed parsers with borrowed child spans. This preserves integer
        // lexemes and ensures that no object key is reserved by the deserializer.
        if self.remaining.saturating_sub(reserve) <= text.len() {
            return Err(DecodeError::Invalid(
                "JSON exceeds the decoding budget".into(),
            ));
        }
        self.spend(1 + text.len())?;
        let first = text.as_bytes().first();
        let nesting = match first {
            Some(b'[') => 2,
            Some(b'{') => 3,
            _ => 1,
        };
        let remaining = depth
            .checked_sub(nesting)
            .ok_or_else(|| DecodeError::Invalid("JSON nesting limit exceeded".to_owned()))?;
        let (tag, field) = match first {
            Some(b'n') => {
                serde_json::from_str::<()>(text)?;
                return Ok(Value::variant(NULL, Vec::new())?);
            }
            Some(b't' | b'f') => (BOOL, Value::Bool(serde_json::from_str(text)?)),
            Some(b'"') => (STRING, Value::string(serde_json::from_str::<String>(text)?)),
            Some(b'[') => {
                let children: Vec<&RawValue> = serde_json::from_str(text)?;
                let items = children
                    .into_iter()
                    .map(|item| self.read_json(item.get(), remaining, reserve))
                    .collect::<Result<_, _>>()?;
                (ARRAY, Value::sequence(items)?)
            }
            Some(b'{') => {
                let fields: BTreeMap<String, &RawValue> = serde_json::from_str(text)?;
                let mut values = Vec::with_capacity(fields.len());
                for (key, item) in fields {
                    values.push(pair(
                        Value::string(key),
                        self.read_json(item.get(), remaining, reserve)?,
                    )?);
                }
                (OBJECT, Value::sequence(values)?)
            }
            _ if text.contains(['.', 'e', 'E']) => {
                (FLOAT, Value::Float(serde_json::from_str(text)?))
            }
            _ => (INT, Value::Int(serde_json::from_str(text)?)),
        };
        Ok(Value::variant(tag, vec![field])?)
    }
}

enum DecodeError {
    Invalid(String),
    Execution(anyhow::Error),
}

impl From<anyhow::Error> for DecodeError {
    fn from(error: anyhow::Error) -> Self {
        Self::Execution(error)
    }
}

impl From<serde_json::Error> for DecodeError {
    fn from(error: serde_json::Error) -> Self {
        Self::Invalid(error.to_string())
    }
}
