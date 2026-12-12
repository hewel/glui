//! The compiler and the standalone runner share this versioned wire format.
use serde::{Deserialize, Serialize};

mod view;
pub use view::*;

pub const HEADER: &[u8] = b"GGUI\x02";
pub type Reg = u16;
pub type Id = u16;

#[derive(Serialize, Deserialize)]
pub struct Package {
    pub window: Window,
    pub template: Template,
    pub program: Program,
}

impl Package {
    pub fn encode(&self) -> Result<Vec<u8>, bitcode::Error> {
        let payload = bitcode::serialize(self)?;
        let mut bytes = Vec::with_capacity(HEADER.len() + payload.len());
        bytes.extend_from_slice(HEADER);
        bytes.extend_from_slice(&payload);
        Ok(bytes)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let payload = bytes
            .strip_prefix(HEADER)
            .ok_or("expected GGUI v2; rebuild the application")?;
        bitcode::deserialize(payload).map_err(|e| format!("decoding GGUI package: {e}"))
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Program {
    pub functions: Vec<Function>,
    pub init: Id,
    pub update: Id,
    pub slots: Vec<Slot>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Slot {
    pub function: Id,
    // None: the whole model. Some([]): constant. Otherwise: top-level field indices.
    pub reads: Option<Vec<u16>>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Function {
    pub name: String,
    pub arity: u16,
    pub registers: u16,
    pub code: Vec<Op>,
}

// Arguments occupy registers 0..arity. Destinations come first. Branch targets
// are absolute instruction indices in the current function, not byte offsets.
#[derive(Debug, Serialize, Deserialize)]
pub enum Op {
    Int(Reg, i64),
    Bool(Reg, bool),
    Eq(Reg, Reg, Reg),
    Lt(Reg, Reg, Reg),
    Le(Reg, Reg, Reg),
    Not(Reg, Reg),
    List(Reg, Vec<Reg>, Option<Reg>),
    Closure(Reg, Id, Vec<Reg>),
    Apply(Reg, Reg, Vec<Reg>),
    Builtin(Reg, Builtin, Vec<Reg>),
    TailCall(Id, Vec<Reg>),
    Text(Reg, String),
    Move(Reg, Reg),
    Field(Reg, Reg, u16),
    Add(Reg, Reg, Reg),
    Sub(Reg, Reg, Reg),
    Mul(Reg, Reg, Reg),
    Concat(Reg, Reg, Reg),
    IntToString(Reg, Reg),
    MakeVariant(Reg, u16, Vec<Reg>),
    SwitchTag(Reg, Vec<(u16, u16)>, Option<u16>),
    Jump(u16),
    Call(Reg, Id, Vec<Reg>),
    Return(Reg),
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum Builtin {
    Map,
    Filter,
    Reverse,
    Length,
    Fold,
    Any,
    All,
    Append,
    IsEmpty,
    Trim,
}
