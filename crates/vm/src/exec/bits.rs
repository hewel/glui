use std::{borrow::Cow, rc::Rc};

use anyhow::{Context, Result, bail, ensure};
use glui_bytecode::{BitKind, BitSegment, BitSize, BitSpec, Endian};

use super::{Execution, Registers, read};
use crate::Value;

#[derive(Debug)]
pub struct BitArray {
    storage: Rc<Vec<u8>>,
    start: usize,
    len: usize,
}

impl BitArray {
    pub(crate) fn from_bytes(storage: Vec<u8>) -> Self {
        let len = storage.len() * 8;
        Self {
            storage: Rc::new(storage),
            start: 0,
            len,
        }
    }

    pub(crate) fn retain_storage(&self, budget: &mut crate::retained::Budget<'_>) -> Option<()> {
        budget.visit()?;
        if budget.first(&self.storage)? {
            budget.buffer(&self.storage)?;
        }
        Some(())
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn to_bytes_bounded(&self, max_bytes: usize) -> Option<Vec<u8>> {
        if self.len() % 8 != 0 || self.len() / 8 > max_bytes {
            return None;
        }
        Some(match self.bytes() {
            Some(bytes) => bytes.to_vec(),
            None => (0..self.len()).step_by(8).map(|i| self.byte(i)).collect(),
        })
    }

    pub fn bytes(&self) -> Option<&[u8]> {
        if self.len == 0 {
            return Some(&[]);
        }
        if self.start % 8 != 0 || self.len % 8 != 0 {
            return None;
        }
        let start = self.start / 8;
        Some(&self.storage[start..start + self.len / 8])
    }

    pub(crate) fn bit(&self, index: usize) -> bool {
        let index = self.start + index;
        self.storage[index / 8] & (0x80 >> (index % 8)) != 0
    }

    pub(crate) fn slice(&self, offset: usize, len: usize) -> Value {
        Value::BitArray(Rc::new(Self {
            storage: Rc::clone(&self.storage),
            start: self.start + offset,
            len,
        }))
    }

    fn byte(&self, at: usize) -> u8 {
        let index = self.start + at;
        let first = self.storage[index / 8];
        let shift = index % 8;
        if shift == 0 {
            first
        } else {
            (first << shift) | (self.storage[index / 8 + 1] >> (8 - shift))
        }
    }
}

#[test]
fn bounded_byte_slices() {
    let bits = BitArray::from_bytes(vec![0xab, 0xcd]);
    assert_eq!(bits.to_bytes_bounded(2), Some(vec![0xab, 0xcd]));
    assert_eq!(bits.to_bytes_bounded(1), None);
    for (len, expected) in [(0, Some(vec![])), (7, None), (8, Some(vec![0xbc]))] {
        let Value::BitArray(slice) = bits.slice(4, len) else {
            unreachable!()
        };
        assert_eq!(slice.to_bytes_bounded(len / 8), expected);
    }
}

#[derive(Default)]
struct Builder {
    storage: Vec<u8>,
    len: usize,
}

impl Builder {
    fn bit(&mut self, value: bool) {
        let shift = self.len % 8;
        if shift == 0 {
            self.storage.push(0);
        }
        if value {
            self.storage[self.len / 8] |= 0x80 >> shift;
        }
        self.len += 1;
    }

    fn bytes(&mut self, bytes: &[u8]) {
        let shift = self.len % 8;
        if shift == 0 {
            self.storage.extend_from_slice(bytes);
        } else {
            for &byte in bytes {
                let end = self.storage.len() - 1;
                self.storage[end] |= byte >> shift;
                self.storage.push(byte << (8 - shift));
            }
        }
        self.len += bytes.len() * 8;
    }

    fn append(&mut self, bits: &BitArray, len: usize) {
        let full = len / 8 * 8;
        if bits.start % 8 == 0 {
            let start = bits.start / 8;
            self.bytes(&bits.storage[start..start + full / 8]);
        } else {
            for at in (0..full).step_by(8) {
                self.bytes(&[bits.byte(at)]);
            }
        }
        for at in full..len {
            self.bit(bits.bit(at));
        }
    }

    fn integer(&mut self, value: u64, extend: bool, width: usize, little: bool) {
        if width <= 64 && width % 8 == 0 {
            let bytes = width / 8;
            if little {
                self.bytes(&value.to_le_bytes()[..bytes]);
            } else {
                self.bytes(&value.to_be_bytes()[8 - bytes..]);
            }
            return;
        }
        for index in bit_order(width, little) {
            let bit = if index >= 64 {
                extend
            } else {
                value & (1 << index) != 0
            };
            self.bit(bit);
        }
    }

