use super::{Captures, Closure, Metadata, Sequence, Value, sequence};
use anyhow::{Context, Result, bail, ensure};
use glui_bytecode::{Binary, Function, Id, Op, Program, Reg};
use std::rc::Rc;

mod bits;
mod builtins;
mod literals;
mod stdlib;

use literals::Literals;

pub use bits::BitArray;
pub use stdlib::Dict;

pub(super) const WORK_LIMIT: usize = 1_000_000;
pub(super) const CALL_DEPTH_LIMIT: usize = 64;
// Oversized frames are legal but shouldn't remain pinned in the recycler.
const CACHED_REGISTER_LIMIT: usize = 4096;

type Registers = [Option<Value>];
type Frame = Vec<Option<Value>>;
const SMALL_FRAME: usize = 8;

fn tiny_leaf(function: &Function) -> bool {
    usize::from(function.registers) <= SMALL_FRAME
        && function.code.len() <= 16
        && function.code.iter().all(|op| {
            matches!(
                op,
                Op::Int(..)
                    | Op::Float(..)
                    | Op::Bool(..)
                    | Op::Text(..)
                    | Op::Move(..)
                    | Op::Field(..)
                    | Op::Add(..)
                    | Op::Sub(..)
                    | Op::Mul(..)
                    | Op::Binary(..)
                    | Op::Not(..)
                    | Op::SwitchTag(..)
                    | Op::Jump(..)
                    | Op::Return(..)
            )
        })
}

