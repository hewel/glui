use std::{collections::HashMap, rc::Rc};

use super::{
    Result,
    report::{Fallback, Report},
};
use crate::{
    ast::{
        AssignmentKind, BinOp, BitArraySize, CallArg, Constant, ImplicitCallArgOrigin, Pattern,
        TypedAssignment, TypedBitArraySize, TypedClauseGuard, TypedConstant, TypedExpr as Expr,
        TypedFunction, TypedPattern, TypedStatement,
        visit::{self, Visit},
    },
    build::Module,
    strings::convert_string_escape_chars,
    type_::{ModuleValueConstructor, Type, ValueConstructorVariant, collapse_links},
};
use ecow::EcoString;
use glui_bytecode::{
    Content, Kind, Site, Style, StyleRule, Template, Utility, abi::UI_DEPTH_LIMIT,
};
use num_traits::ToPrimitive;
use src_span::SrcSpan;

/// A definition is identified by its source, not by the names its pattern binds.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct BindingId<'a> {
    module: &'a str,
    pub span: SrcSpan,
}

#[derive(Clone, Copy)]
pub(super) struct Binding<'a> {
    pub module: &'a Module,
    // Borrow the whole assignment so the RHS, pattern and assertion stay together.
    pub assignment: &'a TypedAssignment,
}

impl<'a> Binding<'a> {
    pub fn id(&self) -> BindingId<'a> {
        BindingId {
            module: self.module.name.as_str(),
            span: self.assignment.location,
        }
    }
}

pub(super) enum ScopeEnv<'a> {
    Body(&'a [TypedStatement]),
    ScopedExpr { bindings: Vec<Binding<'a>> },
}

pub(super) struct ScopedSlot<'a> {
    pub module: &'a Module,
    // Also the report anchor when the entire body supplies the value.
    pub expr: &'a Expr,
    pub env: ScopeEnv<'a>,
}

// Gleam resolves locals to their definition spans, including references inside
// closures. Names alone would confuse a shadowing let with its own RHS.
fn local(expr: &Expr) -> Option<SrcSpan> {
    if let Expr::Var { constructor, .. } = expr
        && let ValueConstructorVariant::LocalVariable { location, .. } = &constructor.variant
    {
        return Some(*location);
    }
    None
}

#[derive(Default)]
struct Uses(HashMap<SrcSpan, usize>);

impl Uses {
    fn add(&mut self, location: SrcSpan) {
        *self.0.entry(location).or_default() += 1;
    }

    fn needs(&self, pattern: &TypedPattern) -> bool {
        match pattern {
            Pattern::Variable { location, .. } => self.0.contains_key(location),
            Pattern::Assign {
                location, pattern, ..
            } => self.0.contains_key(location) || self.needs(pattern),
            Pattern::Tuple { elements, .. } => elements.iter().any(|p| self.needs(p)),
            Pattern::Constructor { arguments, .. } => {
                arguments.iter().any(|a| self.needs(&a.value))
            }
            _ => false,
        }
    }
}

impl<'a> Visit<'a> for Uses {
    fn visit_typed_expr(&mut self, expr: &'a Expr) {
        if let Some(location) = local(expr) {
            self.add(location);
        } else {
            visit::visit_typed_expr(self, expr);
        }
    }

    fn visit_typed_clause_guard(&mut self, guard: &'a TypedClauseGuard) {
        if let TypedClauseGuard::Var {
            definition_location,
            ..
        } = guard
        {
            self.add(*definition_location);
        } else {
            visit::visit_typed_clause_guard(self, guard);
        }
    }

    fn visit_typed_pattern_bit_array_size(&mut self, size: &'a TypedBitArraySize) {
        if let BitArraySize::Variable {
            constructor: Some(c),
            ..
        } = size
            && let ValueConstructorVariant::LocalVariable { location, .. } = &c.variant
        {
            self.add(*location);
        } else {
            visit::visit_typed_pattern_bit_array_size(self, size);
        }
    }

