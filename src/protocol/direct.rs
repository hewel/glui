use std::borrow::Cow;

use anyhow::{Context, Result, ensure};
use ibex_seam::{ArrayView, as_latin1_bytes, as_str_cow, as_utf16_bytes};
use ibex_value::Value;
use ibex_vm::Vm;

use super::{Batch, MAX_OPS, Op, Tuple};

pub(crate) fn decode(vm: &Vm, value: Value) -> Result<Vec<Op<'_>>> {
    let array = ArrayView::new(vm, value).context("expected batch array")?;
    ensure!(
        array.len() <= MAX_OPS,
        "operation {MAX_OPS}: batch operation limit exceeded"
    );
    ensure!(
        array.backing_len() == array.len(),
        "operation {}: sparse batch array",
        array.backing_len()
    );
    let mut batch = Batch::new(array.len());
    for (index, value) in array.iter().enumerate() {
        let fields = ArrayView::new(vm, value)
            .with_context(|| format!("operation {index}: expected tuple array"))?;
        ensure!(
            fields.backing_len() == fields.len(),
            "operation {index}: sparse tuple"
        );
        batch.push(DirectTuple { vm, fields })?;
    }
    Ok(batch.ops)
}

struct DirectTuple<'a> {
    vm: &'a Vm,
    fields: ArrayView<'a>,
}

impl<'a> Tuple<'a> for DirectTuple<'a> {
    fn len(&self) -> usize {
        self.fields.len()
    }

    fn number(&self, field: usize) -> Option<f64> {
        self.fields.get(field)?.as_f64()
    }

    fn is_null(&self, field: usize) -> bool {
        self.fields.get(field).is_some_and(Value::is_null)
    }

    fn string(&mut self, field: usize, max_bytes: usize) -> Result<Cow<'a, str>> {
        let value = self.fields.get(field).context("expected string")?;
        if let Some(bytes) = as_latin1_bytes(self.vm, value) {
            // Latin-1 bytes expand to at most two UTF-8 bytes each.
            ensure!(bytes.len() <= max_bytes, "string byte limit exceeded");
            let extra = max_bytes - bytes.len();
            if extra < bytes.len() {
                ensure!(
                    bytes.iter().filter(|&&b| b >= 0x80).take(extra + 1).count() <= extra,
                    "string byte limit exceeded"
                );
            }
            return as_str_cow(self.vm, value).context("expected string");
        }
        // Ibex's UTF-16 Cow conversion is lossy on isolated surrogates. Decode strictly
        // in one pass so the direct path accepts exactly the strings JSON can replay.
        let bytes = as_utf16_bytes(self.vm, value).context("expected string")?;
        ensure!(bytes.len() / 2 <= max_bytes, "string byte limit exceeded");
        let units = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(u16::from_le_bytes);
        let mut text = String::with_capacity(bytes.len().min(max_bytes));
        for ch in char::decode_utf16(units) {
            let ch = ch.ok().context("unpaired UTF-16 surrogate")?;
            ensure!(
                text.len() + ch.len_utf8() <= max_bytes,
                "string byte limit exceeded"
            );
            text.push(ch);
        }
        Ok(Cow::Owned(text))
    }
}

#[cfg(test)]
mod tests;
