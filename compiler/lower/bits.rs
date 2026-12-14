use super::{Emitter, ModelUse, Op, Operand, Reg, Result, SrcSpan};
use crate::{
    ast::{BitArrayOption, BitArraySegment, BitArraySize, Pattern, TypedPatternBitArraySegment},
    strings::convert_string_escape_chars,
    type_::Type,
};
use glui_bytecode::{BitKind, BitSegment, BitSize, BitSpec, Endian};
use num_traits::ToPrimitive;
use std::sync::Arc;

impl<'a> Emitter<'_, 'a> {
    pub(super) fn bit_array<T>(
        &mut self,
        segments: &'a [BitArraySegment<T, Arc<Type>>],
        span: SrcSpan,
        mut read: impl FnMut(&mut Self, &'a T) -> Result<Reg>,
    ) -> Result<Reg> {
        let segments = segments
            .iter()
            .map(|segment| {
                let value = read(self, &segment.value)?;
                let spec = bit_spec(segment, |size, unit| {
                    Ok(BitSize::Dynamic(read(self, size)?, unit))
                })?;
                Ok(BitSegment { value, spec })
            })
            .collect::<Result<Vec<_>>>()?;
        self.emit(span, |dst| Op::BitArray(dst, segments))
    }

    pub(super) fn bit_pattern(
        &mut self,
        segments: &'a [TypedPatternBitArraySegment],
        operand: Operand,
        span: SrcSpan,
        failures: &mut Option<Vec<usize>>,
    ) -> Result<()> {
        let mut remaining = self.materialize(operand, span, ModelUse::Pattern)?;
        for segment in segments {
            let span = segment.location;
            let mut spec = bit_spec(segment, |size, unit| {
                let Pattern::BitArraySize(size) = size else {
                    return Err((span, "Expected a typed bit array size."));
                };
                if let Some(bits) = size
                    .compile_time_number()
                    .and_then(|n| n.to_u32())
                    .and_then(|n| n.checked_mul(u32::from(unit)))
                {
                    return Ok(BitSize::Fixed(bits));
                }
                Ok(BitSize::Dynamic(self.pattern_size(size)?, unit))
            })?;
            let takes_rest = matches!(spec.size, BitSize::Rest);
            // A literal matches the complete encoded string; `_:utf8` and
            // other non-literal UTF patterns consume one validated scalar.
            let text = if matches!(spec.kind, BitKind::Utf8 | BitKind::Utf16 | BitKind::Utf32)
                && let Pattern::String { value, .. } = segment.value_unwrapping_assign()
            {
                let text = convert_string_escape_chars(value);
                let width = match spec.kind {
                    BitKind::Utf8 => text.len().checked_mul(8),
                    BitKind::Utf16 => text.encode_utf16().count().checked_mul(16),
                    BitKind::Utf32 => text.chars().count().checked_mul(32),
                    _ => unreachable!("UTF string segment"),
                }
                .and_then(|n| u32::try_from(n).ok())
                .ok_or((span, "Bit array pattern is too large."))?;
                let value = self.emit(span, |dst| Op::Text(dst, text.to_string()))?;
                let expected = self.emit(span, |dst| {
                    Op::BitArray(dst, vec![BitSegment { value, spec }])
                })?;
                spec = BitSpec {
                    kind: BitKind::Bits,
                    size: BitSize::Fixed(width),
                    endian: Endian::Big,
                    signed: false,
                };
                Some((value, expected))
            } else {
                None
            };

            let taken = self.emit(span, |dst| Op::BitTake(dst, remaining, spec))?;
            self.test(taken, 1, span, failures)?;
            if let Some((value, expected)) = text {
                let actual = self.field(Operand::Register(taken), 0, span)?;
                self.literal_pattern(Operand::Register(actual), expected, span, failures)?;
                if let Pattern::Assign { name, .. } = segment.value.as_ref() {
                    self.frame
                        .locals
                        .push((name.as_str(), Operand::Register(value)));
                }
            } else if !matches!(segment.value.as_ref(), Pattern::Discard { .. }) {
                let value = self.field(Operand::Register(taken), 0, span)?;
                self.pattern(&segment.value, Operand::Register(value), failures)?;
            }
            if takes_rest {
                return Ok(());
            }
            remaining = self.field(Operand::Register(taken), 1, span)?;
        }
        if failures.is_some() {
            let empty = self.emit(span, |dst| Op::BitArray(dst, Vec::new()))?;
            self.literal_pattern(Operand::Register(remaining), empty, span, failures)?;
        }
        Ok(())
    }

    fn pattern_size(&mut self, size: &'a BitArraySize<Arc<Type>>) -> Result<Reg> {
        let span = size.location();
        match size {
            BitArraySize::Int { int_value, .. } => self.integer(int_value.to_i64(), span),
            BitArraySize::Variable {
                name,
                constructor: Some(constructor),
                ..
            } => {
                let operand = self.reference(&constructor.variant, name.as_str(), span)?;
                self.materialize(operand, span, ModelUse::Pattern)
            }
            BitArraySize::Variable { .. } => Err((span, "Unresolved bit array size variable.")),
            BitArraySize::BinaryOperator {
                operator,
                left,
                right,
                ..
            } => self.binary(
                operator.to_bin_op(),
                span,
                |this| this.pattern_size(left),
                |this| this.pattern_size(right),
            ),
            BitArraySize::Block { inner, .. } => self.pattern_size(inner),
        }
    }
}

fn bit_spec<'a, T, Ty>(
    segment: &'a BitArraySegment<T, Ty>,
    size: impl FnOnce(&'a T, u16) -> Result<BitSize>,
) -> Result<BitSpec> {
    use BitArrayOption::*;
    let mut kind = BitKind::Int;
    let mut endian = Endian::Big;
    for option in &segment.options {
        match option {
            Int { .. } => kind = BitKind::Int,
            Float { .. } => kind = BitKind::Float,
            Bits { .. } => kind = BitKind::Bits,
            Bytes { .. } => kind = BitKind::Bytes,
            Utf8 { .. } => kind = BitKind::Utf8,
            Utf16 { .. } => kind = BitKind::Utf16,
            Utf32 { .. } => kind = BitKind::Utf32,
            Utf8Codepoint { .. } => kind = BitKind::Utf8Codepoint,
            Utf16Codepoint { .. } => kind = BitKind::Utf16Codepoint,
            Utf32Codepoint { .. } => kind = BitKind::Utf32Codepoint,
            Big { .. } => endian = Endian::Big,
            Little { .. } => endian = Endian::Little,
            Native { .. } => endian = Endian::Native,
            Signed { .. } | Unsigned { .. } | Size { .. } | Unit { .. } => (),
        }
    }
    let size = match segment.size() {
        Some(value) => size(value, u16::from(segment.unit()))?,
        None if matches!(kind, BitKind::Bits | BitKind::Bytes) => BitSize::Rest,
        None => BitSize::Default,
    };
    Ok(BitSpec {
        kind,
        size,
        endian,
        signed: segment.signed(),
    })
}