    fn visit_typed_assignment(&mut self, assignment: &'a TypedAssignment) {
        visit::visit_typed_assignment(self, assignment);
        // The upstream visitor omits custom assertion messages.
        if let AssignmentKind::Assert {
            message: Some(message),
            ..
        } = &assignment.kind
        {
            self.visit_typed_expr(message);
        }
    }
}

fn total_constant(value: &TypedConstant, depth: Depth, remaining: &mut usize) -> bool {
    let Some(depth) = depth.descend(remaining) else {
        return false;
    };
    let mut total = |c: &TypedConstant| total_constant(c, depth, remaining);
    match value {
        Constant::Int { int_value, .. } => int_value.to_i64().is_some(),
        Constant::Float { .. } | Constant::String { .. } => true,
        Constant::List { elements, tail, .. } => {
            elements.iter().all(&mut total) && tail.as_deref().is_none_or(total)
        }
        Constant::Tuple { elements, .. } => elements.iter().all(total),
        Constant::Record { arguments, .. } => arguments
            .as_ref()
            .is_none_or(|args| args.iter().all(|arg| total(&arg.value))),
        Constant::Var {
            constructor: Some(c),
            ..
        } => match &c.variant {
            ValueConstructorVariant::ModuleConstant { literal, .. } => total(literal),
            ValueConstructorVariant::ModuleFn { .. } | ValueConstructorVariant::Record { .. } => {
                true
            }
            _ => false,
        },
        _ => false,
    }
}

fn primitive(expr: &Expr) -> bool {
    matches!(
        call(expr),
        Some((
            "glui",
            "text"
                | "Text"
                | "button"
                | "Button"
                | "column"
                | "Column"
                | "row"
                | "Row"
                | "input"
                | "Input",
            _
        ))
    )
}

/// Partial evaluation is an optimization, not a grammar for application code.
pub(super) struct View<'a> {
    module: &'a Module,
    bindings: Vec<Binding<'a>>,
    sites: Vec<(Option<usize>, Part<'a>)>,
}

enum Part<'a> {
    Element {
        kind: Kind,
        style: Style,
        text: String,
        label: Option<ScopedSlot<'a>>,
        placeholder: String,
        click: Option<ScopedSlot<'a>>,
        input: Option<ScopedSlot<'a>>,
    },
    Fragment(ScopedSlot<'a>, Fallback<'a>),
}

fn call(expr: &Expr) -> Option<(&str, &str, &[CallArg<Expr>])> {
    let Expr::Call { fun, arguments, .. } = expr else {
        return None;
    };
    let (module, name) = callee(fun)?;
    Some((module, name, arguments))
}

pub(super) fn callee(fun: &Expr) -> Option<(&str, &str)> {
    if let Some((module, name)) = fun.module_function_name() {
        return Some((module.as_str(), name.as_str()));
    }
    match fun {
        Expr::ModuleSelect {
            module_name,
            label,
            constructor: ModuleValueConstructor::Record { .. },
            ..
        } => Some((module_name.as_str(), label.as_str())),
        Expr::Var { constructor, .. } => match &constructor.variant {
            ValueConstructorVariant::Record { module, name, .. } => {
                Some((module.as_str(), name.as_str()))
            }
            _ => None,
        },
        _ => None,
    }
}

fn list(expr: &Expr) -> Option<&[Expr]> {
    match expr {
        Expr::List {
            elements,
            tail: None,
            ..
        } => Some(elements),
        _ => None,
    }
}

struct Layers<'a> {
    styles: Vec<&'a Expr>,
    click: Option<&'a Expr>,
}

fn modifier(module: &str, name: &str) -> bool {
    matches!(
        (module, name),
        ("glui", "style" | "Styled" | "on_click" | "OnClick")
    )
}

