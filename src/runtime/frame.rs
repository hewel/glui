use std::{borrow::Cow, time::Instant};

use anyhow::{Context, Result, bail, ensure};
use ibex_heap::TypedArrayKind;
use ibex_seam::{ArrayView, FrameBufferPool, FrameWriter, HostRoot, PublishedFrame};
use ibex_value::Value;
use ibex_vm::Vm;

use super::{Request, Runtime};
use crate::protocol::{
    Batch, MAX_OPS, Op, Tuple,
    direct::read_string,
    schema::{ARITY, ATTR, EL, INSERT, MAX_ARITY, MIN_ARITY, PROP, SET_TEXT, TEXT, VERSION},
};

const HEADER_WORDS: usize = 4;
const MAX_WORDS: usize = HEADER_WORDS + MAX_OPS * MAX_ARITY;
// Frame roots have a separate scope from Runtime's dispatcher and request kinds (0).
const FRAME_ROOTS: u32 = 1;
const FLAG: u32 = 1 << 31;
const NULL_STRING: u32 = u32::MAX;

pub(crate) struct Frames {
    pub(super) pool: FrameBufferPool,
    pub(super) capacity: usize,
    detached_at: Option<(u64, u64)>,
}

// The payload and root outlive the decoded strings, including preflight and replay.
// Only immutable VM access is available to the consumer.
pub(crate) struct FrameResult<'a> {
    vm: &'a mut Vm,
    table: HostRoot,
    pub(super) frame: PublishedFrame,
    #[cfg(test)]
    pub(super) timings: [u64; 4],
}

impl FrameResult<'_> {
    pub(crate) fn decode(&self) -> Result<Vec<Op<'_>>> {
        let table = self
            .vm
            .read_host_root(&self.table)
            .context("frame table root expired")?;
        decode(self.vm, self.frame.as_bytes().as_chunks::<4>().0, table)
    }

    #[cfg(test)]
    pub(super) fn vm(&self) -> &Vm {
        self.vm
    }
}

impl Drop for FrameResult<'_> {
    fn drop(&mut self) {
        self.vm.unpin_turn_roots(FRAME_ROOTS);
    }
}

impl Default for Frames {
    fn default() -> Self {
        Self::new(MAX_WORDS)
    }
}

impl Frames {
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            pool: FrameBufferPool::new(FRAME_ROOTS, 1),
            capacity,
            detached_at: None,
        }
    }

    /// The caller must discard the runtime on error. Never retry a guest turn.
    pub(crate) fn call<'a>(
        &mut self,
        runtime: &'a mut Runtime,
        request: Request<'_>,
        timed: bool,
    ) -> Result<FrameResult<'a>> {
        let start = timed.then(Instant::now);
        let elapsed = || start.map_or(0, |start| start.elapsed().as_nanos() as u64);
        ensure!(
            (HEADER_WORDS..=MAX_WORDS).contains(&self.capacity),
            "invalid frame capacity"
        );
        // Ibex 268e3c8 can reuse a detached external slot while its old nursery
        // registration is still pending. A second registration lets minor GC
        // sweep the live writer. Drain it before reuse, not during VM borrowing.
        let heap = &runtime.vm.heap;
        if self.detached_at == Some((heap.minor_gcs, heap.major_gcs)) {
            runtime
                .vm
                .collect_minor()
                .context("retiring detached frame")?;
        }
        let writer = self
            .pool
            .acquire_writer(&mut runtime.vm, TypedArrayKind::Uint32, self.capacity, true)
            .context("acquiring frame writer")?;
        let dispatched = (|| {
            let args = arguments(runtime, request, &writer)?;
            let prepared_ns = elapsed();
            let result = runtime.call(&args).context("dispatch")?;
            let called_ns = elapsed() - prepared_ns;
            let (result, js_ns, encode_ns) = if timed {
                let fields = envelope(&runtime.vm, result, 3, "frame timing envelope")?;
                (
                    fields.get(0).unwrap(),
                    timing_ns(fields.get(1).unwrap())?,
                    timing_ns(fields.get(2).unwrap())?,
                )
            } else {
                (result, 0, 0)
            };
            let fields = envelope(&runtime.vm, result, 2, "frame result")?;
            let used = fields
                .get(0)
                .and_then(Value::as_f64)
                .filter(|n| {
                    (HEADER_WORDS as f64..=self.capacity as f64).contains(n) && n.fract() == 0.0
                })
                .context("invalid used frame word count")? as usize;
            Ok((
                used,
                fields.get(1).unwrap(),
                [prepared_ns, called_ns, js_ns, encode_ns],
            ))
        })();
        let (used, table, _timings) = match dispatched {
            Ok(result) => result,
            Err(error) => {
                writer.abort(&mut runtime.vm);
                return Err(error);
            }
        };

        // All views have ended. The table must stay rooted while publish takes &mut Vm.
        let table_root = runtime.vm.pin_host_root(table, FRAME_ROOTS);
        let heap = &runtime.vm.heap;
        self.detached_at = writer
            .js_typed_array(&runtime.vm)
            .and_then(|view| view.as_ptr())
            .filter(|ptr| heap.is_nursery(*ptr))
            .map(|_| (heap.minor_gcs, heap.major_gcs));
        let frame = match self.pool.publish(&mut runtime.vm, writer, used) {
            Ok(frame) => frame,
            Err(error) => {
                // publish consumes the writer but can fail before unpinning its roots.
                runtime.vm.unpin_turn_roots(FRAME_ROOTS);
                return Err(error).context("publishing frame");
            }
        };
        Ok(FrameResult {
            vm: &mut runtime.vm,
            table: table_root,
            frame,
            #[cfg(test)]
            timings: _timings,
        })
    }
}

