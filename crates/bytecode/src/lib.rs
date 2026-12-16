//! The compiler and the standalone runner share this versioned wire format.
//! Decode untrusted input through [`Package::decode`], not the raw Serde impls.
use bincode::Options;
use serde::{Deserialize, Serialize};

pub mod abi;
pub use abi::{Utility, ViewTag};
mod decode;
mod native;
mod view;
pub use native::Native;
pub use view::*;

pub const HEADER: &[u8] = b"GLUI\x07";
pub const PACKAGE_BYTES_LIMIT: usize = 64 * 1024 * 1024;
const PACKAGE_SIZE_ERROR: &str = "GLUI package exceeds the bytecode size limit";
pub type Reg = u16;
pub type Id = u16;

// Variable-length vectors in this wire schema must use the bounded field
// adapter; string and resource byte buffers are handled by the slice reader.
#[derive(Clone, Serialize, Deserialize)]
pub struct Package {
    pub namespace: String,
    #[serde(deserialize_with = "decode::vec")]
    pub permissions: Vec<String>,
    pub symbols: Symbols,
    #[serde(with = "decode::assets")]
    pub assets: std::collections::BTreeMap<String, Vec<u8>>,
    pub window: Window,
    pub template: Template,
    pub program: Program,
}

/// Labels only, never user values. A missing name means an anonymous value.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Symbols {
    #[serde(deserialize_with = "decode::vec")]
    pub model_fields: Vec<String>,
    #[serde(deserialize_with = "decode::vec")]
    pub messages: Vec<String>,
    #[serde(deserialize_with = "decode::vec")]
    pub effects: Vec<String>,
    pub view: String,
}

impl Package {
    pub fn encode(&self) -> bincode::Result<Vec<u8>> {
        let payload_len = decode::options().serialized_size(self)?;
        if payload_len > (PACKAGE_BYTES_LIMIT - 4) as u64 {
            return Err(serde::ser::Error::custom(PACKAGE_SIZE_ERROR));
        }
        let start = HEADER.len() + 4;
        let mut bytes = Vec::with_capacity(start + payload_len as usize);
        bytes.extend_from_slice(HEADER);
        bytes.extend_from_slice(&[0; 4]);
        decode::options().serialize_into(&mut bytes, self)?;
        let checksum = crc32fast::hash(&bytes[start..]).to_le_bytes();
        bytes[HEADER.len()..start].copy_from_slice(&checksum);
        Ok(bytes)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let payload = bytes
            .strip_prefix(HEADER)
            .ok_or("expected GLUI v7; rebuild the application")?;
        if payload.len() > PACKAGE_BYTES_LIMIT {
            return Err(PACKAGE_SIZE_ERROR.into());
        }
        // Reject incomplete downloads and damaged storage before decompression.
        // Integrity against deliberate replacement requires a signed executable.
        let (checksum, payload) = payload
            .split_first_chunk::<4>()
            .ok_or("truncated GLUI package")?;
        if u32::from_le_bytes(*checksum) != crc32fast::hash(payload) {
            return Err("GLUI checksum mismatch; rebuild the application".into());
        }
        decode::package(payload).map_err(|e| format!("decoding GLUI package: {e}"))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Program {
    #[serde(deserialize_with = "decode::vec")]
    pub functions: Vec<Function>,
    pub init: Id,
    pub update: Id,
    #[serde(deserialize_with = "decode::vec")]
    pub slots: Vec<Slot>,
    pub effects: bool,
    pub subscriptions: Option<Id>,
    pub model_schema: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SlotKind {
    Derived,
    Binding,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SlotInput {
    Derived(usize),
    Param { owner: usize, index: u16 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slot {
    pub function: Id,
    pub kind: SlotKind,
    /// None: whole model. Some([]): no direct model reads. Otherwise: top-level field indices.
    #[serde(with = "crate::decode::reads")]
    pub reads: Option<Vec<u16>>,
    pub owner: usize,
    /// Unique lexical inputs in function parameter order after the model.
    #[serde(with = "crate::decode::vec")]
    pub inputs: Vec<SlotInput>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Function {
    pub name: String,
    pub arity: u16,
    pub registers: u16,
    #[serde(deserialize_with = "decode::vec")]
    pub code: Vec<Op>,
    // Strictly increasing instruction index to source location markers.
    #[serde(deserialize_with = "decode::vec")]
    pub locations: Vec<(u16, String)>,
}

// Arguments occupy registers 0..arity. Destinations come first. Branch targets
// are absolute instruction indices in the current function, not byte offsets.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Op {
    Int(Reg, i64),
    Float(Reg, f64),
    Bool(Reg, bool),
    Eq(Reg, Reg, Reg),
    Lt(Reg, Reg, Reg),
    Le(Reg, Reg, Reg),
    Not(Reg, Reg),
    List(
        Reg,
        #[serde(deserialize_with = "decode::vec")] Vec<Reg>,
        Option<Reg>,
    ),
    Closure(Reg, Id, #[serde(deserialize_with = "decode::vec")] Vec<Reg>),
    Apply(
        Reg,
        Reg,
        #[serde(deserialize_with = "decode::vec")] Vec<Reg>,
    ),
    Builtin(
        Reg,
        Builtin,
        #[serde(deserialize_with = "decode::vec")] Vec<Reg>,
    ),
    Native(
        Reg,
        Native,
        #[serde(deserialize_with = "decode::vec")] Vec<Reg>,
    ),
    TailCall(Id, #[serde(deserialize_with = "decode::vec")] Vec<Reg>),
    TailApply(Reg, #[serde(deserialize_with = "decode::vec")] Vec<Reg>),
    Text(Reg, String),
    Move(Reg, Reg),
    Field(Reg, Reg, u16),
    Add(Reg, Reg, Reg),
    Sub(Reg, Reg, Reg),
    Mul(Reg, Reg, Reg),
    Binary(Reg, Binary, Reg, Reg),
    Concat(Reg, Reg, Reg),
    StripPrefix(Reg, Reg, String),
    BitArray(
        Reg,
        #[serde(deserialize_with = "decode::vec")] Vec<BitSegment>,
    ),
    BitTake(Reg, Reg, BitSpec),
    IntToString(Reg, Reg),
    MakeVariant(
        Reg,
        u16,
        #[serde(deserialize_with = "decode::vec")] Vec<Reg>,
    ),
    SwitchTag(
        Reg,
        #[serde(deserialize_with = "decode::vec")] Vec<(u16, u16)>,
        Option<u16>,
    ),
    Jump(u16),
    Call(Reg, Id, #[serde(deserialize_with = "decode::vec")] Vec<Reg>),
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
    Sort,
    IntCompare,
}