impl<'a> Layers<'a> {
    fn push(&mut self, module: &str, name: &str, arg: &'a Expr) -> Option<()> {
        match (module, name) {
            ("glui", "style" | "Styled") => self.styles.push(arg),
            ("glui", "on_click" | "OnClick") if self.click.is_none() => self.click = Some(arg),
            _ => return None,
        }
        Some(())
    }

    fn peel(&mut self, expr: &'a Expr, depth: usize) -> Result<&'a Expr, &'a Expr> {
        if depth == 64 {
            return Err(expr);
        }
        if let Expr::Pipeline {
            first_value,
            assignments,
            finally,
            ..
        } = expr
        {
            let base = self.peel(&first_value.value, depth + 1)?;
            for step in assignments
                .iter()
                .map(|(a, _)| a.value.as_ref())
                .chain([finally.as_ref()])
            {
                let Some((module, name, [input, arg])) = call(step) else {
                    return Err(step);
                };
                if input.implicit != Some(ImplicitCallArgOrigin::Pipe) {
                    return Err(step);
                }
                self.push(module, name, &arg.value).ok_or(step)?;
            }
            return Ok(base);
        }
        if let Some((module, name, [base, arg])) = call(expr)
            && modifier(module, name)
        {
            let base = self.peel(&base.value, depth + 1)?;
            self.push(module, name, &arg.value).ok_or(expr)?;
            return Ok(base);
        }
        Ok(expr)
    }
}

