use std::rc::Rc;

use anyhow::{Context, Result, bail, ensure};
use glui_bytecode::{Builtin, Id, Program, SlotInput};

mod exec;
mod retained;
mod sequence;
mod verify;

pub use exec::{BitArray, Dict};
pub use sequence::{Sequence, SequenceWeak};
pub use verify::{ExecutionPlan, Step};

#[cfg(test)]
mod tests;

#[derive(Clone, Debug)]
pub enum Value {
    Int(i64),
    Float(f64),
    Bool(bool),
    Text(Rc<String>),
    BitArray(Rc<BitArray>),
    Variant(Rc<Variant>),
    List(Sequence),
    Closure(Rc<Closure>),
    Dict(Rc<Dict>),
}

impl glui_bytecode::MotionValue for Value {
    fn boolean(&self) -> Option<bool> {
        self.bool().ok()
    }

    fn record(&self) -> Option<(u16, &[Self])> {
        match self {
            Self::Variant(v) => Some((v.tag, &v.fields)),
            _ => None,
        }
    }

    fn name(&self) -> Option<&str> {
        self.text().ok()
    }

    fn items(&self) -> Option<impl ExactSizeIterator<Item = &Self>> {
        self.list_iter().ok()
    }

    fn integer(&self) -> Option<i64> {
        self.int().ok()
    }

    fn coordinate(&self) -> Option<f64> {
        self.float().ok()
    }
}

#[derive(Debug)]
pub struct Variant {
    pub tag: u16,
    pub fields: Vec<Value>,
    metadata: Metadata,
}

#[derive(Clone, Copy, Debug, Default)]
struct Metadata {
    depth: u16,
    contains_closure: bool,
}

// A mounted level can contain a Node, its child list and all four modifier
// constructors. Leave room at the leaf for nested style lists and rules.
const VALUE_DEPTH_LIMIT: usize =
    6 * glui_bytecode::abi::UI_DEPTH_LIMIT + 2 * glui_bytecode::abi::STYLE_DEPTH_LIMIT;
const _: () = assert!(VALUE_DEPTH_LIMIT <= u16::MAX as usize);
// Keep recursive codecs and dictionary operations on their original stack budget.
const RECURSIVE_DEPTH_LIMIT: usize = 64;
/// Maximum total JSON source bytes decoded in a turn, including HTTP bodies.
pub const JSON_BYTE_LIMIT: usize = 10 * 1024 * 1024;

impl Metadata {
    fn include(&mut self, child: &Value) -> Result<()> {
        let depth = child.depth() + 1;
        ensure!(depth <= VALUE_DEPTH_LIMIT, "value nesting limit exceeded");
        self.depth = self.depth.max(depth as u16);
        self.contains_closure |= child.contains_closure();
        Ok(())
    }

    fn for_fields(fields: &[Value]) -> Result<Self> {
        let mut metadata = Self {
            depth: 1,
            contains_closure: false,
        };
        for field in fields {
            metadata.include(field)?;
        }
        Ok(metadata)
    }
}

#[derive(Debug)]
pub struct Closure {
    function: Id,
    captures: Captures,
    depth: u16,
}

#[derive(Debug)]
enum Captures {
    None,
    One(Value),
    Many(Box<[Value]>),
}

impl Closure {
    fn captureless(function: Id) -> Self {
        Self {
            function,
            captures: Captures::None,
            depth: 1,
        }
    }

    fn captures(&self) -> &[Value] {
        match &self.captures {
            Captures::None => &[],
            Captures::One(value) => std::slice::from_ref(value),
            Captures::Many(values) => values,
        }
    }
}

// Rc clones are shallow. When the last reference goes away, defer deep
// children to the outermost destructor instead of nesting Rust drop glue.
// Ordinary values never touch the queue. No borrow spans a destructor.
fn drop_deep(value: &mut Value) {
    if value.depth() < 32 {
        return;
    }
    thread_local! {
        static PENDING: std::cell::RefCell<Option<Vec<Value>>> = const { std::cell::RefCell::new(None) };
    }
    PENDING.with(|pending| {
        let value = std::mem::replace(value, Value::Bool(false));
        {
            let mut queue = pending.borrow_mut();
            if let Some(queue) = queue.as_mut() {
                queue.push(value);
                return;
            }
            *queue = Some(Vec::new());
        }
        drop(value);
        loop {
            let child = pending.borrow_mut().as_mut().unwrap().pop();
            let Some(child) = child else { break };
            drop(child);
        }
        *pending.borrow_mut() = None;
    });
}

impl Drop for Variant {
    fn drop(&mut self) {
        if self.metadata.depth > 32 {
            self.fields.iter_mut().for_each(drop_deep);
        }
    }
}

impl Drop for Closure {
    fn drop(&mut self) {
        if self.depth > 32 {
            match &mut self.captures {
                Captures::None => {}
                Captures::One(value) => drop_deep(value),
                Captures::Many(values) => values.iter_mut().for_each(drop_deep),
            }
        }
    }
}

