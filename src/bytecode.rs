// Shared verbatim with the Gleam compiler fork. Changing the wire format requires a new version.
use serde::{Deserialize, Serialize};

pub const HEADER: &[u8] = b"GGUI\x01";
pub type Reg = u16;
pub type Id = u16;

#[derive(Serialize, Deserialize)]
pub struct Package {
    pub template: super::template::Template,
    pub program: Program,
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