    fn finish(self) -> Value {
        Value::BitArray(Rc::new(BitArray {
            storage: Rc::new(self.storage),
            start: 0,
            len: self.len,
        }))
    }
}

impl Execution {
    pub(super) fn same_bits(&mut self, left: &BitArray, right: &BitArray) -> Result<bool> {
        if left.len != right.len {
            return Ok(false);
        }
        if Rc::ptr_eq(&left.storage, &right.storage) && left.start == right.start {
            return Ok(true);
        }
        if let (Some(left), Some(right)) = (left.bytes(), right.bytes()) {
            self.spend(left.len())?;
            return Ok(left == right);
        }
        self.spend(left.len.div_ceil(8))?;
        let full = left.len / 8 * 8;
        Ok((0..full)
            .step_by(8)
            .all(|at| left.byte(at) == right.byte(at))
            && (full..left.len).all(|at| left.bit(at) == right.bit(at)))
    }

    pub(super) fn pack_bits<'a>(&mut self, bits: &'a BitArray) -> Result<Cow<'a, [u8]>> {
        if let Some(bytes) = bits.bytes() {
            return Ok(Cow::Borrowed(bytes));
        }
        self.spend(bits.len.div_ceil(8))?;
        let mut packed = Builder::default();
        packed.append(bits, bits.len);
        Ok(Cow::Owned(packed.storage))
    }

    pub(super) fn join_bits<'a>(
        &mut self,
        bits: impl Iterator<Item = Result<&'a BitArray>>,
    ) -> Result<Value> {
        let mut first = None::<&BitArray>;
        let mut builder = Builder::default();
        for part in bits {
            self.spend(1)?;
            let part = part?;
            if part.is_empty() {
                continue;
            }
            if builder.len == 0 {
                if let Some(first) = first {
                    self.spend(first.len.div_ceil(8))?;
                    builder.append(first, first.len);
                } else {
                    first = Some(part);
                    continue;
                }
            }
            self.spend(part.len.div_ceil(8))?;
            builder.append(part, part.len);
        }
        Ok(if builder.len != 0 {
            builder.finish()
        } else if let Some(part) = first {
            part.slice(0, part.len)
        } else {
            Value::bit_array(Vec::new())
        })
    }

    pub(super) fn build_bits(
        &mut self,
        segments: &[BitSegment],
        registers: &Registers,
    ) -> Result<Value> {
        if let [segment] = segments {
            if matches!(segment.spec.kind, BitKind::Bits | BitKind::Bytes)
                && matches!(segment.spec.size, BitSize::Default | BitSize::Rest)
            {
                let value = read(registers, segment.value);
                let bits = value.bits()?;
                ensure!(
                    valid_width(segment.spec, bits.len),
                    "byte segment is not a whole number of bytes"
                );
                return Ok(value.clone());
            }
        }
        self.spend(segments.len())?;
        let mut out = Builder::default();
        for &BitSegment { value, spec } in segments {
            let value = read(registers, value);
            let little = little(spec.endian);
            match spec.kind {
                BitKind::Int | BitKind::Float | BitKind::Bits | BitKind::Bytes => {
                    let raw = matches!(spec.kind, BitKind::Bits | BitKind::Bytes)
                        .then(|| value.bits())
                        .transpose()?;
                    let width = width(spec, raw.map_or(0, BitArray::len), registers, true)?
                        .filter(|&width| valid_width(spec, width))
                        .context("invalid bit array segment size")?;
                    if let Some(raw) = raw {
                        ensure!(
                            width <= raw.len,
                            "bit array segment is shorter than its size"
                        );
                        self.spend(width.div_ceil(8))?;
                        out.append(raw, width);
                    } else {
                        self.spend(width)?;
                        if matches!(spec.kind, BitKind::Int) {
                            let n = value.int()?;
                            out.integer(n as u64, n < 0, width, little);
                        } else {
                            let n = value.float()?;
                            let bits = match width {
                                16 => u64::from(encode_half(n)),
                                32 => u64::from((n as f32).to_bits()),
                                64 => n.to_bits(),
                                _ => unreachable!("validated float width"),
                            };
                            out.integer(bits, false, width, little);
                        }
                    }
                }
                BitKind::Utf8 | BitKind::Utf16 | BitKind::Utf32 => {
                    let text = value.text()?;
                    if matches!(spec.kind, BitKind::Utf8) {
                        self.spend(text.len())?;
                        out.bytes(text.as_bytes());
                    } else {
                        for ch in text.chars() {
                            self.spend(4)?;
                            encode_char(&mut out, ch, spec.kind, little);
                        }
                    }
                }
                BitKind::Utf8Codepoint | BitKind::Utf16Codepoint | BitKind::Utf32Codepoint => {
                    let ch = u32::try_from(value.int()?)
                        .ok()
                        .and_then(char::from_u32)
                        .context("invalid Unicode code point")?;
                    self.spend(4)?;
                    encode_char(&mut out, ch, spec.kind, little);
                }
            }
        }
        Ok(out.finish())
    }

    pub(super) fn take_bits(
        &mut self,
        value: &Value,
        spec: BitSpec,
        registers: &Registers,
    ) -> Result<Value> {
        let bits = value.bits()?;
        let little = little(spec.endian);
        let (value, width) = match spec.kind {
            BitKind::Int | BitKind::Float | BitKind::Bits | BitKind::Bytes => {
                let Some(width) = width(spec, bits.len, registers, false)?
                    .filter(|&width| width <= bits.len && valid_width(spec, width))
                else {
                    return Value::variant(0, Vec::new());
                };
                let value = match spec.kind {
                    BitKind::Bits | BitKind::Bytes => bits.slice(0, width),
                    BitKind::Int => {
                        self.spend(width)?;
                        let Some(n) = decode_int(bits, width, little, spec.signed) else {
                            bail!("bit array integer is outside the VM integer range");
                        };
                        Value::Int(n)
                    }
                    BitKind::Float => {
                        self.spend(width)?;
                        let n = read_integer(bits, width, little);
                        let n = match width {
                            16 => decode_half(n as u16),
                            32 => f64::from(f32::from_bits(n as u32)),
                            64 => f64::from_bits(n),
                            _ => unreachable!("validated float width"),
                        };
                        if !n.is_finite() {
                            return Value::variant(0, Vec::new());
                        }
                        Value::Float(n)
                    }
                    _ => unreachable!("width-bearing segment"),
                };
                (value, width)
            }
            _ => {
                self.spend(4)?;
                let Some((ch, width)) = decode_char(bits, spec.kind, little) else {
                    return Value::variant(0, Vec::new());
                };
                let value = match spec.kind {
                    BitKind::Utf8Codepoint | BitKind::Utf16Codepoint | BitKind::Utf32Codepoint => {
                        Value::Int(i64::from(u32::from(ch)))
                    }
                    _ => Value::string(ch.to_string()),
                };
                (value, width)
            }
        };
        Value::variant(1, vec![value, bits.slice(width, bits.len - width)])
    }
}