impl Value {
    fn depth(&self) -> usize {
        match self {
            Self::Variant(v) => usize::from(v.metadata.depth),
            Self::List(v) => usize::from(v.metadata().depth),
            Self::Closure(v) => usize::from(v.depth),
            Self::Dict(v) => v.depth(),
            _ => 0,
        }
    }

    pub fn contains_closure(&self) -> bool {
        match self {
            Self::Closure(_) => true,
            Self::Variant(v) => v.metadata.contains_closure,
            Self::List(v) => v.metadata().contains_closure,
            Self::Dict(v) => v.contains_closure(),
            _ => false,
        }
    }

    pub fn variant(tag: u16, fields: Vec<Value>) -> Result<Self> {
        let metadata = Metadata::for_fields(&fields)?;
        Ok(Self::Variant(Rc::new(Variant {
            tag,
            fields,
            metadata,
        })))
    }

    pub fn sequence(items: Vec<Value>) -> Result<Self> {
        Ok(Self::List(Sequence::prepend(items, None)?))
    }

    pub fn string(s: impl Into<String>) -> Self {
        Self::Text(Rc::new(s.into()))
    }

    pub fn bit_array(bytes: Vec<u8>) -> Self {
        Self::BitArray(Rc::new(BitArray::from_bytes(bytes)))
    }

    pub fn bits(&self) -> Result<&BitArray> {
        match self {
            Self::BitArray(bits) => Ok(bits),
            _ => bail!("expected a bit array"),
        }
    }

    pub fn float(&self) -> Result<f64> {
        match self {
            Self::Float(value) => Ok(*value),
            _ => bail!("expected a float"),
        }
    }

    pub fn int(&self) -> Result<i64> {
        match self {
            Self::Int(n) => Ok(*n),
            _ => bail!("expected an integer"),
        }
    }

    pub fn text(&self) -> Result<&str> {
        Ok(self.text_rc()?.as_str())
    }

    pub fn field(&self, index: u16) -> Result<&Value> {
        match self {
            Self::Variant(variant) => variant.fields.get(usize::from(index)),
            Self::List(items) if index == 0 => items.head(),
            Self::List(_) if index == 1 => bail!("list tail is not a borrowed field"),
            Self::List(_) => None,
            _ => bail!("expected a variant or list"),
        }
        .with_context(|| format!("invalid field index {index}"))
    }

    pub fn list(&self) -> Result<&[Value]> {
        Ok(self.sequence_ref()?.as_slice())
    }

    pub fn list_iter(&self) -> Result<impl ExactSizeIterator<Item = &Value>> {
        Ok(self.sequence_ref()?.iter())
    }

    /// Visits the values held by a list's storage, including discarded chunk
    /// prefixes and cached flat entries. Intended for conservative memory
    /// accounting; use [`Self::list_iter`] to traverse the logical list.
    pub fn retained_list_iter(&self) -> Result<impl Iterator<Item = &Value>> {
        Ok(self.sequence_ref()?.retained_items())
    }

    fn sequence_ref(&self) -> Result<&Sequence> {
        match self {
            Self::List(items) => Ok(items),
            _ => bail!("expected a list"),
        }
    }

    fn bool(&self) -> Result<bool> {
        match self {
            Self::Bool(value) => Ok(*value),
            _ => bail!("expected a boolean"),
        }
    }

    fn text_rc(&self) -> Result<&Rc<String>> {
        match self {
            Self::Text(text) => Ok(text),
            _ => bail!("expected text"),
        }
    }

    fn tag(&self) -> Result<u16> {
        match self {
            Self::Variant(variant) => Ok(variant.tag),
            Self::Bool(value) => Ok(u16::from(*value)),
            Self::List(items) => Ok(u16::from(!items.is_empty())),
            _ => bail!("expected a variant, boolean, or list"),
        }
    }

    fn closure(&self) -> Result<&Closure> {
        match self {
            Self::Closure(closure) => Ok(closure),
            _ => bail!("expected a closure"),
        }
    }
}

pub struct Vm {
    program: Program,
    execution: exec::Execution,
    row_work: usize,
    // Active row's remaining allowance at the last aggregate debit.
    row_checkpoint: Option<usize>,
    comparison_work: usize,
}

// Deferred row renderers share one finite pool, not a fresh turn per key.
// A single renderer, event handler or slot still gets at most WORK_LIMIT.
const ROW_WORK_LIMIT: usize = 4 * exec::WORK_LIMIT;
const COMPARISON_WORK_LIMIT: usize = 4 * 1024 * 1024;