fn clear_locals(locals: &mut Registers) {
    for slot in locals {
        if slot.is_some() {
            *slot = None;
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Comparison {
    Gleam,
    Representation,
}

// Resume only unvisited siblings, never materialize a whole list or recurse
// through a chain of single-child nodes.
enum Siblings<'a> {
    Fields(&'a [Value], &'a [Value]),
    Lists(sequence::Iter<'a>, sequence::Iter<'a>),
}

impl<'a> Siblings<'a> {
    fn next(&mut self) -> Option<(&'a Value, &'a Value)> {
        match self {
            Self::Fields(a, b) => {
                let (left, rest) = a.split_first()?;
                *a = rest;
                let (right, rest) = b.split_first()?;
                *b = rest;
                Some((left, right))
            }
            Self::Lists(a, b) if !a.shares_remaining(b) => Some((a.next()?, b.next()?)),
            _ => None,
        }
    }

    fn has_more(&self) -> bool {
        match self {
            Self::Fields(a, _) => !a.is_empty(),
            Self::Lists(a, b) => !a.shares_remaining(b),
        }
    }
}

pub(super) struct Execution {
    pub(super) used_random: bool,
    frames: Vec<Frame>,
    leaves: Vec<bool>,
    tail_args: Vec<Value>,
    literals: Vec<Literals>,
    remaining: usize,
    json: stdlib::JsonBudget,
}

enum Exit<'a> {
    Return(Value),
    TailCall(Id, &'a [Reg]),
    TailApply(Reg, &'a [Reg]),
}

fn site(function: &Function, pc: usize) -> String {
    let name = &function.name;
    let preceding = function
        .locations
        .partition_point(|&(start, _)| usize::from(start) <= pc);
    match preceding.checked_sub(1) {
        Some(i) => format!(
            "in bytecode function `{name}` at {} (instruction {pc})",
            function.locations[i].1
        ),
        None => format!("in bytecode function `{name}` (instruction {pc})"),
    }
}

pub(super) fn target(program: &Program, id: Id, arity: usize) -> Result<&Function> {
    let function = program
        .functions
        .get(usize::from(id))
        .with_context(|| format!("invalid function index {id}"))?;
    ensure!(
        arity == usize::from(function.arity),
        "function `{}` expects {} arguments, got {arity}",
        function.name,
        function.arity
    );
    Ok(function)
}

impl Execution {
    pub(super) fn new(program: &Program) -> Self {
        Self {
            used_random: false,
            frames: Vec::new(),
            leaves: program.functions.iter().map(tiny_leaf).collect(),
            tail_args: Vec::new(),
            literals: Literals::prepare(program),
            remaining: WORK_LIMIT,
            json: stdlib::JsonBudget::default(),
        }
    }

    fn literal(&self, id: Id, pc: usize) -> Value {
        self.literals[usize::from(id)]
            .get(pc)
            .expect("prepared literal")
            .value
            .clone()
    }

    fn prepared(&mut self, id: Id, pc: usize, depth: usize) -> Result<Option<Value>> {
        let Some(literal) = self.literals[usize::from(id)].get(pc) else {
            return Ok(None);
        };
        let work = literal.cost.work as usize;
        if work > self.remaining || depth + usize::from(literal.cost.depth) >= CALL_DEPTH_LIMIT {
            // Execute normally so a limit error retains its original location.
            return Ok(None);
        }
        let value = literal.value.clone();
        self.spend(work)?;
        Ok(Some(value))
    }

    pub(super) fn begin(&mut self) {
        self.remaining = WORK_LIMIT;
        self.json = stdlib::JsonBudget::default();
    }

    fn spend(&mut self, work: usize) -> Result<()> {
        if work > self.remaining {
            self.remaining = 0;
            bail!("bytecode execution budget exceeded");
        }
        self.remaining -= work;
        Ok(())
    }

    pub(super) fn remaining(&self) -> usize {
        self.remaining
    }

    pub(super) fn swap_allowance(&mut self, allowance: usize) -> usize {
        std::mem::replace(&mut self.remaining, allowance)
    }

    fn equal(&mut self, left: &Value, right: &Value, nesting: usize) -> Result<bool> {
        self.compare(left, right, nesting, Comparison::Gleam)
    }

    pub(super) fn compare<'a>(
        &mut self,
        mut left: &'a Value,
        mut right: &'a Value,
        nesting: usize,
        mode: Comparison,
    ) -> Result<bool> {
        // Only dictionary lookup re-enters comparison recursively.
        ensure!(
            nesting <= crate::RECURSIVE_DEPTH_LIMIT,
            "dictionary nesting limit exceeded"
        );
        // A pair of lists needs two pending sibling cursors. Keep shallow
        // comparisons allocation-free without recursing on deeply nested data.
        let mut inline = [None, None];
        let mut depth = 0usize;
        let mut overflow = Vec::new();
        loop {
            self.spend(1)?;
            let mut children = match (left, right) {
                (Value::Variant(a), Value::Variant(b)) if !Rc::ptr_eq(a, b) => {
                    if a.tag != b.tag || a.fields.len() != b.fields.len() {
                        return Ok(false);
                    }
                    Some(Siblings::Fields(&a.fields, &b.fields))
                }
                (Value::Closure(a), Value::Closure(b)) if !Rc::ptr_eq(a, b) => {
                    if a.function != b.function || a.captures().len() != b.captures().len() {
                        return Ok(false);
                    }
                    Some(Siblings::Fields(a.captures(), b.captures()))
                }
                (Value::List(a), Value::List(b)) => {
                    if a.len() != b.len() {
                        return Ok(false);
                    }
                    Some(Siblings::Lists(a.iter(), b.iter()))
                }
                _ => {
                    let equal = match (left, right) {
                        (Value::Variant(_), Value::Variant(_))
                        | (Value::Closure(_), Value::Closure(_)) => true,
                        (Value::Int(a), Value::Int(b)) => a == b,
                        (Value::Float(a), Value::Float(b)) => match mode {
                            Comparison::Gleam => a == b,
                            Comparison::Representation => a.to_bits() == b.to_bits(),
                        },
                        (Value::Bool(a), Value::Bool(b)) => a == b,
                        (Value::BitArray(a), Value::BitArray(b)) => self.same_bits(a, b)?,
                        (Value::Dict(a), Value::Dict(b)) => {
                            Rc::ptr_eq(a, b)
                                || match mode {
                                    Comparison::Gleam => a.equal(b, self, nesting + 1)?,
                                    Comparison::Representation => {
                                        a.same_representation(b, self, nesting + 1)?
                                    }
                                }
                        }
                        (Value::Text(a), Value::Text(b)) => {
                            Rc::ptr_eq(a, b)
                                || (a.len() == b.len() && {
                                    self.spend(a.len())?;
                                    a == b
                                })
                        }
                        _ => false,
                    };
                    if !equal {
                        return Ok(false);
                    }
                    None
                }
            };
            loop {
                let Some(mut siblings) = children.take().or_else(|| {
                    depth = depth.checked_sub(1)?;
                    if depth < inline.len() {
                        inline[depth].take()
                    } else {
                        overflow.pop()
                    }
                }) else {
                    return Ok(true);
                };
                if let Some(pair) = siblings.next() {
                    (left, right) = pair;
                    if siblings.has_more() {
                        if depth < inline.len() {
                            inline[depth] = Some(siblings);
                        } else {
                            overflow.push(siblings);
                        }
                        depth += 1;
                    }
                    break;
                }
            }
        }
    }

    fn prepare<'a>(
        &mut self,
        function: &Function,
        captures: &'a [Value],
        args: impl Iterator<Item = &'a Value>,
    ) -> Result<Frame> {
        let count = usize::from(function.registers);
        self.spend(count)?;
        let mut registers = self.frames.pop().unwrap_or_default();
        registers.resize_with(count, || None);
        for (register, arg) in registers.iter_mut().zip(captures.iter().chain(args)) {
            *register = Some(arg.clone());
        }
        Ok(registers)
    }

    fn recycle(&mut self, mut registers: Frame) {
        if registers.capacity() <= CACHED_REGISTER_LIMIT {
            registers.clear();
            self.frames.push(registers);
        }
    }

    fn call_leaf<'a>(
        &mut self,
        program: &Program,
        id: Id,
        arg: impl Fn(usize) -> &'a Value,
        depth: usize,
    ) -> Result<Value> {
        ensure!(
            depth < CALL_DEPTH_LIMIT,
            "bytecode call depth limit exceeded"
        );
        let function = &program.functions[usize::from(id)];
        let count = usize::from(function.registers);
        self.spend(count).with_context(|| site(function, 0))?;
        let mut stack = [const { None }; SMALL_FRAME];
        for i in 0..usize::from(function.arity) {
            stack[i] = Some(arg(i).clone());
        }
        let mut pc = 0;
        match self
            .execute(program, id, &mut stack[..count], depth, &mut pc)
            .with_context(|| site(function, pc))?
        {
            Exit::Return(value) => Ok(value),
            _ => unreachable!("leaf functions cannot tail call"),
        }
    }

    fn install_tail_args(&mut self, registers: &mut Registers) {
        let arity = self.tail_args.len();
        for (slot, value) in registers.iter_mut().zip(self.tail_args.drain(..)) {
            *slot = Some(value);
        }
        clear_locals(&mut registers[arity..]);
        if self.tail_args.capacity() > CACHED_REGISTER_LIMIT {
            self.tail_args = Vec::new();
        }
    }

    fn restart(&mut self, registers: &mut Registers, args: &[Reg], arity: Reg) {
        if args.iter().copied().eq(0..arity) {
            clear_locals(&mut registers[args.len()..]);
        } else if args.len() <= SMALL_FRAME {
            // Read all sources before overwriting any, including repeated sources.
            let mut scratch = [const { None }; SMALL_FRAME];
            for (slot, &reg) in scratch.iter_mut().zip(args) {
                *slot = Some(read(registers, reg).clone());
            }
            registers[..args.len()].swap_with_slice(&mut scratch[..args.len()]);
            clear_locals(&mut registers[args.len()..]);
        } else {
            self.tail_args
                .extend(args.iter().map(|&reg| read(registers, reg).clone()));
            self.install_tail_args(registers);
        }
    }

    pub(super) fn call<'a>(
        &mut self,
        program: &Program,
        mut id: Id,
        captures: &'a [Value],
        args: impl Iterator<Item = &'a Value>,
        depth: usize,
    ) -> Result<Value> {
        ensure!(
            depth < CALL_DEPTH_LIMIT,
            "bytecode call depth limit exceeded"
        );
        let mut function = &program.functions[usize::from(id)];
        let mut registers = self
            .prepare(function, captures, args)
            .with_context(|| site(function, 0))?;
        let mut pc = 0;
        let result = loop {
            let (next_id, captures, args) =
                match self.execute(program, id, &mut registers, depth, &mut pc) {
                    Ok(Exit::Return(value)) => break Ok(value),
                    Ok(Exit::TailCall(id, args)) => (id, &[][..], args),
                    Ok(Exit::TailApply(reg, args)) => {
                        match closure_target(program, read(&registers, reg), args.len()) {
                            Ok((id, captures)) => (id, captures, args),
                            Err(err) => break Err(err),
                        }
                    }
                    Err(err) => break Err(err),
                };
            let next = &program.functions[usize::from(next_id)];
            let count = usize::from(next.registers);
            if let Err(err) = self.spend(count.max(registers.len())) {
                break Err(err);
            }
            // Only the arguments need a parallel copy. A forwarding tail call
            // leaves them in place; any other assignment uses reusable scratch.
            let forward = captures.is_empty() && args.iter().copied().eq(0..next.arity);
            if !forward {
                self.tail_args.extend(
                    captures
                        .iter()
                        .chain(args.iter().map(|&reg| read(&registers, reg)))
                        .cloned(),
                );
            }
            if registers.len() >= count {
                registers.truncate(count);
            } else {
                registers.resize_with(count, || None);
            }
            if forward {
                clear_locals(&mut registers[args.len()..]);
            } else {
                self.install_tail_args(&mut registers);
            }
            function = next;
            id = next_id;
            pc = 0;
        };
        self.recycle(registers);
        result.with_context(|| site(function, pc))
    }

    fn execute<'p>(
        &mut self,
        program: &'p Program,
        id: Id,
        registers: &mut Registers,
        depth: usize,
        pc: &mut usize,
    ) -> Result<Exit<'p>> {
        let function = &program.functions[usize::from(id)];
        loop {
            self.spend(1)?;
            let op = &function.code[*pc];
            let get = |reg| read(registers, reg);
            let (dst, value) = match op {
                Op::Int(dst, n) => (*dst, Value::Int(*n)),
                Op::Float(dst, n) => (*dst, Value::Float(*n)),
                Op::Bool(dst, value) => (*dst, Value::Bool(*value)),
                Op::Text(dst, _) => (*dst, self.literal(id, *pc)),
                Op::Move(dst, src) => (*dst, get(*src).clone()),
                Op::Field(dst, src, field) => (*dst, self.field(get(*src), *field)?),
                Op::Add(dst, left, right) => (
                    *dst,
                    Value::Int(
                        get(*left)
                            .int()?
                            .checked_add(get(*right).int()?)
                            .context("integer addition overflow")?,
                    ),
                ),
                Op::Sub(dst, left, right) => (
                    *dst,
                    Value::Int(
                        get(*left)
                            .int()?
                            .checked_sub(get(*right).int()?)
                            .context("integer subtraction overflow")?,
                    ),
                ),
                Op::Mul(dst, left, right) => (
                    *dst,
                    Value::Int(
                        get(*left)
                            .int()?
                            .checked_mul(get(*right).int()?)
                            .context("integer multiplication overflow")?,
                    ),
                ),
                Op::Binary(dst, kind, left, right) => {
                    (*dst, binary(*kind, get(*left), get(*right))?)
                }
                Op::Eq(dst, left, right) => {
                    (*dst, Value::Bool(self.equal(get(*left), get(*right), 0)?))
                }
                Op::Lt(dst, left, right) => {
                    (*dst, Value::Bool(get(*left).int()? < get(*right).int()?))
                }
                Op::Le(dst, left, right) => {
                    (*dst, Value::Bool(get(*left).int()? <= get(*right).int()?))
                }
                Op::Not(dst, src) => (*dst, Value::Bool(!get(*src).bool()?)),
                Op::Concat(dst, left, right) => (*dst, self.concat(get(*left), get(*right))?),
                Op::StripPrefix(dst, src, prefix) => (*dst, self.strip_prefix(get(*src), prefix)?),
                Op::BitArray(dst, segments) => (*dst, self.build_bits(segments, registers)?),
                Op::BitTake(dst, src, spec) => (*dst, self.take_bits(get(*src), *spec, registers)?),
                Op::IntToString(dst, src) => (*dst, Value::string(get(*src).int()?.to_string())),
                Op::MakeVariant(dst, _, fields) if fields.is_empty() => {
                    (*dst, self.literal(id, *pc))
                }
                Op::MakeVariant(dst, tag, fields) => {
                    let value = match self.prepared(id, *pc, depth)? {
                        Some(value) => value,
                        None => Value::variant(*tag, self.collect(fields, registers)?)?,
                    };
                    (*dst, value)
                }
                Op::List(dst, items, tail) => {
                    let value = match self.prepared(id, *pc, depth)? {
                        Some(value) => value,
                        None => self.list(items, tail.map(get), registers)?,
                    };
                    (*dst, value)
                }
                Op::Closure(dst, _, captures) if captures.is_empty() => {
                    (*dst, self.literal(id, *pc))
                }
                Op::Closure(dst, function, sources) => {
                    let (depth, captures) = if let [src] = sources.as_slice() {
                        self.spend(1)?;
                        let value = get(*src);
                        let depth = Metadata::for_fields(std::slice::from_ref(value))?.depth;
                        (depth, Captures::One(value.clone()))
                    } else {
                        let values = self.collect(sources, registers)?;
                        let depth = Metadata::for_fields(&values)?.depth;
                        (depth, Captures::Many(values.into_boxed_slice()))
                    };
                    (
                        *dst,
                        Value::Closure(Rc::new(Closure {
                            function: *function,
                            depth,
                            captures,
                        })),
                    )
                }
                Op::SwitchTag(src, cases, default) => {
                    let tag = get(*src).tag()?;
                    let mut target = *default;
                    for &(case, index) in cases {
                        self.spend(1)?;
                        if case == tag {
                            target = Some(index);
                            break;
                        }
                    }
                    *pc = usize::from(
                        target.with_context(|| format!("no matching case for tag {tag}"))?,
                    );
                    continue;
                }
                Op::Jump(target) => {
                    *pc = usize::from(*target);
                    continue;
                }
                Op::Call(dst, callee, args) => {
                    let value = match self.prepared(id, *pc, depth)? {
                        Some(value) => value,
                        None if self.leaves[usize::from(*callee)] => {
                            self.call_leaf(program, *callee, |i| get(args[i]), depth + 1)?
                        }
                        None => self.call(
                            program,
                            *callee,
                            &[],
                            args.iter().map(|&reg| get(reg)),
                            depth + 1,
                        )?,
                    };
                    (*dst, value)
                }
                Op::Apply(dst, fun, args) => {
                    let (id, captures) = closure_target(program, get(*fun), args.len())?;
                    (
                        *dst,
                        self.call(
                            program,
                            id,
                            captures,
                            args.iter().map(|&reg| get(reg)),
                            depth + 1,
                        )?,
                    )
                }
                Op::Builtin(dst, builtin, args) => (
                    *dst,
                    self.builtin(program, builtin, args, registers, depth)?,
                ),
                Op::Native(dst, native, args) => {
                    (*dst, self.native(program, *native, args, registers, depth)?)
                }
                // Direct TailCall supplies the entire argument list, never captures.
                Op::TailCall(next, args) if *next == id => {
                    self.spend(usize::from(function.registers))?;
                    self.restart(registers, args, function.arity);
                    *pc = 0;
                    continue;
                }
                Op::TailCall(id, args) => return Ok(Exit::TailCall(*id, args)),
                Op::TailApply(fun, args) => return Ok(Exit::TailApply(*fun, args)),
                Op::Panic(text) => {
                    self.spend(text.len())?;
                    bail!("{text}");
                }
                Op::PanicValue(src) => {
                    let text = get(*src).text()?;
                    self.spend(text.len())?;
                    bail!("{text}");
                }
                Op::Return(src) => {
                    let value = registers[usize::from(*src)]
                        .take()
                        .expect("verified return register");
                    return Ok(Exit::Return(value));
                }
            };
            registers[usize::from(dst)] = Some(value);
            *pc += 1;
        }
    }

    fn collect(&mut self, items: &[Reg], registers: &Registers) -> Result<Vec<Value>> {
        self.spend(items.len())?;
        Ok(items
            .iter()
            .map(|&reg| read(registers, reg).clone())
            .collect())
    }

    fn list(
        &mut self,
        items: &[Reg],
        tail: Option<&Value>,
        registers: &Registers,
    ) -> Result<Value> {
        let tail_seq = tail.map(Value::sequence_ref).transpose()?;
        if items.is_empty() {
            if let Some(tail) = tail {
                return Ok(tail.clone());
            }
        }
        let sequence = if let [item] = items {
            self.spend(1)?;
            Sequence::prepend_one(read(registers, *item).clone(), tail_seq)?
        } else {
            Sequence::prepend(self.collect(items, registers)?, tail_seq)?
        };
        Ok(Value::List(sequence))
    }

    fn field(&mut self, value: &Value, index: u16) -> Result<Value> {
        if let (Value::List(items), 1) = (value, index) {
            return Ok(Value::List(items.tail()?));
        }
        Ok(value.field(index)?.clone())
    }

    fn strip_prefix(&mut self, value: &Value, prefix: &str) -> Result<Value> {
        let text = value.text()?;
        self.spend(prefix.len().min(text.len()))?;
        let Some(suffix) = text.strip_prefix(prefix) else {
            return Value::variant(0, Vec::new());
        };
        if prefix.is_empty() {
            return Value::variant(1, vec![value.clone()]);
        }
        self.spend(suffix.len())?;
        Value::variant(1, vec![Value::string(suffix)])
    }

    fn concat(&mut self, left: &Value, right: &Value) -> Result<Value> {
        let left = left.text_rc()?;
        let right = right.text_rc()?;
        if left.is_empty() {
            return Ok(Value::Text(Rc::clone(right)));
        }
        if right.is_empty() {
            return Ok(Value::Text(Rc::clone(left)));
        }
        self.spend(left.len())?;
        self.spend(right.len())?;
        let mut text = String::with_capacity(left.len() + right.len());
        text.push_str(left);
        text.push_str(right);
        Ok(Value::Text(Rc::new(text)))
    }
}

