use super::view::callee;
use crate::{ast::TypedExpr as Expr, build::Module};
use glui_bytecode::{Slot, Template};
use serde_json::{Value, json};
use src_span::SrcSpan;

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

struct Binding<'a> {
    site: usize,
    kind: &'static str,
    span: SrcSpan,
    fallback: Option<Fallback<'a>>,
    whole: Option<(ModelUse<'a>, SrcSpan)>,
}

// Parallel to the emitted slots, never part of the package. Resolve source
// positions and names only for a requested report, after successful lowering.
#[derive(Default)]
pub(super) struct Report<'a> {
    bindings: Vec<Binding<'a>>,
}

fn name(fun: &Expr) -> Option<String> {
    callee(fun).map(|(module, name)| format!("{module}.{name}"))
}

impl<'a> Report<'a> {
    pub fn bind(
        &mut self,
        site: usize,
        kind: &'static str,
        expr: &'a Expr,
        fallback: Option<Fallback<'a>>,
    ) {
        self.bindings.push(Binding {
            site,
            kind,
            span: expr.location(),
            fallback,
            whole: None,
        });
    }

    pub fn degrade(&mut self, slot: usize, reason: (ModelUse<'a>, SrcSpan)) {
        self.bindings[slot].whole = Some(reason);
    }

    pub fn json(self, entry: &Module, template: &Template, slots: &[Slot]) -> Value {
        let source = |span: SrcSpan| {
            let pos = entry
                .ast
                .type_info
                .line_numbers
                .line_and_utf16_column_number(span.start);
            format!("{}.gleam:{}:{}", entry.name, pos.line, pos.column)
        };
        let mut constant = 0;
        let mut fields = 0;
        let mut whole = 0;
        let mut root_fragment = false;
        let mut fallbacks = Vec::new();
        let mut details = Vec::with_capacity(slots.len());
        for (slot, binding) in self.bindings.into_iter().enumerate() {
            let reads = slots[slot].reads.as_deref();
            match reads {
                Some([]) => constant += 1,
                Some(_) => fields += 1,
                None => whole += 1,
            }
            let site = binding.site;
            let parent = template.sites[site].parent;
            let mut callee = None;
            if let Some(fallback) = &binding.fallback {
                root_fragment |= parent.is_none();
                if matches!(
                    fallback.reason,
                    "non_primitive_call" | "modifier_unsupported"
                ) && let Expr::Call { fun, .. } = fallback.trigger
                {
                    callee = name(fun);
                }
                fallbacks.push(json!({
                    "slot": slot, "site": site, "parent": parent, "root": parent.is_none(),
                    "reason": fallback.reason, "callee": callee, "source": source(fallback.trigger.location()),
                }));
            }
            let model_callee = match binding.whole {
                Some((ModelUse::Arg(fun), _)) => name(fun),
                _ => None,
            };
            details.push(json!({
                "slot": slot, "site": site, "kind": binding.kind, "reads": reads,
                "source": source(binding.span), "callee": callee.as_ref().or(model_callee.as_ref()),
                "fallback_reason": binding.fallback.map(|f| f.reason),
                "whole_model_reason": binding.whole.map(|(usage, _)| usage.reason()),
                "whole_model_source": binding.whole.map(|(_, span)| source(span)),
                "whole_model_callee": model_callee,
            }));
        }
        let sites = template.sites.len();
        let fragments = fallbacks.len();
        let mut report = json!({
            "entry": entry.name,
            "summary": {
                "sites": sites, "static_elements": sites - fragments, "fragments": fragments,
                "slots": slots.len(), "constant_slots": constant, "field_slots": fields,
                "whole_model_slots": whole, "root_fragment": root_fragment,
            },
        });
        report["fallbacks"] = Value::Array(fallbacks);
        report["slots"] = Value::Array(details);
        report
    }
}
