use super::{builtin_arity, exec::target};
use anyhow::{Context, Result, ensure};
use std::{collections::HashSet, rc::Rc};
use ui_bytecode::{Function, Op, Program, Reg};

pub(super) fn program(program: &Program) -> Result<()> {
    ensure!(
        program.functions.len() <= usize::from(u16::MAX) + 1,
        "function table exceeds the bytecode address space"
    );
    target(program, program.init, 0).context("invalid init entry point")?;
    target(program, program.update, 2).context("invalid update entry point")?;
    for (index, slot) in program.slots.iter().enumerate() {
        target(program, slot.function, 1)
            .with_context(|| format!("invalid function for slot {index}"))?;
    }
    for (index, function) in program.functions.iter().enumerate() {
        verify_function(program, function)
            .with_context(|| format!("invalid bytecode in function {index} `{}`", function.name))?;
    }
    Ok(())
}

fn verify_function(program: &Program, function: &Function) -> Result<()> {
    ensure!(
        function.arity <= function.registers,
        "arity {} exceeds register count {}",
        function.arity,
        function.registers
    );
    let len = function.code.len();
    ensure!(len > 0, "empty function body");
    ensure!(
        len <= usize::from(u16::MAX) + 1,
        "function body exceeds the bytecode address space"
    );

    let mut leaders = vec![false; len];
    leaders[0] = true;
    let mut tags = HashSet::new();
    for (pc, op) in function.code.iter().enumerate() {
        verify_instruction(program, function, pc, op, &mut leaders, &mut tags)
            .with_context(|| format!("instruction {pc}"))?;
    }
    // Definite initialization is meaningful only for instructions reachable
    // from entry; the pass above checks the structure of dead code too.
    verify_register_flow(function, &leaders)
}

fn verify_instruction(
    program: &Program,
    function: &Function,
    pc: usize,
    op: &Op,
    leaders: &mut [bool],
    tags: &mut HashSet<u16>,
) -> Result<()> {
    let (dst, sources) = operands(op);
    if let Some(dst) = dst {
        ensure!(
            dst < function.registers,
            "destination register {dst} out of range"
        );
    }
    for src in sources {
        ensure!(
            src < function.registers,
            "source register {src} out of range"
        );
    }
    match op {
        Op::Call(_, id, args) | Op::TailCall(id, args) => {
            target(program, *id, args.len())?;
        }
        Op::Closure(_, id, captures) => {
            let callee = program
                .functions
                .get(usize::from(*id))
                .with_context(|| format!("invalid closure function index {id}"))?;
            ensure!(
                captures.len() <= usize::from(callee.arity),
                "closure captures {} registers, more than {} arguments of function `{}`",
                captures.len(),
                callee.arity,
                callee.name
            );
        }
        Op::Builtin(_, builtin, args) => {
            let arity = builtin_arity(builtin);
            ensure!(
                args.len() == arity,
                "builtin {builtin:?} expects {arity} arguments, got {}",
                args.len()
            );
        }
        Op::SwitchTag(_, cases, _) => {
            tags.clear();
            for &(tag, _) in cases {
                ensure!(tags.insert(tag), "duplicate switch tag {tag}");
            }
        }
        _ => {}
    }
    if let Some(targets) = targets(op) {
        for target in targets {
            let target = usize::from(target);
            *leaders
                .get_mut(target)
                .with_context(|| format!("invalid branch target {target}"))? = true;
        }
        // Even unreachable instructions must be structurally well formed.
        if let Some(next) = leaders.get_mut(pc + 1) {
            *next = true;
        }
    } else {
        ensure!(
            pc + 1 < leaders.len(),
            "falls through the end of the function"
        );
    }
    Ok(())
}

