//! Optimize lowered code while virtual registers and source locations are intact.
use glui_bytecode::{Binary, Function, Id, Op, Program, Reg};
use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap},
    rc::Rc,
};

use super::registers::{operands, remap};

pub(super) fn program(program: &mut Program) {
    for function in &mut program.functions {
        simplify(function);
    }
    let mut leaves: Vec<_> = program.functions.iter().map(Leaf::new).collect();
    // Collapse tiny forwarding functions (e.g. left(px) -> value("left", px))
    // before inlining at their call sites. Only straight-line leaves qualify.
    for (id, function) in program.functions.iter_mut().enumerate() {
        if function.code.len() <= 5
            && matches!(function.code.last(), Some(Op::TailCall(..)))
            && inline(function, &leaves)
        {
            simplify(function);
            leaves[id] = Leaf::new(function);
        }
    }
    for function in &mut program.functions {
        if inline(function, &leaves) {
            simplify(function);
        }
        allocate_registers(function);
    }
    prune_functions(program);
}

const MAX_INSTRUCTIONS: usize = u16::MAX as usize + 1;
const MAX_FOLDED_TEXT: usize = 64 * 1024;

#[derive(Clone, PartialEq, Eq, Hash)]
enum Literal {
    Int(i64),
    Float(u64),
    Bool(bool),
    Text(Rc<str>),
}

impl Literal {
    fn from_op(op: &Op) -> Option<Self> {
        Some(match op {
            Op::Int(_, value) => Self::Int(*value),
            Op::Float(_, value) => Self::Float(value.to_bits()),
            Op::Bool(_, value) => Self::Bool(*value),
            Op::Text(_, value) => Self::Text(Rc::from(value.as_str())),
            _ => return None,
        })
    }

    fn op(&self, dst: Reg) -> Op {
        match self {
            Self::Int(value) => Op::Int(dst, *value),
            Self::Float(value) => Op::Float(dst, f64::from_bits(*value)),
            Self::Bool(value) => Op::Bool(dst, *value),
            Self::Text(value) => Op::Text(dst, value.to_string()),
        }
    }

    fn equal(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Float(a), Self::Float(b)) => f64::from_bits(*a) == f64::from_bits(*b),
            _ => self == other,
        }
    }
}

fn fold(op: &Op, values: &HashMap<Reg, Literal>) -> Option<Literal> {
    use Literal::{Bool, Float, Int, Text};
    let value = |reg: &Reg| values.get(reg);
    let int = |reg| match value(reg)? {
        Int(value) => Some(*value),
        _ => None,
    };
    let float = |reg| match value(reg)? {
        Float(value) => Some(f64::from_bits(*value)),
        _ => None,
    };
    Some(match op {
        Op::Add(_, a, b) => Int(int(a)?.checked_add(int(b)?)?),
        Op::Sub(_, a, b) => Int(int(a)?.checked_sub(int(b)?)?),
        Op::Mul(_, a, b) => Int(int(a)?.checked_mul(int(b)?)?),
        Op::Binary(_, kind, a, b) => match kind {
            Binary::Div => {
                let (a, b) = (int(a)?, int(b)?);
                Int(if b == 0 { 0 } else { a.checked_div(b)? })
            }
            Binary::Rem => {
                let (a, b) = (int(a)?, int(b)?);
                Int(if b == 0 || b == -1 { 0 } else { a % b })
            }
            Binary::FAdd => Float((float(a)? + float(b)?).to_bits()),
            Binary::FSub => Float((float(a)? - float(b)?).to_bits()),
            Binary::FMul => Float((float(a)? * float(b)?).to_bits()),
            Binary::FDiv => {
                let (a, b) = (float(a)?, float(b)?);
                Float((if b == 0.0 { 0.0 } else { a / b }).to_bits())
            }
            Binary::FLe => Bool(float(a)? <= float(b)?),
            Binary::FLt => Bool(float(a)? < float(b)?),
        },
        Op::Eq(_, a, b) => Bool(value(a)?.equal(value(b)?)),
        Op::Lt(_, a, b) => Bool(int(a)? < int(b)?),
        Op::Le(_, a, b) => Bool(int(a)? <= int(b)?),
        Op::Not(_, a) => match value(a)? {
            Bool(value) => Bool(!value),
            _ => return None,
        },
        Op::IntToString(_, a) => Text(Rc::from(int(a)?.to_string())),
        Op::Concat(_, a, b) => {
            let (Text(a), Text(b)) = (value(a)?, value(b)?) else {
                return None;
            };
            let len = a.len() + b.len();
            if len > MAX_FOLDED_TEXT {
                return None;
            }
            let mut text = String::with_capacity(len);
            text.push_str(a);
            text.push_str(b);
            Text(Rc::from(text))
        }
        _ => return None,
    })
}

