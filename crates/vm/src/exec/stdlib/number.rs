use super::{Execution, Value, ensure, error_nil, ok};
use anyhow::{Context, Result};
use glui_bytecode::Native;

impl Execution {
    pub(super) fn native_number<'a>(
        &mut self,
        op: Native,
        get: impl Fn(usize) -> &'a Value,
    ) -> Result<Value> {
        use Native::*;
        let int = |n| get(n).int();
        let float = |n| get(n).float();
        let value = match op {
            IntParse | IntBaseParse => {
                let input = get(0).text()?;
                self.spend(input.len())?;
                let base = if matches!(op, IntParse) { 10 } else { int(1)? };
                return if (2..=36).contains(&base) {
                    match i64::from_str_radix(input, base as u32) {
                        Ok(parsed) => ok(Value::Int(parsed)),
                        Err(_) => error_nil(),
                    }
                } else {
                    error_nil()
                };
            }
            IntToBase => return to_base(int(0)?, int(1)?),
            IntToFloat => Value::Float(int(0)? as f64),
            IntAnd => Value::Int(int(0)? & int(1)?),
            IntNot => Value::Int(!int(0)?),
            IntOr => Value::Int(int(0)? | int(1)?),
            IntXor => Value::Int(int(0)? ^ int(1)?),
            IntShiftLeft | IntShiftRight => {
                let value = int(0)?;
                let count = int(1)?;
                let left = matches!(op, IntShiftLeft) ^ (count < 0);
                let bits = count.unsigned_abs();
                Value::Int(if left && value != 0 {
                    ensure!(bits < 64, "integer shift overflow");
                    i64::try_from(i128::from(value) << bits).context("integer shift overflow")?
                } else if left {
                    0
                } else {
                    value >> bits.min(63)
                })
            }
            FloatParse => {
                let input = get(0).text()?;
                self.spend(input.len())?;
                let mantissa = input.split(['e', 'E']).next().unwrap_or_default();
                let mantissa = mantissa.trim_start_matches(['+', '-']);
                if !mantissa
                    .split_once('.')
                    .is_some_and(|(whole, fractional)| !whole.is_empty() && !fractional.is_empty())
                {
                    return error_nil();
                }
                return match input.parse::<f64>() {
                    Ok(value) if value.is_finite() => ok(Value::Float(value)),
                    _ => error_nil(),
                };
            }
            FloatToString => {
                let mut text = format!("{:?}", float(0)?);
                if let Some(exponent) = text.find('e') {
                    if !text[..exponent].contains('.') {
                        text.insert_str(exponent, ".0");
                    }
                }
                Value::string(text)
            }
            FloatCeiling => Value::Float(float(0)?.ceil()),
            FloatFloor => Value::Float(float(0)?.floor()),
            FloatRound | FloatTruncate => {
                let value = float(0)?;
                let integer = if matches!(op, FloatRound) {
                    value.round()
                } else {
                    value.trunc()
                };
                // i64::MAX rounds up when represented as f64.
                ensure!(
                    (i64::MIN as f64..-(i64::MIN as f64)).contains(&integer),
                    "float outside integer range"
                );
                Value::Int(integer as i64)
            }
            FloatPower => finite(float(0)?.powf(float(1)?))?,
            FloatLog => finite(float(0)?.ln())?,
            FloatExp => finite(float(0)?.exp())?,
            FloatRandom => {
                self.used_random = true;
                let mut bytes = [0; 8];
                getrandom::fill(&mut bytes)
                    .map_err(|error| anyhow::anyhow!("random source unavailable: {error}"))?;
                Value::Float((u64::from_ne_bytes(bytes) >> 11) as f64 / (1_u64 << 53) as f64)
            }
            _ => unreachable!("not a number instruction"),
        };
        Ok(value)
    }
}

fn finite(value: f64) -> Result<Value> {
    ensure!(value.is_finite(), "non-finite floating-point result");
    Ok(Value::Float(value))
}

fn to_base(value: i64, base: i64) -> Result<Value> {
    ensure!((2..=36).contains(&base), "invalid integer base");
    let mut value_digits = value.unsigned_abs();
    let base = base as u64;
    let mut buffer = [0; 65];
    let mut cursor = buffer.len();
    loop {
        let digit = (value_digits % base) as usize;
        cursor -= 1;
        buffer[cursor] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ"[digit];
        value_digits /= base;
        if value_digits == 0 {
            break;
        }
    }
    if value < 0 {
        cursor -= 1;
        buffer[cursor] = b'-';
    }
    Ok(Value::string(
        std::str::from_utf8(&buffer[cursor..]).expect("ASCII digits"),
    ))
}