fn little(endian: Endian) -> bool {
    match endian {
        Endian::Big => false,
        Endian::Little => true,
        Endian::Native => cfg!(target_endian = "little"),
    }
}

fn width(
    spec: BitSpec,
    remaining: usize,
    registers: &Registers,
    building: bool,
) -> Result<Option<usize>> {
    Ok(match spec.size {
        BitSize::Fixed(n) => usize::try_from(n).ok(),
        BitSize::Dynamic(reg, unit) => {
            let n = read(registers, reg).int()?;
            // Construction clamps negative sizes; a pattern requiring a
            // negative number of bits does not match.
            let n = if building { n.max(0) } else { n };
            usize::try_from(n)
                .ok()
                .and_then(|n| n.checked_mul(usize::from(unit)))
        }
        BitSize::Rest => Some(remaining),
        BitSize::Default => Some(match spec.kind {
            BitKind::Int => 8,
            BitKind::Float => 64,
            _ => remaining,
        }),
    })
}

fn valid_width(spec: BitSpec, width: usize) -> bool {
    match spec.kind {
        BitKind::Float => matches!(width, 16 | 32 | 64),
        // Explicit units override `bytes` and need not be a multiple of eight.
        BitKind::Bytes if matches!(spec.size, BitSize::Default | BitSize::Rest) => width % 8 == 0,
        _ => true,
    }
}

// Byte order changes the order of octets, not the bit order within each
// octet. With little endian the high partial octet is emitted last.
fn bit_order(width: usize, little: bool) -> impl Iterator<Item = usize> {
    (0..width).map(move |position| {
        if little {
            let start = position / 8 * 8;
            (start + (width - start).min(8)) - 1 - position % 8
        } else {
            width - 1 - position
        }
    })
}

fn read_integer(bits: &BitArray, width: usize, little: bool) -> u64 {
    if width % 8 == 0 {
        let mut bytes = [0; 8];
        let count = width / 8;
        if little {
            for (i, byte) in bytes[..count].iter_mut().enumerate() {
                *byte = bits.byte(i * 8);
            }
            return u64::from_le_bytes(bytes);
        }
        for (i, byte) in bytes[8 - count..].iter_mut().enumerate() {
            *byte = bits.byte(i * 8);
        }
        return u64::from_be_bytes(bytes);
    }
    let mut result = 0;
    for (position, index) in bit_order(width, little).enumerate() {
        result |= u64::from(bits.bit(position)) << index;
    }
    result
}