// None is fallthrough; Some(empty) ends the current path.
fn targets(op: &Op) -> Option<impl Iterator<Item = usize> + '_> {
    let (cases, fallback): (&[(u16, u16)], _) = match op {
        Op::SwitchTag(_, cases, fallback) => (cases, *fallback),
        Op::Jump(target) => (&[], Some(*target)),
        Op::Return(_) | Op::TailCall(..) | Op::TailApply(..) | Op::Panic(_) | Op::PanicValue(_) => {
            (&[], None)
        }
        _ => return None,
    };
    Some(
        cases
            .iter()
            .map(|&(_, target)| target)
            .chain(fallback)
            .map(usize::from),
    )
}

fn remap_targets(op: &mut Op, offsets: &[usize]) {
    let map = |target: &mut u16| *target = offsets[usize::from(*target)] as u16;
    match op {
        Op::Jump(target) => map(target),
        Op::SwitchTag(_, cases, fallback) => {
            for (_, target) in cases {
                map(target);
            }
            if let Some(target) = fallback {
                map(target);
            }
        }
        _ => {}
    }
}

fn simplify(function: &mut Function) {
    let code = &mut function.code;
    let registers = usize::from(function.registers);
    let mut leaders = vec![false; code.len()];
    for (pc, op) in code.iter().enumerate() {
        if let Some(targets) = targets(op) {
            for target in targets {
                // Lowering emits forward branches; retain verifier semantics if
                // the compiler ever starts emitting intraprocedural loops.
                if target <= pc || target >= leaders.len() {
                    return;
                }
                leaders[target] = true;
            }
            if pc + 1 < leaders.len() {
                leaders[pc + 1] = true;
            }
        }
    }
    let mut definitions = vec![0_u8; registers];
    definitions[..usize::from(function.arity)].fill(1);
    for op in code.iter_mut() {
        if let (Some(dst), _) = operands(op) {
            let count = &mut definitions[usize::from(*dst)];
            *count = count.saturating_add(1);
        }
    }
    let mut reachable = vec![false; code.len()];
    reachable[0] = true;
    let mut values = HashMap::new();
    let mut literals = HashMap::new();
    let mut aliases = HashMap::new();
    let mut uses = vec![0_usize; registers];
    let len = code.len();
    for (pc, op) in code.iter_mut().enumerate() {
        if !reachable[pc] {
            continue;
        }
        if leaders[pc] {
            values.clear();
            literals.clear();
            aliases.clear();
        }
        let (dst, sources) = operands(op);
        for src in sources {
            if let Some(&canonical) = aliases.get(src) {
                *src = canonical;
            }
            uses[usize::from(*src)] += 1;
        }
        if let Some(dst) = dst.copied() {
            let literal = Literal::from_op(op);
            if let Some(value) = literal.or_else(|| {
                if let Op::Move(_, src) = op {
                    values.get(src).cloned()
                } else {
                    let value = fold(op, &values)?;
                    for src in operands(op).1 {
                        uses[usize::from(*src)] -= 1;
                    }
                    *op = value.op(dst);
                    Some(value)
                }
            }) {
                if let Some(&src) = literals.get(&value) {
                    if let Op::Move(_, previous) = op {
                        uses[usize::from(*previous)] -= 1;
                    }
                    *op = Op::Move(dst, src);
                    uses[usize::from(src)] += 1;
                } else if definitions[usize::from(dst)] == 1 {
                    let _ = literals.insert(value.clone(), dst);
                }
                let _ = values.insert(dst, value);
            } else {
                let _ = values.remove(&dst);
            }
            if let Op::Move(_, src) = *op
                && definitions[usize::from(src)] == 1
            {
                let _ = aliases.insert(dst, src);
            } else {
                let _ = aliases.remove(&dst);
            }
        }
        if let Op::SwitchTag(src, cases, fallback) = op
            && let Some(Literal::Bool(value)) = values.get(src)
            && let Some(target) = cases
                .iter()
                .find_map(|&(tag, to)| (tag == u16::from(*value)).then_some(to))
                .or(*fallback)
        {
            uses[usize::from(*src)] -= 1;
            *op = Op::Jump(target);
        }
        if let Some(targets) = targets(op) {
            for target in targets {
                reachable[target] = true;
            }
        } else if pc + 1 < len {
            reachable[pc + 1] = true;
        }
    }
    // Walk backwards so removing a discard also removes its last input load.
    // Unused computations may still trap (e.g. checked arithmetic or a call).
    for (keep, op) in reachable.iter_mut().zip(code.iter_mut()).rev() {
        if *keep
            && matches!(
                op,
                Op::Int(..) | Op::Float(..) | Op::Text(..) | Op::Bool(..) | Op::Move(..)
            )
        {
            let (dst, sources) = operands(op);
            if dst.is_some_and(|reg| uses[usize::from(*reg)] == 0) {
                *keep = false;
                for src in sources {
                    uses[usize::from(*src)] -= 1;
                }
            }
        }
    }
    retain(function, &reachable);
}

