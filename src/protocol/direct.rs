use std::borrow::Cow;

use anyhow::{Context, Result, ensure};
use ibex_seam::{ArrayView, as_latin1_bytes, as_str_cow, as_utf16_bytes};
use ibex_value::Value;
use ibex_vm::Vm;

use super::{Batch, MAX_OPS, Op, Tuple};

pub(crate) fn decode(vm: &Vm, value: Value) -> Result<Vec<Op<'_>>> {
    decode_with(vm, value, Batch::push)
}

#[cfg(feature = "gui-bench")]
pub(crate) fn decode_numeric(vm: &Vm, value: Value) -> Result<Vec<Op<'_>>> {
    decode_with(vm, value, Batch::push_numeric)
}

#[cfg(feature = "gui-bench")]
pub(crate) fn decode_styles<'a>(
    vm: &'a Vm,
    value: Value,
    classes: &'static [&'static str],
) -> Result<Vec<Op<'a>>> {
    decode_with(vm, value, |batch, tuple| {
        batch.push_direct(tuple, Some(classes))
    })
}

fn decode_with<'a>(
    vm: &'a Vm,
    value: Value,
    push: impl Fn(&mut Batch<'a>, DirectTuple<'a>) -> Result<()>,
) -> Result<Vec<Op<'a>>> {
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
        push(&mut batch, DirectTuple { vm, fields })?;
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
        read_string(self.vm, value, max_bytes)
    }
}

pub(crate) fn read_string(vm: &Vm, value: Value, max_bytes: usize) -> Result<Cow<'_, str>> {
    if let Some(bytes) = as_latin1_bytes(vm, value) {
        // Latin-1 bytes expand to at most two UTF-8 bytes each.
        ensure!(bytes.len() <= max_bytes, "string byte limit exceeded");
        let extra = max_bytes - bytes.len();
        if extra < bytes.len() {
            ensure!(
                bytes.iter().filter(|&&b| b >= 0x80).take(extra + 1).count() <= extra,
                "string byte limit exceeded"
            );
        }
        return as_str_cow(vm, value).context("expected string");
    }
    // Ibex's UTF-16 Cow conversion is lossy on isolated surrogates. Decode strictly
    // in one pass so the direct path accepts exactly the strings JSON can replay.
    let bytes = as_utf16_bytes(vm, value).context("expected string")?;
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

#[cfg(test)]
mod tests;
