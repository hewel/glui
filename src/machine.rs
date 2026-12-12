use std::rc::Rc;

use anyhow::{Context, Result, bail, ensure};

use super::bytecode::{Function, Id, Op, Program, Reg};

const WORK_LIMIT: usize = 1_000_000;
const CALL_DEPTH_LIMIT: usize = 64;
// Loops can build nested values without making calls. Bound their depth independently
// so structural comparisons and dropping the last reference are stack-safe too.
const VALUE_DEPTH_LIMIT: usize = 64;

#[derive(Clone)]
enum Value {
    Int(i64),
    Text(Rc<String>),
    Variant(Rc<Variant>),
}

struct Variant {
    tag: u16,
    fields: Vec<Value>,
    depth: usize,
}

impl Value {
    fn int(&self) -> Result<i64> {
        match self {
            Self::Int(n) => Ok(*n),
            _ => bail!("expected an integer"),
        }
    }

    fn text(&self) -> Result<&Rc<String>> {
        match self {
            Self::Text(text) => Ok(text),
            _ => bail!("expected text"),
        }
    }

    fn variant(&self) -> Result<&Variant> {
        match self {
            Self::Variant(variant) => Ok(variant),
            _ => bail!("expected a variant"),
        }
    }

    fn field(&self, index: u16) -> Result<&Self> {
        self.variant()?
            .fields
            .get(usize::from(index))
            .with_context(|| format!("invalid field index {index}"))
    }
}

type Registers = Vec<Option<Value>>;

pub(crate) struct Machine {
    program: Program,
    model: Value,
    slots: Vec<Value>,
    frames: Vec<Registers>,
    replacements: Vec<(usize, Value)>,
}

impl Machine {
    pub(crate) fn new(program: Program) -> Result<Self> {
        let mut frames = Vec::new();
        let mut vm = Execution::new(&program, &mut frames);
        let model = vm.invoke(program.init, [])?;
        vm.spend(program.slots.len())?;
        let slots = program
            .slots
            .iter()
            .enumerate()
            .map(|(index, slot)| {
                vm.invoke(slot.function, [&model])
                    .with_context(|| format!("initializing slot {index}"))
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            program,
            model,
            slots,
            frames,
            replacements: Vec::new(),
        })
    }

    pub(crate) fn click(&mut self, slot: usize) -> Result<()> {
        let message = self.slots.get(slot).context("invalid message slot")?;
        let mut vm = Execution::new(&self.program, &mut self.frames);
        let model = vm.invoke(self.program.update, [&self.model, message])?;
        if vm.same(&self.model, &model)? {
            return Ok(());
        }

        vm.spend(self.program.slots.len())?;
        // Compute all replacements before publishing anything, so a failed refresh
        // cannot leave the previous model paired with partially updated slots.
        self.replacements.clear();
        for (index, slot) in self.program.slots.iter().enumerate() {
            let changed = match &slot.reads {
                None => true,
                Some(fields) => vm
                    .fields_changed(&self.model, &model, fields)
                    .with_context(|| format!("checking dependencies of slot {index}"))?,
            };
            if changed {
                let value = vm
                    .invoke(slot.function, [&model])
                    .with_context(|| format!("refreshing slot {index}"))?;
                self.replacements.push((index, value));
            }
        }
        self.model = model;
        for (index, value) in self.replacements.drain(..) {
            self.slots[index] = value;
        }
        Ok(())
    }

    pub(crate) fn text(&self, slot: usize) -> Result<&str> {
        Ok(self
            .slots
            .get(slot)
            .context("invalid text slot")?
            .text()
            .with_context(|| format!("reading text slot {slot}"))?
            .as_str())
    }
}

struct Execution<'p> {
    program: &'p Program,
    frames: &'p mut Vec<Registers>,
    remaining: usize,
}

impl<'p> Execution<'p> {
    fn new(program: &'p Program, frames: &'p mut Vec<Registers>) -> Self {
        Self {
            program,
            frames,
            remaining: WORK_LIMIT,
        }
    }

    fn spend(&mut self, work: usize) -> Result<()> {
        self.remaining = self
            .remaining
            .checked_sub(work)
            .context("bytecode execution budget exceeded")?;
        Ok(())
    }