impl<'a> View<'a> {
    pub(super) fn analyze(
        module: &'a Module,
        function: &'a TypedFunction,
        forced: bool,
        modules: &[&'a Module],
    ) -> Result<Self> {
        let body = function.body.as_slice();
        let root = match body.last() {
            Some(TypedStatement::Expression(expr)) => expr,
            Some(TypedStatement::Use(use_)) => &use_.call,
            Some(TypedStatement::Assignment(assignment)) => &assignment.value,
            _ => return Err((function.location, "view must end with a UI expression.")),
        };
        let mut view = Self {
            module,
            bindings: Vec::new(),
            sites: Vec::new(),
        };
        let mut evaluator = Evaluator::new(modules, body);
        if !matches!(body, [TypedStatement::Expression(_)])
            && (forced || !view.extend(body, &mut evaluator))
        {
            let reason = if forced {
                "forced_fragment"
            } else {
                "scoped_view"
            };
            let slot = ScopedSlot {
                module,
                expr: root,
                env: ScopeEnv::Body(body),
            };
            view.sites.push((
                None,
                Part::Fragment(
                    slot,
                    Fallback {
                        reason,
                        trigger: root,
                    },
                ),
            ));
        } else if forced {
            view.fragment(root, None, "forced_fragment", root);
        } else {
            view.visit(root, None, &mut evaluator, 0)?;
        }
        Ok(view)
    }

    fn extend(&mut self, body: &'a [TypedStatement], evaluator: &mut Evaluator<'_, 'a>) -> bool {
        let [prefix @ .., TypedStatement::Expression(_)] = body else {
            return false;
        };
        let start = self.bindings.len();
        for statement in prefix {
            let TypedStatement::Assignment(assignment) = statement else {
                self.bindings.truncate(start);
                return false;
            };
            if !matches!(assignment.kind, AssignmentKind::Let)
                || !evaluator.irrefutable(&assignment.pattern)
                || !evaluator.total(&assignment.value)
            {
                self.bindings.truncate(start);
                return false;
            }
            if let Pattern::Variable { location, .. } = &assignment.pattern {
                if primitive(&assignment.value) {
                    let uses = evaluator.uses.get_or_insert_with(|| {
                        let mut uses = Uses::default();
                        for statement in evaluator.body {
                            uses.visit_typed_statement(statement);
                        }
                        uses
                    });
                    if uses.0.get(location) == Some(&1) {
                        let _ = evaluator.nodes.insert(*location, &assignment.value);
                    }
                } else if let Some(value) = evaluator.evaluate(&assignment.value) {
                    let _ = evaluator.locals.insert(*location, value);
                }
            }
            self.bindings.push(Binding {
                module: self.module,
                assignment,
            });
        }
        true
    }

    fn slot(&self, expr: &'a Expr) -> ScopedSlot<'a> {
        let mut bindings = Vec::new();
        if !self.bindings.is_empty() {
            let mut uses = Uses::default();
            uses.visit_typed_expr(expr);
            // Every edge points backwards. A single reverse pass closes over
            // the RHS dependencies, then replay in original definition order.
            for binding in self.bindings.iter().rev() {
                if uses.needs(&binding.assignment.pattern) {
                    uses.visit_typed_expr(&binding.assignment.value);
                    bindings.push(*binding);
                }
            }
            bindings.reverse();
        }
        ScopedSlot {
            module: self.module,
            expr,
            env: ScopeEnv::ScopedExpr { bindings },
        }
    }

    fn fragment(
        &mut self,
        expr: &'a Expr,
        parent: Option<usize>,
        reason: &'static str,
        trigger: &'a Expr,
    ) {
        let slot = self.slot(expr);
        self.sites
            .push((parent, Part::Fragment(slot, Fallback { reason, trigger })));
    }

    fn visit(
        &mut self,
        expr: &'a Expr,
        parent: Option<usize>,
        evaluator: &mut Evaluator<'_, 'a>,
        depth: usize,
    ) -> Result<()> {
        if let Expr::Block { statements, .. } = expr {
            let start = self.bindings.len();
            if let TypedStatement::Expression(last) = statements.last()
                && self.extend(statements.as_slice(), evaluator)
            {
                let result = self.visit(last, parent, evaluator, depth);
                self.bindings.truncate(start);
                return result;
            }
            return Ok(self.fragment(expr, parent, "expression", expr));
        }
        let mut layers = Layers {
            styles: Vec::new(),
            click: None,
        };
        if depth >= UI_DEPTH_LIMIT {
            return Err((expr.location(), "UI nesting limit exceeded."));
        }
        let base = match layers.peel(expr, 0) {
            Ok(base) => base,
            Err(step) => return Ok(self.fragment(expr, parent, "modifier_unsupported", step)),
        };
        let base = local(base)
            .and_then(|id| evaluator.nodes.get(&id).copied())
            .unwrap_or(base);
        let mut style = Style::default();
        for layer in layers.styles {
            let Some(value) = evaluator.evaluate(layer) else {
                return Ok(self.fragment(expr, parent, "dynamic_style", layer));
            };
            if !apply_styles(&mut style, StyleRule::default(), &value, &mut 4096)
                .map_err(|e| (layer.location(), e))?
            {
                return Ok(self.fragment(expr, parent, "dynamic_style", layer));
            }
        }
        let mut click = layers.click;
        let mut label = None;
        let mut children = &[][..];
        let mut input = None;
        let mut placeholder = String::new();
        let kind = match call(base) {
            Some(("glui", name @ ("row" | "Row" | "column" | "Column"), [arg])) => {
                let Some(items) = list(&arg.value) else {
                    return Ok(self.fragment(expr, parent, "dynamic_children", &arg.value));
                };
                children = items;
                if matches!(name, "row" | "Row") {
                    Kind::Row
                } else {
                    Kind::Column
                }
            }
            Some(("glui", name @ ("text" | "Text" | "button" | "Button"), [arg])) => {
                label = Some(&arg.value);
                if matches!(name, "text" | "Text") {
                    Kind::Text
                } else {
                    Kind::Button
                }
            }
            Some(("glui", "input" | "Input", [text, hint, change, submit])) if click.is_none() => {
                let Some(Static::Text(value)) = evaluator.evaluate(&hint.value) else {
                    return Ok(self.fragment(expr, parent, "dynamic_hint", &hint.value));
                };
                placeholder = value.to_string();
                label = Some(&text.value);
                input = Some(&change.value);
                click = Some(&submit.value);
                Kind::Input
            }
            Some(("glui", "Decorated" | "Handle" | "input" | "Input", _)) => {
                return Ok(self.fragment(expr, parent, "modifier_unsupported", base));
            }
            _ if matches!(base, Expr::Call { .. }) => {
                return Ok(self.fragment(expr, parent, "non_primitive_call", base));
            }
            _ => return Ok(self.fragment(expr, parent, "expression", base)),
        };
        if parent.is_none() && !matches!(kind, Kind::Column | Kind::Row) {
            return Err((expr.location(), "The window root must be a column or row."));
        }
        if matches!(kind, Kind::Button | Kind::Input) != click.is_some() {
            return Err((
                expr.location(),
                "Each button needs exactly one glui.on_click.",
            ));
        }
        let text = match label.and_then(|expr| evaluator.evaluate(expr)) {
            Some(Static::Text(value)) => {
                label = None;
                value.to_string()
            }
            _ => String::new(),
        };
        let index = self.sites.len();
        self.sites.push((
            parent,
            Part::Element {
                kind,
                style,
                text,
                label: label.map(|e| self.slot(e)),
                placeholder,
                click: click.map(|e| self.slot(e)),
                input: input.map(|e| self.slot(e)),
            },
        ));
        for child in children {
            self.visit(child, Some(index), evaluator, depth + 1)?;
        }
        Ok(())
    }

    pub(super) fn emit(
        self,
        mut report: Option<&mut Report<'a>>,
    ) -> (Template, Vec<ScopedSlot<'a>>) {
        let mut template = Template::default();
        let mut styles = HashMap::new();
        let mut slots = Vec::new();
        for (site, (parent, part)) in self.sites.into_iter().enumerate() {
            let mut bind = |slot: ScopedSlot<'a>, kind, fallback| {
                let id = slots.len();
                if let Some(report) = &mut report {
                    report.bind(site, kind, &slot, fallback);
                }
                slots.push(slot);
                id
            };
            let content = match part {
                Part::Fragment(slot, fallback) => {
                    Content::Fragment(bind(slot, "fragment", Some(fallback)))
                }
                Part::Element {
                    kind,
                    style,
                    text,
                    label,
                    placeholder,
                    click,
                    input,
                } => {
                    let mut dynamic = |slot, kind| bind(slot, kind, None);
                    let next = styles.len();
                    let style = *styles.entry(style).or_insert(next);
                    Content::Element {
                        kind,
                        style,
                        text,
                        placeholder,
                        // Refresh runs in slot order: input's change precedes submit.
                        binding: label.map(|e| dynamic(e, "label")),
                        input: input.map(|e| dynamic(e, "input")),
                        click: click.map(|e| dynamic(e, "click")),
                    }
                }
            };
            template.sites.push(Site { parent, content });
        }
        template.styles.resize_with(styles.len(), Style::default);
        for (style, id) in styles {
            template.styles[id] = style;
        }
        (template, slots)
    }
}

// Read utility bodies from the linked SDK rather than duplicating the semantics
// of each shorthand. Only literal values and straight-line SDK functions are
// evaluated; unknown expressions fall back to VM rendering, never to default styles.
struct Evaluator<'m, 'a> {
    modules: &'m [&'a Module],
    body: &'a [TypedStatement],
    locals: HashMap<SrcSpan, Static>,
    nodes: HashMap<SrcSpan, &'a Expr>,
    uses: Option<Uses>,
    functions: HashMap<(&'a str, &'a str), &'a TypedFunction>,
}

