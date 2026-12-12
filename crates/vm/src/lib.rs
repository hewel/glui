use std::rc::Rc;

use anyhow::{Context, Result, bail};
use ui_bytecode::{Builtin, Id, Program};

mod exec;
mod verify;

#[cfg(test)]
mod tests;

#[derive(Clone, Debug)]
pub enum Value {
    Int(i64),
    Bool(bool),
    Text(Rc<String>),
    Variant(Rc<Variant>),
    List(Rc<Sequence>),
    Closure(Rc<Closure>),
}

#[derive(Debug)]
pub struct Variant {
    pub tag: u16,
    pub fields: Vec<Value>,
    depth: usize,
}

#[derive(Debug)]
pub struct Sequence {
    items: Vec<Value>,
    depth: usize,
}

#[derive(Debug)]
pub struct Closure {
    function: Id,
    captures: Vec<Value>,
    depth: usize,
}

impl Value {
    fn depth(&self) -> usize {
        match self {
            Self::Variant(v) => v.depth,
            Self::List(v) => v.depth,
            Self::Closure(v) => v.depth,
            _ => 0,
        }
    }

    fn sequence(items: Vec<Value>) -> Result<Self> {
        let depth = exec::depth(&items)?;
        Ok(Self::List(Rc::new(Sequence { items, depth })))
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
            Self::List(items) if index == 0 => items.items.first(),
            Self::List(_) if index == 1 => bail!("list tail is not a borrowed field"),
            Self::List(_) => None,
            _ => bail!("expected a variant or list"),
        }
        .with_context(|| format!("invalid field index {index}"))
    }

    pub fn list(&self) -> Result<&[Value]> {
        match self {
            Self::List(items) => Ok(&items.items),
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
            Self::List(items) => Ok(u16::from(!items.items.is_empty())),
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
}

impl Vm {
    pub fn new(program: Program) -> Result<Self> {
        verify::program(&program)?;
        Ok(Self {
            program,
            execution: exec::Execution::new(),
        })
    }

    pub fn program(&self) -> &Program {
        &self.program
    }

    /// Starts a new work budget shared by calls, applications, and comparisons.
    pub fn begin(&mut self) {
        self.execution.begin();
    }

    pub fn call(&mut self, id: Id, args: &[&Value]) -> Result<Value> {
        let function = exec::target(&self.program, id, args.len())?;
        self.execution
            .call(&self.program, function, &[], args.iter().copied(), 0)
    }

    pub fn apply(&mut self, fun: &Value, args: &[&Value]) -> Result<Value> {
        let closure = fun.closure()?;
        let function = exec::target(
            &self.program,
            closure.function,
            closure.captures.len() + args.len(),
        )?;
        self.execution.call(
            &self.program,
            function,
            &closure.captures,
            args.iter().copied(),
            0,
        )
    }

    pub fn same(&mut self, a: &Value, b: &Value) -> Result<bool> {
        self.execution.same(a, b, 0)
    }
}

fn builtin_arity(builtin: &Builtin) -> usize {
    match builtin {
        Builtin::Fold => 3,
        Builtin::Map | Builtin::Filter | Builtin::Any | Builtin::All | Builtin::Append => 2,
        Builtin::Reverse | Builtin::Length | Builtin::IsEmpty | Builtin::Trim => 1,
    }
}
