use gleam_ui_bytecode::{BitSize, Op, Reg};

pub(super) fn remap(op: &mut Op, f: impl Fn(Reg) -> Reg) {
    let (dst, sources) = operands(op);
    for reg in sources.chain(dst) {
        *reg = f(*reg);
    }
}

pub(super) fn operands(op: &mut Op) -> (Option<&mut Reg>, impl Iterator<Item = &mut Reg>) {
    let mut segments = &mut [][..];
    let (dst, first, second, rest): (_, _, _, &mut [Reg]) = match op {
        Op::Int(dst, _) | Op::Float(dst, _) | Op::Bool(dst, _) | Op::Text(dst, _) => {
            (Some(dst), None, None, &mut [])
        }
        Op::BitArray(dst, bits) => {
            segments = bits;
            (Some(dst), None, None, &mut [])
        }
        Op::Move(dst, src)
        | Op::Field(dst, src, _)
        | Op::Not(dst, src)
        | Op::IntToString(dst, src)
        | Op::StripPrefix(dst, src, _) => (Some(dst), Some(src), None, &mut []),
        Op::BitTake(dst, src, spec) => (Some(dst), Some(src), size_reg(&mut spec.size), &mut []),
        Op::Add(dst, a, b)
        | Op::Sub(dst, a, b)
        | Op::Mul(dst, a, b)
        | Op::Concat(dst, a, b)
        | Op::Eq(dst, a, b)
        | Op::Lt(dst, a, b)
        | Op::Le(dst, a, b)
        | Op::Binary(dst, _, a, b) => (Some(dst), Some(a), Some(b), &mut []),
        Op::Call(dst, _, args)
        | Op::Builtin(dst, _, args)
        | Op::Native(dst, _, args)
        | Op::MakeVariant(dst, _, args)
        | Op::Closure(dst, _, args) => (Some(dst), None, None, args),
        Op::List(dst, elements, tail) => (Some(dst), tail.as_mut(), None, elements),
        Op::Apply(dst, callee, args) => (Some(dst), Some(callee), None, args),
        Op::TailCall(_, args) => (None, None, None, args),
        Op::TailApply(callee, args) => (None, Some(callee), None, args),
        Op::SwitchTag(src, _, _) | Op::Return(src) | Op::PanicValue(src) => {
            (None, Some(src), None, &mut [])
        }
        Op::Jump(_) | Op::Panic(_) => (None, None, None, &mut []),
    };
    (
        dst,
        first
            .into_iter()
            .chain(second)
            .chain(rest)
            .chain(segments.iter_mut().flat_map(|segment| {
                std::iter::once(&mut segment.value).chain(size_reg(&mut segment.spec.size))
            })),
    )
}

fn size_reg(size: &mut BitSize) -> Option<&mut Reg> {
    match size {
        BitSize::Dynamic(reg, _) => Some(reg),
        _ => None,
    }
}
