use super::{builtin_arity, exec::target};
use anyhow::{Context, Result, ensure};
use glui_bytecode::{
    AttrSource, BitKind, BitSize, BitSpec, Content, FragmentShape, Function, HandlerSource, Kind,
    Modifier, Op, Program, Reg, SlotInput, SlotKind, StyleSource, Template, abi::UI_DEPTH_LIMIT,
};
use std::rc::Rc;

const ADDRESS_SPACE: usize = u16::MAX as usize + 1;
const MAX_SLOT_INPUTS: usize = 256;
const FLOW_WORD_LIMIT: usize = 4_000_000;
const VERIFICATION_WORK_LIMIT: usize = 32_000_000;
// Serialized opcode streams can be highly compressed. Bound their expanded
// representation before preparing any side tables, including interned values.
const PROGRAM_STORAGE_LIMIT: usize = 32 * 1024 * 1024;
const LITERAL_BYTES_LIMIT: usize = 1_000_000;
// Runtime errors may retain one formatted location per active call frame.
const DIAGNOSTIC_LABEL_LIMIT: usize = 4096;

struct Budget {
    work: usize,
    storage: usize,
}

impl Budget {
    fn spend(&mut self, work: usize) -> Result<()> {
        self.work = self
            .work
            .checked_sub(work)
            .context("bytecode verification budget exceeded")?;
        Ok(())
    }

    fn store(&mut self, bytes: usize) -> Result<()> {
        self.storage = self
            .storage
            .checked_sub(bytes)
            .context("expanded bytecode storage limit exceeded")?;
        Ok(())
    }
}

pub(super) fn program(program: &Program) -> Result<()> {
    ensure!(
        program.functions.len() <= ADDRESS_SPACE,
        "function table exceeds the bytecode address space"
    );
    target(program, program.init, 0).context("invalid init entry point")?;
    target(program, program.update, 2).context("invalid update entry point")?;
    if let Some(id) = program.subscriptions {
        target(program, id, 1).context("invalid subscriptions entry point")?;
    }
    ensure!(
        program.slots.len() <= ADDRESS_SPACE,
        "slot table exceeds the bytecode address space"
    );
    let mut budget = Budget {
        work: VERIFICATION_WORK_LIMIT,
        storage: PROGRAM_STORAGE_LIMIT,
    };
    budget.store(program.model_schema.len())?;
    budget.store(program.functions.len() * size_of::<Function>())?;
    budget.store(program.slots.len() * size_of::<glui_bytecode::Slot>())?;
    let mut inputs = std::collections::HashSet::new();
    for (index, slot) in program.slots.iter().enumerate() {
        if let Some(reads) = &slot.reads {
            budget.spend(reads.len())?;
            budget.store(size_of_val(reads.as_slice()))?;
        }
        ensure!(
            slot.inputs.len() <= MAX_SLOT_INPUTS,
            "too many inputs for slot {index}"
        );
        budget.spend(slot.inputs.len())?;
        budget.store(size_of_val(slot.inputs.as_slice()))?;
        inputs.clear();
        for input in &slot.inputs {
            if let SlotInput::Derived(dep) = *input {
                ensure!(dep < index, "input {dep} must precede slot {index}");
                ensure!(
                    program.slots[dep].kind == SlotKind::Derived,
                    "input {dep} is not derived"
                );
            }
            ensure!(
                inputs.insert(input),
                "duplicate input {input:?} for slot {index}"
            );
        }
        target(program, slot.function, 1 + slot.inputs.len())
            .with_context(|| format!("invalid function for slot {index}"))?;
    }
    let mut tags = [0; ADDRESS_SPACE / 64];
    for (index, function) in program.functions.iter().enumerate() {
        verify_function(program, function, &mut budget, &mut tags)
            .with_context(|| format!("invalid bytecode in function {index} `{}`", function.name))?;
    }
    Ok(())
}

/// Lexical execution order, indexed by subtemplate ID. Child blocks are
/// entered only through their owning selection or deferred row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutionPlan {
    pub blocks: Vec<Vec<Step>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Evaluate(usize),
    Select {
        site: usize,
        selector: usize,
        shape: FragmentShape,
        arms: Vec<usize>,
    },
    DeferRows {
        site: usize,
        list: usize,
        row: usize,
    },
}

