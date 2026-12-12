//! The compiler and the standalone runner share this versioned wire format.
use serde::{Deserialize, Serialize};

mod native;
mod view;
pub use native::Native;
pub use view::*;

pub const HEADER: &[u8] = b"GGUI\x03";
const PACKAGE_BYTES_LIMIT: usize = 64 * 1024 * 1024;
const PACKAGE_SIZE_ERROR: &str = "GGUI package exceeds the bytecode size limit";
pub type Reg = u16;
pub type Id = u16;

#[derive(Serialize, Deserialize)]
pub struct Package {
    pub namespace: String,
    pub window: Window,
    pub template: Template,
    pub program: Program,
}

impl Package {
    pub fn encode(&self) -> Result<Vec<u8>, bitcode::Error> {
        let payload = bitcode::serialize(self)?;
        if payload.len() > PACKAGE_BYTES_LIMIT {
            return Err(serde::ser::Error::custom(PACKAGE_SIZE_ERROR));
        }
        let mut bytes = Vec::with_capacity(HEADER.len() + payload.len());
        bytes.extend_from_slice(HEADER);
        bytes.extend_from_slice(&payload);
        Ok(bytes)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let payload = bytes
            .strip_prefix(HEADER)
            .ok_or("expected GGUI v3; rebuild the application")?;
        if payload.len() > PACKAGE_BYTES_LIMIT {
            return Err(PACKAGE_SIZE_ERROR.into());
        }
        bitcode::deserialize(payload).map_err(|e| format!("decoding GGUI package: {e}"))
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Program {
    pub functions: Vec<Function>,
    pub init: Id,
    pub update: Id,
    pub slots: Vec<Slot>,
    pub effects: bool,
    pub subscriptions: Option<Id>,
    pub model_schema: String,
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
    // Strictly increasing instruction index to source location markers.
    pub locations: Vec<(u16, String)>,
}

// Arguments occupy registers 0..arity. Destinations come first. Branch targets
// are absolute instruction indices in the current function, not byte offsets.
#[derive(Debug, Serialize, Deserialize)]
pub enum Op {
    Int(Reg, i64),
    Float(Reg, f64),
    Bool(Reg, bool),
    Eq(Reg, Reg, Reg),
    Lt(Reg, Reg, Reg),
    Le(Reg, Reg, Reg),
    Not(Reg, Reg),
    List(Reg, Vec<Reg>, Option<Reg>),
    Closure(Reg, Id, Vec<Reg>),
    Apply(Reg, Reg, Vec<Reg>),
    Builtin(Reg, Builtin, Vec<Reg>),
    Native(Reg, Native, Vec<Reg>),
    TailCall(Id, Vec<Reg>),
    TailApply(Reg, Vec<Reg>),
    Text(Reg, String),
    Move(Reg, Reg),
    Field(Reg, Reg, u16),
    Add(Reg, Reg, Reg),
    Sub(Reg, Reg, Reg),
    Mul(Reg, Reg, Reg),
    Binary(Reg, Binary, Reg, Reg),
    Concat(Reg, Reg, Reg),
    StripPrefix(Reg, Reg, String),
    BitArray(Reg, Vec<BitSegment>),
    BitTake(Reg, Reg, BitSpec),
    IntToString(Reg, Reg),
    MakeVariant(Reg, u16, Vec<Reg>),
    SwitchTag(Reg, Vec<(u16, u16)>, Option<u16>),
    Jump(u16),
    Call(Reg, Id, Vec<Reg>),
    Return(Reg),
    Panic(String),
    PanicValue(Reg),
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum Binary {
    Div,
    Rem,
    FAdd,
    FSub,
    FMul,
    FDiv,
    FLt,
    FLe,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct BitSegment {
    pub value: Reg,
    pub spec: BitSpec,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct BitSpec {
    pub kind: BitKind,
    pub size: BitSize,
    pub endian: Endian,
    pub signed: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum BitKind {
    Int,
    Float,
    Bits,
    Bytes,
    Utf8,
    Utf16,
    Utf32,
    Utf8Codepoint,
    Utf16Codepoint,
    Utf32Codepoint,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum BitSize {
    Default,
    Rest,
    Fixed(u32),
    Dynamic(Reg, u16),
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum Endian {
    Big,
    Little,
    Native,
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
