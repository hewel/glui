use super::{Execution, Value, error_nil, ok, pair, size};
use anyhow::{Context, Result, ensure};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use gleam_ui_bytecode::Native;

impl Execution {
    pub(super) fn native_bits<'a>(
        &mut self,
        op: Native,
        get: impl Fn(usize) -> &'a Value,
    ) -> Result<Value> {
        use Native::*;
        let first = get(0);
        match op {
            BitsFromString => {
                let input = first.text()?;
                self.spend(input.len())?;
                Ok(Value::bit_array(input.as_bytes().to_vec()))
            }
            BitsConcat => self.join_bits(first.list_iter()?.map(Value::bits)),
            BitsDecode64 | BitsDecode16 => {
                let input = first.text()?;
                self.spend(input.len())?;
                let output = if matches!(op, BitsDecode64) {
                    STANDARD.decode(input).ok()
                } else {
                    decode_hex(input)
                };
                match output {
                    Some(bytes) => ok(Value::bit_array(bytes)),
                    None => error_nil(),
                }
            }
            _ => {
                let bits = first.bits()?;
                match op {
                    BitsLength => size(bits.len()),
                    BitsByteSize => size(bits.len().div_ceil(8)),
                    BitsSlice => {
                        let position = get(1).int()?;
                        let length = get(2).int()?;
                        let Some(other_end) = position.checked_add(length) else {
                            return error_nil();
                        };
                        let (start, end) = if length < 0 {
                            (other_end, position)
                        } else {
                            (position, other_end)
                        };
                        if start < 0 || bits.len() % 8 != 0 || end as u64 > (bits.len() / 8) as u64
                        {
                            return error_nil();
                        }
                        ok(bits.slice(start as usize * 8, length.unsigned_abs() as usize * 8))
                    }
                    BitsIsUtf8 | BitsToString => {
                        if matches!(op, BitsIsUtf8) && bits.len() % 8 != 0 {
                            return Ok(Value::Bool(false));
                        }
                        let bytes = self.pack_bits(bits)?;
                        self.spend(bytes.len())?;
                        let string = std::str::from_utf8(&bytes);
                        if matches!(op, BitsIsUtf8) {
                            Ok(Value::Bool(string.is_ok()))
                        } else {
                            self.copy_text(string.context("invalid UTF-8 bit array")?)
                        }
                    }
                    BitsToInteger => {
                        ensure!(bits.len() <= 63, "bit array integer out of range");
                        self.spend(bits.len())?;
                        let integer =
                            (0..bits.len()).fold(0, |value, i| value << 1 | i64::from(bits.bit(i)));
                        pair(Value::Int(integer), size(bits.len())?)
                    }
                    BitsEncode64 | BitsEncode16 => {
                        let bytes = self.pack_bits(bits)?;
                        if matches!(op, BitsEncode64) {
                            let padding = get(1).bool()?;
                            self.spend(bytes.len().div_ceil(3).saturating_mul(4))?;
                            let encoded = if padding {
                                STANDARD.encode(&bytes)
                            } else {
                                STANDARD_NO_PAD.encode(&bytes)
                            };
                            Ok(Value::string(encoded))
                        } else {
                            self.spend(bytes.len().saturating_mul(2))?;
                            let mut output = String::with_capacity(bytes.len() * 2);
                            for &byte in bytes.iter() {
                                output.push(char::from(HEX[usize::from(byte >> 4)]));
                                output.push(char::from(HEX[usize::from(byte & 0xf)]));
                            }
                            Ok(Value::string(output))
                        }
                    }
                    _ => unreachable!("not a bit array instruction"),
                }
            }
        }
    }
}

const HEX: &[u8; 16] = b"0123456789ABCDEF";

fn decode_hex(input: &str) -> Option<Vec<u8>> {
    if input.len() % 2 != 0 {
        return None;
    }
    input
        .as_bytes()
        .chunks_exact(2)
        .map(|digits| {
            let high = char::from(digits[0]).to_digit(16)? as u8;
            let low = char::from(digits[1]).to_digit(16)? as u8;
            Some(high << 4 | low)
        })
        .collect()
}