impl super::Vm {
    /// Verify all scopes, including inactive arms, without evaluating any slots.
    pub fn verify_template(&self, template: &Template) -> Result<()> {
        self.verify_execution_plan(template).map(|_| ())
    }

    /// Verify all scopes and group slots in evaluation order, not site order.
    pub fn verify_execution_plan(&self, template: &Template) -> Result<ExecutionPlan> {
        use glui_bytecode::{ClipRef, StyleField, StyleValue};
        let durations = template
            .keyframes
            .iter()
            .map(|clip| clip.validate().map_err(anyhow::Error::msg))
            .collect::<Result<Vec<_>>>()?;
        for declaration in template.styles.iter().flat_map(|s| &s.declarations) {
            match &declaration.value {
                StyleValue::Transition(_, timing)
                | StyleValue::Flip(timing)
                | StyleValue::Reveal(_, _, timing)
                | StyleValue::Collapse(_, timing) => {
                    ensure!(timing.valid(), "invalid transition curve")
                }
                StyleValue::TransitionDelay(..) | StyleValue::TransformOrigin(_) => (),
                StyleValue::EnterFrom(value, timing) | StyleValue::ExitTo(value, timing) => {
                    ensure!(value.valid() && timing.valid(), "invalid motion value");
                }
                StyleValue::Animation(reference, mode) => {
                    let ClipRef::Static(index) = reference else {
                        anyhow::bail!("expected a static keyframe index");
                    };
                    let duration = durations
                        .get(*index as usize)
                        .context("invalid keyframe index")?;
                    mode.validate(*duration).map_err(anyhow::Error::msg)?;
                }
                value => ensure!(
                    !matches!(
                        value.field(),
                        Some(
                            StyleField::Transition
                                | StyleField::TransitionDelay
                                | StyleField::TransformOrigin
                                | StyleField::EnterFrom
                                | StyleField::ExitTo
                                | StyleField::Animation
                                | StyleField::Flip
                                | StyleField::Reveal
                                | StyleField::Collapse
                        )
                    ),
                    "invalid transition payload"
                ),
            }
        }
        let slots = &self.program().slots;
        let subs = &template.subs;
        ensure!(
            subs.first().context("missing root subtemplate")?.params == 0,
            "root cannot have parameters"
        );
        // Forward ownership makes table order a topological traversal.
        let mut roots = vec![None; subs.len()];
        roots[0] = Some((FragmentShape::Node, 0));
        let mut depths = Vec::new();
        let mut open = Vec::new();
        let mut bound = vec![false; slots.len()];
        let style = |index: usize| -> Result<()> {
            ensure!(index < template.styles.len(), "invalid style index {index}");
            Ok(())
        };
        for (owner, sub) in subs.iter().enumerate() {
            let (shape, base) = roots[owner].context("unowned subtemplate")?;
            let mut bind = |index: usize| -> Result<()> {
                let slot = slots.get(index).context("invalid UI binding")?;
                ensure!(
                    slot.kind == SlotKind::Binding,
                    "derived slot {index} used as a binding"
                );
                ensure!(slot.owner == owner, "wrong owner for binding {index}");
                ensure!(!bound[index], "duplicate binding {index}");
                bound[index] = true;
                Ok(())
            };
            let mut root_count = 0;
            depths.clear();
            open.clear();
            for (i, site) in sub.sites.iter().enumerate() {
                let depth = if let Some(p) = site.parent {
                    while open.last().is_some_and(|&top| top != p) {
                        open.pop();
                    }
                    ensure!(open.last() == Some(&p), "invalid parent at site {i}");
                    depths[p] + 1
                } else {
                    open.clear();
                    root_count += 1;
                    base
                };
                ensure!(depth < UI_DEPTH_LIMIT, "UI nesting limit exceeded");
                depths.push(depth);
                if matches!(
                    site.content,
                    Content::Element {
                        kind: Kind::Column | Kind::Row,
                        ..
                    }
                ) {
                    open.push(i);
                }
                let mut own = |child: usize, shape| -> Result<()> {
                    ensure!(
                        child > owner && child < subs.len(),
                        "invalid subtemplate reference {child}"
                    );
                    ensure!(
                        roots[child].replace((shape, depth + 1)).is_none(),
                        "duplicate subtemplate owner for {child}"
                    );
                    Ok(())
                };
                if matches!(
                    site.content,
                    Content::Fragment {
                        shape: FragmentShape::Children,
                        ..
                    } | Content::Branch {
                        shape: FragmentShape::Children,
                        ..
                    }
                ) {
                    ensure!(
                        site.parent.is_some() || shape == FragmentShape::Children,
                        "children site cannot be the root of a node"
                    );
                    ensure!(
                        site.modifiers.is_empty(),
                        "children site cannot have modifiers"
                    );
                }
                match &site.content {
                    Content::Element {
                        style: base,
                        binding,
                        click,
                        input,
                        ..
                    } => {
                        style(*base)?;
                        for &slot in [binding, click, input].into_iter().flatten() {
                            bind(slot)?;
                        }
                    }
                    Content::Fragment { slot, .. } => bind(*slot)?,
                    Content::Branch {
                        selector,
                        shape,
                        arms,
                    } => {
                        bind(*selector)?;
                        ensure!(!arms.is_empty(), "branch requires arms");
                        for &arm in arms {
                            own(arm, *shape)?;
                        }
                    }
                    Content::Keyed { list, row } => {
                        bind(*list)?;
                        own(*row, FragmentShape::Node)?;
                        ensure!(subs[*row].params == 1, "keyed row requires one parameter");
                    }
                }
                for modifier in &site.modifiers {
                    match modifier {
                        Modifier::Attr(AttrSource::Static { .. }) => (),
                        Modifier::Style(StyleSource::Static(index)) => style(*index)?,
                        Modifier::Attr(
                            AttrSource::Fixed { value: slot, .. } | AttrSource::Dynamic(slot),
                        )
                        | Modifier::Handler(
                            HandlerSource::Fixed { callback: slot, .. }
                            | HandlerSource::Dynamic(slot),
                        )
                        | Modifier::Style(StyleSource::Dynamic(slot))
                        | Modifier::Lifecycle(slot) => bind(*slot)?,
                    }
                }
            }
            ensure!(
                shape == FragmentShape::Children || root_count == 1,
                "subtemplate {owner} must have exactly one root"
            );
        }
        let mut spans = vec![Span::default(); subs.len()];
        for (index, slot) in slots.iter().enumerate() {
            ensure!(
                slot.kind == SlotKind::Derived || bound[index],
                "unbound UI slot {index}"
            );
            spans
                .get_mut(slot.owner)
                .context("invalid slot owner")?
                .include(index, 1);
        }
        // Fold completed children into parents. Consecutive arms start directly
        // after the selector; an empty subtree occupies no slot positions.
        let mut blocks: Vec<_> = spans.iter().map(|s| Vec::with_capacity(s.count)).collect();
        let mut entries = vec![None; if subs.len() > 1 { slots.len() } else { 0 }];
        for (owner, sub) in subs.iter().enumerate().rev() {
            for (i, site) in sub.sites.iter().enumerate() {
                let (entry, children) = match &site.content {
                    Content::Branch { selector, arms, .. } => (*selector, arms.as_slice()),
                    Content::Keyed { list, row } => (*list, std::slice::from_ref(row)),
                    _ => continue,
                };
                let mut next = entry + 1;
                for &child in children {
                    let span = spans[child];
                    if span.count != 0 {
                        ensure!(
                            span.start == next,
                            "invalid lexical order for subtemplate {child}"
                        );
                        spans[owner].include(next, span.count);
                        next = span.end;
                    }
                }
                entries[entry] = Some((i, next));
            }
            let span = spans[owner];
            ensure!(
                span.end - span.start == span.count,
                "interleaved slots in subtemplate {owner}"
            );
        }
        // Each interval now contains exactly its subtree. An earlier derived
        // owned by an enclosing interval necessarily precedes the entry slot:
        // there is no space between that entry and the child's first slot.
        for (index, slot) in slots.iter().enumerate() {
            for input in &slot.inputs {
                match *input {
                    SlotInput::Derived(dep) => ensure!(
                        spans[slots[dep].owner].contains(index),
                        "input {dep} does not dominate slot {index}"
                    ),
                    SlotInput::Param {
                        owner,
                        index: param,
                    } => ensure!(
                        spans.get(owner).is_some_and(|span| span.contains(index))
                            && param < subs[owner].params,
                        "invalid parameter for slot {index}"
                    ),
                }
            }
        }
        // A control entry consumes its entire verified subtree. Modifiers on
        // the same site remain ordinary slots after that interval.
        for (owner, span) in spans.iter().enumerate() {
            let block = &mut blocks[owner];
            let mut cursor = span.start;
            while cursor < span.end {
                ensure!(
                    slots[cursor].owner == owner,
                    "wrong block for slot {cursor}"
                );
                if let Some(&Some((site, next))) = entries.get(cursor) {
                    block.push(match &subs[owner].sites[site].content {
                        Content::Branch { shape, arms, .. } => Step::Select {
                            site,
                            selector: cursor,
                            shape: *shape,
                            arms: arms.clone(),
                        },
                        Content::Keyed { row, .. } => Step::DeferRows {
                            site,
                            list: cursor,
                            row: *row,
                        },
                        _ => unreachable!("only control sites have entries"),
                    });
                    cursor = next;
                } else {
                    block.push(Step::Evaluate(cursor));
                    cursor += 1;
                }
            }
        }
        Ok(ExecutionPlan { blocks })
    }
}

