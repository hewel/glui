use super::{Closure, Value, Variant};
use anyhow::{Context, Result, bail, ensure};
use std::rc::Rc;
use ui_bytecode::{Function, Id, Op, Program, Reg};

mod builtins;

const WORK_LIMIT: usize = 1_000_000;
const CALL_DEPTH_LIMIT: usize = 64;
// Loops can build nested values without making calls; bound their depth too.
const VALUE_DEPTH_LIMIT: usize = 64;

// A record update must not walk an unchanged list, or re-walk shared subtrees
// exponentially. Only inspect direct children when an immutable value is built.
pub(super) fn depth(children: &[Value]) -> Result<usize> {
    let depth = 1 + children.iter().map(Value::depth).max().unwrap_or(0);
    ensure!(depth <= VALUE_DEPTH_LIMIT, "value nesting limit exceeded");
    Ok(depth)
}

type Registers = Vec<Option<Value>>;

pub(super) struct Execution {
    frames: Vec<Registers>,
    remaining: usize,
}

enum Exit<'a> {
    Return(Value),
    TailCall(Id, &'a [Reg]),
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
            (Value::Bool(left), Value::Bool(right)) => Ok(left == right),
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
                if Rc::ptr_eq(left, right) {
                    return Ok(true);
                }
                self.same_values(&left.items, &right.items, nesting + 1)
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
            .with_context(|| format!("entering bytecode function `{}`", function.name))?;
        let result = loop {
            match self.execute(program, function, &mut registers, depth) {
                Ok(Exit::Return(value)) => break Ok(value),
                Ok(Exit::TailCall(id, args)) => {
                    // Reusing a second frame makes argument permutation a parallel assignment.
                    function = &program.functions[usize::from(id)];
                    let next =
                        self.prepare(function, &[], args.iter().map(|&reg| read(&registers, reg)));
                    match next {
                        Ok(next) => self.recycle(std::mem::replace(&mut registers, next)),
                        Err(err) => break Err(err),
                    }
                }
                Err(err) => break Err(err),
            }
        };
        self.recycle(registers);
        result.with_context(|| format!("in bytecode function `{}`", function.name))
    }

    fn execute<'p>(
        &mut self,
        program: &'p Program,
        function: &'p Function,
        registers: &mut Registers,
        depth: usize,
    ) -> Result<Exit<'p>> {
        let mut pc = 0;
        loop {
            self.spend(1)?;
            let op = &function.code[pc];
            pc += 1;
            let get = |reg| read(registers, reg);
            let (dst, value) = match op {
                Op::Int(dst, n) => (*dst, Value::Int(*n)),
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
                Op::IntToString(dst, src) => {
                    (*dst, Value::Text(Rc::new(get(*src).int()?.to_string())))
                }
                Op::MakeVariant(dst, tag, fields) => {
                    let fields = self.collect(fields, registers)?;
                    let depth = self::depth(&fields)?;
                    (
                        *dst,
                        Value::Variant(Rc::new(Variant {
                            tag: *tag,
                            fields,
                            depth,
                        })),
                    )
                }
                Op::List(dst, items, tail) => (*dst, self.list(items, tail.map(get), registers)?),
                Op::Closure(dst, function, captures) => {
                    let captures = self.collect(captures, registers)?;
                    (
                        *dst,
                        Value::Closure(Rc::new(Closure {
                            function: *function,
                            depth: self::depth(&captures)?,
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
                    pc = usize::from(
                        target.with_context(|| format!("no matching case for tag {tag}"))?,
                    );
                    continue;
                }
                Op::Jump(target) => {
                    pc = usize::from(*target);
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
                    let closure = get(*fun).closure()?;
                    let function = target(
                        program,
                        closure.function,
                        closure.captures.len() + args.len(),
                    )?;
                    (
                        *dst,
                        self.call(
                            program,
                            function,
                            &closure.captures,
                            args.iter().map(|&reg| get(reg)),
                            depth + 1,
                        )?,
                    )
                }
                Op::Builtin(dst, builtin, args) => (
                    *dst,
                    self.builtin(program, builtin, args, registers, depth)?,
                ),
                Op::TailCall(id, args) => return Ok(Exit::TailCall(*id, args)),
                Op::Return(src) => {
                    let value = registers[usize::from(*src)]
                        .take()
                        .expect("verified return register");
                    return Ok(Exit::Return(value));
                }
            };
            registers[usize::from(dst)] = Some(value);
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
        let tail_items = match tail {
            Some(tail) => {
                let values = tail.list()?;
                if items.is_empty() {
                    return Ok(tail.clone());
                }
                values
            }
            None => &[],
        };
        self.spend(items.len())?;
        self.spend(tail_items.len())?;
        let mut values = Vec::with_capacity(items.len() + tail_items.len());
        values.extend(items.iter().map(|&item| read(registers, item).clone()));
        values.extend_from_slice(tail_items);
        Value::sequence(values)
    }

    fn field(&mut self, value: &Value, index: u16) -> Result<Value> {
        if let Value::List(items) = value {
            if index == 1 {
                let (_, tail) = items
                    .items
                    .split_first()
                    .context("cannot read the tail of an empty list")?;
                self.spend(tail.len())?;
                return Value::sequence(tail.to_vec());
            }
        }
        Ok(value.field(index)?.clone())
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

fn read(registers: &Registers, reg: Reg) -> &Value {
    registers[usize::from(reg)]
        .as_ref()
        .expect("verified source register")
}
