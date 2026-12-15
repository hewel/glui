//! Resolve model arguments after emission, before inlining or register reuse.
use super::{Function, Id, ModelUse, Module, Op, Report, Slot, SlotKind, SrcSpan, registers};
use petgraph::{algo::kosaraju_scc, graphmap::DiGraphMap};
use std::collections::BTreeSet;

type Reason<'a> = (ModelUse<'a>, &'a Module, SrcSpan);

#[derive(Default)]
pub(super) struct Reads<'a> {
    pub fields: BTreeSet<u16>,
    // In evaluation order, ending at the first unconditional escape.
    pub calls: Vec<(Id, usize, Reason<'a>)>,
    pub whole: Option<Reason<'a>>,
}

impl<'a> Reads<'a> {
    // In a standalone SDK keyed_list([model], key, render) fragment the
    // singleton is only observed through those two callbacks. Require the
    // entire emitted body, including capture-free closures, so no other
    // model escape is lost. Unknown callback demands still widen to Whole.
    pub(super) fn singleton_callbacks(
        &mut self,
        function: &Function,
        expr: &'a crate::ast::TypedExpr,
    ) {
        let crate::ast::TypedExpr::Call { fun, .. } = expr else {
            return;
        };
        if !matches!(
            super::super::view::callee(fun),
            Some(("glui", "keyed_list" | "keyed_list_by"))
        ) {
            return;
        }
        let [
            Op::List(items, values, None),
            Op::Closure(key, key_id, a),
            Op::Closure(render, render_id, b),
            Op::TailCall(_, args),
        ] = function.code.as_slice()
        else {
            return;
        };
        if values == &[0]
            && a.is_empty()
            && b.is_empty()
            && args == &[*items, *key, *render]
            && let Some(reason) = self.whole.take()
        {
            self.calls.push((*key_id, 0, reason));
            self.calls.push((*render_id, 0, reason));
        }
    }
}

#[derive(Clone, Default)]
enum ParamRead {
    #[default]
    Unused,
    Fields(BTreeSet<u16>),
    Whole(Id, &'static str),
}

impl ParamRead {
    fn fields(&mut self) -> Option<&mut BTreeSet<u16>> {
        if matches!(self, Self::Unused) {
            *self = Self::Fields(BTreeSet::new());
        }
        match self {
            Self::Fields(fields) => Some(fields),
            _ => None,
        }
    }