#[derive(Clone)]
enum Static {
    Int(i64),
    Text(EcoString),
    List(Rc<[Static]>),
    Style(Utility, Rc<[Static]>),
}

#[derive(Clone, Copy)]
struct Depth(usize);

impl Depth {
    fn descend(self, remaining: &mut usize) -> Option<Self> {
        *remaining = remaining.checked_sub(1)?;
        Some(Self(self.0.checked_sub(1)?))
    }
}

impl<'m, 'a> Evaluator<'m, 'a> {
    fn new(modules: &'m [&'a Module], body: &'a [TypedStatement]) -> Self {
        let functions = modules
            .iter()
            .filter(|m| matches!(m.name.as_str(), "glui/style" | "glui/theme"))
            .flat_map(|m| {
                m.ast.definitions.functions.iter().filter_map(|f| {
                    let (_, name) = f.name.as_ref()?;
                    Some(((m.name.as_str(), name.as_str()), f))
                })
            })
            .collect();
        Self {
            functions,
            modules,
            body,
            locals: HashMap::new(),
            nodes: HashMap::new(),
            uses: None,
        }
    }

    fn projectable(&self, ty: std::sync::Arc<Type>) -> bool {
        match collapse_links(ty).as_ref() {
            Type::Tuple { .. } => true,
            Type::Named { module, name, .. } => self
                .modules
                .iter()
                .find(|m| m.name == *module)
                .is_some_and(|m| {
                    m.ast
                        .definitions
                        .custom_types
                        .iter()
                        .any(|t| t.name == *name && t.constructors.len() == 1)
                }),
            _ => false,
        }
    }

    fn irrefutable(&self, pattern: &TypedPattern) -> bool {
        match pattern {
            Pattern::Variable { .. } | Pattern::Discard { .. } => true,
            Pattern::Assign { pattern, .. } => self.irrefutable(pattern),
            Pattern::Tuple { elements, .. } => elements.iter().all(|p| self.irrefutable(p)),
            Pattern::Constructor { arguments, .. } => {
                self.projectable(pattern.type_())
                    && arguments.iter().all(|a| self.irrefutable(&a.value))
            }
            _ => false,
        }
    }

    // Only called on the straight-line prefix: all visible locals are the
    // view argument or earlier proven lets. Keep anonymous functions intact
    // in the body: even an alias could fan out and duplicate their identity.
    fn total(&self, expr: &Expr) -> bool {
        match expr {
            Expr::Int { int_value, .. } => int_value.to_i64().is_some(),
            Expr::Float { .. } | Expr::String { .. } => true,
            Expr::Var { constructor, .. } => match &constructor.variant {
                ValueConstructorVariant::ModuleConstant { literal, .. } => {
                    total_constant(literal, Depth(64), &mut 4096)
                }
                ValueConstructorVariant::LocalVariable { .. }
                | ValueConstructorVariant::ModuleFn { .. }
                | ValueConstructorVariant::Record { .. } => true,
            },
            Expr::ModuleSelect { constructor, .. } => match constructor {
                ModuleValueConstructor::Constant { literal, .. } => {
                    total_constant(literal, Depth(64), &mut 4096)
                }
                ModuleValueConstructor::Fn { .. } | ModuleValueConstructor::Record { .. } => true,
            },
            Expr::RecordAccess { record, .. }
            | Expr::PositionalAccess { record, .. }
            | Expr::TupleIndex { tuple: record, .. } => {
                self.projectable(record.type_()) && self.total(record)
            }
            Expr::Tuple { elements, .. } => elements.iter().all(|e| self.total(e)),
            Expr::List { elements, tail, .. } => {
                elements.iter().all(|e| self.total(e))
                    && tail.as_deref().is_none_or(|e| self.total(e))
            }
            Expr::Call { fun, arguments, .. } => {
                let Some((module, _)) = callee(fun) else {
                    return false;
                };
                arguments.iter().all(|a| self.total(&a.value))
                    && (fun.module_function_name().is_none()
                        || primitive(expr)
                        || (matches!(module, "glui/style" | "glui/theme")
                            && self.evaluate(expr).is_some()))
            }
            _ => false,
        }
    }

    fn evaluate(&self, expr: &Expr) -> Option<Static> {
        self.expr(expr, &[], Depth(64), &mut 4096)
    }

    fn expr(
        &self,
        expr: &Expr,
        env: &[(&str, Static)],
        depth: Depth,
        remaining: &mut usize,
    ) -> Option<Static> {
        let depth = depth.descend(remaining)?;
        Some(match expr {
            Expr::String { value, .. } => Static::Text(convert_string_escape_chars(value)),
            Expr::Int { int_value, .. } => Static::Int(int_value.to_i64()?),
            Expr::NegateInt { value, .. } => match value.as_ref() {
                Expr::Int { int_value, .. } => {
                    Static::Int(i64::try_from(int_value.to_i128()?.checked_neg()?).ok()?)
                }
                other => Static::Int(
                    self.expr(other, env, depth, remaining)?
                        .int()?
                        .checked_neg()?,
                ),
            },
            Expr::BinOp {
                operator,
                left,
                right,
                ..
            } => binary(
                *operator,
                self.expr(left, env, depth, remaining)?,
                self.expr(right, env, depth, remaining)?,
            )?,
            Expr::List {
                elements,
                tail: None,
                ..
            } => Static::List(
                elements
                    .iter()
                    .map(|e| self.expr(e, env, depth, remaining))
                    .collect::<Option<Rc<[_]>>>()?,
            ),
            Expr::Var {
                name, constructor, ..
            } => match &constructor.variant {
                ValueConstructorVariant::LocalVariable { location, .. } if env.is_empty() => {
                    self.locals.get(location)?.clone()
                }
                ValueConstructorVariant::LocalVariable { .. } => env
                    .iter()
                    .find_map(|(key, value)| (*key == name.as_str()).then(|| value.clone()))?,
                ValueConstructorVariant::ModuleConstant { literal, .. } => {
                    constant(literal, depth, remaining)?
                }
                ValueConstructorVariant::Record {
                    module,
                    variant_index,
                    arity: 0,
                    ..
                } if module == "glui/style" => {
                    Static::Style(Utility::get(*variant_index)?, Rc::from([]))
                }
                _ => return None,
            },
            Expr::ModuleSelect {
                module_name,
                constructor,
                ..
            } => match constructor {
                ModuleValueConstructor::Constant { literal, .. } => {
                    constant(literal, depth, remaining)?
                }
                ModuleValueConstructor::Record {
                    variant_index,
                    arity: 0,
                    ..
                } if module_name == "glui/style" => {
                    Static::Style(Utility::get(*variant_index)?, Rc::from([]))
                }
                _ => return None,
            },
            Expr::Call { fun, arguments, .. } => {
                if let Some((module, name)) = fun.module_function_name() {
                    let function = *self.functions.get(&(module.as_str(), name.as_str()))?;
                    let [TypedStatement::Expression(body)] = function.body.as_slice() else {
                        return None;
                    };
                    let args = function
                        .arguments
                        .iter()
                        .zip(arguments)
                        .map(|(arg, expr)| {
                            Some((
                                arg.get_variable_name()?.as_str(),
                                self.expr(&expr.value, env, depth, remaining)?,
                            ))
                        })
                        .collect::<Option<Vec<_>>>()?;
                    return self.expr(body, &args, depth, remaining);
                }
                let (module, name, args) = call(expr)?;
                if module != "glui/style" {
                    return None;
                }
                let constructor = Utility::SCHEMA
                    .constructors
                    .iter()
                    .find(|c| c.name == name && c.arity() == args.len())?;
                Static::Style(
                    Utility::get(constructor.tag)?,
                    args.iter()
                        .map(|e| self.expr(&e.value, env, depth, remaining))
                        .collect::<Option<Rc<[_]>>>()?,
                )
            }
            _ => return None,
        })
    }
}

