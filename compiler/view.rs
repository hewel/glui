use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

use super::{
    Result,
    report::{Fallback, Report},
};
use crate::{
    ast::{
        ArgNames, AssignmentKind, BinOp, BitArraySize, CallArg, Constant, ImplicitCallArgOrigin,
        Pattern, TypedAssignment, TypedBitArraySize, TypedClause, TypedClauseGuard, TypedConstant,
        TypedExpr as Expr, TypedFunction, TypedPattern, TypedStatement,
        visit::{self, Visit},
    },
    build::Module,
    strings::convert_string_escape_chars,
    type_::{ModuleValueConstructor, Type, ValueConstructorVariant, collapse_links},
};
use ecow::EcoString;
use glui_bytecode::{
    AttrSource, Content, FragmentShape, HandlerSource, Kind, Modifier, Site, SlotInput, Style,
    StyleRule, StyleSource, SubTemplate, Template, TransitionSetting, Utility, abi::UI_DEPTH_LIMIT,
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
    pub input: Option<Input<'a>>,
}

#[derive(Clone, Copy)]
pub(super) struct Input<'a> {
    pub slot: usize,
    // When only one name is live the producer returns that component directly.
    pub projected: Option<&'a str>,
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
    NamedRow,
    Body(&'a [TypedStatement]),
    ScopedExpr(Vec<SlotFrame<'a>>),
}

#[derive(Clone, Copy)]
pub(super) enum Local<'a> {
    Let(Binding<'a>),
    Param {
        name: &'a str,
        location: SrcSpan,
        owner: usize,
        index: u16,
    },
}

pub(super) struct SlotFrame<'a> {
    pub module: &'a Module,
    pub bindings: Vec<Local<'a>>,
    // Evaluate together, before replacing the caller's lexical environment.
    pub arguments: Vec<(&'a str, &'a Expr, Option<usize>)>,
}

pub(super) struct ScopedSlot<'a> {
    pub module: &'a Module,
    // Also the report anchor when the entire body supplies the value.
    pub expr: &'a Expr,
    pub env: ScopeEnv<'a>,
    pub output: Output<'a>,
    pub inputs: Vec<SlotInput>,
}

pub(super) enum Output<'a> {
    KeyedList { key: &'a Expr, int_key: bool },
    StyleRun(&'a [Expr]),
    Select(Vec<Vec<&'a str>>),
    Value,
    Projection(&'a TypedPattern, &'a str),
    Flag,
    Attribute(&'a Expr),
    Handler(&'a Expr, &'a Expr),
}

type TaskId = usize;

// A task's index is its execution position, independent of its template target.
pub(super) struct Task<'a> {
    pub slot: ScopedSlot<'a>,
    pub owner: usize,
    pub site: usize,
    pub kind: TaskKind<'a>,
}

#[derive(Clone, Copy)]
pub(super) enum TaskKind<'a> {
    Keyed { row: usize, end: usize },
    Select,
    Derived,
    Label,
    Input,
    Click,
    Style,
    Attr,
    Handler,
    Lifecycle,
    Fragment(Fallback<'a>),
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

fn parameter(names: &ArgNames) -> Option<(&str, SrcSpan)> {
    match names {
        ArgNames::Named { name, location }
        | ArgNames::NamedLabelled {
            name,
            name_location: location,
            ..
        } => Some((name.as_str(), *location)),
        _ => None,
    }
}

pub(super) fn identity(expr: &Expr) -> bool {
    if let Expr::Fn {
        arguments, body, ..
    } = expr
        && let [arg] = arguments.as_slice()
        && let Some((_, location)) = parameter(&arg.names)
        && let [TypedStatement::Expression(value)] = body.as_slice()
    {
        return local(value) == Some(location);
    }
    false
}

#[derive(Default)]
struct Uses(HashMap<SrcSpan, usize>);

impl Uses {
    fn add(&mut self, location: SrcSpan) {
        *self.0.entry(location).or_default() += 1;
    }

    fn live<'a>(&self, pattern: &'a TypedPattern, visit: &mut impl FnMut(&'a str, SrcSpan, usize)) {
        let mut bound = |name: &'a str, location| {
            if let Some(&count) = self.0.get(&location) {
                visit(name, location, count);
            }
        };
        match pattern {
            Pattern::Variable { location, name, .. } | Pattern::Assign { location, name, .. } => {
                bound(name.as_str(), *location);
                if let Pattern::Assign { pattern, .. } = pattern {
                    self.live(pattern, visit);
                }
            }
            Pattern::Tuple { elements, .. } | Pattern::List { elements, .. } => {
                for p in elements {
                    self.live(p, visit);
                }
                if let Pattern::List {
                    tail: Some(tail), ..
                } = pattern
                {
                    self.live(&tail.pattern, visit);
                }
            }
            Pattern::StringPrefix {
                left_side_assignment,
                right_side_assignment,
                right_location,
                ..
            } => {
                if let Some(alias) = left_side_assignment {
                    bound(
                        &alias.name,
                        SrcSpan::new(alias.name_start_position, alias.location.end),
                    );
                }
                if let Some(name) = right_side_assignment.assigned_name() {
                    bound(name, *right_location);
                }
            }
            Pattern::BitArray { segments, .. } => {
                for segment in segments {
                    self.live(&segment.value, visit);
                }
            }
            Pattern::Constructor { arguments, .. } => {
                for a in arguments {
                    self.live(&a.value, visit);
                }
            }
            Pattern::Int { .. }
            | Pattern::Float { .. }
            | Pattern::String { .. }
            | Pattern::Discard { .. }
            | Pattern::BitArraySize(_)
            | Pattern::Invalid { .. } => (),
        }
    }

    fn needs(&self, pattern: &TypedPattern) -> bool {
        let mut needed = false;
        self.live(pattern, &mut |_, _, _| needed = true);
        needed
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

// Follow named references (including callbacks) with a worklist so recursive
// helpers do not recurse on the compiler stack. An indirect call is not proof
// of purity, even when the callee itself came from a tracked model field.
#[derive(Default)]
struct Effects<'a> {
    pending: Vec<(&'a str, &'a str)>,
    seen: HashSet<(&'a str, &'a str)>,
    unknown: bool,
}

impl<'a> Visit<'a> for Effects<'a> {
    fn visit_typed_expr(&mut self, expr: &'a Expr) {
        if self.unknown {
            return;
        }
        if let Some((module, name)) = expr.module_function_name() {
            let key = (module.as_str(), name.as_str());
            if self.seen.insert(key) {
                self.pending.push(key);
            }
        }
        if let Expr::Call { fun, arguments, .. } = expr {
            self.unknown = callee(fun).is_none()
                || arguments.iter().any(|arg| {
                    matches!(collapse_links(arg.value.type_()).as_ref(), Type::Fn { .. })
                        && !matches!(arg.value, Expr::Fn { .. })
                        && callee(&arg.value).is_none()
                });
        }
        visit::visit_typed_expr(self, expr);
    }

    fn visit_typed_assignment(&mut self, assignment: &'a TypedAssignment) {
        visit::visit_typed_assignment(self, assignment);
        if let AssignmentKind::Assert {
            message: Some(message),
            ..
        } = &assignment.kind
        {
            self.visit_typed_expr(message);
        }
    }
}

fn deterministic<'a>(slot: &ScopedSlot<'a>, functions: &Functions<'a>) -> bool {
    use super::lower::Intrinsic;
    use glui_bytecode::Native;
    let mut effects = Effects::default();
    if let ScopeEnv::ScopedExpr(frames) = &slot.env {
        for frame in frames {
            for &(_, arg, input) in &frame.arguments {
                if input.is_none() {
                    effects.visit_typed_expr(arg);
                }
            }
            for binding in &frame.bindings {
                if let Local::Let(binding) = binding
                    && binding.input.is_none()
                {
                    effects.visit_typed_expr(&binding.assignment.value);
                }
            }
        }
    }
    effects.visit_typed_expr(slot.expr);
    while let Some((module, name)) = effects.pending.pop() {
        if let Some((intrinsic, _)) = Intrinsic::standard(module, name) {
            if matches!(intrinsic, Intrinsic::Native(Native::FloatRandom)) {
                return false;
            }
            continue;
        }
        let Some((_, function)) = functions.get(&(module, name)) else {
            return false;
        };
        if function.body_start.is_none() {
            return false;
        }
        for statement in function.body.iter() {
            effects.visit_typed_statement(statement);
        }
    }
    !effects.unknown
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
            ValueConstructorVariant::Record { arity: 0, .. } => true,
            _ => false,
        },
        _ => false,
    }
}

fn total_function(module: &str, name: &str) -> bool {
    match module {
        "gleam/int" | "gleam/float" => name == "to_string",
        // These SDK wrappers construct data; attribute/style validation happens
        // during materialization, not while evaluating the Gleam expression.
        "glui" => matches!(
            name,
            "text"
                | "button"
                | "column"
                | "row"
                | "input"
                | "style"
                | "attr"
                | "id"
                | "on_click"
                | "listen"
                | "role"
                | "label"
                | "mode"
                | "scope"
                | "a11y_live"
                | "tab_index"
                | "selectable"
                | "a11y_atomic"
                | "disabled"
                | "checked"
                | "selected"
                | "invalid"
                | "focus"
                | "modal"
                | "prevent_close"
        ),
        _ => false,
    }
}

fn total_pattern(pattern: &TypedPattern) -> bool {
    match pattern {
        Pattern::Variable { .. }
        | Pattern::Discard { .. }
        | Pattern::String { .. }
        | Pattern::Float { .. } => true,
        Pattern::Int { int_value, .. } => int_value.to_i64().is_some(),
        Pattern::Assign { pattern, .. } => total_pattern(pattern),
        Pattern::Constructor { arguments, .. } => arguments.iter().all(|a| total_pattern(&a.value)),
        Pattern::Tuple { elements, .. } => elements.iter().all(total_pattern),
        Pattern::List { elements, tail, .. } => {
            elements.iter().all(total_pattern)
                && tail.as_deref().is_none_or(|t| total_pattern(&t.pattern))
        }
        _ => false,
    }
}

/// Partial evaluation is an optimization, not a grammar for application code.
pub(super) struct View<'m, 'a> {
    scopes: Vec<Evaluator<'m, 'a>>,
    // Structural arguments can extend an earlier caller's scope.
    extensions: Vec<(usize, usize)>,
    owner: usize,
    subs: Vec<PendingSub>,
    tasks: Vec<Task<'a>>,
    // Ordered strict argument uses; None marks possibly trapping body work.
    order: Vec<(usize, Option<usize>)>,
    deferred: Vec<Deferred<'a>>,
    // Undo log: a speculative child can finish a let in an older caller frame.
    completed: Vec<usize>,
    fuel: usize,
}

pub(super) fn input_key(input: &SlotInput) -> (bool, usize, u16) {
    match *input {
        SlotInput::Derived(id) => (false, id, 0),
        SlotInput::Param { owner, index } => (true, owner, index),
    }
}

const MAX_SLOT_INPUTS: usize = 256;
const WRAPPER_DEPTH: usize = 8;
const EXPANSION_FUEL: usize = 8192;

#[derive(Clone, Copy)]
struct Node<'a> {
    expr: &'a Expr,
    // A pipeline prefix is the actual first argument of a piped wrapper.
    steps: Option<usize>,
}

impl<'a> Node<'a> {
    fn new(expr: &'a Expr) -> Self {
        Self { expr, steps: None }
    }