fn operands(op: &Op) -> (Option<Reg>, impl Iterator<Item = Reg> + '_) {
    let (dst, first, second, rest): (_, _, _, &[Reg]) = match op {
        Op::Int(dst, _) | Op::Bool(dst, _) | Op::Text(dst, _) => (Some(*dst), None, None, &[]),
        Op::Move(dst, src)
        | Op::Field(dst, src, _)
        | Op::IntToString(dst, src)
        | Op::Not(dst, src) => (Some(*dst), Some(*src), None, &[]),
        Op::Add(dst, a, b)
        | Op::Sub(dst, a, b)
        | Op::Mul(dst, a, b)
        | Op::Eq(dst, a, b)
        | Op::Lt(dst, a, b)
        | Op::Le(dst, a, b)
        | Op::Concat(dst, a, b) => (Some(*dst), Some(*a), Some(*b), &[]),
        Op::Call(dst, _, args)
        | Op::Builtin(dst, _, args)
        | Op::Closure(dst, _, args)
        | Op::MakeVariant(dst, _, args) => (Some(*dst), None, None, args),
        Op::TailCall(_, args) => (None, None, None, args),
        Op::Apply(dst, fun, args) => (Some(*dst), Some(*fun), None, args),
        Op::List(dst, items, tail) => (Some(*dst), *tail, None, items),
        Op::Return(src) | Op::SwitchTag(src, _, _) => (None, Some(*src), None, &[]),
        Op::Jump(_) => (None, None, None, &[]),
    };
    (
        dst,
        [first, second]
            .into_iter()
            .flatten()
            .chain(rest.iter().copied()),
    )
}

// None means fallthrough. Some(empty) means the instruction ends the function.
fn targets(op: &Op) -> Option<impl Iterator<Item = u16> + '_> {
    let (cases, other): (&[(u16, u16)], Option<u16>) = match op {
        Op::SwitchTag(_, cases, other) => (cases, *other),
        Op::Jump(target) => (&[], Some(*target)),
        Op::Return(_) | Op::TailCall(..) => (&[], None),
        _ => return None,
    };
    Some(cases.iter().map(|&(_, pc)| pc).chain(other))
}

fn verify_register_flow(function: &Function, leaders: &[bool]) -> Result<()> {
    let mut blocks = Vec::new();
    let mut index = vec![0; leaders.len()];
    for (pc, &leader) in leaders.iter().enumerate() {
        if leader {
            index[pc] = blocks.len();
            blocks.push(pc);
        }
    }
    blocks.push(leaders.len());
    let block_count = blocks.len() - 1;
    let mut entries = vec![None; block_count];
    let mut initial = vec![0; usize::from(function.registers).div_ceil(64)];
    for reg in 0..function.arity {
        let (word, mask) = bit(reg);
        initial[word] |= mask;
    }
    entries[0] = Some(Rc::new(initial));
    let mut pending = vec![0];
    let mut queued = vec![false; block_count];
    queued[0] = true;
    while let Some(block) = pending.pop() {
        queued[block] = false;
        let start = blocks[block];
        let end = blocks[block + 1];
        let mut available = Rc::clone(entries[block].as_ref().expect("queued reachable block"));
        for (pc, op) in (start..end).zip(&function.code[start..end]) {
            let (dst, sources) = operands(op);
            for src in sources {
                let (word, mask) = bit(src);
                ensure!(
                    available[word] & mask != 0,
                    "instruction {pc} reads uninitialized register {src}"
                );
            }
            if let Some(dst) = dst {
                let (word, mask) = bit(dst);
                if available[word] & mask == 0 {
                    Rc::make_mut(&mut available)[word] |= mask;
                }
            }
        }
        let mut merge = |next: usize| {
            if intersect(&mut entries[next], &available) && !queued[next] {
                queued[next] = true;
                pending.push(next);
            }
        };
        if let Some(targets) = targets(&function.code[end - 1]) {
            for target in targets {
                merge(index[usize::from(target)]);
            }
        } else {
            merge(block + 1);
        }
    }
    Ok(())
}

fn bit(reg: Reg) -> (usize, u64) {
    let reg = usize::from(reg);
    (reg / 64, 1 << (reg % 64))
}

// A join keeps only registers initialized on every incoming path. A block's
// state can only shrink after its first visit, even along a back edge.
fn intersect(entry: &mut Option<Rc<Vec<u64>>>, incoming: &Rc<Vec<u64>>) -> bool {
    let Some(current) = entry else {
        *entry = Some(Rc::clone(incoming));
        return true;
    };
    if Rc::ptr_eq(current, incoming)
        || !current
            .iter()
            .zip(incoming.iter())
            .any(|(&current, &incoming)| current & incoming != current)
    {
        return false;
    }
    for (current, &incoming) in Rc::make_mut(current).iter_mut().zip(incoming.iter()) {
        *current &= incoming;
    }
    true
}
