use super::{Execution, Registers, read, target};
use crate::Value;
use anyhow::{Result, ensure};
use glui_bytecode::{Native, Program, Reg};

mod bits;
mod dict;
mod json;
mod number;
mod text;

pub use dict::Dict;
pub(super) use json::JsonBudget;

// The same declaration-order tags are used by the compiler when constructing
// or matching Prelude Result/Nil and tuples in ordinary Gleam.
fn ok(value: Value) -> Result<Value> {
    Value::variant(0, vec![value])
}

fn error(value: Value) -> Result<Value> {
    Value::variant(1, vec![value])
}

fn error_nil() -> Result<Value> {
    error(Value::variant(0, Vec::new())?)
}

fn pair(first: Value, second: Value) -> Result<Value> {
    Value::variant(0, vec![first, second])
}

fn size(value: usize) -> Result<Value> {
    Ok(Value::Int(i64::try_from(value)?))
}

impl Execution {
    pub(super) fn native(
        &mut self,
        program: &Program,
        op: Native,
        args: &[Reg],
        registers: &Registers,
        depth: usize,
    ) -> Result<Value> {
        use Native::*;
        let get = |index: usize| read(registers, args[index]);
        match op {
            Identity => Ok(get(0).clone()),
            ReverseList => self.reverse_list(get(0), None),
            ReverseListAppend => self.reverse_list(get(0), Some(get(1))),
            DictNew | DictSize | DictHasKey | DictGet | DictInsert | DictDelete | DictFold
            | DictMap | DictUpdate => self.native_dict(program, op, get, depth),
            StringLength | StringByteSize | StringConcat | StringAppend | StringLowercase
            | StringUppercase | StringLess | StringGraphemeSlice | StringByteSlice | StringCrop
            | StringContains | StringStartsWith | StringEndsWith | StringSplit
            | StringSplitOnce | StringReplace | StringTrim | StringPopGrapheme
            | StringToGraphemes | StringFromCodepoints | StringRemovePrefix
            | StringRemoveSuffix => self.native_text(op, get),
            IntParse | IntBaseParse | IntToBase | IntToFloat | IntAnd | IntNot | IntOr | IntXor
            | IntShiftLeft | IntShiftRight | FloatParse | FloatToString | FloatCeiling
            | FloatFloor | FloatRound | FloatTruncate | FloatPower | FloatLog | FloatExp
            | FloatRandom => self.native_number(op, get),
            BitsFromString | BitsLength | BitsByteSize | BitsSlice | BitsIsUtf8 | BitsToString
            | BitsConcat | BitsToInteger | BitsEncode64 | BitsDecode64 | BitsEncode16
            | BitsDecode16 => self.native_bits(op, get),
            JsonEncode => self.json_encode(get(0)),
            JsonParse => self.json_parse(get(0).text()?),
        }
    }

    fn copy_text(&mut self, text: &str) -> Result<Value> {
        self.spend(text.len())?;
        Ok(Value::string(text))
    }

    fn text_part(&mut self, original: &Value, part: &str) -> Result<Value> {
        if original.text()?.len() == part.len() {
            Ok(original.clone())
        } else {
            self.copy_text(part)
        }
    }
}