    fn step(self) -> Result<(&'a Expr, Option<Self>), (&'static str, &'a Expr)> {
        let Expr::Pipeline {
            first_value,
            assignments,
            finally,
            ..
        } = self.expr
        else {
            return Ok((self.expr, None));
        };
        let n = self.steps.unwrap_or(assignments.len() + 1);
        if n == 0 {
            return Ok((&first_value.value, None));
        }
        let step = if n > assignments.len() {
            finally.as_ref()
        } else {
            &assignments[n - 1].0.value
        };
        if !matches!(call(step), Some((_, _, [first, ..])) if first.implicit == Some(ImplicitCallArgOrigin::Pipe))
        {
            return Err(("modifier_unsupported", step));
        }
        Ok((
            step,
            Some(Self {
                expr: self.expr,
                steps: Some(n - 1),
            }),
        ))
    }
}

struct Checkpoint {
    sites: usize,
    tasks: usize,
    order: usize,
    deferred: usize,
    completed: usize,
    subs: usize,
    extensions: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum ListUse {
    Container,
    Tail,
    Arm,
    StrippedArm,
}

struct Deferred<'a> {
    binding: Binding<'a>,
    mark: TaskId,
    previous: Option<usize>,
    end: Option<TaskId>,
}

struct Parameter<'a> {
    name: &'a str,
    location: SrcSpan,
    value: Node<'a>,
    structural: bool,
    strict: bool,
    input: Option<usize>,
}

// A lambda forwarding to an unknown Node callback is still indirect, even
// when a layout helper wraps the callback's result (e.g. virtualized rows).
#[derive(Default)]
struct IndirectRenderer(bool);

impl<'a> Visit<'a> for IndirectRenderer {
    fn visit_typed_expr(&mut self, expr: &'a Expr) {
        if let Expr::Call { fun, .. } = expr
            && callee(fun).is_none()
            && node_type(expr.type_())
        {
            self.0 = true;
        } else if !self.0 && !matches!(expr, Expr::Fn { .. }) {
            visit::visit_typed_expr(self, expr);
        }
    }
}

fn indirect_renderer(render: &Expr) -> bool {
    let Expr::Fn { body, .. } = render else {
        return callee(render).is_none();
    };
    let mut indirect = IndirectRenderer::default();
    for statement in body.iter() {
        indirect.visit_typed_statement(statement);
    }
    indirect.0
}

fn node_type(ty: std::sync::Arc<Type>) -> bool {
    matches!(collapse_links(ty).as_ref(), Type::Named { module, name, .. }
        if module == "glui" && name == "Node")
}

fn value_or_list(expr: &Expr, module_name: &str, type_name: &str) -> bool {
    let mut ty = collapse_links(expr.type_());
    if let Type::Named {
        module,
        name,
        arguments,
        ..
    } = ty.as_ref()
        && module == "gleam"
        && name == "List"
        && let [item] = arguments.as_slice()
    {
        ty = collapse_links(item.clone());
    }
    matches!(ty.as_ref(), Type::Named { module, name, .. } if module == module_name && name == type_name)
}

#[derive(Default)]
struct PendingSub {
    params: u16,
    sites: Vec<PendingSite>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum RootId {
    Anonymous,
    Static,
    Dynamic,
}

struct PendingSite {
    parent: Option<usize>,
    part: Part,
    modifiers: Vec<Modifier>,
    outer_styles: Vec<Style>,
}

impl PendingSite {
    fn new(parent: Option<usize>, part: Part) -> Self {
        Self {
            parent,
            part,
            modifiers: Vec::new(),
            outer_styles: Vec::new(),
        }
    }

    fn root_id(&self, subs: &[PendingSub]) -> RootId {
        for modifier in self.modifiers.iter().rev() {
            match modifier {
                Modifier::Attr(AttrSource::Static { key, .. }) if key == "id" => {
                    return RootId::Static;
                }
                Modifier::Attr(AttrSource::Fixed { key, .. }) if key == "id" => {
                    return RootId::Dynamic;
                }
                Modifier::Attr(AttrSource::Dynamic(_)) => return RootId::Dynamic,
                _ => (),
            }
        }
        match &self.part {
            Part::Element { .. } | Part::Keyed { .. } => RootId::Anonymous,
            Part::Fragment(_, _, id) => *id,
            Part::Branch { arms, .. } => arms
                .iter()
                .flat_map(|&arm| &subs[arm].sites)
                .filter(|site| site.parent.is_none())
                .map(|site| site.root_id(subs))
                .max()
                .unwrap_or(RootId::Anonymous),
        }
    }
}

enum Part {
    Keyed {
        list: TaskId,
        row: usize,
    },
    Element {
        kind: Kind,
        style: Style,
        text: String,
        label: Option<TaskId>,
        placeholder: String,
        click: Option<TaskId>,
        input: Option<TaskId>,
    },
    Fragment(TaskId, FragmentShape, RootId),
    Branch {
        selector: TaskId,
        shape: FragmentShape,
        arms: Vec<usize>,
    },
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

// Node and List(Node) share the same lattice: a list summarizes only its
// immediate elements. Never descend into a container's children for its own ID.
struct RootIds<'v, 'm, 'a> {
    scopes: &'v [Evaluator<'m, 'a>],
    active: Vec<&'a TypedFunction>,
    remaining: usize,
}

#[derive(Default)]
struct IdEnv {
    // Only an expression in an existing expansion can see that frame's locals.
    scope: Option<usize>,
    bindings: Vec<(SrcSpan, RootId)>,
}

impl<'a> RootIds<'_, '_, 'a> {
    fn body(&mut self, body: &'a [TypedStatement], env: &mut IdEnv, depth: Depth) -> RootId {
        let [prefix @ .., TypedStatement::Expression(last)] = body else {
            return RootId::Dynamic;
        };
        let mark = env.bindings.len();
        for statement in prefix {
            if let TypedStatement::Assignment(a) = statement
                && let Pattern::Variable { location, .. } = &a.pattern
                && value_or_list(&a.value, "glui", "Node")
            {
                let id = self.expr_root_id(Node::new(&a.value), env, depth);
                env.bindings.push((*location, id));
            }
        }
        let id = self.expr_root_id(Node::new(last), env, depth);
        env.bindings.truncate(mark);
        id
    }

    fn variable(&mut self, span: SrcSpan, env: &mut IdEnv, depth: Depth) -> RootId {
        if let Some((_, id)) = env.bindings.iter().rev().find(|(loc, _)| *loc == span) {
            return *id;
        }
        let Some(scope) = env.scope else {
            return RootId::Dynamic;
        };
        let frame = &self.scopes[scope];
        for binding in frame.bindings.iter().rev() {
            if let Local::Let(binding) = binding
                && let Pattern::Variable { location, .. } = &binding.assignment.pattern
                && *location == span
            {
                return self.expr_root_id(Node::new(&binding.assignment.value), env, depth);
            }
        }
        if let Some(p) = frame.params.iter().find(|p| p.location == span) {
            let mut caller = IdEnv {
                scope: Some(frame.caller),
                ..IdEnv::default()
            };
            return self.expr_root_id(p.value, &mut caller, depth);
        }
        RootId::Dynamic
    }

    fn list_root_id(
        &mut self,
        elements: &'a [Expr],
        tail: Option<&'a Expr>,
        env: &mut IdEnv,
        depth: Depth,
    ) -> RootId {
        let mut id = RootId::Anonymous;
        for item in elements.iter().chain(tail) {
            id = id.max(self.expr_root_id(Node::new(item), env, depth));
            if id == RootId::Dynamic {
                break;
            }
        }
        id
    }

    fn expr_root_id(&mut self, node: Node<'a>, env: &mut IdEnv, depth: Depth) -> RootId {
        let Some(depth) = depth.descend(&mut self.remaining) else {
            return RootId::Dynamic;
        };
        let Ok((expr, pipe)) = node.step() else {
            return RootId::Dynamic;
        };
        match expr {
            Expr::Block { statements, .. } => self.body(statements.as_slice(), env, depth),
            Expr::List { elements, tail, .. } => {
                self.list_root_id(elements, tail.as_deref(), env, depth)
            }
            Expr::Case { clauses, .. } => clauses
                .iter()
                .map(|c| self.expr_root_id(Node::new(&c.then), env, depth))
                .max()
                .unwrap_or(RootId::Dynamic),
            Expr::Var { .. } => {
                local(expr).map_or(RootId::Dynamic, |span| self.variable(span, env, depth))
            }
            Expr::Pipeline { .. } => self.expr_root_id(Node::new(expr), env, depth),
            Expr::Call { .. } => {
                let Some((module, name, args)) = call(expr) else {
                    return RootId::Dynamic;
                };
                let input = |arg: &'a CallArg<Expr>| pipe.unwrap_or_else(|| Node::new(&arg.value));
                match (module, name, args) {
                    (
                        "glui",
                        "column" | "row" | "text" | "button" | "input" | "keyed_list"
                        | "keyed_list_by" | "Column" | "Row" | "Text" | "Button" | "Input"
                        | "Keyed",
                        _,
                    ) => RootId::Anonymous,
                    ("glui", "id", [_, value]) => Self::id_value(&value.value),
                    ("glui", "attr", [n, key, value]) => {
                        self.attribute(input(n), key, value, env, depth)
                    }
                    ("glui", "Decorated", [n, attr]) => match call(&attr.value) {
                        Some(("glui", "Attribute", [key, value])) => {
                            self.attribute(input(n), key, value, env, depth)
                        }
                        _ => RootId::Dynamic,
                    },
                    (
                        "glui",
                        "style" | "Styled" | "on_click" | "OnClick" | "listen" | "Handle" | "on"
                        | "lifecycle" | "WithLifecycle" | "map" | "prevent_close" | "disabled"
                        | "role" | "label" | "mode" | "scope" | "tab_index" | "modal" | "focus"
                        | "selectable" | "checked" | "selected" | "invalid" | "a11y_live"
                        | "a11y_atomic",
                        [n, ..],
                    ) => self.expr_root_id(input(n), env, depth),
                    ("gleam/list", "append", [a, b]) => self
                        .expr_root_id(input(a), env, depth)
                        .max(self.expr_root_id(Node::new(&b.value), env, depth)),
                    ("gleam/list", "reverse" | "filter" | "take" | "drop", [xs, ..]) => {
                        self.expr_root_id(input(xs), env, depth)
                    }
                    ("gleam/list", "map" | "filter_map", [_, callback]) => match &callback.value {
                        Expr::Fn { body, .. } => self.body(body.as_slice(), env, depth),
                        fun => match callee(fun) {
                            Some((module, name)) => {
                                self.function(module, name, &[], None, env, depth)
                            }
                            None => RootId::Dynamic,
                        },
                    },
                    // filter_map emits only the successful callback results.
                    ("gleam", "Ok", [n]) => self.expr_root_id(input(n), env, depth),
                    ("gleam", "Error", _) => RootId::Anonymous,
                    _ => self.function(module, name, args, pipe, env, depth),
                }
            }
            _ => RootId::Dynamic,
        }
    }

    fn id_value(value: &Expr) -> RootId {
        if matches!(value, Expr::String { .. }) {
            RootId::Static
        } else {
            RootId::Dynamic
        }
    }

    fn attribute(
        &mut self,
        node: Node<'a>,
        key: &CallArg<Expr>,
        value: &CallArg<Expr>,
        env: &mut IdEnv,
        depth: Depth,
    ) -> RootId {
        let Expr::String { value: key, .. } = &key.value else {
            return RootId::Dynamic;
        };
        if convert_string_escape_chars(key) == "id" {
            Self::id_value(&value.value)
        } else {
            self.expr_root_id(node, env, depth)
        }
    }