#[derive(Clone, Copy, Default)]
struct Span {
    start: usize,
    end: usize,
    count: usize,
}

impl Span {
    fn include(&mut self, start: usize, len: usize) {
        self.start = if self.count == 0 {
            start
        } else {
            self.start.min(start)
        };
        self.end = self.end.max(start + len);
        self.count += len;
    }

    fn contains(&self, index: usize) -> bool {
        (self.start..self.end).contains(&index)
    }
}

fn verify_function(
    program: &Program,
    function: &Function,
    budget: &mut Budget,
    tags: &mut [u64],
) -> Result<()> {
    ensure!(
        function.arity <= function.registers,
        "arity {} exceeds register count {}",
        function.arity,
        function.registers
    );
    let len = function.code.len();
    ensure!(len > 0, "empty function body");
    ensure!(
        len <= ADDRESS_SPACE,
        "function body exceeds the bytecode address space"
    );

    ensure!(
        function.name.len() <= DIAGNOSTIC_LABEL_LIMIT,
        "function name exceeds the diagnostic label limit"
    );
    budget.store(function.name.len())?;
    budget.store(size_of_val(function.code.as_slice()))?;
    ensure!(function.locations.len() <= len, "too many source locations");
    budget.store(size_of_val(function.locations.as_slice()))?;
    let mut previous = None;
    for &(pc, ref location) in &function.locations {
        budget.spend(1)?;
        budget.store(location.len())?;
        ensure!(
            usize::from(pc) < len,
            "source location has invalid instruction index {pc}"
        );
        ensure!(
            previous.is_none_or(|previous| pc > previous),
            "source locations must be strictly increasing"
        );
        ensure!(
            !location.is_empty(),
            "empty source location at instruction {pc}"
        );
        ensure!(
            location.len() <= DIAGNOSTIC_LABEL_LIMIT,
            "diagnostic label at instruction {pc} exceeds the size limit"
        );
        previous = Some(pc);
    }
    let mut leaders = vec![false; len];
    leaders[0] = true;
    for (pc, op) in function.code.iter().enumerate() {
        verify_instruction(program, function, pc, op, &mut leaders, tags, budget)
            .with_context(|| format!("instruction {pc}"))?;
    }
    // Definite initialization is meaningful only for instructions reachable
    // from entry; the pass above checks the structure of dead code too.
    verify_register_flow(function, &leaders, budget)
}