impl Static {
    fn int(&self) -> Option<i64> {
        match self {
            Self::Int(n) => Some(*n),
            _ => None,
        }
    }
}

fn constant(value: &TypedConstant, depth: Depth, remaining: &mut usize) -> Option<Static> {
    let depth = depth.descend(remaining)?;
    Some(match value {
        Constant::Int { int_value, .. } => Static::Int(int_value.to_i64()?),
        Constant::String { value, .. } => Static::Text(convert_string_escape_chars(value)),
        Constant::BinaryOperator {
            operator,
            left,
            right,
            ..
        } => binary(
            *operator,
            constant(left, depth, remaining)?,
            constant(right, depth, remaining)?,
        )?,
        Constant::Var {
            constructor: Some(c),
            ..
        } => {
            let ValueConstructorVariant::ModuleConstant { literal, .. } = &c.variant else {
                return None;
            };
            return constant(literal, depth, remaining);
        }
        _ => return None,
    })
}

fn binary(operator: BinOp, left: Static, right: Static) -> Option<Static> {
    if operator == BinOp::Concatenate {
        let (Static::Text(mut a), Static::Text(b)) = (left, right) else {
            return None;
        };
        if a.len() + b.len() > 64 * 1024 {
            return None;
        }
        a.push_str(&b);
        return Some(Static::Text(a));
    }
    let (a, b) = (left.int()?, right.int()?);
    Some(Static::Int(match operator {
        BinOp::AddInt => a.checked_add(b)?,
        BinOp::SubInt => a.checked_sub(b)?,
        BinOp::MultInt => a.checked_mul(b)?,
        BinOp::DivInt => {
            if b == 0 {
                0
            } else {
                a.checked_div(b)?
            }
        }
        BinOp::RemainderInt => {
            if b == 0 || b == -1 {
                0
            } else {
                a % b
            }
        }
        _ => return None,
    }))
}