fn binary(op: Binary, left: &Value, right: &Value) -> Result<Value> {
    Ok(match op {
        Binary::Div => {
            let (left, right) = (left.int()?, right.int()?);
            Value::Int(if right == 0 {
                0
            } else {
                left.checked_div(right)
                    .context("integer division overflow")?
            })
        }
        Binary::Rem => {
            let (left, right) = (left.int()?, right.int()?);
            Value::Int(if right == 0 || right == -1 {
                0
            } else {
                left % right
            })
        }
        Binary::FAdd => Value::Float(left.float()? + right.float()?),
        Binary::FSub => Value::Float(left.float()? - right.float()?),
        Binary::FMul => Value::Float(left.float()? * right.float()?),
        Binary::FDiv => {
            let (left, right) = (left.float()?, right.float()?);
            Value::Float(if right == 0.0 { 0.0 } else { left / right })
        }
        Binary::FLt => Value::Bool(left.float()? < right.float()?),
        Binary::FLe => Value::Bool(left.float()? <= right.float()?),
    })
}

fn closure_target<'v>(
    program: &Program,
    value: &'v Value,
    arity: usize,
) -> Result<(Id, &'v [Value])> {
    let closure = value.closure()?;
    let captures = closure.captures();
    target(program, closure.function, captures.len() + arity)?;
    Ok((closure.function, captures))
}

fn read(registers: &Registers, reg: Reg) -> &Value {
    registers[usize::from(reg)]
        .as_ref()
        .expect("verified source register")
}