fn source_at(locations: &[(u16, String)], pc: usize) -> Option<&str> {
    let end = locations.partition_point(|&(at, _)| usize::from(at) <= pc);
    end.checked_sub(1).map(|i| locations[i].1.as_str())
}

fn push_location(locations: &mut Vec<(u16, String)>, pc: usize, source: Option<&str>) {
    if let Some(source) = source
        && locations
            .last()
            .is_none_or(|(_, previous)| previous != source)
    {
        locations.push((pc as u16, source.to_owned()));
    }
}

fn retain(function: &mut Function, keep: &[bool]) {
    if keep.iter().all(|&keep| keep) {
        return;
    }
    let mut offsets = Vec::with_capacity(keep.len());
    let mut locations = Vec::new();
    let mut count = 0;
    for (pc, &keep) in keep.iter().enumerate() {
        offsets.push(count);
        if keep {
            push_location(&mut locations, count, source_at(&function.locations, pc));
            count += 1;
        }
    }
    let mut pc = 0;
    function.code.retain_mut(|op| {
        let keep = keep[pc];
        pc += 1;
        if keep {
            remap_targets(op, &offsets);
        }
        keep
    });
    function.locations = locations;
}

struct Leaf {
    code: Vec<Op>,
    locations: Vec<(u16, String)>,
    registers: u16,
}

impl Leaf {
    fn new(function: &Function) -> Option<Self> {
        let (Op::Return(_), body) = function.code.split_last()? else {
            return None;
        };
        // Inline a capped, straight-line leaf only. Keep calls, explicit
        // panics and unbounded allocations out of the candidate set.
        if body.len() > 5
            || !body.iter().all(|op| match op {
                Op::Text(_, value) => value.len() <= 128,
                Op::MakeVariant(_, _, fields) => fields.len() <= 5,
                Op::Int(..)
                | Op::Float(..)
                | Op::Bool(..)
                | Op::Move(..)
                | Op::Field(..)
                | Op::Add(..)
                | Op::Sub(..)
                | Op::Mul(..)
                | Op::Binary(..)
                | Op::Lt(..)
                | Op::Le(..)
                | Op::Not(..)
                | Op::IntToString(..) => true,
                _ => false,
            })
        {
            return None;
        }
        let mut code = function.code.clone();
        // Substitution must not write to caller argument registers.
        if code
            .iter_mut()
            .any(|op| operands(op).0.is_some_and(|dst| *dst < function.arity))
        {
            return None;
        }
        Some(Self {
            code,
            locations: function.locations.clone(),
            registers: function.registers - function.arity,
        })
    }
}

fn inline(function: &mut Function, leaves: &[Option<Leaf>]) -> bool {
    let candidate = |op: &Op| match op {
        Op::Call(_, id, _) | Op::TailCall(id, _) => leaves[usize::from(*id)].as_ref(),
        _ => None,
    };
    if !function.code.iter().any(|op| candidate(op).is_some()) {
        return false;
    }
    let original_len = function.code.len();
    let growth = MAX_INSTRUCTIONS
        .saturating_sub(original_len)
        .min(original_len / 2 + 8)
        .min(256);
    let mut growth_left = growth;
    let mut registers = function.registers;
    let mut code = Vec::with_capacity(original_len);
    let mut offsets = Vec::with_capacity(original_len);
    let mut locations = Vec::new();
    let mut changed = false;
    for (pc, op) in std::mem::take(&mut function.code).into_iter().enumerate() {
        offsets.push(code.len());
        let call_source = source_at(&function.locations, pc);
        if let Some(leaf) = candidate(&op)
            && leaf.code.len() - 1 <= growth_left
            && let Some(new_registers) = registers.checked_add(leaf.registers)
        {
            let (dst, args) = match &op {
                Op::Call(dst, _, args) => (Some(*dst), args),
                Op::TailCall(_, args) => (None, args),
                _ => unreachable!(),
            };
            let map = |reg: Reg| {
                args.get(usize::from(reg))
                    .copied()
                    .unwrap_or_else(|| registers + (reg - args.len() as u16))
            };
            for (index, mut op) in leaf.code.iter().cloned().enumerate() {
                let source = if matches!(op, Op::Return(_)) {
                    call_source
                } else {
                    source_at(&leaf.locations, index).or(call_source)
                };
                remap(&mut op, map);
                if let (Op::Return(src), Some(dst)) = (&op, dst) {
                    op = Op::Move(dst, *src);
                }
                push_location(&mut locations, code.len(), source);
                code.push(op);
            }
            registers = new_registers;
            growth_left -= leaf.code.len() - 1;
            changed = true;
        } else {
            push_location(&mut locations, code.len(), call_source);
            code.push(op);
        }
    }
    for op in &mut code {
        remap_targets(op, &offsets);
    }
    function.code = code;
    function.locations = locations;
    function.registers = registers;
    changed
}