    fn function(
        &mut self,
        module: &str,
        name: &str,
        args: &'a [CallArg<Expr>],
        pipe: Option<Node<'a>>,
        caller: &mut IdEnv,
        depth: Depth,
    ) -> RootId {
        let Some(&(_, f)) = self.scopes[0].functions.get(&(module, name)) else {
            return RootId::Dynamic;
        };
        if f.body_start.is_none()
            || f.external_erlang.is_some()
            || f.external_javascript.is_some()
            || self.active.iter().any(|active| std::ptr::eq(*active, f))
        {
            return RootId::Dynamic;
        }
        // A named map callback has no actual argument here: references to its
        // item stay unknown. Never resolve callee spans in the caller's frame.
        let mut env = IdEnv::default();
        for (i, (param, arg)) in f.arguments.iter().zip(args).enumerate() {
            let location = match &param.names {
                ArgNames::Named { location, .. }
                | ArgNames::NamedLabelled {
                    name_location: location,
                    ..
                } => *location,
                _ => continue,
            };
            if value_or_list(&arg.value, "glui", "Node") {
                let node = pipe
                    .filter(|_| i == 0)
                    .unwrap_or_else(|| Node::new(&arg.value));
                let id = self.expr_root_id(node, caller, depth);
                env.bindings.push((location, id));
            }
        }
        self.active.push(f);
        let id = self.body(f.body.as_slice(), &mut env, depth);
        let _ = self.active.pop();
        id
    }
}

#[derive(Default)]
struct Layers<'a> {
    modifiers: Vec<Layer<'a>>,
    has_click: bool,
}