fn decode_int(bits: &BitArray, width: usize, little: bool, signed: bool) -> Option<i64> {
    if width <= 64 {
        let value = read_integer(bits, width, little);
        if signed && width != 0 {
            let padding = 64 - width;
            return Some(((value << padding) as i64) >> padding);
        }
        return i64::try_from(value).ok();
    }
    let negative = signed && bits.bit(if little { (width - 1) / 8 * 8 } else { 0 });
    let mut result = if negative { u64::MAX } else { 0 };
    for (position, index) in bit_order(width, little).enumerate() {
        let bit = bits.bit(position);
        if index >= 63 && bit != negative {
            return None;
        }
        if index < 63 {
            result = (result & !(1 << index)) | (u64::from(bit) << index);
        }
    }
    Some(result as i64)
}

fn encode_char(out: &mut Builder, ch: char, kind: BitKind, little: bool) {
    match kind {
        BitKind::Utf8 | BitKind::Utf8Codepoint => out.bytes(ch.encode_utf8(&mut [0; 4]).as_bytes()),
        BitKind::Utf16 | BitKind::Utf16Codepoint => {
            for &mut unit in ch.encode_utf16(&mut [0; 2]) {
                let bytes = if little {
                    unit.to_le_bytes()
                } else {
                    unit.to_be_bytes()
                };
                out.bytes(&bytes);
            }
        }
        _ => {
            let code = u32::from(ch);
            let bytes = if little {
                code.to_le_bytes()
            } else {
                code.to_be_bytes()
            };
            out.bytes(&bytes);
        }
    }
}

fn decode_char(bits: &BitArray, kind: BitKind, little: bool) -> Option<(char, usize)> {
    match kind {
        BitKind::Utf8 | BitKind::Utf8Codepoint => {
            if bits.len < 8 {
                return None;
            }
            let first = bits.byte(0);
            let len = match first {
                0..=0x7f => 1,
                0xc2..=0xdf => 2,
                0xe0..=0xef => 3,
                0xf0..=0xf4 => 4,
                _ => return None,
            };
            if bits.len < len * 8 {
                return None;
            }
            let mut bytes = [first, 0, 0, 0];
            for (i, byte) in bytes[..len].iter_mut().enumerate().skip(1) {
                *byte = bits.byte(i * 8);
            }
            Some((
                std::str::from_utf8(&bytes[..len]).ok()?.chars().next()?,
                len * 8,
            ))
        }
        BitKind::Utf16 | BitKind::Utf16Codepoint => {
            if bits.len < 16 {
                return None;
            }
            let unit = |at| {
                let bytes = [bits.byte(at), bits.byte(at + 8)];
                if little {
                    u16::from_le_bytes(bytes)
                } else {
                    u16::from_be_bytes(bytes)
                }
            };
            let first = unit(0);
            if (0xd800..=0xdbff).contains(&first) {
                if bits.len < 32 {
                    return None;
                }
                Some((char::decode_utf16([first, unit(16)]).next()?.ok()?, 32))
            } else {
                Some((char::from_u32(u32::from(first))?, 16))
            }
        }
        _ => {
            if bits.len < 32 {
                return None;
            }
            let code = read_integer(bits, 32, little) as u32;
            Some((char::from_u32(code)?, 32))
        }
    }
}

fn encode_half(value: f64) -> u16 {
    let sign = ((value.to_bits() >> 48) as u16) & 0x8000;
    let abs = value.abs();
    let magnitude = if abs.is_nan() {
        0x7e00
    } else if abs >= 65520.0 {
        0x7c00
    } else if abs < 2f64.powi(-14) {
        (abs * 2f64.powi(24)).round_ties_even() as u16
    } else {
        let exponent = i32::from(((abs.to_bits() >> 52) & 0x7ff) as u16) - 1023;
        // Rounding the significand may carry into the next exponent.
        (((exponent + 14) as u16) << 10) + (abs * 2f64.powi(10 - exponent)).round_ties_even() as u16
    };
    sign | magnitude
}

fn decode_half(bits: u16) -> f64 {
    let fraction = f64::from(bits & 0x3ff);
    let exponent = i32::from((bits >> 10) & 0x1f);
    let value = match exponent {
        0 => fraction * 2f64.powi(-24),
        31 if fraction == 0.0 => f64::INFINITY,
        31 => f64::NAN,
        _ => (1024.0 + fraction) * 2f64.powi(exponent - 25),
    };
    if bits & 0x8000 == 0 { value } else { -value }
}