fn verify_instruction(
    program: &Program,
    function: &Function,
    pc: usize,
    op: &Op,
    leaders: &mut [bool],
    tags: &mut [u64],
    budget: &mut Budget,
) -> Result<()> {
    budget.spend(1)?;
    let (dst, sources) = operands(op);
    if let Some(dst) = dst {
        ensure!(
            dst < function.registers,
            "destination register {dst} out of range"
        );
    }
    for src in sources {
        budget.spend(1)?;
        ensure!(
            src < function.registers,
            "source register {src} out of range"
        );
    }
    match op {
        Op::Call(_, id, args) | Op::TailCall(id, args) => {
            budget.store(size_of_val(args.as_slice()))?;
            target(program, *id, args.len())?;
        }
        Op::Closure(_, id, captures) => {
            budget.store(size_of_val(captures.as_slice()))?;
            if captures.is_empty() {
                budget.store(size_of::<(usize, super::Value)>() + size_of::<super::Closure>())?;
            }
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
            budget.store(size_of_val(args.as_slice()))?;
            let arity = builtin_arity(builtin);
            ensure!(
                args.len() == arity,
                "builtin {builtin:?} expects {arity} arguments, got {}",
                args.len()
            );
        }
        Op::Native(_, native, args) => {
            budget.store(size_of_val(args.as_slice()))?;
            let arity = native.arity();
            ensure!(
                args.len() == arity,
                "native {native:?} expects {arity} arguments, got {}",
                args.len()
            );
        }
        Op::SwitchTag(_, cases, _) => {
            budget.spend(cases.len())?;
            budget.store(size_of_val(cases.as_slice()))?;
            for &(tag, _) in cases {
                let (word, bit) = bit(tag);
                ensure!(tags[word] & bit == 0, "duplicate switch tag {tag}");
                tags[word] |= bit;
            }
            for &(tag, _) in cases {
                let (word, bit) = bit(tag);
                tags[word] &= !bit;
            }
        }
        Op::BitArray(_, segments) => {
            budget.store(size_of_val(segments.as_slice()))?;
            for segment in segments {
                verify_bitspec(segment.spec)?;
            }
        }
        Op::BitTake(_, _, spec) => verify_bitspec(*spec)?,
        Op::Text(_, text) => {
            verify_literal(text, budget)?;
            budget.store(text.len() + size_of::<(usize, super::Value)>())?;
        }
        Op::Panic(text) | Op::StripPrefix(_, _, text) => verify_literal(text, budget)?,
        Op::MakeVariant(_, _, fields) if fields.is_empty() => {
            budget.store(size_of::<(usize, super::Value)>() + size_of::<super::Variant>())?;
        }
        Op::MakeVariant(_, _, args)
        | Op::List(_, args, _)
        | Op::Apply(_, _, args)
        | Op::TailApply(_, args) => budget.store(size_of_val(args.as_slice()))?,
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

fn verify_literal(text: &str, budget: &mut Budget) -> Result<()> {
    ensure!(
        text.len() <= LITERAL_BYTES_LIMIT,
        "bytecode string exceeds the literal size limit"
    );
    budget.store(text.len())?;
    budget.spend(text.len().div_ceil(64))
}

fn verify_bitspec(spec: BitSpec) -> Result<()> {
    if let BitSize::Dynamic(_, unit) = spec.size {
        ensure!((1..=256).contains(&unit), "invalid bit segment unit {unit}");
    }
    match spec.kind {
        BitKind::Bits | BitKind::Bytes => {}
        BitKind::Int | BitKind::Float => ensure!(
            !matches!(spec.size, BitSize::Rest),
            "numeric bit segments cannot use a rest size"
        ),
        _ => ensure!(
            matches!(spec.size, BitSize::Default),
            "Unicode bit segments cannot have an explicit size"
        ),
    }
    Ok(())
}

fn size_operand(size: BitSize) -> Option<Reg> {
    match size {
        BitSize::Dynamic(reg, _) => Some(reg),
        _ => None,
    }
}

fn operands(op: &Op) -> (Option<Reg>, impl Iterator<Item = Reg> + '_) {
    let (dst, first, second, rest): (_, _, _, &[Reg]) = match op {
        Op::Int(dst, _)
        | Op::Float(dst, _)
        | Op::Bool(dst, _)
        | Op::Text(dst, _)
        | Op::BitArray(dst, _) => (Some(*dst), None, None, &[]),
        Op::Move(dst, src)
        | Op::Field(dst, src, _)
        | Op::StripPrefix(dst, src, _)
        | Op::IntToString(dst, src)
        | Op::Not(dst, src) => (Some(*dst), Some(*src), None, &[]),
        Op::BitTake(dst, src, spec) => (Some(*dst), Some(*src), size_operand(spec.size), &[]),
        Op::Add(dst, a, b)
        | Op::Sub(dst, a, b)
        | Op::Mul(dst, a, b)
        | Op::Binary(dst, _, a, b)
        | Op::Eq(dst, a, b)
        | Op::Lt(dst, a, b)
        | Op::Le(dst, a, b)
        | Op::Concat(dst, a, b) => (Some(*dst), Some(*a), Some(*b), &[]),
        Op::Call(dst, _, args)
        | Op::Builtin(dst, _, args)
        | Op::Native(dst, _, args)
        | Op::Closure(dst, _, args)
        | Op::MakeVariant(dst, _, args) => (Some(*dst), None, None, args),
        Op::TailCall(_, args) => (None, None, None, args),
        Op::TailApply(fun, args) => (None, Some(*fun), None, args),
        Op::Apply(dst, fun, args) => (Some(*dst), Some(*fun), None, args),
        Op::List(dst, items, tail) => (Some(*dst), *tail, None, items),
        Op::Return(src) | Op::PanicValue(src) | Op::SwitchTag(src, _, _) => {
            (None, Some(*src), None, &[])
        }
        Op::Jump(_) | Op::Panic(_) => (None, None, None, &[]),
    };
    let segments = match op {
        Op::BitArray(_, segments) => segments.as_slice(),
        _ => &[],
    };
    (
        dst,
        [first, second]
            .into_iter()
            .flatten()
            .chain(rest.iter().copied())
            .chain(
                segments
                    .iter()
                    .flat_map(|seg| std::iter::once(seg.value).chain(size_operand(seg.spec.size))),
            ),
    )
}

// None means fallthrough. Some(empty) means the instruction ends the function.
fn targets(op: &Op) -> Option<impl Iterator<Item = u16> + '_> {
    let (cases, other): (&[(u16, u16)], Option<u16>) = match op {
        Op::SwitchTag(_, cases, other) => (cases, *other),
        Op::Jump(target) => (&[], Some(*target)),
        Op::Return(_) | Op::TailCall(..) | Op::TailApply(..) | Op::Panic(_) | Op::PanicValue(_) => {
            (&[], None)
        }
        _ => return None,
    };
    Some(cases.iter().map(|&(_, pc)| pc).chain(other))
}

fn verify_register_flow(function: &Function, leaders: &[bool], budget: &mut Budget) -> Result<()> {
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
    let words = usize::from(function.registers).div_ceil(64);
    ensure!(
        block_count * words <= FLOW_WORD_LIMIT,
        "function register flow exceeds the verification size limit"
    );
    budget.spend(words + usize::from(function.arity))?;
    let mut entries = vec![None; block_count];
    let mut initial = vec![0; words];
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
            budget.spend(1)?;
            let (dst, sources) = operands(op);
            for src in sources {
                budget.spend(1)?;
                let (word, mask) = bit(src);
                ensure!(
                    available[word] & mask != 0,
                    "instruction {pc} reads uninitialized register {src}"
                );
            }
            if let Some(dst) = dst {
                let (word, mask) = bit(dst);
                if available[word] & mask == 0 {
                    if Rc::strong_count(&available) != 1 {
                        budget.spend(words)?;
                    }
                    Rc::make_mut(&mut available)[word] |= mask;
                }
            }
        }
        let mut merge = |next: usize| -> Result<()> {
            budget.spend(1)?;
            if intersect(&mut entries[next], &available, budget)? && !queued[next] {
                queued[next] = true;
                pending.push(next);
            }
            Ok(())
        };
        if let Some(targets) = targets(&function.code[end - 1]) {
            for target in targets {
                merge(index[usize::from(target)])?;
            }
        } else {
            merge(block + 1)?;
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
fn intersect(
    entry: &mut Option<Rc<Vec<u64>>>,
    incoming: &Rc<Vec<u64>>,
    budget: &mut Budget,
) -> Result<bool> {
    let Some(current) = entry else {
        *entry = Some(Rc::clone(incoming));
        return Ok(true);
    };
    if Rc::ptr_eq(current, incoming) {
        return Ok(false);
    }
    budget.spend(current.len())?;
    let Some(first_changed) = current
        .iter()
        .zip(incoming.iter())
        .position(|(&current, &incoming)| current & incoming != current)
    else {
        return Ok(false);
    };
    budget.spend(current.len())?;
    for (current, &incoming) in Rc::make_mut(current)[first_changed..]
        .iter_mut()
        .zip(&incoming[first_changed..])
    {
        *current &= incoming;
    }
    Ok(true)
}