enum Layer<'a> {
    // The RHS ends before any modifiers at the use site.
    Finish(usize),
    Style(usize, &'a Expr),
    StaticStyle(Style),
    StyleRun(usize, &'a [Expr]),
    Click(usize, &'a Expr),
    Lifecycle(usize, &'a Expr),
    Attribute(String, String),
    Fixed(usize, String, &'a Expr, Output<'a>),
    Dynamic(usize, &'a Expr, &'a Expr),
    Handler(usize, String, bool, &'a Expr),
    DynamicHandler(usize, &'a Expr, &'a Expr, &'a Expr),
}

impl<'a> Layers<'a> {
    fn peel(
        &mut self,
        frame: &Evaluator<'_, 'a>,
        scope: usize,
        name: &str,
        args: &'a [CallArg<Expr>],
    ) -> Result<(), &'static str> {
        let text = |arg: &CallArg<Expr>| frame.evaluate(&arg.value)?.text();
        let flag = |arg: &CallArg<Expr>| match frame.evaluate(&arg.value)? {
            Static::Bool(value) => Some(value),
            _ => None,
        };
        let fixed = |key: String, value: &'a CallArg<Expr>, output| {
            if let Some(value) = text(value) {
                Layer::Attribute(key, value)
            } else {
                Layer::Fixed(scope, key, &value.value, output)
            }
        };
        let attribute = |key: &'a CallArg<Expr>, value: &'a CallArg<Expr>| {
            if let Some(key) = text(key) {
                fixed(key, value, Output::Value)
            } else {
                Layer::Dynamic(scope, &key.value, &value.value)
            }
        };
        let layer = match (name, args) {
            ("style" | "Styled", [styles]) => Layer::Style(scope, &styles.value),
            ("lifecycle" | "WithLifecycle", [binding]) => Layer::Lifecycle(scope, &binding.value),
            ("on_click" | "OnClick", [message]) if !self.has_click => {
                self.has_click = true;
                Layer::Click(scope, &message.value)
            }
            ("listen" | "Handle", [event, capture, callback]) => {
                match (text(event), flag(capture)) {
                    (Some(name), Some(capture)) => {
                        Layer::Handler(scope, name, capture, &callback.value)
                    }
                    _ => {
                        Layer::DynamicHandler(scope, &event.value, &capture.value, &callback.value)
                    }
                }
            }
            ("Decorated", [attr]) => {
                if let Some(("glui", "Attribute", [key, value])) = call(&attr.value) {
                    attribute(key, value)
                } else {
                    let Some(Static::Attribute(key, value)) = frame.evaluate(&attr.value) else {
                        return Err("modifier_unsupported");
                    };
                    Layer::Attribute(key.to_string(), value.to_string())
                }
            }
            ("attr", [key, value]) => attribute(key, value),
            ("id" | "role" | "label" | "mode" | "scope" | "a11y_live", [value]) => {
                fixed(name.to_owned(), value, Output::Value)
            }
            ("tab_index", [value]) => Layer::Attribute(
                name.to_owned(),
                frame
                    .evaluate(&value.value)
                    .and_then(|v| v.int())
                    .ok_or("modifier_unsupported")?
                    .to_string(),
            ),
            (
                "selectable" | "a11y_atomic" | "disabled" | "checked" | "selected" | "invalid"
                | "focus" | "modal" | "prevent_close",
                [value],
            ) => match flag(value) {
                Some(flag) => Layer::Attribute(name.to_owned(), flag.to_string()),
                None => Layer::Fixed(scope, name.to_owned(), &value.value, Output::Flag),
            },
            _ => return Err("modifier_unsupported"),
        };
        self.modifiers.push(layer);
        Ok(())
    }
}

impl<'m, 'a> View<'m, 'a> {
    pub(super) fn analyze(
        module: &'a Module,
        function: &'a TypedFunction,
        forced: bool,
        modules: &'m [&'a Module],
    ) -> Result<Self> {
        let body = function.body.as_slice();
        let root = match body.last() {
            Some(TypedStatement::Expression(expr)) => expr,
            Some(TypedStatement::Use(use_)) => &use_.call,
            Some(TypedStatement::Assignment(assignment)) => &assignment.value,
            _ => return Err((function.location, "view must end with a UI expression.")),
        };
        let mut view = Self {
            scopes: vec![Evaluator::new(modules, module, function)],
            extensions: Vec::new(),
            owner: 0,
            subs: vec![PendingSub::default()],
            tasks: Vec::new(),
            order: Vec::new(),
            deferred: Vec::new(),
            completed: Vec::new(),
            fuel: EXPANSION_FUEL,
        };
        if !forced && view.extend(0, body) {
            view.visit(0, root, None, 0)?;
            if view
                .tasks
                .iter()
                .all(|t| t.slot.inputs.len() <= MAX_SLOT_INPUTS)
                && view.valid_deferred(0)
            {
                return Ok(view);
            }
        }
        view.tasks.clear();
        view.subs.truncate(1);
        view.subs[0].sites.clear();
        view.push_fragment(
            None,
            FragmentShape::Node,
            RootId::Dynamic,
            ScopedSlot {
                module,
                expr: root,
                env: ScopeEnv::Body(body),
                output: Output::Value,
                inputs: Vec::new(),
            },
            Fallback {
                reason: if forced {
                    "forced_fragment"
                } else {
                    "scoped_view"
                },
                trigger: root,
            },
        );
        Ok(view)
    }
}

impl<'m, 'a> Evaluator<'m, 'a> {
    fn uses(&mut self) -> &Uses {
        self.uses.get_or_insert_with(|| {
            let mut uses = Uses::default();
            for statement in self.function.body.iter() {
                uses.visit_typed_statement(statement);
            }
            uses
        })
    }
}

impl<'m, 'a> View<'m, 'a> {
    fn valid_deferred(&self, start: usize) -> bool {
        self.deferred[start..].iter().all(|pending| {
            if pending.end.is_some() {
                return true;
            }
            // Otherwise the original let must run once in the next task's prefix.
            let mark = pending.mark;
            let binding = pending.binding;
            let mut consumers = self
                .tasks
                .iter()
                .enumerate()
                .skip(mark)
                .filter(|(_, task)| {
                    matches!(&task.slot.env, ScopeEnv::ScopedExpr(frames) if frames.iter().any(|f|
                    f.bindings.iter().any(|b| matches!(b, Local::Let(b) if std::ptr::eq(b.assignment, binding.assignment)))))
                });
            matches!(consumers.next(), Some((i, _)) if i == mark) && consumers.next().is_none()
        })
    }

    fn extend(&mut self, scope: usize, body: &'a [TypedStatement]) -> bool {
        let [prefix @ .., TypedStatement::Expression(_)] = body else {
            return false;
        };
        if !prefix.is_empty() {
            self.extensions
                .push((scope, self.scopes[scope].bindings.len()));
        }
        let mut previous = None;
        for statement in prefix {
            let TypedStatement::Assignment(assignment) = statement else {
                return false;
            };
            let frame = &mut self.scopes[scope];
            let pattern = &assignment.pattern;
            if !matches!(assignment.kind, AssignmentKind::Let) || !frame.irrefutable(pattern) {
                return false;
            }
            let expr = &assignment.value;
            let total = frame.total(expr);
            let mut binding = Binding {
                module: frame.module,
                assignment,
                input: None,
            };
            let mut names = 0;
            let mut references = 0;
            let mut single = None;
            frame.uses().live(pattern, &mut |name, _, count| {
                names += 1;
                references += count;
                single = Some(name);
            });
            if value_or_list(expr, "glui", "Node") {
                let strict = (!total).then(|| {
                    let index = self.deferred.len();
                    self.deferred.push(Deferred {
                        binding,
                        mark: self.tasks.len(),
                        previous,
                        end: None,
                    });
                    previous = Some(index);
                    index
                });
                if references == 1
                    && let Pattern::Variable { location, .. } = pattern
                    && (node_type(expr.type_()) || total || matches!(expr, Expr::Case { .. }))
                {
                    let _ = frame.nodes.insert(*location, (expr, strict));
                }
            } else if let Some(value) = frame.evaluate(expr) {
                if let Pattern::Variable { location, .. } = pattern {
                    let _ = frame.locals.insert(*location, value);
                }
            } else if !total
                || matches!(expr, Expr::Case { .. })
                || (references > 1 && !matches!(expr, Expr::Var { .. } | Expr::ModuleSelect { .. }))
            {
                let projected =
                    single.filter(|_| names == 1 && !matches!(pattern, Pattern::Variable { .. }));
                let output =
                    projected.map_or(Output::Value, |name| Output::Projection(pattern, name));
                let slot = self.output_slot(scope, expr, output);
                if !deterministic(&slot, &self.scopes[scope].functions) {
                    return false;
                }
                let slot =
                    self.schedule(self.subs[self.owner].sites.len(), slot, TaskKind::Derived);
                binding.input = Some(Input { slot, projected });
            }
            self.scopes[scope].bindings.push(Local::Let(binding));
        }
        true
    }

    fn restore_extensions(&mut self, mark: usize) {
        while self.extensions.len() > mark {
            let (scope, len) = self.extensions.pop().unwrap();
            let frame = &mut self.scopes[scope];
            for binding in frame.bindings.drain(len..) {
                if let Local::Let(binding) = binding
                    && let Pattern::Variable { location, .. } = &binding.assignment.pattern
                {
                    let _ = frame.nodes.remove(location);
                    let _ = frame.locals.remove(location);
                }
            }
        }
    }

    fn barrier(&mut self, mut scope: usize, expr: &Expr) {
        if scope != 0 && !self.scopes[scope].total(expr) {
            while scope != 0 {
                self.order.push((scope, None));
                scope = self.scopes[scope].caller;
            }
        }
    }

    fn slot(&mut self, scope: usize, expr: &'a Expr) -> ScopedSlot<'a> {
        self.output_slot(scope, expr, Output::Value)
    }

    fn output_slot(&mut self, scope: usize, expr: &'a Expr, output: Output<'a>) -> ScopedSlot<'a> {
        let extra = match output {
            Output::Value
            | Output::Projection(..)
            | Output::Flag
            | Output::Select(_)
            | Output::StyleRun(_) => [None, None],
            Output::Attribute(value) | Output::KeyedList { key: value, .. } => [Some(value), None],
            Output::Handler(capture, callback) => [Some(capture), Some(callback)],
        };
        let expressions = match output {
            Output::StyleRun(items) => items,
            _ => std::slice::from_ref(expr),
        }
        .iter()
        .chain(extra.into_iter().flatten());
        let mut frames = Vec::new();
        let mut inputs = Vec::new();
        if scope != 0 || !self.scopes[scope].bindings.is_empty() {
            let mut uses = Uses::default();
            if let Output::Select(_) = output {
                let Expr::Case {
                    subjects, clauses, ..
                } = expr
                else {
                    unreachable!()
                };
                for subject in subjects {
                    uses.visit_typed_expr(subject);
                }
                for clause in clauses {
                    for pattern in clause.patterns().flatten() {
                        uses.visit_typed_pattern(pattern);
                    }
                    if let Some(guard) = &clause.guard {
                        uses.visit_typed_clause_guard(guard);
                    }
                }
            } else {
                for expr in expressions.clone() {
                    uses.visit_typed_expr(expr);
                }
            }
            self.dependencies(scope, uses, &mut frames, &mut inputs);
            inputs.sort_unstable_by_key(input_key);
            inputs.dedup();
        }
        if matches!(output, Output::Select(_) | Output::KeyedList { .. }) {
            // A strict argument cannot move into a conditional arm or a deferred row.
            let mut caller = scope;
            while caller != 0 {
                self.order.push((caller, None));
                caller = self.scopes[caller].caller;
            }
        } else {
            for expr in expressions {
                self.barrier(scope, expr);
            }
        }
        ScopedSlot {
            module: self.scopes[scope].module,
            expr,
            env: ScopeEnv::ScopedExpr(frames),
            inputs,
            output,
        }
    }

    fn dependencies(
        &mut self,
        scope: usize,
        mut uses: Uses,
        frames: &mut Vec<SlotFrame<'a>>,
        inputs: &mut Vec<SlotInput>,
    ) {
        let frame = &self.scopes[scope];
        let mut bindings = Vec::new();
        let mut strict_prefix = false;
        for &local in frame.bindings.iter().rev() {
            match local {
                Local::Let(binding) if uses.needs(&binding.assignment.pattern) => {
                    if let Some(input) = binding.input {
                        inputs.push(SlotInput::Derived(input.slot));
                    } else {
                        uses.visit_typed_expr(&binding.assignment.value);
                        strict_prefix |= scope != 0 && !frame.total(&binding.assignment.value);
                    }
                }
                Local::Param {
                    location,
                    owner,
                    index,
                    ..
                } if uses.0.contains_key(&location) => {
                    inputs.push(SlotInput::Param { owner, index });
                }
                _ => continue,
            }
            bindings.push(local);
        }
        bindings.reverse();
        let mut arguments = Vec::new();
        if scope != 0 {
            let caller = frame.caller;
            let mut outer = Uses::default();
            for param in &frame.params {
                if uses.0.contains_key(&param.location) {
                    if let Some(input) = param.input {
                        inputs.push(SlotInput::Derived(input));
                    } else {
                        outer.visit_typed_expr(param.value.expr);
                    }
                    arguments.push((param.name, param.value.expr, param.input));
                }
            }
            self.dependencies(caller, outer, frames, inputs);
            for i in 0..self.scopes[scope].params.len() {
                let p = &self.scopes[scope].params[i];
                if uses.0.contains_key(&p.location) && p.strict {
                    // A structural parameter must be consumed by tree traversal,
                    // never by replaying the subtree inside a scalar slot.
                    let value = p.value.expr;
                    self.order
                        .push((scope, Some(if p.structural { usize::MAX } else { i })));
                    self.barrier(caller, value);
                }
            }
        }
        // A fragment reading a local variable can still replay a trapping RHS.
        if strict_prefix {
            let mut caller = scope;
            while caller != 0 {
                self.order.push((caller, None));
                caller = self.scopes[caller].caller;
            }
        }
        frames.push(SlotFrame {
            module: self.scopes[scope].module,
            bindings,
            arguments,
        });
    }

    fn schedule(&mut self, site: usize, slot: ScopedSlot<'a>, kind: TaskKind<'a>) -> TaskId {
        let id = self.tasks.len();
        self.tasks.push(Task {
            owner: self.owner,
            slot,
            site,
            kind,
        });
        id
    }

    fn bind(&mut self, site: usize, scope: usize, expr: &'a Expr, kind: TaskKind<'a>) -> TaskId {
        let slot = self.slot(scope, expr);
        self.schedule(site, slot, kind)
    }

    fn root_id(&self, scope: usize, expr: &'a Expr) -> RootId {
        let mut ids = RootIds {
            scopes: &self.scopes,
            active: Vec::new(),
            remaining: 4096,
        };
        let mut env = IdEnv {
            scope: Some(scope),
            ..IdEnv::default()
        };
        ids.expr_root_id(Node::new(expr), &mut env, Depth(64))
    }

    fn push_fragment(
        &mut self,
        parent: Option<usize>,
        shape: FragmentShape,
        root_id: RootId,
        slot: ScopedSlot<'a>,
        fallback: Fallback<'a>,
    ) {
        let id = self.schedule(
            self.subs[self.owner].sites.len(),
            slot,
            TaskKind::Fragment(fallback),
        );
        self.subs[self.owner]
            .sites
            .push(PendingSite::new(parent, Part::Fragment(id, shape, root_id)));
    }

    fn fragment(
        &mut self,
        scope: usize,
        expr: &'a Expr,
        parent: Option<usize>,
        reason: &'static str,
        trigger: &'a Expr,
    ) -> Result<()> {
        // A failed expansion may still have a standalone opaque base. A
        // partial pipeline or on_click must stay in the original VM task.
        let mut layers = Layers::default();
        let mut node = Node::new(expr);
        while let Ok((step, pipe)) = node.step() {
            let Some(("glui", name, [input, args @ ..])) = call(step) else {
                break;
            };
            if !node_type(input.value.type_())
                || layers.peel(&self.scopes[scope], scope, name, args).is_err()
            {
                break;
            }
            node = pipe.unwrap_or_else(|| Node::new(&input.value));
        }
        let base = match node.steps {
            None => node.expr,
            Some(0) => node.step().unwrap().0,
            _ => expr,
        };
        let split = !layers.has_click && !std::ptr::eq(base, expr);
        let index = self.subs[self.owner].sites.len();
        let slot = self.slot(scope, if split { base } else { expr });
        self.push_fragment(
            parent,
            FragmentShape::Node,
            self.root_id(scope, slot.expr),
            slot,
            Fallback { reason, trigger },
        );
        if split {
            self.apply_layers(index, layers)?;
        }
        Ok(())
    }

    fn checkpoint(&self) -> Checkpoint {
        Checkpoint {
            sites: self.subs[self.owner].sites.len(),
            tasks: self.tasks.len(),
            order: self.order.len(),
            deferred: self.deferred.len(),
            completed: self.completed.len(),
            subs: self.subs.len(),
            extensions: self.extensions.len(),
        }
    }

    fn rollback(&mut self, mark: Checkpoint) {
        self.restore_extensions(mark.extensions);
        self.subs.truncate(mark.subs);
        self.subs[self.owner].sites.truncate(mark.sites);
        self.tasks.truncate(mark.tasks);
        self.order.truncate(mark.order);
        for index in self.completed.drain(mark.completed..) {
            self.deferred[index].end = None;
        }
        self.deferred.truncate(mark.deferred);
    }

    fn ready(&self, index: usize) -> bool {
        let pending = &self.deferred[index];
        let expected = pending
            .previous
            .and_then(|i| self.deferred[i].end)
            .unwrap_or(pending.mark);
        pending.end.is_none() && self.tasks.len() == expected
    }

    fn complete(&mut self, index: usize) {
        self.deferred[index].end = Some(self.tasks.len());
        self.completed.push(index);
    }

    fn visit(
        &mut self,
        scope: usize,
        expr: &'a Expr,
        parent: Option<usize>,
        depth: usize,
    ) -> Result<()> {
        if depth >= UI_DEPTH_LIMIT {
            return Err((expr.location(), "UI nesting limit exceeded."));
        }
        // A failed expansion replaces the entire speculative subtree with one task.
        let mark = self.checkpoint();
        let result = self.element(scope, Node::new(expr), parent, depth, Layers::default());
        self.restore_extensions(mark.extensions);
        let (reason, trigger) = match result {
            Ok(Ok(())) if self.valid_deferred(mark.deferred) => return Ok(()),
            Ok(Ok(())) => ("scoped_view", expr),
            Ok(Err(fallback)) => fallback,
            // A bad UI expression in an inactive arm must not fail compilation.
            Err(_) if self.owner != 0 => ("expression", expr),
            Err(error) => return Err(error),
        };
        self.rollback(mark);
        self.fragment(scope, expr, parent, reason, trigger)
    }

    // Only follow structural arguments back into the caller. Scalar arguments
    // are evaluated by the emitter in a fresh group before entering the body.
    fn argument(
        &mut self,
        scope: usize,
        expr: &Expr,
        layers: Option<&mut Layers<'a>>,
    ) -> Option<(usize, Node<'a>)> {
        let id = local(expr)?;
        let frame = &self.scopes[scope];
        if let Some(&(value, strict)) = frame.nodes.get(&id) {
            if let Some(index) = strict {
                // Leave strict children intact until visit owns their checkpoint.
                let layers = layers?;
                if !self.ready(index) {
                    return None;
                }
                layers.modifiers.push(Layer::Finish(index));
            }
            return Some((scope, Node::new(value)));
        }
        let (index, p) = frame
            .params
            .iter()
            .enumerate()
            .find(|(_, p)| p.location == id && p.structural)?;
        self.order.push((scope, Some(index)));
        Some((frame.caller, p.value))
    }

    // A list passed through a layout wrapper is a structural use, including
    // when it supplies only the spread. A partial pipeline has no standalone
    // expression we could compile as a children slot.
    fn child_list(&mut self, mut scope: usize, mut expr: &'a Expr) -> Option<(usize, &'a Expr)> {
        while let Some((caller, node)) = self.argument(scope, expr, None) {
            if node.steps.is_some() {
                return None;
            }
            scope = caller;
            expr = node.expr;
        }
        Some((scope, expr))
    }

    fn expand(
        &mut self,
        scope: usize,
        step: &'a Expr,
        pipe: Option<Node<'a>>,
        parent: Option<usize>,
        depth: usize,
        layers: Layers<'a>,
    ) -> Result<(), &'static str> {
        let reason = if pipe.is_some() {
            "modifier_unsupported"
        } else {
            "non_primitive_call"
        };
        let (module, name, args) = call(step).ok_or(reason)?;
        // A source-level nested call in a structural argument restarts from
        // its caller; cap the physical stack as well as the expansion chain.
        if (module == "glui" && name != "on") || self.fuel <= args.len() || self.scopes.len() > 64 {
            return Err(reason);
        }
        self.fuel -= 1 + args.len();
        let caller = &self.scopes[scope];
        let &(source, function) = caller.functions.get(&(module, name)).ok_or(reason)?;
        if !node_type(function.return_type.clone())
            || function.body_start.is_none()
            || args.len() != function.arguments.len()
        {
            return Err(reason);
        }
        let mut ancestor = scope;
        let mut nesting = 0;
        loop {
            let frame = &self.scopes[ancestor];
            if std::ptr::eq(frame.function, function) {
                self.scopes[ancestor].recursive = true;
                return Err(reason);
            }
            if ancestor == 0 {
                break;
            }
            ancestor = frame.caller;
            nesting += 1;
        }
        if nesting >= WRAPPER_DEPTH {
            return Err(reason);
        }
        let body = function.body.as_slice();
        let Some(TypedStatement::Expression(root)) = body.last() else {
            return Err(reason);
        };
        let mut frame = Evaluator::frame(
            caller.modules,
            source,
            function,
            caller.functions.clone(),
            scope,
        );
        for (i, (param, arg)) in function.arguments.iter().zip(args).enumerate() {
            let (name, location) = parameter(&param.names).ok_or(reason)?;
            let value = if i == 0
                && let Some(pipe) = pipe
            {
                pipe
            } else {
                Node::new(&arg.value)
            };
            let structural = value_or_list(value.expr, "glui", "Node");
            let strict = if !structural && let Some(v) = caller.evaluate(value.expr) {
                let _ = frame.locals.insert(location, v);
                false
            } else {
                structural || !caller.total(value.expr)
            };
            frame.params.push(Parameter {
                name,
                location,
                value,
                structural,
                strict,
                input: None,
            });
        }
        let start = self.tasks.len();
        // Lift through the last shared strict argument, including earlier strict
        // scalars, so argument evaluation still precedes any body work.
        let mut prefix = Uses::default();
        for statement in &body[..body.len() - 1] {
            // Structural lets may never reach element() if their use would
            // reorder strict work. Preserve the reason at the wrapper boundary.
            if let TypedStatement::Assignment(assignment) = statement
                && let Some(("glui", "keyed_list" | "keyed_list_by", [_, _, render])) =
                    call(&assignment.value)
                && indirect_renderer(&render.value)
            {
                return Err("indirect_renderer");
            }
            prefix.visit_typed_statement(statement);
        }
        let lift = (0..frame.params.len()).rev().find(|&i| {
            let p = &frame.params[i];
            let location = p.location;
            p.strict
                && !p.structural
                && (prefix.0.contains_key(&location)
                    || frame.uses().0.get(&location).is_some_and(|&n| n > 1))
        });
        if let Some(last) = lift {
            for p in &mut frame.params[..=last] {
                if !p.strict {
                    continue;
                }
                if p.structural {
                    return Err(reason);
                }
                let slot = self.slot(scope, p.value.expr);
                if !deterministic(&slot, &frame.functions) {
                    return Err(reason);
                }
                p.input =
                    Some(self.schedule(self.subs[self.owner].sites.len(), slot, TaskKind::Derived));
                p.strict = false;
            }
        }
        let id = self.scopes.len();
        let mark = self.order.len();
        self.scopes.push(frame);
        let extensions = self.extensions.len();
        let result = if !self.extend(id, body) {
            Ok(Err((reason, step)))
        } else if self.tasks.len() > start && layers.modifiers.is_empty() {
            // A dynamic final expression need not swallow the wrapper's prefix.
            self.visit(id, root, parent, depth).map(Ok)
        } else {
            self.element(id, Node::new(root), parent, depth, layers)
        };
        self.restore_extensions(extensions);
        let frame = self.scopes.pop().unwrap();
        if let Ok(Err((
            cause @ ("dynamic_child_id" | "indirect_renderer" | "unsupported_renderer_capture"),
            _,
        ))) = result
        {
            return Err(cause);
        }
        if !matches!(result, Ok(Ok(()))) || frame.recursive || self.fuel == 0 {
            return Err(reason);
        }

        // Constructing a constructor reference (e.g. an input's Edit callback)
        // cannot trap. It may move past a strict argument, but must not fan out
        // into distinct closures in different slots.
        let movable = |p: &Parameter<'_>| match p.value.expr {
            Expr::Var { constructor, .. } => {
                matches!(constructor.variant, ValueConstructorVariant::Record { .. })
            }
            Expr::ModuleSelect { constructor, .. } => {
                matches!(constructor, ModuleValueConstructor::Record { .. })
            }
            _ => false,
        };
        // In slot execution order, each strict RHS must occur exactly once,
        // left-to-right, before any potentially failing work in this body.
        let mut expected = frame
            .params
            .iter()
            .enumerate()
            .filter(|(_, p)| p.strict && !movable(p))
            .map(|(i, _)| i);
        let mut moved = Vec::new();
        for &(owner, event) in &self.order[mark..] {
            if owner != id {
                continue;
            }
            if let Some(i) = event
                && frame.params.get(i).is_some_and(movable)
            {
                if moved.contains(&i) {
                    return Err(reason);
                }
                moved.push(i);
            } else if event != expected.next() {
                return Err(reason);
            }
        }
        if expected.next().is_some() {
            return Err(reason);
        }
        let mut write = mark;
        for read in mark..self.order.len() {
            if self.order[read].0 != id {
                self.order[write] = self.order[read];
                write += 1;
            }
        }
        self.order.truncate(write);
        Ok(())
    }

    fn branch(
        &mut self,
        scope: usize,
        expr: &'a Expr,
        clauses: &'a [TypedClause],
        parent: Option<usize>,
        depth: usize,
        shape: FragmentShape,
        strip_prefix: bool,
    ) -> Result<(), &'static str> {
        // The enclosing visit owns the checkpoint, including any wrapper prefix.
        if depth + 1 >= UI_DEPTH_LIMIT || clauses.len() > u16::MAX as usize {
            return Err("branch_limit");
        }
        let owner = self.owner;
        let site = self.subs[owner].sites.len();
        let slot = self.output_slot(
            scope,
            expr,
            Output::Select(Vec::with_capacity(clauses.len())),
        );
        let selector = self.schedule(site, slot, TaskKind::Select);
        let mut arms = Vec::with_capacity(clauses.len());
        for clause in clauses {
            let arm = self.subs.len();
            let mut uses = Uses::default();
            uses.visit_typed_expr(&clause.then);
            let frame = &mut self.scopes[scope];
            let mark = frame.bindings.len();
            let mut names = Vec::new();
            // Gleam resolves uses to the initial pattern. Each alternative
            // binds the same names, not necessarily in the same positions.
            for pattern in &clause.pattern {
                uses.live(pattern, &mut |name, location, _| {
                    frame.bindings.push(Local::Param {
                        name,
                        location,
                        owner: arm,
                        index: names.len() as u16,
                    });
                    names.push(name);
                });
            }
            let Ok(params) = u16::try_from(names.len()) else {
                frame.bindings.truncate(mark);
                return Err("branch_limit");
            };
            let Output::Select(layouts) = &mut self.tasks[selector].slot.output else {
                unreachable!()
            };
            layouts.push(names);
            self.owner = arm;
            self.subs.push(PendingSub {
                params,
                sites: Vec::new(),
            });
            let result = match shape {
                FragmentShape::Node => self
                    .visit(scope, &clause.then, None, depth + 1)
                    .map(|_| true),
                FragmentShape::Children => self.children(
                    scope,
                    &clause.then,
                    None,
                    depth + 1,
                    if strip_prefix {
                        ListUse::StrippedArm
                    } else {
                        ListUse::Arm
                    },
                ),
            };
            self.owner = owner;
            self.scopes[scope].bindings.truncate(mark);
            if !result.map_err(|_| "branch_limit")? {
                return Err("dynamic_child_id");
            }
            arms.push(arm);
        }
        if self.tasks[selector..]
            .iter()
            .any(|task| task.slot.inputs.len() > MAX_SLOT_INPUTS)
        {
            return Err("branch_limit");
        }
        self.subs[owner].sites.push(PendingSite::new(
            parent,
            Part::Branch {
                selector,
                shape,
                arms,
            },
        ));
        Ok(())
    }

    fn keyed(
        &mut self,
        scope: usize,
        [items, key, render]: [&'a Expr; 3],
        int_key: bool,
        parent: Option<usize>,
        depth: usize,
    ) -> Result<(), &'static str> {
        let indirect = "indirect_renderer";
        if indirect_renderer(render) {
            return Err(indirect);
        }
        let unsupported = "unsupported_renderer_capture";
        let caller = &self.scopes[scope];
        let (named, arguments, body) = match render {
            Expr::Fn {
                arguments, body, ..
            } => (None, arguments.as_slice(), body.as_slice()),
            fun => {
                let &(module, function) = caller
                    .functions
                    .get(&callee(fun).ok_or(indirect)?)
                    .ok_or(indirect)?;
                if function.body_start.is_none() || !node_type(function.return_type.clone()) {
                    return Err(indirect);
                }
                if self.scopes.len() > 64
                    || self
                        .scopes
                        .iter()
                        .any(|s| std::ptr::eq(s.function, function))
                {
                    return Err(unsupported);
                }
                let frame = Evaluator::frame(
                    caller.modules,
                    module,
                    function,
                    caller.functions.clone(),
                    scope,
                );
                (
                    Some(frame),
                    function.arguments.as_slice(),
                    function.body.as_slice(),
                )
            }
        };
        let [arg] = arguments else {
            return Err(indirect);
        };
        let Some(TypedStatement::Expression(root)) = body.last() else {
            return Err(unsupported);
        };

        // The enclosing visit owns rollback. Restore lexical state before it
        // decides whether to keep this entire list/row interval.
        let owner = self.owner;
        let site = self.subs[owner].sites.len();
        let row = self.subs.len();
        let slot = self.output_slot(scope, items, Output::KeyedList { key, int_key });
        let list = self.schedule(site, slot, TaskKind::Keyed { row, end: 0 });
        self.subs.push(PendingSub {
            params: 1,
            sites: Vec::new(),
        });
        self.owner = row;
        let mark = self.checkpoint();
        let frame = if let Some(frame) = named {
            self.scopes.push(frame);
            self.scopes.len() - 1
        } else {
            scope
        };
        let bindings = self.scopes[frame].bindings.len();
        if let Some((name, location)) = parameter(&arg.names) {
            self.scopes[frame].bindings.push(Local::Param {
                name,
                location,
                owner: row,
                index: 0,
            });
        }
        let mut valid = self.extend(frame, body)
            && self.visit(frame, root, None, depth + 1).is_ok()
            && self.valid_deferred(mark.deferred);
        self.restore_extensions(mark.extensions);
        self.scopes[frame].bindings.truncate(bindings);
        if frame != scope {
            // A named renderer has no lexical caller arguments. If structural
            // lets cannot be split safely, keep its entire body in one row slot.
            self.order.truncate(mark.order);
            if !valid
                && body[..body.len() - 1].iter().all(|s| {
                    matches!(s,
                TypedStatement::Assignment(a) if matches!(a.kind, AssignmentKind::Let)
                    && self.scopes[frame].irrefutable(&a.pattern))
                })
            {
                self.rollback(mark);
                self.push_fragment(
                    None,
                    FragmentShape::Node,
                    RootId::Dynamic,
                    ScopedSlot {
                        module: self.scopes[scope].module,
                        expr: render,
                        env: ScopeEnv::NamedRow,
                        output: Output::Value,
                        inputs: vec![SlotInput::Param {
                            owner: row,
                            index: 0,
                        }],
                    },
                    Fallback {
                        reason: "scoped_view",
                        trigger: render,
                    },
                );
                valid = true;
            }
            let _ = self.scopes.pop();
        }
        self.owner = owner;
        if !valid
            || self.tasks[list..]
                .iter()
                .any(|t| t.slot.inputs.len() > MAX_SLOT_INPUTS)
        {
            return Err(unsupported);
        }
        self.tasks[list].kind = TaskKind::Keyed {
            row,
            end: self.tasks.len(),
        };
        self.subs[owner]
            .sites
            .push(PendingSite::new(parent, Part::Keyed { list, row }));
        Ok(())
    }

    fn element(
        &mut self,
        mut scope: usize,
        mut node: Node<'a>,
        parent: Option<usize>,
        depth: usize,
        mut layers: Layers<'a>,
    ) -> Result<Result<(), (&'static str, &'a Expr)>> {
        let base = loop {
            if self.scopes.len() > 1 {
                // Charge speculative work too: failed expansions never refund fuel.
                self.fuel = self.fuel.saturating_sub(1);
                if self.fuel == 0 {
                    return Ok(Err(("expression", node.expr)));
                }
            }
            let expr = node.expr;
            if let Expr::Block { statements, .. } = expr {
                let mark = self.tasks.len();
                if let TypedStatement::Expression(last) = statements.last()
                    && self.extend(scope, statements.as_slice())
                {
                    if self.tasks.len() > mark && layers.modifiers.is_empty() {
                        self.visit(scope, last, parent, depth)?;
                        return Ok(Ok(()));
                    }
                    node = Node::new(last);
                    continue;
                }
                return Ok(Err(("expression", expr)));
            }
            if let Some((caller, value)) = self.argument(scope, expr, Some(&mut layers)) {
                scope = caller;
                node = value;
                continue;
            }
            let (step, pipe) = match node.step() {
                Ok((base, None)) if !std::ptr::eq(base, expr) => {
                    node = Node::new(base);
                    continue;
                }
                Ok(step) => step,
                Err(fallback) => return Ok(Err(fallback)),
            };
            if let Some(("glui", name, [input, args @ ..])) = call(step)
                && node_type(input.value.type_())
                && name != "on"
            {
                if let Err(reason) = layers.peel(&self.scopes[scope], scope, name, args) {
                    return Ok(Err((reason, step)));
                }
                node = pipe.unwrap_or_else(|| Node::new(&input.value));
                continue;
            }
            // Expand on's actual SDK closure. Its handler argument is evaluated
            // in the caller frame before constructing the non-stopping wrapper.
            if pipe.is_some()
                || matches!(call(step), Some((module, name, _)) if module != "glui" || name == "on")
            {
                return Ok(self
                    .expand(scope, step, pipe, parent, depth, layers)
                    .map_err(|reason| (reason, step)));
            }
            break expr;
        };
        if let Expr::Case { clauses, .. } = base
            && !clauses.is_empty()
            && !layers.has_click
        {
            let index = self.subs[self.owner].sites.len();
            if let Err(reason) = self.branch(
                scope,
                base,
                clauses,
                parent,
                depth,
                FragmentShape::Node,
                false,
            ) {
                return Ok(Err((reason, base)));
            }
            self.apply_layers(index, layers)?;
            return Ok(Ok(()));
        }
        let mut submit = None;
        let mut label = None;
        let mut children = None;
        let mut input = None;
        let mut placeholder = String::new();
        let kind = match call(base) {
            Some(("glui", name @ ("keyed_list" | "keyed_list_by"), [items, key, render]))
                if !layers.has_click && depth + 1 < UI_DEPTH_LIMIT =>
            {
                let index = self.subs[self.owner].sites.len();
                if let Err(reason) = self.keyed(
                    scope,
                    [&items.value, &key.value, &render.value],
                    name == "keyed_list",
                    parent,
                    depth,
                ) {
                    return Ok(Err((reason, base)));
                }
                self.apply_layers(index, layers)?;
                return Ok(Ok(()));
            }
            Some(("glui", name @ ("row" | "Row" | "column" | "Column"), [arg])) => {
                children = Some(&arg.value);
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
            Some(("glui", "input" | "Input", [text, hint, change, message]))
                if !layers.has_click =>
            {
                let Some(Static::Text(value)) = self.scopes[scope].evaluate(&hint.value) else {
                    return Ok(Err(("dynamic_hint", &hint.value)));
                };
                placeholder = value.to_string();
                label = Some(&text.value);
                input = Some(&change.value);
                submit = Some(&message.value);
                Kind::Input
            }
            Some(("glui", "Decorated" | "Handle" | "input" | "Input", _)) => {
                return Ok(Err(("modifier_unsupported", base)));
            }
            // Hosted leaves (surface and Surface) need their full runtime descriptor.
            // The fragment fallback still peels independently optimizable outer layers.
            _ if matches!(base, Expr::Call { .. }) => return Ok(Err(("non_primitive_call", base))),
            _ => return Ok(Err(("expression", base))),
        };
        if self.owner == 0 && parent.is_none() && !matches!(kind, Kind::Column | Kind::Row) {
            if !self.tasks.is_empty() {
                // The prefix must run before the runtime checks the root kind.
                return Ok(Err(("expression", base)));
            }
            return Err((base.location(), "The window root must be a column or row."));
        }
        if kind != Kind::Button && layers.has_click {
            return Err((base.location(), "glui.on_click requires a button."));
        }
        let text = match label.and_then(|expr| self.scopes[scope].evaluate(expr)) {
            Some(Static::Text(value)) => {
                label = None;
                value.to_string()
            }
            _ => String::new(),
        };
        let index = self.subs[self.owner].sites.len();
        let label = label.map(|e| self.bind(index, scope, e, TaskKind::Label));
        let input = input.map(|e| self.bind(index, scope, e, TaskKind::Input));
        let click = submit.map(|e| self.bind(index, scope, e, TaskKind::Click));
        self.subs[self.owner].sites.push(PendingSite::new(
            parent,
            Part::Element {
                kind,
                style: Style::default(),
                text,
                label,
                placeholder,
                click,
                input,
            },
        ));
        if let Some(children) = children
            && !self.children(scope, children, Some(index), depth + 1, ListUse::Container)?
        {
            let reason = if self.valid_deferred(0) {
                "dynamic_child_id"
            } else {
                "scoped_view"
            };
            return Ok(Err((reason, base)));
        }
        self.apply_layers(index, layers)?;
        Ok(Ok(()))
    }

    // A list is either a set of direct siblings or one opaque range. Never
    // split siblings which could exchange a dynamic id across site boundaries.
    fn children(
        &mut self,
        scope: usize,
        expr: &'a Expr,
        parent: Option<usize>,
        depth: usize,
        usage: ListUse,
    ) -> Result<bool> {
        let Some((scope, expr)) = self.child_list(scope, expr) else {
            return Ok(false);
        };
        if usage != ListUse::Tail
            && let Expr::List { elements, tail, .. } = expr
        {
            let start = self.subs[self.owner].sites.len();
            for child in &elements[usize::from(usage == ListUse::StrippedArm)..] {
                if self.scopes.len() > 1 && self.fuel == 0 {
                    return Ok(false);
                }
                let (mut owner, mut child) = (scope, child);
                while let Some((caller, actual)) = self.argument(owner, child, None) {
                    if actual.steps.is_some() {
                        let _ = self.order.pop();
                        break;
                    }
                    owner = caller;
                    child = actual.expr;
                }
                self.visit(owner, child, parent, depth)?;
            }
            if let Some(tail) = tail
                && !self.children(scope, tail, parent, depth, ListUse::Tail)?
            {
                return Ok(false);
            }
            return Ok(self.compatible_siblings(start, parent));
        }

        // Strict aliases are deliberately not peeled by child_list: finish
        // them only after the entire branch has passed speculation.
        let (value, strict) = local(expr)
            .and_then(|id| self.scopes[scope].nodes.get(&id).copied())
            .unwrap_or((expr, None));
        if matches!(value, Expr::Case { .. } | Expr::Block { .. }) {
            let mark = self.checkpoint();
            let success = match value {
                Expr::Block { statements, .. } => {
                    if let TypedStatement::Expression(last) = statements.last()
                        && self.extend(scope, statements.as_slice())
                    {
                        self.children(scope, last, parent, depth, usage)
                            .unwrap_or(false)
                    } else {
                        false
                    }
                }
                Expr::Case { clauses, .. } if !clauses.is_empty() => {
                    let prefix = (usage == ListUse::Container)
                        .then(|| self.common_prefix(scope, value, clauses))
                        .flatten();
                    let mut ok = true;
                    if let Some((rhs, pending)) = prefix {
                        ok = pending.is_none_or(|i| self.ready(i))
                            && self.visit(scope, rhs, parent, depth).is_ok();
                        if ok && let Some(i) = pending {
                            self.complete(i);
                        }
                    }
                    ok && strict.is_none_or(|i| self.ready(i))
                        && self
                            .branch(
                                scope,
                                value,
                                clauses,
                                parent,
                                depth,
                                FragmentShape::Children,
                                prefix.is_some(),
                            )
                            .is_ok()
                        && self.compatible_siblings(mark.sites, parent)
                }
                _ => false,
            };
            if success && self.valid_deferred(mark.deferred) {
                self.restore_extensions(mark.extensions);
                if let Some(i) = strict {
                    self.complete(i);
                }
                return Ok(true);
            }
            self.rollback(mark);
        }
        let slot = self.slot(scope, expr);
        self.push_fragment(
            parent,
            FragmentShape::Children,
            self.root_id(scope, expr),
            slot,
            Fallback {
                reason: "dynamic_children",
                trigger: expr,
            },
        );
        Ok(true)
    }

    fn compatible_siblings(&self, start: usize, parent: Option<usize>) -> bool {
        let mut seen = RootId::Anonymous;
        for site in &self.subs[self.owner].sites[start..] {
            if site.parent != parent {
                continue;
            }
            let id = site.root_id(&self.subs);
            if id != RootId::Anonymous
                && seen != RootId::Anonymous
                && (id == RootId::Dynamic || seen == RootId::Dynamic)
            {
                return false;
            }
            seen = seen.max(id);
        }
        true
    }

    // Only an already-bound node used exactly once at the head of every
    // literal arm may move out. In particular, never hoist an arm expression.
    fn common_prefix(
        &mut self,
        scope: usize,
        case: &'a Expr,
        clauses: &'a [TypedClause],
    ) -> Option<(&'a Expr, Option<usize>)> {
        let first = |clause: &TypedClause| {
            let Expr::List { elements, .. } = &clause.then else {
                return None;
            };
            local(elements.first()?)
        };
        let id = first(clauses.first()?)?;
        let frame = &mut self.scopes[scope];
        if !clauses.iter().all(|c| first(c) == Some(id))
            || frame.uses().0.get(&id) != Some(&clauses.len())
        {
            return None;
        }
        let &(_, start) = self.extensions.iter().rev().find(|&&(s, _)| s == scope)?;
        for binding in frame.bindings[start..].iter().rev() {
            let Local::Let(binding) = binding else {
                return None;
            };
            let assignment = binding.assignment;
            if let Pattern::Variable { location, .. } = &assignment.pattern
                && *location == id
            {
                let pending = self
                    .deferred
                    .iter()
                    .rposition(|d| std::ptr::eq(d.binding.assignment, assignment));
                return Some((&assignment.value, pending));
            }
            if !std::ptr::eq(&assignment.value, case) && !frame.total(&assignment.value) {
                return None;
            }
        }
        None
    }

    fn apply_layers(&mut self, index: usize, layers: Layers<'a>) -> Result<()> {
        // Modifiers consume the completed base node, including all its children.
        let mut modifiers = Vec::new();
        let mut base_style = Style::default();
        let mut outer_styles = Vec::new();
        let mut dynamic_style = !matches!(
            self.subs[self.owner].sites[index].part,
            Part::Element { .. }
        );
        let mut layers = layers.modifiers;
        while let Some(layer) = layers.pop() {
            match layer {
                Layer::Finish(i) => {
                    // Peeling a chain encounters the last let first. Commit in
                    // reverse (evaluation) order, never past a pending predecessor.
                    if self.deferred[i]
                        .previous
                        .is_none_or(|p| self.deferred[p].end.is_some())
                    {
                        self.complete(i);
                    }
                }
                Layer::Style(frame, expr) => {
                    // Evaluation can give up partway through a list. Only merge
                    // a complete layer, never its partially evaluated prefix.
                    let mut layer = Style::default();
                    if let Some(value) = self.scopes[frame].evaluate(expr)
                        && apply_styles(&mut layer, StyleRule::default(), &value, &mut 4096)
                            .map_err(|e| (expr.location(), e))?
                    {
                        layers.push(Layer::StaticStyle(layer));
                    } else if let Expr::List {
                        elements,
                        tail: None,
                        ..
                    } = expr
                        && self.scopes[frame].split_styles(frame, elements, &mut layers)
                    {
                        continue;
                    } else {
                        let id = self.bind(index, frame, expr, TaskKind::Style);
                        modifiers.push(Modifier::Style(StyleSource::Dynamic(id)));
                        dynamic_style = true;
                    }
                }
                Layer::StyleRun(frame, items) => {
                    let slot = self.output_slot(frame, &items[0], Output::StyleRun(items));
                    let id = self.schedule(index, slot, TaskKind::Style);
                    modifiers.push(Modifier::Style(StyleSource::Dynamic(id)));
                    dynamic_style = true;
                }
                Layer::StaticStyle(layer) => {
                    let target = if !dynamic_style {
                        &mut base_style
                    } else if let Some(Modifier::Style(StyleSource::Static(i))) = modifiers.last() {
                        &mut outer_styles[*i]
                    } else {
                        modifiers.push(Modifier::Style(StyleSource::Static(outer_styles.len())));
                        outer_styles.push(layer);
                        continue;
                    };
                    if target.declarations.is_empty() {
                        *target = layer;
                    } else {
                        for d in layer.declarations {
                            target.push(d.rule, d.value);
                        }
                    }
                }
                Layer::Lifecycle(frame, binding) => {
                    let slot = self.bind(index, frame, binding, TaskKind::Lifecycle);
                    modifiers.push(Modifier::Lifecycle(slot));
                }
                Layer::Click(frame, message) => {
                    let slot = self.bind(index, frame, message, TaskKind::Click);
                    let Part::Element { click, .. } = &mut self.subs[self.owner].sites[index].part
                    else {
                        unreachable!()
                    };
                    *click = Some(slot);
                }
                Layer::Attribute(key, value) => {
                    modifiers.push(Modifier::Attr(AttrSource::Static { key, value }));
                }
                Layer::Fixed(frame, key, expr, output) => {
                    let slot = self.output_slot(frame, expr, output);
                    let value = self.schedule(index, slot, TaskKind::Attr);
                    modifiers.push(Modifier::Attr(AttrSource::Fixed { key, value }));
                }
                Layer::Dynamic(frame, key, value) => {
                    let slot = self.output_slot(frame, key, Output::Attribute(value));
                    let id = self.schedule(index, slot, TaskKind::Attr);
                    modifiers.push(Modifier::Attr(AttrSource::Dynamic(id)));
                }
                Layer::DynamicHandler(frame, name, capture, callback) => {
                    let slot = self.output_slot(frame, name, Output::Handler(capture, callback));
                    let id = self.schedule(index, slot, TaskKind::Handler);
                    modifiers.push(Modifier::Handler(HandlerSource::Dynamic(id)));
                }
                Layer::Handler(frame, name, capture, expr) => {
                    let callback = self.bind(index, frame, expr, TaskKind::Handler);
                    modifiers.push(Modifier::Handler(HandlerSource::Fixed {
                        name,
                        capture,
                        callback,
                    }));
                }
            }
        }
        let site = &mut self.subs[self.owner].sites[index];
        if let Part::Element { style, .. } = &mut site.part {
            *style = base_style;
        }
        site.outer_styles = outer_styles;
        site.modifiers = modifiers;
        Ok(())
    }

    pub(super) fn emit(self, report: Option<&mut Report<'a>>) -> (Template, Vec<Task<'a>>) {
        if let Some(report) = report {
            report.bind(&self.tasks);
        }
        let mut styles = HashMap::new();
        let mut clips = HashMap::new();
        let mut intern = |mut style: Style| {
            use glui_bytecode::{ClipRef, StyleValue};
            for declaration in &mut style.declarations {
                if let StyleValue::Animation(reference, _) = &mut declaration.value
                    && let ClipRef::Shared(clip) = reference
                {
                    let next = clips.len() as u32;
                    *reference = ClipRef::Static(*clips.entry(clip.clone()).or_insert(next));
                }
            }
            let next = styles.len();
            *styles.entry(style).or_insert(next)
        };
        let subs = self
            .subs
            .into_iter()
            .map(|sub| sub.emit(&mut intern))
            .collect();
        let mut template = Template {
            styles: vec![Style::default(); styles.len()],
            keyframes: vec![Default::default(); clips.len()],
            subs,
        };
        for (clip, id) in clips {
            template.keyframes[id as usize] = std::sync::Arc::unwrap_or_clone(clip);
        }
        for (style, id) in styles {
            template.styles[id] = style;
        }
        (template, self.tasks)
    }
}

