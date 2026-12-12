use super::{Captures, Closure, Metadata, Sequence, VALUE_DEPTH_LIMIT, Value};
use anyhow::{Context, Result, bail, ensure};
use std::{collections::HashMap, rc::Rc};
use ui_bytecode::{Binary, Function, Id, Op, Program, Reg};

mod bits;
mod builtins;
mod stdlib;

pub use bits::BitArray;
pub use stdlib::Dict;

const WORK_LIMIT: usize = 1_000_000;
const CALL_DEPTH_LIMIT: usize = 64;
// Oversized frames are legal but shouldn't remain pinned in the recycler.
const CACHED_REGISTER_LIMIT: usize = 4096;

type Registers = Vec<Option<Value>>;

#[derive(Clone, Copy)]
pub(super) enum Comparison {
    Gleam,
    Representation,
}

pub(super) struct Execution {
    frames: Vec<Registers>,
    tail_args: Vec<Value>,
    literals: Vec<Vec<(usize, Value)>>,
    remaining: usize,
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
        let mut text = HashMap::new();
        let mut closures = HashMap::new();
        let mut variants = HashMap::new();
        let literals = program
            .functions
            .iter()
            .map(|function| {
                function
                    .code
                    .iter()
                    .enumerate()
                    .filter_map(|(pc, op)| {
                        let value = match op {
                            Op::Text(_, value) => text
                                .entry(value.as_str())
                                .or_insert_with(|| Value::string(value.as_str()))
                                .clone(),
                            Op::Closure(_, id, captures) if captures.is_empty() => closures
                                .entry(*id)
                                .or_insert_with(|| {
                                    Value::Closure(Rc::new(Closure::captureless(*id)))
                                })
                                .clone(),
                            Op::MakeVariant(_, tag, fields) if fields.is_empty() => variants
                                .entry(*tag)
                                .or_insert_with(|| {
                                    Value::variant(*tag, Vec::new()).expect("nullary variant")
                                })
                                .clone(),
                            _ => return None,
                        };
                        Some((pc, value))
                    })
                    .collect()
            })
            .collect();
        Self {
            frames: Vec::new(),
            tail_args: Vec::new(),
            literals,
            remaining: WORK_LIMIT,
        }
    }

    fn literal(&self, id: Id, pc: usize) -> Value {
        let constants = &self.literals[usize::from(id)];
        let index = constants
            .binary_search_by_key(&pc, |&(pc, _)| pc)
            .expect("prepared literal");
        constants[index].1.clone()
    }

    pub(super) fn begin(&mut self) {
        self.remaining = WORK_LIMIT;
    }

    fn spend(&mut self, work: usize) -> Result<()> {
        if work > self.remaining {
            self.remaining = 0;
            bail!("bytecode execution budget exceeded");
        }
        self.remaining -= work;
        Ok(())
    }

    fn equal(&mut self, left: &Value, right: &Value, nesting: usize) -> Result<bool> {
        self.compare(left, right, nesting, Comparison::Gleam)
    }

    pub(super) fn compare(
        &mut self,
        left: &Value,
        right: &Value,
        nesting: usize,
        mode: Comparison,
    ) -> Result<bool> {
        self.spend(1)?;
        ensure!(nesting <= VALUE_DEPTH_LIMIT, "value nesting limit exceeded");
        match (left, right) {
            (Value::Int(left), Value::Int(right)) => Ok(left == right),
            (Value::Float(left), Value::Float(right)) => Ok(match mode {
                Comparison::Gleam => left == right,
                Comparison::Representation => left.to_bits() == right.to_bits(),
            }),
            (Value::Bool(left), Value::Bool(right)) => Ok(left == right),
            (Value::BitArray(left), Value::BitArray(right)) => self.same_bits(left, right),
            (Value::Dict(left), Value::Dict(right)) => {
                if Rc::ptr_eq(left, right) {
                    return Ok(true);
                }
                match mode {
                    Comparison::Gleam => left.equal(right, self, nesting + 1),
                    Comparison::Representation => {
                        left.same_representation(right, self, nesting + 1)
                    }
                }
            }
            (Value::Text(left), Value::Text(right)) => {
                if Rc::ptr_eq(left, right) {
                    return Ok(true);
                }
                if left.len() != right.len() {
                    return Ok(false);
                }
                self.spend(left.len())?;
                Ok(left == right)
            }
            (Value::Variant(left), Value::Variant(right)) => {
                if Rc::ptr_eq(left, right) {
                    return Ok(true);
                }
                if left.tag != right.tag {
                    return Ok(false);
                }
                self.same_values(&left.fields, &right.fields, nesting + 1, mode)
            }
            (Value::List(left), Value::List(right)) => {
                if left.len() != right.len() {
                    return Ok(false);
                }
                let mut left = left.iter();
                let mut right = right.iter();
                while !left.shares_remaining(&right) {
                    let (Some(a), Some(b)) = (left.next(), right.next()) else {
                        return Ok(true);
                    };
                    if !self.compare(a, b, nesting + 1, mode)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            (Value::Closure(left), Value::Closure(right)) => {
                if Rc::ptr_eq(left, right) {
                    return Ok(true);
                }
                if left.function != right.function {
                    return Ok(false);
                }
                self.same_values(left.captures(), right.captures(), nesting + 1, mode)
            }
            _ => Ok(false),
        }
    }

    fn same_values(
        &mut self,
        left: &[Value],
        right: &[Value],
        nesting: usize,
        mode: Comparison,
    ) -> Result<bool> {
        if left.len() != right.len() {
            return Ok(false);
        }
        for (left, right) in left.iter().zip(right) {
            if !self.compare(left, right, nesting, mode)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn prepare<'a>(
        &mut self,
        function: &Function,
        captures: &'a [Value],
        args: impl Iterator<Item = &'a Value>,
    ) -> Result<Registers> {
        let count = usize::from(function.registers);
        self.spend(count)?;
        let mut registers = self.frames.pop().unwrap_or_default();
        registers.resize_with(count, || None);
        for (register, arg) in registers.iter_mut().zip(captures.iter().chain(args)) {
            *register = Some(arg.clone());
        }
        Ok(registers)
    }

    fn recycle(&mut self, mut registers: Registers) {
        if registers.capacity() <= CACHED_REGISTER_LIMIT {
            registers.clear();
            self.frames.push(registers);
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
            if captures.is_empty() && args.iter().copied().eq(0..next.arity) {
                registers.truncate(args.len());
            } else {
                self.tail_args.extend(
                    captures
                        .iter()
                        .chain(args.iter().map(|&reg| read(&registers, reg)))
                        .cloned(),
                );
                registers.clear();
                registers.extend(self.tail_args.drain(..).map(Some));
                if self.tail_args.capacity() > CACHED_REGISTER_LIMIT {
                    self.tail_args = Vec::new();
                }
            }
            registers.resize_with(count, || None);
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
                Op::MakeVariant(dst, tag, fields) => (
                    *dst,
                    Value::variant(*tag, self.collect(fields, registers)?)?,
                ),
                Op::List(dst, items, tail) => (*dst, self.list(items, tail.map(get), registers)?),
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
                Op::Call(dst, id, args) => (
                    *dst,
                    self.call(
                        program,
                        *id,
                        &[],
                        args.iter().map(|&reg| get(reg)),
                        depth + 1,
                    )?,
                ),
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
