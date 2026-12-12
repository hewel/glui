use super::{Closure, Metadata, Sequence, VALUE_DEPTH_LIMIT, Value};
use anyhow::{Context, Result, bail, ensure};
use std::rc::Rc;
use ui_bytecode::{Binary, Function, Id, Op, Program, Reg};

mod bits;
mod builtins;
mod stdlib;

pub use bits::BitArray;
pub use stdlib::Dict;

const WORK_LIMIT: usize = 1_000_000;
const CALL_DEPTH_LIMIT: usize = 64;

type Registers = Vec<Option<Value>>;

pub(super) struct Execution {
    frames: Vec<Registers>,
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
    pub(super) fn new() -> Self {
        Self {
            frames: Vec::new(),
            remaining: WORK_LIMIT,
        }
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

    pub(super) fn same(&mut self, left: &Value, right: &Value, nesting: usize) -> Result<bool> {
        self.spend(1)?;
        ensure!(nesting <= VALUE_DEPTH_LIMIT, "value nesting limit exceeded");
        match (left, right) {
            (Value::Int(left), Value::Int(right)) => Ok(left == right),
            (Value::Float(left), Value::Float(right)) => Ok(left == right),
            (Value::Bool(left), Value::Bool(right)) => Ok(left == right),
            (Value::BitArray(left), Value::BitArray(right)) => self.same_bits(left, right),
            (Value::Dict(left), Value::Dict(right)) => {
                if Rc::ptr_eq(left, right) {
                    return Ok(true);
                }
                left.equal(right, self, nesting + 1)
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
                self.same_values(&left.fields, &right.fields, nesting + 1)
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
                    if !self.same(a, b, nesting + 1)? {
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
                self.same_values(&left.captures, &right.captures, nesting + 1)
            }
            _ => Ok(false),
        }
    }

    fn same_values(&mut self, left: &[Value], right: &[Value], nesting: usize) -> Result<bool> {
        if left.len() != right.len() {
            return Ok(false);
        }
        for (left, right) in left.iter().zip(right) {
            if !self.same(left, right, nesting)? {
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
        registers.clear();
        self.frames.push(registers);
    }

    pub(super) fn call<'p, 'a>(
        &mut self,
        program: &'p Program,
        mut function: &'p Function,
        captures: &'a [Value],
        args: impl Iterator<Item = &'a Value>,
        depth: usize,
    ) -> Result<Value> {
        ensure!(
            depth < CALL_DEPTH_LIMIT,
            "bytecode call depth limit exceeded"
        );
        let mut registers = self
            .prepare(function, captures, args)
            .with_context(|| site(function, 0))?;
        let mut pc = 0;
        let result = loop {
            let (next_function, captures, args) =
                match self.execute(program, function, &mut registers, depth, &mut pc) {
                    Ok(Exit::Return(value)) => break Ok(value),
                    Ok(Exit::TailCall(id, args)) => {
                        (&program.functions[usize::from(id)], &[][..], args)
                    }
                    Ok(Exit::TailApply(reg, args)) => {
                        match closure_target(program, read(&registers, reg), args.len()) {
                            Ok((function, captures)) => (function, captures, args),
                            Err(err) => break Err(err),
                        }
                    }
                    Err(err) => break Err(err),
                };
            // Reusing a second frame makes argument permutation a parallel assignment.
            let next = self.prepare(
                next_function,
                captures,
                args.iter().map(|&reg| read(&registers, reg)),
            );
            match next {
                Ok(next) => self.recycle(std::mem::replace(&mut registers, next)),
                Err(err) => break Err(err),
            }
            function = next_function;
            pc = 0;
        };
        self.recycle(registers);
        result.with_context(|| site(function, pc))
    }

    fn execute<'p>(
        &mut self,
        program: &'p Program,
        function: &'p Function,
        registers: &mut Registers,
        depth: usize,
        pc: &mut usize,
    ) -> Result<Exit<'p>> {
        loop {
            self.spend(1)?;
            let op = &function.code[*pc];
            let get = |reg| read(registers, reg);
            let (dst, value) = match op {
                Op::Int(dst, n) => (*dst, Value::Int(*n)),
                Op::Float(dst, n) => (*dst, Value::Float(*n)),
                Op::Bool(dst, value) => (*dst, Value::Bool(*value)),
                Op::Text(dst, text) => {
                    self.spend(text.len())?;
                    (*dst, Value::Text(Rc::new(text.clone())))
                }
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
                    (*dst, Value::Bool(self.same(get(*left), get(*right), 0)?))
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
                Op::MakeVariant(dst, tag, fields) => (
                    *dst,
                    Value::variant(*tag, self.collect(fields, registers)?)?,
                ),
                Op::List(dst, items, tail) => (*dst, self.list(items, tail.map(get), registers)?),
                Op::Closure(dst, function, captures) => {
                    let captures = self.collect(captures, registers)?;
                    (
                        *dst,
                        Value::Closure(Rc::new(Closure {
                            function: *function,
                            depth: usize::from(Metadata::for_fields(&captures)?.depth),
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
                        &program.functions[usize::from(*id)],
                        &[],
                        args.iter().map(|&reg| get(reg)),
                        depth + 1,
                    )?,
                ),
                Op::Apply(dst, fun, args) => {
                    let (function, captures) = closure_target(program, get(*fun), args.len())?;
                    (
                        *dst,
                        self.call(
                            program,
                            function,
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
        Ok(Value::List(Rc::new(sequence)))
    }

    fn field(&mut self, value: &Value, index: u16) -> Result<Value> {
        if let (Value::List(items), 1) = (value, index) {
            return Ok(Value::List(Rc::new(items.tail()?)));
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

fn closure_target<'p, 'v>(
    program: &'p Program,
    value: &'v Value,
    arity: usize,
) -> Result<(&'p Function, &'v [Value])> {
    let closure = value.closure()?;
    let function = target(program, closure.function, closure.captures.len() + arity)?;
    Ok((function, &closure.captures))
}

fn read(registers: &Registers, reg: Reg) -> &Value {
    registers[usize::from(reg)]
        .as_ref()
        .expect("verified source register")
}