impl PendingSub {
    fn emit(self, intern: &mut impl FnMut(Style) -> usize) -> SubTemplate {
        let mut sites = Vec::with_capacity(self.sites.len());
        for PendingSite {
            parent,
            part,
            mut modifiers,
            outer_styles,
        } in self.sites
        {
            let content = match part {
                Part::Fragment(slot, shape, _) => Content::Fragment { slot, shape },
                Part::Keyed { list, row } => Content::Keyed { list, row },
                Part::Branch {
                    selector,
                    shape,
                    arms,
                } => Content::Branch {
                    selector,
                    arms,
                    shape,
                },
                Part::Element {
                    kind,
                    style,
                    text,
                    label,
                    placeholder,
                    click,
                    input,
                } => Content::Element {
                    kind,
                    style: intern(style),
                    text,
                    placeholder,
                    binding: label,
                    input,
                    click,
                },
            };
            let mut outer = outer_styles.into_iter();
            for modifier in &mut modifiers {
                if let Modifier::Style(StyleSource::Static(index)) = modifier {
                    *index = intern(outer.next().unwrap());
                }
            }
            sites.push(Site {
                parent,
                content,
                modifiers,
            });
        }
        SubTemplate {
            params: self.params,
            sites,
        }
    }
}

// Read utility bodies from the linked SDK rather than duplicating the semantics
// of each shorthand. Only literal values and straight-line SDK functions are
// evaluated; unknown expressions fall back to VM rendering, never to default styles.
struct Evaluator<'m, 'a> {
    modules: &'m [&'a Module],
    module: &'a Module,
    function: &'a TypedFunction,
    caller: usize,
    recursive: bool,
    params: Vec<Parameter<'a>>,
    bindings: Vec<Local<'a>>,
    locals: HashMap<SrcSpan, Static>,
    nodes: HashMap<SrcSpan, (&'a Expr, Option<usize>)>,
    uses: Option<Uses>,
    functions: Rc<Functions<'a>>,
}