    fn join(&mut self, other: &Self) {
        match other {
            Self::Unused => (),
            Self::Fields(fields) => {
                if let Some(reads) = self.fields() {
                    reads.extend(fields);
                }
            }
            Self::Whole(id, reason) => *self = Self::Whole(*id, reason),
        }
    }
}

fn parameters(owner: Id, function: &mut Function, summaries: &[Vec<ParamRead>]) -> Vec<ParamRead> {
    let mut reads = vec![ParamRead::Unused; usize::from(function.registers)];
    // Emission has only forward branches. A case result can have several
    // defining moves, all before its consumers. Propagate demand back through
    // every definition without killing it at the first arm encountered.
    for op in function.code.iter_mut().rev() {
        match op {
            Op::Move(dst, src) => {
                let [src, dst] = reads
                    .get_disjoint_mut([usize::from(*src), usize::from(*dst)])
                    .expect("emitted moves have distinct virtual registers");
                src.join(dst);
            }
            Op::Field(_, src, index) => {
                if let Some(fields) = reads[usize::from(*src)].fields() {
                    let _ = fields.insert(*index);
                }
            }
            Op::Call(_, id, args) | Op::TailCall(id, args) => {
                let callee = &summaries[usize::from(*id)];
                for (index, &arg) in args.iter().enumerate() {
                    reads[usize::from(arg)].join(&callee[index]);
                }
            }
            _ => {
                let reason = match op {
                    Op::Closure(..) => "closure_capture",
                    Op::Apply(..) | Op::TailApply(..) => "indirect_call",
                    Op::Return(_) => "return",
                    Op::SwitchTag(..) => "variant_match",
                    Op::MakeVariant(..) | Op::List(..) => "store",
                    _ => "value",
                };
                for src in registers::operands(op).1 {
                    reads[usize::from(*src)] = ParamRead::Whole(owner, reason);
                }
            }
        }
    }
    reads.truncate(usize::from(function.arity));
    reads
}

pub(super) fn singleton_rows<'a>(
    functions: &[Function],
    entries: &mut [(Id, Reads<'a>)],
    tasks: &[super::Task<'a>],
) {
    // The specialized equivalent of singleton_callbacks: [model] escapes
    // only through the key and the slots consuming the row's item parameter.
    // Require the complete producer so unrelated model uses cannot be lost.
    for (index, task) in tasks.iter().enumerate() {
        let super::super::view::TaskKind::Keyed { row, end } = task.kind else {
            continue;
        };
        let (id, reads) = &entries[index];
        if reads.whole.is_none() {
            continue;
        }
        let [
            Op::List(_, values, None),
            Op::Closure(key, key_id, captures),
            adapter @ ..,
            Op::Builtin(_, glui_bytecode::Builtin::Map, _),
            Op::MakeVariant(..),
            Op::Return(_),
        ] = functions[usize::from(*id)].code.as_slice()
        else {
            continue;
        };
        if values != &[0]
            || !captures.is_empty()
            || !(adapter.is_empty()
                || matches!(adapter, [Op::Closure(_, _, args)] if args == &[*key]))
        {
            continue;
        }
        let (prefix, rest) = entries.split_at_mut(index + 1);
        let reads = &mut prefix[index].1;
        let reason = reads.whole.take().unwrap();
        reads.calls.push((*key_id, 0, reason));
        for ((function, _), consumer) in rest.iter().zip(&tasks[index + 1..end]) {
            if let Some(param) = consumer.slot.inputs.iter().position(|input| {
                *input
                    == glui_bytecode::SlotInput::Param {
                        owner: row,
                        index: 0,
                    }
            }) {
                reads.calls.push((*function, param + 1, reason));
            }
        }
    }
}

pub(super) fn resolve<'a>(
    functions: &mut [Function],
    entries: Vec<(Id, Reads<'a>)>,
    tasks: &[super::Task<'a>],
    mut report: Option<&mut Report<'a>>,
) -> Vec<Slot> {
    // Only named functions reachable from a deferred model argument matter.
    // IDs and summaries belong to this lowering, not the dev module cache.
    let mut graph = DiGraphMap::<Id, ()>::new();
    let mut pending = Vec::new();
    for (_, reads) in &entries {
        for &(id, ..) in &reads.calls {
            if !graph.contains_node(id) {
                pending.push(graph.add_node(id));
            }
        }
    }
    while let Some(id) = pending.pop() {
        for op in &functions[usize::from(id)].code {
            if let Op::Call(_, next, _) | Op::TailCall(next, _) = op {
                if !graph.contains_node(*next) {
                    pending.push(*next);
                }
                let _ = graph.add_edge(id, *next, ());
            }
        }
    }
    let mut summaries = Vec::new();
    if graph.node_count() != 0 {
        summaries.resize_with(functions.len(), Vec::new);
        // Reverse topological order: callees are complete before callers.
        for component in kosaraju_scc(&graph) {
            let recursive = component.len() > 1 || graph.contains_edge(component[0], component[0]);
            for id in component {
                let index = usize::from(id);
                let function = &mut functions[index];
                summaries[index] = if recursive {
                    vec![ParamRead::Whole(id, "recursion"); usize::from(function.arity)]
                } else {
                    parameters(id, function, &summaries)
                };
            }
        }
    }
    entries
        .into_iter()
        .enumerate()
        .map(|(index, (function, mut reads))| {
            let mut detail = None;
            for (id, param, reason) in reads.calls {
                match &summaries[usize::from(id)][param] {
                    ParamRead::Unused => (),
                    ParamRead::Fields(fields) => reads.fields.extend(fields),
                    ParamRead::Whole(owner, cause) => {
                        reads.whole = Some(reason);
                        detail = Some((functions[usize::from(*owner)].name.as_str(), *cause));
                        break;
                    }
                }
            }
            let reads = match reads.whole {
                Some(reason) => {
                    if let Some(report) = report.as_deref_mut() {
                        report.degrade(index, reason, detail);
                    }
                    None
                }
                None => Some(reads.fields.into_iter().collect()),
            };
            Slot {
                function,
                reads,
                owner: tasks[index].owner,
                inputs: tasks[index].slot.inputs.clone(),
                kind: match tasks[index].kind {
                    super::super::view::TaskKind::Derived => SlotKind::Derived,
                    _ => SlotKind::Binding,
                },
            }
        })
        .collect()
}