    fn same(&mut self, left: &Value, right: &Value) -> Result<bool> {
        self.spend(1)?;
        match (left, right) {
            (Value::Int(left), Value::Int(right)) => Ok(left == right),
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
                if left.tag != right.tag || left.fields.len() != right.fields.len() {
                    return Ok(false);
                }
                for (left, right) in left.fields.iter().zip(&right.fields) {
                    if !self.same(left, right)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn fields_changed(&mut self, old: &Value, new: &Value, fields: &[u16]) -> Result<bool> {
        for &field in fields {
            if !self.same(old.field(field)?, new.field(field)?)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn invoke<const N: usize>(&mut self, id: Id, args: [&Value; N]) -> Result<Value> {
        self.call(id, &mut args.into_iter().map(Ok), 0)
    }

    fn call<'a>(
        &mut self,
        id: Id,
        args: &mut dyn ExactSizeIterator<Item = Result<&'a Value>>,
        depth: usize,
    ) -> Result<Value> {
        ensure!(
            depth < CALL_DEPTH_LIMIT,
            "bytecode call depth limit exceeded"
        );
        let function = self
            .program
            .functions
            .get(usize::from(id))
            .with_context(|| format!("invalid function index {id}"))?;
        self.run(function, args, depth)
            .with_context(|| format!("in bytecode function `{}`", function.name))
    }

    fn run<'a>(
        &mut self,
        function: &Function,
        args: &mut dyn ExactSizeIterator<Item = Result<&'a Value>>,
        depth: usize,
    ) -> Result<Value> {
        let arity = usize::from(function.arity);
        let count = usize::from(function.registers);
        ensure!(
            args.len() == arity,
            "expected {arity} arguments, got {}",
            args.len()
        );
        ensure!(arity <= count, "not enough registers for {arity} arguments");
        self.spend(count)?;
        let mut registers = self.frames.pop().unwrap_or_default();
        registers.resize(count, None);
        for (register, arg) in registers.iter_mut().zip(args) {
            *register = Some(arg?.clone());
        }

        let mut pc = 0;
        loop {
            self.spend(1)?;
            let op = function
                .code
                .get(pc)
                .with_context(|| format!("invalid instruction index {pc}"))?;
            pc += 1;
            let get = |reg| read_register(&registers, reg);
            let (dst, value) = match op {
                Op::Int(dst, n) => (*dst, Value::Int(*n)),
                Op::Text(dst, text) => {
                    self.spend(text.len())?;
                    (*dst, Value::Text(Rc::new(text.clone())))
                }
                Op::Move(dst, src) => (*dst, get(*src)?.clone()),
                Op::Field(dst, src, field) => (*dst, get(*src)?.field(*field)?.clone()),
                Op::Add(dst, left, right) => (
                    *dst,
                    Value::Int(
                        get(*left)?
                            .int()?
                            .checked_add(get(*right)?.int()?)
                            .context("integer addition overflow")?,
                    ),
                ),
                Op::Sub(dst, left, right) => (
                    *dst,
                    Value::Int(
                        get(*left)?
                            .int()?
                            .checked_sub(get(*right)?.int()?)
                            .context("integer subtraction overflow")?,
                    ),
                ),
                Op::Mul(dst, left, right) => (
                    *dst,
                    Value::Int(
                        get(*left)?
                            .int()?
                            .checked_mul(get(*right)?.int()?)
                            .context("integer multiplication overflow")?,
                    ),
                ),
                Op::Concat(dst, left, right) => {
                    let left = get(*left)?.text()?;
                    let right = get(*right)?.text()?;
                    let value = if left.is_empty() {
                        Rc::clone(right)
                    } else if right.is_empty() {
                        Rc::clone(left)
                    } else {
                        let len = left
                            .len()
                            .checked_add(right.len())
                            .context("text length overflow")?;
                        self.spend(len)?;
                        let mut text = String::with_capacity(len);
                        text.push_str(left);
                        text.push_str(right);
                        Rc::new(text)
                    };
                    (*dst, Value::Text(value))
                }
                Op::IntToString(dst, src) => {
                    (*dst, Value::Text(Rc::new(get(*src)?.int()?.to_string())))
                }
                Op::MakeVariant(dst, tag, fields) => {
                    self.spend(fields.len())?;
                    let mut depth = 1;
                    let mut values = Vec::with_capacity(fields.len());
                    for &src in fields {
                        let value = get(src)?;
                        if let Value::Variant(variant) = value {
                            depth = depth.max(variant.depth + 1);
                        }
                        values.push(value.clone());
                    }
                    ensure!(depth <= VALUE_DEPTH_LIMIT, "variant nesting limit exceeded");
                    (
                        *dst,
                        Value::Variant(Rc::new(Variant {
                            tag: *tag,
                            fields: values,
                            depth,
                        })),
                    )
                }
                Op::SwitchTag(src, cases, default) => {
                    let tag = get(*src)?.variant()?.tag;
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
                    self.call(*id, &mut args.iter().map(|&reg| get(reg)), depth + 1)?,
                ),
                Op::Return(src) => {
                    let result = registers
                        .get_mut(usize::from(*src))
                        .and_then(Option::take)
                        .context("invalid or uninitialized return register")?;
                    registers.clear();
                    self.frames.push(registers);
                    return Ok(result);
                }
            };
            *registers
                .get_mut(usize::from(dst))
                .with_context(|| format!("invalid register index {dst}"))? = Some(value);
        }
    }
}

fn read_register(registers: &[Option<Value>], reg: Reg) -> Result<&Value> {
    registers
        .get(usize::from(reg))
        .with_context(|| format!("invalid register index {reg}"))?
        .as_ref()
        .with_context(|| format!("uninitialized register {reg}"))
}