fn apply_styles(
    style: &mut Style,
    rule: StyleRule,
    value: &Static,
    remaining: &mut usize,
) -> Result<bool, &'static str> {
    use Static::{Int, List, Text};
    let List(items) = value else {
        return Ok(false);
    };
    for item in items.iter() {
        let Some(next) = remaining.checked_sub(1) else {
            return Ok(false);
        };
        *remaining = next;
        let Static::Style(utility, args) = item else {
            return Ok(false);
        };
        match (*utility, args.as_ref()) {
            (Utility::Hover, [styles]) => {
                if !apply_styles(style, rule.and("hover", 0)?, styles, remaining)? {
                    return Ok(false);
                }
            }
            (Utility::Rule, [Text(name), Int(n), styles]) => {
                if !apply_styles(style, rule.and(name, *n)?, styles, remaining)? {
                    return Ok(false);
                }
            }
            (Utility::Property, [Text(name), Int(a), Int(b), Int(c), Int(d)]) => {
                style.property(rule, name, [*a, *b, *c, *d])?;
            }
            (Utility::Token, [Text(name), Int(rgb)]) => style.token(rule, name, *rgb)?,
            (Utility::ColorToken, [Text(role), Text(name)]) => {
                style.color_token(rule, role, name)?
            }
            (Utility::TokenRgba, [Text(name), Int(color)]) => {
                style.token_rgba(rule, name, *color)?
            }
            (Utility::Tint, [Text(role), Text(name), Int(alpha), Int(width), Int(offset)]) => {
                style.tint(rule, role, name, *alpha, *width, *offset)?
            }
            (
                kind @ (Utility::Outset | Utility::Contact | Utility::InsetShadow),
                [Int(x), Int(y), Int(blur), Int(spread), Int(color)],
            ) => style.shadow_layer(rule, kind, [*x, *y, *blur, *spread], *color)?,
            (Utility::Start, []) => style.legacy(Utility::Start, 0, rule)?,
            (utility, [Int(n)]) => style.legacy(utility, *n, rule)?,
            _ => return Ok(false),
        }
    }
    Ok(true)
}