fn arguments(
    runtime: &mut Runtime,
    request: Request<'_>,
    writer: &FrameWriter,
) -> Result<[Value; 5]> {
    let [kind, id, value, height] = runtime.arguments(request)?;
    // The input string allocation can move the writer; load it from its root last.
    let view = writer
        .js_typed_array(&runtime.vm)
        .context("frame writer root expired")?;
    Ok([kind, id, value, height, view])
}

fn envelope<'a>(vm: &'a Vm, value: Value, len: usize, label: &str) -> Result<ArrayView<'a>> {
    let array = ArrayView::new(vm, value).with_context(|| format!("expected {label} array"))?;
    ensure!(
        array.len() == len && array.backing_len() == len,
        "invalid {label} length"
    );
    Ok(array)
}

fn timing_ns(value: Value) -> Result<u64> {
    let ms = value.as_f64().context("expected frame timing number")?;
    let ns = (ms * 1e6).round();
    ensure!(
        ms >= 0.0 && ns < u64::MAX as f64,
        "invalid frame timing duration"
    );
    Ok(ns as u64)
}

fn decode<'a>(vm: &'a Vm, words: &[[u8; 4]], table: Value) -> Result<Vec<Op<'a>>> {
    let [version, ops, used, strings, data @ ..] = words else {
        bail!("truncated frame header");
    };
    let mut data = data;
    ensure!(
        u32::from_le_bytes(*version) == VERSION,
        "frame version mismatch"
    );
    ensure!(
        u32::from_le_bytes(*used) as usize == words.len(),
        "frame used word count mismatch"
    );
    let ops = u32::from_le_bytes(*ops) as usize;
    ensure!(ops <= MAX_OPS, "frame operation count exceeds limit");
    // The checked operation count bounds both products and the subsequent allocation.
    ensure!(
        (ops * MIN_ARITY..=ops * MAX_ARITY).contains(&data.len()),
        "frame word count inconsistent with operation count"
    );
    let strings = u32::from_le_bytes(*strings) as usize;
    ensure!(
        strings <= 2 * ops,
        "frame string count inconsistent with operation count"
    );
    let table = envelope(vm, table, strings, "frame string table")?;
    let mut next_string = 0;
    let mut batch = Batch::new(ops);
    for index in 0..ops {
        let encoded = u32::from_le_bytes(
            *data
                .first()
                .with_context(|| format!("operation {index}: missing opcode"))?,
        );
        let append = encoded == (INSERT | FLAG);
        let opcode = if append { INSERT } else { encoded };
        let &arity = ARITY
            .get(opcode as usize)
            .with_context(|| format!("operation {index}: unknown opcode"))?;
        let (fields, rest) = data
            .split_at_checked(arity)
            .with_context(|| format!("operation {index}: truncated frame instruction"))?;
        ensure!(
            !append || u32::from_le_bytes(fields[3]) == 0,
            "operation {index}: nonzero append operand"
        );
        batch.push_numeric(WordTuple {
            vm,
            table,
            fields,
            opcode,
            append,
            next_string: &mut next_string,
        })?;
        data = rest;
    }
    ensure!(data.is_empty(), "trailing frame words");
    ensure!(next_string == strings, "unused frame string table entries");
    Ok(batch.ops)
}

struct WordTuple<'a, 'frame> {
    vm: &'a Vm,
    table: ArrayView<'a>,
    fields: &'frame [[u8; 4]],
    opcode: u32,
    append: bool,
    next_string: &'frame mut usize,
}

impl WordTuple<'_, '_> {
    fn word(&self, field: usize) -> u32 {
        u32::from_le_bytes(self.fields[field])
    }
}

impl<'a> Tuple<'a> for WordTuple<'a, '_> {
    fn len(&self) -> usize {
        self.fields.len()
    }

    fn number(&self, field: usize) -> Option<f64> {
        match (field, self.opcode) {
            (0, _) => Some(self.opcode.into()),
            (2, EL | ATTR) if self.word(field) & FLAG != 0 => None,
            (2, TEXT | SET_TEXT | PROP) | (3, ATTR | PROP) => None,
            (3, INSERT) if self.append => None,
            _ => Some(self.word(field).into()),
        }
    }

    fn is_null(&self, field: usize) -> bool {
        field == 3
            && (self.append || matches!(self.opcode, ATTR | PROP) && self.word(field) == NULL_STRING)
    }

    fn string(&mut self, field: usize, max_bytes: usize) -> Result<Cow<'a, str>> {
        let word = self.word(field);
        let index = if field == 2 && matches!(self.opcode, EL | ATTR) {
            word & !FLAG
        } else {
            word
        } as usize;
        let value = self
            .table
            .get(index)
            .context("frame string index out of bounds")?;
        // Every occurrence is emitted in encounter order, so no scan or bitmap is
        // needed to reject extra, repeated, or skipped entries in the table.
        ensure!(
            index == *self.next_string,
            "out-of-order frame string index"
        );
        let s = read_string(self.vm, value, max_bytes)?;
        *self.next_string += 1;
        Ok(s)
    }
}

#[cfg(test)]
mod tests;