type Functions<'a> = HashMap<(&'a str, &'a str), (&'a Module, &'a TypedFunction)>;

#[derive(Clone)]
enum Static {
    Bool(bool),
    Attribute(EcoString, EcoString),
    Int(i64),
    Float(f64),
    Motion(u16, Rc<[Static]>),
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
    fn new(modules: &'m [&'a Module], module: &'a Module, function: &'a TypedFunction) -> Self {
        let functions = modules
            .iter()
            .flat_map(|&m| {
                m.ast.definitions.functions.iter().filter_map(move |f| {
                    let (_, name) = f.name.as_ref()?;
                    Some(((m.name.as_str(), name.as_str()), (m, f)))
                })
            })
            .collect();
        Self::frame(modules, module, function, Rc::new(functions), 0)
    }

    fn frame(
        modules: &'m [&'a Module],
        module: &'a Module,
        function: &'a TypedFunction,
        functions: Rc<Functions<'a>>,
        caller: usize,
    ) -> Self {
        Self {
            functions,
            modules,
            module,
            function,
            caller,
            recursive: false,
            params: Vec::new(),
            bindings: Vec::new(),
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
        self.total_at(expr, 0)
    }

    fn total_at(&self, expr: &Expr, helper_depth: usize) -> bool {
        let total = |e: &Expr| self.total_at(e, helper_depth);
        match expr {
            Expr::Int { int_value, .. } => int_value.to_i64().is_some(),
            Expr::Float { .. } | Expr::String { .. } => true,
            Expr::Var { constructor, .. } => match &constructor.variant {
                ValueConstructorVariant::ModuleConstant { literal, .. } => {
                    total_constant(literal, Depth(64), &mut 4096)
                }
                ValueConstructorVariant::LocalVariable { .. } => true,
                ValueConstructorVariant::ModuleFn { .. } => false,
                ValueConstructorVariant::Record { arity, .. } => *arity == 0,
            },
            Expr::ModuleSelect { constructor, .. } => match constructor {
                ModuleValueConstructor::Constant { literal, .. } => {
                    total_constant(literal, Depth(64), &mut 4096)
                }
                ModuleValueConstructor::Fn { .. } => false,
                ModuleValueConstructor::Record { arity, .. } => *arity == 0,
            },
            Expr::RecordAccess { record, .. }
            | Expr::PositionalAccess { record, .. }
            | Expr::TupleIndex { tuple: record, .. } => {
                self.projectable(record.type_()) && total(record)
            }
            Expr::NegateBool { value, .. } => total(value),
            Expr::BinOp {
                operator,
                left,
                right,
                ..
            } => {
                matches!(
                    operator,
                    BinOp::Concatenate
                        | BinOp::Eq
                        | BinOp::NotEq
                        | BinOp::LtInt
                        | BinOp::LtEqInt
                        | BinOp::GtInt
                        | BinOp::GtEqInt
                        | BinOp::LtFloat
                        | BinOp::LtEqFloat
                        | BinOp::GtFloat
                        | BinOp::GtEqFloat
                        | BinOp::And
                        | BinOp::Or
                ) && total(left)
                    && total(right)
            }
            Expr::Pipeline {
                first_value,
                assignments,
                finally,
                ..
            } => {
                total(&first_value.value)
                    && assignments.iter().all(|(a, _)| total(&a.value))
                    && total(finally)
            }
            Expr::Case {
                subjects, clauses, ..
            } => {
                subjects.iter().all(total)
                    && clauses.iter().all(|c| {
                        c.guard.is_none()
                            && c.patterns().flatten().all(total_pattern)
                            && total(&c.then)
                    })
            }
            Expr::Tuple { elements, .. } => elements.iter().all(total),
            Expr::List { elements, tail, .. } => {
                elements.iter().all(total) && tail.as_deref().is_none_or(total)
            }
            Expr::Call { fun, arguments, .. } => {
                let Some((module, name)) = callee(fun) else {
                    return false;
                };
                if !arguments.iter().all(|a| total(&a.value)) {
                    return false;
                }
                if fun.module_function_name().is_none() || total_function(module, name) {
                    return true;
                }
                if !matches!(module, "glui/style" | "glui/theme") || helper_depth >= 4 {
                    return false;
                }
                // Helper parameters are total locals, not constants from the
                // caller's frame. Only fold concrete calls in that frame.
                if helper_depth == 0 && self.evaluate(expr).is_some() {
                    return true;
                }
                let Some((_, f)) = self.functions.get(&(module, name)) else {
                    return false;
                };
                f.body_start.is_some()
                    && matches!(f.body.as_slice(), [TypedStatement::Expression(body)]
                         if self.total_at(body, helper_depth + 1))
            }
            _ => false,
        }
    }

    // Only literal lists have known boundaries. Leave failed folds (including
    // invalid utilities) in the VM so earlier expressions can still trap first.
    fn split_styles(&self, frame: usize, items: &'a [Expr], layers: &mut Vec<Layer<'a>>) -> bool {
        let start = layers.len();
        let mut dynamic = 0;
        let mut fuel = 4096;
        let mut work = 4096;
        for (i, item) in items.iter().enumerate() {
            let Some(value) = self.expr(item, &[], Depth(64), &mut fuel) else {
                continue;
            };
            if dynamic < i {
                layers.push(Layer::StyleRun(frame, &items[dynamic..i]));
            }
            if i == 0 || dynamic < i {
                layers.push(Layer::StaticStyle(Style::default()));
            }
            let Some(Layer::StaticStyle(style)) = layers.last_mut() else {
                unreachable!()
            };
            if apply_items(style, StyleRule::default(), &[value], &mut work) != Ok(true) {
                layers.truncate(start);
                return false;
            }
            dynamic = i + 1;
        }
        if dynamic == 0 {
            return false;
        }
        if dynamic < items.len() {
            layers.push(Layer::StyleRun(frame, &items[dynamic..]));
        }
        // apply_layers pops its stack in strict source order.
        layers[start..].reverse();
        true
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
            Expr::Case {
                subjects, clauses, ..
            } => {
                let [subject] = subjects.as_slice() else {
                    return None;
                };
                let n = self.expr(subject, env, depth, remaining)?.int()?;
                for clause in clauses {
                    if clause.guard.is_some() || !clause.alternative_patterns.is_empty() {
                        return None;
                    }
                    match clause.pattern.as_slice() {
                        [Pattern::Int { int_value, .. }] if int_value.to_i64()? != n => continue,
                        [Pattern::Int { .. } | Pattern::Discard { .. }] => {
                            return self.expr(&clause.then, env, depth, remaining);
                        }
                        _ => return None,
                    }
                }
                return None;
            }
            Expr::Int { int_value, .. } => Static::Int(int_value.to_i64()?),
            Expr::Float { float_value, .. } => Static::Float(float_value.value()),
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
            // A wrapper may forward a literal id through a record argument.
            // Inspect only a direct constructor, never a call returning a record.
            // The argument itself remains subject to strict evaluation checks.
            Expr::RecordAccess { record, index, .. } if env.is_empty() => {
                let location = local(record)?;
                let param = self.params.iter().find(|p| p.location == location)?;
                let Expr::Call { fun, arguments, .. } = param.value.expr else {
                    return None;
                };
                if fun.module_function_name().is_some() || callee(fun).is_none() {
                    return None;
                }
                let Expr::String { value, .. } =
                    &arguments.get(usize::try_from(*index).ok()?)?.value
                else {
                    return None;
                };
                Static::Text(convert_string_escape_chars(value))
            }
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
                ValueConstructorVariant::Record { module, name, .. } if module == "gleam" => {
                    boolean(name)?
                }
                ValueConstructorVariant::Record {
                    variant_index,
                    arity: 0,
                    ..
                } => Static::constructor(expr.type_(), *variant_index, Rc::from([]))?,
                _ => return None,
            },
            Expr::ModuleSelect { constructor, .. } => match constructor {
                ModuleValueConstructor::Constant { literal, .. } => {
                    constant(literal, depth, remaining)?
                }
                ModuleValueConstructor::Record {
                    variant_index,
                    arity: 0,
                    ..
                } => Static::constructor(expr.type_(), *variant_index, Rc::from([]))?,
                _ => return None,
            },
            Expr::Call { fun, arguments, .. } => {
                if let Some((module, name)) = fun.module_function_name() {
                    if module == "gleam/int" {
                        let mut int = |arg: &CallArg<Expr>| {
                            self.expr(&arg.value, env, depth, remaining)?.int()
                        };
                        match (name.as_str(), arguments.as_slice()) {
                            ("to_string", [value]) => {
                                return Some(Static::Text(int(value)?.to_string().into()));
                            }
                            ("clamp", [x, min, max]) => {
                                let (x, a, b) = (int(x)?, int(min)?, int(max)?);
                                return Some(Static::Int(x.clamp(a.min(b), a.max(b))));
                            }
                            _ => (),
                        }
                    }
                    if !matches!(module.as_str(), "glui/style" | "glui/theme")
                        && !(module == "gleam/int" && name == "max")
                        && !value_or_list(expr, "glui/style", "Style")
                        && !value_or_list(expr, "glui/style", "Origin")
                        && !value_or_list(expr, "glui/style", "RevealAxis")
                        && !["Value", "Step", "Clip", "Playback", "Timing", "Easing"]
                            .iter()
                            .any(|ty| value_or_list(expr, "glui/motion", ty))
                    {
                        return None;
                    }
                    let (_, function) = *self.functions.get(&(module.as_str(), name.as_str()))?;
                    if function.body_start.is_none() || function.arguments.len() != arguments.len()
                    {
                        return None;
                    }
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
                    // The SDK grid clamps its column count with gleam/int.max.
                    // Interpret the linked comparison, not a guessed default.
                    if let Expr::Case {
                        subjects, clauses, ..
                    } = body
                        && let [
                            Expr::BinOp {
                                operator: BinOp::GtInt,
                                left,
                                right,
                                ..
                            },
                        ] = subjects.as_slice()
                    {
                        let greater = self.expr(left, &args, depth, remaining)?.int()?
                            > self.expr(right, &args, depth, remaining)?.int()?;
                        for clause in clauses {
                            let [Pattern::Constructor { name, .. }] = clause.pattern.as_slice()
                            else {
                                return None;
                            };
                            if clause.guard.is_some() || !clause.alternative_patterns.is_empty() {
                                return None;
                            }
                            if name == if greater { "True" } else { "False" } {
                                return self.expr(&clause.then, &args, depth, remaining);
                            }
                        }
                        return None;
                    }
                    return self.expr(body, &args, depth, remaining);
                }
                let (module, name, args) = call(expr)?;
                if let ("glui", "Attribute", [key, value]) = (module, name, args) {
                    let Static::Text(key) = self.expr(&key.value, env, depth, remaining)? else {
                        return None;
                    };
                    let Static::Text(value) = self.expr(&value.value, env, depth, remaining)?
                    else {
                        return None;
                    };
                    return Some(Static::Attribute(key, value));
                }
                let tag = match fun.as_ref() {
                    Expr::ModuleSelect {
                        constructor: ModuleValueConstructor::Record { variant_index, .. },
                        ..
                    } => *variant_index,
                    Expr::Var { constructor, .. } => match &constructor.variant {
                        ValueConstructorVariant::Record { variant_index, .. } => *variant_index,
                        _ => return None,
                    },
                    _ => return None,
                };
                Static::constructor(
                    expr.type_(),
                    tag,
                    args.iter()
                        .map(|e| self.expr(&e.value, env, depth, remaining))
                        .collect::<Option<Rc<[_]>>>()?,
                )?
            }
            _ => return None,
        })
    }
}

