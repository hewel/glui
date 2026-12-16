use super::view::{Task, TaskKind, callee, input_key};
use crate::{ast::TypedExpr as Expr, build::Module};
use glui_bytecode::SlotInput;
use glui_bytecode::{Content, FragmentShape, Slot, SlotKind, Template};
use serde_json::{Value, json};
use src_span::SrcSpan;
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
pub(super) struct Fallback<'a> {
    pub reason: &'static str,
    pub trigger: &'a Expr,
}

#[derive(Clone, Copy)]
pub(super) enum ModelUse<'a> {
    Arg(&'a Expr),
    Value,
    VariantMatch,
    Pattern,
}

impl ModelUse<'_> {
    fn reason(self) -> &'static str {
        match self {
            Self::Arg(_) => "model_arg",
            Self::Value => "model_value",
            Self::VariantMatch => "model_variant_match",
            Self::Pattern => "model_pattern",
        }
    }
}

struct SlotReport<'a> {
    module: &'a Module,
    site: usize,
    kind: TaskKind<'a>,
    span: SrcSpan,
    whole: Option<(ModelUse<'a>, &'a Module, SrcSpan)>,
    detail: Option<(String, &'static str)>,
}

// Parallel to the emitted slots, never part of the package. Resolve source
// positions and names only for a requested report, after successful lowering.
#[derive(Default)]
pub(super) struct Report<'a> {
    bindings: Vec<SlotReport<'a>>,
}

fn input_json(input: &SlotInput) -> Value {
    match input {
        SlotInput::Derived(id) => json!(id),
        SlotInput::Param { .. } => json!(input),
    }
}

fn name(fun: &Expr) -> Option<String> {
    callee(fun).map(|(module, name)| format!("{module}.{name}"))
}

