use std::borrow::Cow;

use anyhow::{Context, Result, anyhow, bail, ensure};

mod direct;
#[cfg(test)]
pub(crate) mod json;

pub(crate) use direct::decode;
#[cfg(test)]
pub(crate) use json::decode_json;

pub(crate) type Id = u32;
pub(crate) const MAX_OPS: usize = 65_536;
const MAX_STRING_BYTES: usize = 1 << 20;
const MAX_BATCH_STRING_BYTES: usize = 8 << 20;
const MAX_FIELDS: usize = 4;
const MAX_OPCODE_BYTES: usize = "setText".len();

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Op<'a> {
    Element(Id, Cow<'a, str>),
    Text(Id, Cow<'a, str>),
    SetText(Id, Cow<'a, str>),
    Attr(Id, Cow<'a, str>, Option<Cow<'a, str>>),
    Insert(Id, Id, Option<Id>),
    Remove(Id),
}

trait Tuple<'a> {
    fn len(&self) -> usize;
    fn number(&self, field: usize) -> Option<f64>;
    fn is_null(&self, field: usize) -> bool;
    fn string(&mut self, field: usize, max_bytes: usize) -> Result<Cow<'a, str>>;
}

struct Batch<'a> {
    ops: Vec<Op<'a>>,
    string_bytes_left: usize,
}

impl<'a> Batch<'a> {
    fn new(capacity: usize) -> Self {
        Self {
            ops: Vec::with_capacity(capacity),
            string_bytes_left: MAX_BATCH_STRING_BYTES,
        }
    }

    fn push(&mut self, tuple: impl Tuple<'a>) -> Result<()> {
        let index = self.ops.len();
        let op = self
            .decode_tuple(tuple)
            .map_err(|err| anyhow!("operation {index}: {err:#}"))?;
        self.ops.push(op);
        Ok(())
    }

    fn decode_tuple(&mut self, mut tuple: impl Tuple<'a>) -> Result<Op<'a>> {
        ensure!(
            tuple.len() != 0 && tuple.len() <= MAX_FIELDS,
            "invalid tuple length"
        );
        let kind = self.read_string(&mut tuple, 0, MAX_OPCODE_BYTES)?;
        let arity = match kind.as_ref() {
            "el" | "text" | "setText" => 3,
            "attr" | "insert" => 4,
            "remove" => 2,
            _ => bail!("field 0: unknown opcode"),
        };
        ensure!(
            tuple.len() == arity,
            "wrong tuple length (expected {arity})"
        );
        let id = read_id(&tuple, 1)?;
        Ok(match kind.as_ref() {
            "el" => Op::Element(id, self.read_name(&mut tuple, 2)?),
            "text" => Op::Text(id, self.read_string(&mut tuple, 2, MAX_STRING_BYTES)?),
            "setText" => Op::SetText(id, self.read_string(&mut tuple, 2, MAX_STRING_BYTES)?),
            "attr" => {
                let name = self.read_name(&mut tuple, 2)?;
                let value = if tuple.is_null(3) {
                    None
                } else {
                    Some(self.read_string(&mut tuple, 3, MAX_STRING_BYTES)?)
                };
                Op::Attr(id, name, value)
            }
            "insert" => Op::Insert(
                id,
                read_id(&tuple, 2)?,
                if tuple.is_null(3) {
                    None
                } else {
                    Some(read_id(&tuple, 3)?)
                },
            ),
            "remove" => Op::Remove(id),
            _ => unreachable!("opcode validated by arity check"),
        })
    }

    fn read_string(
        &mut self,
        tuple: &mut impl Tuple<'a>,
        field: usize,
        max_bytes: usize,
    ) -> Result<Cow<'a, str>> {
        let value = tuple
            .string(field, max_bytes.min(self.string_bytes_left))
            .with_context(|| format!("field {field}"))?;
        self.string_bytes_left -= value.len();
        Ok(value)
    }

    fn read_name(&mut self, tuple: &mut impl Tuple<'a>, field: usize) -> Result<Cow<'a, str>> {
        let name = self.read_string(tuple, field, MAX_STRING_BYTES)?;
        // Use an ASCII subset of XML names for the bridge's HTML local names.
        let mut bytes = name.bytes();
        ensure!(
            bytes
                .next()
                .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
                && bytes
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':')),
            "field {field}: invalid name"
        );
        Ok(name)
    }
}

fn read_id<'a>(tuple: &impl Tuple<'a>, field: usize) -> Result<Id> {
    let id = tuple
        .number(field)
        .filter(|n| (0.0..=f64::from(Id::MAX)).contains(n) && n.fract() == 0.0)
        .with_context(|| format!("field {field}: expected a u32 logical id"))?;
    Ok(id as Id)
}