impl glui_bytecode::MotionValue for Static {
    fn boolean(&self) -> Option<bool> {
        match self {
            Self::Bool(open) => Some(*open),
            _ => None,
        }
    }

    fn record(&self) -> Option<(u16, &[Self])> {
        match self {
            Self::Motion(tag, fields) => Some((*tag, fields)),
            _ => None,
        }
    }

    fn items(&self) -> Option<impl ExactSizeIterator<Item = &Self>> {
        match self {
            Self::List(items) => Some(items.iter()),
            _ => None,
        }
    }

    fn name(&self) -> Option<&str> {
        match self {
            Self::Text(name) => Some(name.as_str()),
            _ => None,
        }
    }

    fn integer(&self) -> Option<i64> {
        self.int()
    }

    fn coordinate(&self) -> Option<f64> {
        match self {
            Self::Float(n) => Some(*n),
            _ => None,
        }
    }
}

impl Static {
    fn constructor(ty: std::sync::Arc<Type>, tag: u16, fields: Rc<[Self]>) -> Option<Self> {
        let ty = collapse_links(ty);
        let Type::Named { module, name, .. } = ty.as_ref() else {
            return None;
        };
        match (module.as_str(), name.as_str()) {
            ("glui/style", "Style") => {
                Some(Self::Style(Utility::decode(tag, fields.len())?, fields))
            }
            ("glui/style", "Origin" | "RevealAxis")
            | (
                "glui/motion",
                "Easing" | "Timing" | "Property" | "Value" | "Step" | "Clip" | "Playback",
            ) => Some(Self::Motion(tag, fields)),
            _ => None,
        }
    }