fn allocate_registers(function: &mut Function) {
    if function
        .code
        .iter()
        .enumerate()
        .any(|(pc, op)| targets(op).is_some_and(|mut targets| targets.any(|target| target <= pc)))
    {
        return;
    }
    // Conservative intervals cover all definitions/uses of a virtual register,
    // including a case result assigned in multiple branches. In forward-only
    // code a non-overlapping interval cannot clobber a value on any path.
    let mut intervals = vec![(usize::MAX, 0); usize::from(function.registers)];
    let arity = usize::from(function.arity);
    intervals[..arity].fill((0, 0));
    for (pc, op) in function.code.iter_mut().enumerate() {
        let (dst, sources) = operands(op);
        for (reg, at) in sources
            .map(|reg| (reg, 2 * pc + 1))
            .chain(dst.map(|reg| (reg, 2 * pc + 2)))
        {
            let (start, end) = &mut intervals[usize::from(*reg)];
            *start = (*start).min(at);
            *end = (*end).max(at);
        }
    }
    let mut order: Vec<_> = intervals
        .iter()
        .copied()
        .enumerate()
        .skip(arity)
        .filter(|(_, (start, _))| *start != usize::MAX)
        .collect();
    order.sort_unstable_by_key(|&(reg, (start, _))| (start, reg));
    let mut active: BinaryHeap<_> = intervals[..arity]
        .iter()
        .enumerate()
        .map(|(reg, &(_, end))| Reverse((end, reg as Reg)))
        .collect();
    let mut mapping: Vec<_> = (0..function.registers).collect();
    let mut available = Vec::new();
    let mut used = function.arity;
    for (virtual_reg, (start, end)) in order {
        while active.peek().is_some_and(|Reverse((end, _))| *end < start) {
            available.push(active.pop().unwrap().0.1);
        }
        let reg = available.pop().unwrap_or_else(|| {
            let reg = used;
            used += 1;
            reg
        });
        mapping[virtual_reg] = reg;
        active.push(Reverse((end, reg)));
    }
    function.registers = used;
    let mut has_moves = false;
    for op in &mut function.code {
        remap(op, |reg| mapping[usize::from(reg)]);
        has_moves |= matches!(op, Op::Move(dst, src) if dst == src);
    }
    if has_moves {
        let keep: Vec<_> = function
            .code
            .iter()
            .map(|op| !matches!(op, Op::Move(dst, src) if dst == src))
            .collect();
        retain(function, &keep);
    }
}

fn prune_functions(program: &mut Program) {
    let mut pending = vec![program.init, program.update];
    pending.extend(program.subscriptions);
    // Derived functions are entry points too, even without a template target.
    pending.extend(program.slots.iter().map(|slot| slot.function));
    let mut keep = vec![false; program.functions.len()];
    while let Some(id) = pending.pop() {
        if std::mem::replace(&mut keep[usize::from(id)], true) {
            continue;
        }
        pending.extend(
            program.functions[usize::from(id)]
                .code
                .iter()
                .filter_map(|op| match op {
                    Op::Call(_, id, _) | Op::TailCall(id, _) | Op::Closure(_, id, _) => Some(*id),
                    _ => None,
                }),
        );
    }
    if keep.iter().all(|&keep| keep) {
        return;
    }
    let mut next = 0;
    let mapping: Vec<_> = keep
        .iter()
        .map(|&keep| {
            let id = next as Id;
            next += usize::from(keep);
            id
        })
        .collect();
    let map = |id: &mut Id| *id = mapping[usize::from(*id)];
    map(&mut program.init);
    map(&mut program.update);
    if let Some(id) = &mut program.subscriptions {
        map(id);
    }
    for slot in &mut program.slots {
        map(&mut slot.function);
    }
    let mut keep = keep.into_iter();
    program.functions.retain_mut(|function| {
        if !keep.next().unwrap() {
            return false;
        }
        for op in &mut function.code {
            match op {
                Op::Call(_, id, _) | Op::TailCall(id, _) | Op::Closure(_, id, _) => map(id),
                _ => {}
            }
        }
        true
    });
}
