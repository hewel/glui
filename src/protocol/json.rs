use std::{borrow::Cow, mem};

use anyhow::{Result, anyhow, bail, ensure};
use serde_json::Value as Json;

use super::{Batch, MAX_BATCH_STRING_BYTES, MAX_OPS, Op, Tuple};

// Escaping can take six JSON bytes per decoded byte. The rest covers tuple syntax and ids.
const MAX_JSON_BYTES: usize = MAX_BATCH_STRING_BYTES * 6 + MAX_OPS * 64 + 2;

pub(crate) fn decode_json(encoded: &str) -> Result<Vec<Op<'static>>> {
    from_values(parse(encoded)?)
}

pub(crate) fn parse(encoded: &str) -> Result<Vec<Json>> {
    ensure!(
        encoded.len() <= MAX_JSON_BYTES,
        "JSON batch byte limit exceeded"
    );
    // Keep the original prototype's Vec<Value> intermediate for an honest baseline.
    let values: Vec<Json> =
        serde_json::from_str(encoded).map_err(|_| anyhow!("invalid JSON batch"))?;
    ensure!(
        values.len() <= MAX_OPS,
        "operation {MAX_OPS}: batch operation limit exceeded"
    );
    Ok(values)
}

pub(crate) fn from_values(values: Vec<Json>) -> Result<Vec<Op<'static>>> {
    let mut batch = Batch::new(values.len());
    for (index, value) in values.into_iter().enumerate() {
        let Json::Array(fields) = value else {
            bail!("operation {index}: expected tuple array");
        };
        batch.push(JsonTuple { fields })?;
    }
    Ok(batch.ops)
}

struct JsonTuple {
    fields: Vec<Json>,
}

impl Tuple<'static> for JsonTuple {
    fn len(&self) -> usize {
        self.fields.len()
    }

    fn number(&self, field: usize) -> Option<f64> {
        // JSON.stringify emits valid u32 ids as decimal integers. Do not round fractional
        // wire values to integers just because the JSON number representation uses f64.
        self.fields[field].as_u64().map(|value| value as f64)
    }

    fn is_null(&self, field: usize) -> bool {
        self.fields[field].is_null()
    }

    fn string(&mut self, field: usize, max_bytes: usize) -> Result<Cow<'static, str>> {
        let Json::String(value) = mem::take(&mut self.fields[field]) else {
            bail!("expected string");
        };
        ensure!(value.len() <= max_bytes, "string byte limit exceeded");
        Ok(Cow::Owned(value))
    }
}

#[cfg(test)]
mod tests;