    fn text(self) -> Option<String> {
        match self {
            Self::Text(value) => Some(value.to_string()),
            _ => None,
        }
    }

    fn int(&self) -> Option<i64> {
        match self {
            Self::Int(n) => Some(*n),
            _ => None,
        }
    }
}

fn boolean(name: &str) -> Option<Static> {
    match name {
        "True" => Some(Static::Bool(true)),
        "False" => Some(Static::Bool(false)),
        _ => None,
    }
}

fn constant(value: &TypedConstant, depth: Depth, remaining: &mut usize) -> Option<Static> {
    let depth = depth.descend(remaining)?;
    Some(match value {
        Constant::Int { int_value, .. } => Static::Int(int_value.to_i64()?),
        Constant::Float { float_value, .. } => Static::Float(float_value.value()),
        Constant::List {
            elements,
            tail: None,
            ..
        } => Static::List(
            elements
                .iter()
                .map(|e| constant(e, depth, remaining))
                .collect::<Option<Rc<[_]>>>()?,
        ),
        Constant::String { value, .. } => Static::Text(convert_string_escape_chars(value)),
        Constant::Record {
            record_constructor: Some(c),
            arguments,
            ..
        } => {
            let ValueConstructorVariant::Record {
                module,
                name,
                variant_index,
                ..
            } = &c.variant
            else {
                return None;
            };
            if module == "gleam" {
                return boolean(name);
            }
            let fields = arguments
                .iter()
                .flatten()
                .map(|arg| constant(&arg.value, depth, remaining))
                .collect::<Option<Rc<[_]>>>()?;
            Static::constructor(value.type_(), *variant_index, fields)?
        }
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
            return match &c.variant {
                ValueConstructorVariant::ModuleConstant { literal, .. } => {
                    constant(literal, depth, remaining)
                }
                ValueConstructorVariant::Record {
                    variant_index,
                    arity: 0,
                    ..
                } => Static::constructor(value.type_(), *variant_index, Rc::from([])),
                _ => None,
            };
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
    let Static::List(items) = value else {
        return Ok(false);
    };
    apply_items(style, rule, items, remaining)
}

fn apply_items(
    style: &mut Style,
    rule: StyleRule,
    items: &[Static],
    remaining: &mut usize,
) -> Result<bool, &'static str> {
    use Static::{Int, Text};
    for item in items {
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
            (
                kind @ (Utility::Transitions | Utility::TransitionDelay),
                [Static::List(properties), value],
            ) => {
                let Some(next) = remaining.checked_sub(properties.len()) else {
                    return Ok(false);
                };
                *remaining = next;
                let setting = TransitionSetting::decode(kind, value)?;
                for property in properties.iter() {
                    style.push_transition(rule, property, setting)?;
                }
            }
            (
                kind @ (Utility::TransformOrigin
                | Utility::EnterFrom
                | Utility::ExitTo
                | Utility::Animate
                | Utility::Flip
                | Utility::Reveal
                | Utility::Collapse),
                fields,
            ) => {
                style.push_motion(rule, kind, fields, |work, _| {
                    *remaining = remaining
                        .checked_sub(work)
                        .ok_or("Motion style work limit exceeded.")?;
                    Ok(())
                })?;
            }
            (Utility::Start, []) => style.legacy(Utility::Start, 0, rule)?,
            (utility, [Int(n)]) => style.legacy(utility, *n, rule)?,
            _ => return Ok(false),
        }
    }
    Ok(true)
}