impl Vm {
    /// Verifies the complete program, including functions not called by an entry point.
    pub fn new(program: Program) -> Result<Self> {
        verify::program(&program)?;
        let execution = exec::Execution::new(&program);
        Ok(Self {
            program,
            execution,
            row_work: ROW_WORK_LIMIT,
            row_checkpoint: None,
            comparison_work: COMPARISON_WORK_LIMIT,
        })
    }

    pub fn program(&self) -> &Program {
        &self.program
    }

    /// Start a turn with separate limits for ordinary execution and deferred rows.
    pub fn begin(&mut self) {
        assert!(
            self.row_checkpoint.is_none(),
            "cannot begin a turn in a row"
        );
        self.execution.begin();
        self.row_work = ROW_WORK_LIMIT;
        self.comparison_work = COMPARISON_WORK_LIMIT;
    }

    fn settle_row(&mut self) {
        if let Some(checkpoint) = self.row_checkpoint {
            self.row_work -= checkpoint - self.execution.remaining();
        }
    }

    /// Run all calls for one row under a single cap. Nested rows have their
    /// own caps but share the turn's row pool, including work spent on errors.
    pub fn with_row_budget<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        self.settle_row();
        let allowance = self.row_work.min(exec::WORK_LIMIT);
        let nested = self.row_checkpoint.replace(allowance).is_some();
        let saved = self.execution.swap_allowance(allowance);
        let result = f(self);
        self.settle_row();
        // Resume a suspended row from a fresh checkpoint, not its original
        // allowance: its work before this scope has already been charged.
        self.row_checkpoint = nested.then_some(saved.min(self.row_work));
        self.execution
            .swap_allowance(self.row_checkpoint.unwrap_or(saved));
        result
    }

    /// Evaluate a deferred keyed row.
    pub fn render_row(&mut self, renderer: &Value) -> Result<Value> {
        self.with_row_budget(|vm| vm.apply(renderer, &[]))
    }

    pub fn call(&mut self, id: Id, args: &[&Value]) -> Result<Value> {
        exec::target(&self.program, id, args.len())?;
        self.execution
            .call(&self.program, id, &[], args.iter().copied(), 0)
    }

    /// Evaluate a verified slot, loading its model and ordered inputs directly
    /// into the call frame without cloning an argument vector.
    pub fn call_slot<'a>(
        &mut self,
        index: usize,
        model: &'a Value,
        resolve: impl FnMut(&SlotInput) -> &'a Value,
    ) -> Result<Value> {
        let slot = self.program.slots.get(index).context("invalid slot")?;
        self.execution.used_random = false;
        let args = std::iter::once(model).chain(slot.inputs.iter().map(resolve));
        self.execution
            .call(&self.program, slot.function, &[], args, 0)
    }

    /// Query immediately after `call_slot`, including random draws in callees.
    pub fn slot_used_random(&self) -> bool {
        self.execution.used_random
    }

    pub fn apply(&mut self, fun: &Value, args: &[&Value]) -> Result<Value> {
        let closure = fun.closure()?;
        exec::target(
            &self.program,
            closure.function,
            closure
                .captures()
                .len()
                .checked_add(args.len())
                .context("closure arity overflow")?,
        )?;
        self.execution.call(
            &self.program,
            closure.function,
            closure.captures(),
            args.iter().copied(),
            0,
        )
    }

    /// Compare representations without spending application or row work.
    /// Only `Some(true)` permits reuse. Both this check and the sum of all
    /// checks in the turn are bounded; exhaustion or excess depth yields None.
    pub fn same_bounded(&mut self, a: &Value, b: &Value, budget: usize) -> Option<bool> {
        let allowance = budget.min(self.comparison_work);
        if allowance == 0 {
            return None;
        }
        let saved = self.execution.swap_allowance(allowance);
        let result = self.same(a, b);
        self.comparison_work -= allowance - self.execution.swap_allowance(saved);
        result.ok()
    }

    /// Inspect retained callbacks without consuming execution or reuse work.
    pub fn same_for_inspection(&mut self, a: &Value, b: &Value, budget: usize) -> Option<bool> {
        let saved = self.execution.swap_allowance(budget);
        let result = self.same(a, b);
        self.execution.swap_allowance(saved);
        result.ok()
    }

    /// Compares values for retained UI reuse, distinguishing observable
    /// representations such as `0.0` and `-0.0`, including inside captures.
    /// This does not implement Gleam's `==` operator.
    pub fn same(&mut self, a: &Value, b: &Value) -> Result<bool> {
        self.execution
            .compare(a, b, 0, exec::Comparison::Representation)
    }
}

fn builtin_arity(builtin: &Builtin) -> usize {
    match builtin {
        Builtin::Fold => 3,
        Builtin::Map
        | Builtin::Filter
        | Builtin::Any
        | Builtin::All
        | Builtin::Append
        | Builtin::Sort
        | Builtin::IntCompare => 2,
        Builtin::Reverse | Builtin::Length | Builtin::IsEmpty | Builtin::Trim => 1,
    }
}