impl<'a> Report<'a> {
    pub fn bind(&mut self, tasks: &[Task<'a>]) {
        self.bindings = tasks
            .iter()
            .map(|task| SlotReport {
                module: task.slot.module,
                site: task.site,
                kind: task.kind,
                span: task.slot.expr.location(),
                whole: None,
                detail: None,
            })
            .collect();
    }

    pub fn degrade(
        &mut self,
        slot: usize,
        reason: (ModelUse<'a>, &'a Module, SrcSpan),
        detail: Option<(&str, &'static str)>,
    ) {
        let binding = &mut self.bindings[slot];
        binding.whole = Some(reason);
        binding.detail = detail.map(|(function, cause)| (function.to_owned(), cause));
    }

    pub fn json(self, entry: &Module, template: &Template, slots: &[Slot]) -> Value {
        let source = |module: &Module, span: SrcSpan| {
            let pos = module
                .ast
                .type_info
                .line_numbers
                .line_and_utf16_column_number(span.start);
            format!("{}.gleam:{}:{}", module.name, pos.line, pos.column)
        };
        debug_assert_eq!(self.bindings.len(), slots.len());
        let mut constant = 0;
        let mut derived = 0;
        let mut fields = 0;
        let mut whole = 0;
        let mut root_fragment = false;
        let mut dynamic_attr_slots = 0;
        let mut dynamic_style_slots = 0;
        let mut handler_slots = 0;
        let mut fallbacks = Vec::new();
        let mut details = Vec::with_capacity(slots.len());
        for (slot, binding) in self.bindings.iter().enumerate() {
            let entry = &slots[slot];
            let reads = entry.reads.as_deref();
            let slot_kind = match entry.kind {
                SlotKind::Derived => "derived",
                SlotKind::Binding => "binding",
            };
            match reads {
                Some([]) if entry.inputs.is_empty() => constant += 1,
                Some([]) => (),
                Some(_) => fields += 1,
                None => whole += 1,
            }
            let site = binding.site;
            // A derived prefix can run even in a zero-root children arm.
            let sites = &template.subs[entry.owner].sites;
            let mut callee = None;
            let (kind, fallback) = match binding.kind {
                TaskKind::Derived => {
                    derived += 1;
                    ("derived", None)
                }
                TaskKind::Select => ("selector", None),
                TaskKind::Keyed { .. } => ("keyed", None),
                TaskKind::Label => ("label", None),
                TaskKind::Input => ("input", None),
                TaskKind::Click => ("click", None),
                TaskKind::Lifecycle => ("lifecycle", None),
                TaskKind::Style => {
                    dynamic_style_slots += 1;
                    ("style", None)
                }
                TaskKind::Attr => {
                    dynamic_attr_slots += 1;
                    ("attr", None)
                }
                TaskKind::Handler => {
                    handler_slots += 1;
                    ("handler", None)
                }
                TaskKind::Fragment(fallback) => {
                    let kind = match sites[site].content {
                        Content::Fragment {
                            shape: FragmentShape::Children,
                            ..
                        } => "children",
                        _ => "fragment",
                    };
                    (kind, Some(fallback))
                }
            };
            if let Some(fallback) = fallback {
                let parent = sites[site].parent;
                let root = entry.owner == 0 && parent.is_none();
                root_fragment |= root;
                if matches!(
                    fallback.reason,
                    "non_primitive_call" | "modifier_unsupported"
                ) && let Expr::Call { fun, .. } = fallback.trigger
                {
                    callee = name(fun);
                }
                fallbacks.push(json!({
                    "slot": slot, "site": site, "parent": parent, "root": root,
                    "reason": fallback.reason, "callee": callee, "source": source(binding.module, fallback.trigger.location()),
                }));
            }
            let model_callee = match binding.whole {
                Some((ModelUse::Arg(fun), ..)) => name(fun),
                _ => None,
            };
            details.push(json!({
                "slot": slot, "site": site, "kind": kind, "reads": reads,
                "slot_kind": slot_kind, "owner": entry.owner,
                "inputs": entry.inputs.iter().map(input_json).collect::<Vec<_>>(),
                "source": source(binding.module, binding.span), "callee": callee.as_ref().or(model_callee.as_ref()),
                "fallback_reason": fallback.map(|f| f.reason),
                "whole_model_reason": binding.whole.map(|(usage, ..)| usage.reason()),
                "whole_model_source": binding.whole.map(|(_, module, span)| source(module, span)),
                "whole_model_callee": model_callee,
                "whole_model_detail": binding.detail.as_ref().map(|(function, reason)| json!({
                    "function": function, "reason": reason,
                })),
            }));
        }
        let mut branches = Vec::new();
        let mut keyed = Vec::new();
        let mut whole_row_fragments = 0;
        let mut children_branches = 0;
        let mut static_elements = 0;
        let mut fragments = 0;
        let mut sites = 0;
        for (owner, sub) in template.subs.iter().enumerate() {
            sites += sub.sites.len();
            for (site, spec) in sub.sites.iter().enumerate() {
                match &spec.content {
                    Content::Element { .. } => static_elements += 1,
                    Content::Fragment { .. } => fragments += 1,
                    Content::Branch {
                        selector,
                        shape,
                        arms,
                    } => {
                        children_branches += usize::from(*shape == FragmentShape::Children);
                        branches.push(json!({
                            "owner": owner, "site": site, "selector": selector, "shape": shape,
                            "arms": arms, "params": arms.iter().map(|&arm| template.subs[arm].params).collect::<Vec<_>>(),
                        }));
                    }
                    Content::Keyed { list, row } => {
                        let whole = matches!(
                            template.subs[*row].sites[0].content,
                            Content::Fragment { .. }
                        );
                        whole_row_fragments += usize::from(whole);
                        let mut fields = Some(BTreeSet::new());
                        let mut inputs = Vec::new();
                        let mut reasons = Vec::new();
                        let TaskKind::Keyed { end, .. } = self.bindings[*list].kind else {
                            unreachable!()
                        };
                        for i in list + 1..end {
                            let slot = &slots[i];
                            match &slot.reads {
                                None => fields = None,
                                Some(reads) => {
                                    if let Some(union) = &mut fields {
                                        union.extend(reads.iter().copied());
                                    }
                                }
                            }
                            inputs.extend(slot.inputs.iter().filter(|input| match input {
                                SlotInput::Derived(id) => slots[*id].owner < *row,
                                SlotInput::Param { owner, .. } => *owner < *row,
                            }));
                            if let TaskKind::Fragment(fallback) = self.bindings[i].kind {
                                reasons.push(fallback.reason);
                            }
                        }
                        inputs.sort_unstable_by_key(|input| input_key(input));
                        inputs.dedup();
                        keyed.push(json!({
                            "owner": owner, "site": site, "list": list, "row": row,
                            "whole_row_fragment": whole, "external_model_reads": fields,
                            "external_inputs": inputs.into_iter().map(input_json).collect::<Vec<_>>(),
                            "row_fallback_reasons": reasons,
                        }));
                    }
                }
            }
        }
        let mut report = json!({
            "entry": entry.name,
            "summary": {
                "sites": sites, "static_elements": static_elements, "fragments": fragments,
                "fragment_sites": fragments, "subtemplates": template.subs.len(), "branches": branches.len(),
                "children_branches": children_branches,
                "keyed_sites": keyed.len(), "row_templates": keyed.len(),
                "whole_row_fragments": whole_row_fragments,
                "slots": slots.len(), "constant_slots": constant, "field_slots": fields,
                "derived_slots": derived,
                "whole_model_slots": whole, "root_fragment": root_fragment,
                "dynamic_attr_slots": dynamic_attr_slots, "handler_slots": handler_slots,
                "dynamic_style_slots": dynamic_style_slots,
            },
        });
        report["branches"] = Value::Array(branches);
        report["keyed"] = Value::Array(keyed);
        report["fallbacks"] = Value::Array(fallbacks);
        report["slots"] = Value::Array(details);
        report
    }
}
