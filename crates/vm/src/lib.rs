use std::rc::Rc;

use anyhow::{Context, Result, bail, ensure};
use ui_bytecode::{Builtin, Id, Program};

mod exec;
mod sequence;
mod verify;

pub use exec::{BitArray, Dict};
pub use sequence::Sequence;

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
    List(Rc<Sequence>),
    Closure(Rc<Closure>),
    Dict(Rc<Dict>),
}

#[derive(Debug)]
pub struct Variant {
    pub tag: u16,
    pub fields: Vec<Value>,
    metadata: Metadata,
}

#[derive(Clone, Copy, Debug, Default)]
struct Metadata {
    depth: u8,
    contains_closure: bool,
}

const VALUE_DEPTH_LIMIT: usize = 64;

impl Metadata {
    fn include(&mut self, child: &Value) -> Result<()> {
        let depth = child.depth() + 1;
        ensure!(depth <= VALUE_DEPTH_LIMIT, "value nesting limit exceeded");
        self.depth = self.depth.max(depth as u8);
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
    captures: Vec<Value>,
    depth: usize,
}

impl Value {
    fn depth(&self) -> usize {
        match self {
            Self::Variant(v) => usize::from(v.metadata.depth),
            Self::List(v) => usize::from(v.metadata().depth),
            Self::Closure(v) => v.depth,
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
        Ok(Self::List(Rc::new(Sequence::prepend(items, None)?)))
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
            Self::List(items) if index == 0 => items.iter().next(),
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
            Self::List(items) => Ok(u16::from(items.len() != 0)),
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
