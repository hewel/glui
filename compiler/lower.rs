use super::Result;
use crate::{
    ast::{TypedArg, TypedExpr as Expr, TypedFunction, TypedStatement},
    build::Module,
    type_::{Type, collapse_links},
};
use src_span::SrcSpan;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use ui_bytecode::{Builtin, Function, Id, Op, Program, Reg, Slot};

mod emit;
mod scope;

use emit::Emitter;

pub(super) fn program<'a>(
    modules: &[&'a Module],
    entry: &'a Module,
    view: &'a TypedFunction,
    slots: &[&'a Expr],
    error_module: &mut &'a Module,
) -> Result<Program> {
    *error_module = entry;
    let [view_model] = view.arguments.as_slice() else {
        return Err((view.location, "Expected one model argument on view."));
    };
    if !view.publicity.is_public() {
        return Err((view.location, "Export a public view(model) function."));
    }
    let mut work = Worklist::new(modules);
    let (init_fn, _) = Worklist::entry::<0>(
        entry,
        "init",
        view.location,
        "Export a public init() function.",
    )?;
    let (update_fn, [update_model, update_message]) = Worklist::entry::<2>(
        entry,
        "update",
        view.location,
        "Export a public update(model, message) function.",
    )?;
    let models = [
        (&init_fn.return_type, init_fn.location),
        (&update_model.type_, update_model.location),
        (&update_fn.return_type, update_fn.location),
        (&view_model.type_, view_model.location),
    ];
    for (index, (type_, location)) in models.iter().enumerate() {
        if !models
            .iter()
            .take(index)
            .all(|(previous, _)| type_.same_as(previous))
        {
            return Err((
                *location,
                "init, update, and view must use the same model type.",
            ));
        }
    }
    let invalid_view = (
        view.location,
        "Expected view(model) to return ui.Node(message).",
    );
    let (module, name, arguments) = view
        .return_type
        .named_type_information()
        .ok_or(invalid_view)?;
    let [view_message] = arguments.as_slice() else {
        return Err(invalid_view);
    };
    if module != "ui" || name != "Node" {
        return Err(invalid_view);
    }
    if !view_message.same_as(&update_message.type_) {
        return Err((
            update_message.location,
            "The update message must match the message type in view's ui.Node.",
        ));
    }

    // Only project fields out of captures if doing so cannot evaluate a variant-specific
    // field before the matching branch gets to run.
    let project_model = match collapse_links(view_model.type_.clone()).as_ref() {
        Type::Tuple { .. } => true,
        Type::Named { module, name, .. } => {
            work.modules.get(module.as_str()).is_some_and(|module| {
                module
                    .ast
                    .definitions
                    .custom_types
                    .iter()
                    .any(|type_| type_.name == *name && type_.constructors.len() == 1)
            })
        }
        _ => false,
    };
    let init = work.named(entry.name.as_str(), "init", init_fn.location)?;
    let update = work.named(entry.name.as_str(), "update", update_fn.location)?;
    for &expr in slots {
        let _ = work.queue(Job::Slot(expr), expr.location())?;
    }
    let mut slot_entries = Vec::with_capacity(slots.len());
    while let Some((id, job)) = work.pending.pop_front() {
        let function = match job {
            Job::Named(module, name, function) => {
                *error_module = module;
                if function.external_erlang.is_some() || function.external_javascript.is_some() {
                    return Err((
                        function.location,
                        "Native bytecode cannot use external functions.",
                    ));
                }
                let mut reads = None;
                let mut emitter = Emitter::new(
                    &mut work,
                    &mut reads,
                    false,
                    None,
                    &function.arguments,
                    function.location,
                )?;
                emitter.function_body(function.body.iter(), function.location)?;
                emitter
                    .finish(format!("{}.{name}", module.name), function.location)?
                    .0
            }
            Job::Slot(expr) => {
                *error_module = entry;
                let mut reads = Some(BTreeSet::new());
                let mut emitter = Emitter::new(
                    &mut work,
                    &mut reads,
                    project_model,
                    None,
                    &view.arguments,
                    view.location,
                )?;
                emitter.bind_model();
                if slots.len() == 1
                    && view.body.len() > 1
                    && matches!(view.body.last(), Some(TypedStatement::Expression(root)) if std::ptr::eq(root, expr))
                {
                    emitter.function_body(view.body.iter(), view.location)?;
                } else {
                    emitter.return_expr(expr)?;
                }
                let (function, _) =
                    emitter.finish(format!("view$slot{}", slot_entries.len()), expr.location())?;
                slot_entries.push(Slot {
                    function: id,
                    reads: reads.map(|fields| fields.into_iter().collect()),
                });
                function
            }
        };
        let place = work.functions.get_mut(usize::from(id)).ok_or((
            view.location,
            "Invalid native bytecode function identifier.",
        ))?;
        *place = Some(function);
    }
    let functions = work
        .functions
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or((view.location, "A native bytecode function was not emitted."))?;
    Ok(Program {
        functions,
        init,
        update,
        slots: slot_entries,
    })
}

type Name<'a> = (&'a str, &'a str);
type Reads = Option<BTreeSet<u16>>;

#[derive(Clone, Copy)]
enum Job<'a> {
    Named(&'a Module, &'a str, &'a TypedFunction),
    Slot(&'a Expr),
}

struct Worklist<'a> {
    modules: BTreeMap<&'a str, &'a Module>,
    ids: BTreeMap<Name<'a>, Id>,
    pending: VecDeque<(Id, Job<'a>)>,
    functions: Vec<Option<Function>>,
}

impl<'a> Worklist<'a> {
    fn new(modules: &[&'a Module]) -> Self {
        Self {
            modules: modules
                .iter()
                .map(|&module| (module.name.as_str(), module))
                .collect(),
            ids: BTreeMap::new(),
            pending: VecDeque::new(),
            functions: Vec::new(),
        }
    }

    fn entry<const ARITY: usize>(
        module: &'a Module,
        name: &str,
        span: SrcSpan,
        error: &'static str,
    ) -> Result<(&'a TypedFunction, &'a [TypedArg; ARITY])> {
        let function = find_function(module, name).ok_or((span, error))?;
        if !function.publicity.is_public() {
            return Err((function.location, error));
        }
        let arguments = function
            .arguments
            .as_slice()
            .try_into()
            .map_err(|_| (function.location, error))?;
        Ok((function, arguments))
    }

    fn reserve(&mut self, span: SrcSpan) -> Result<Id> {
        let id = narrow(self.functions.len(), span, "Too many bytecode functions.")?;
        self.functions.push(None);
        Ok(id)
    }

    fn queue(&mut self, job: Job<'a>, span: SrcSpan) -> Result<Id> {
        let id = self.reserve(span)?;
        self.pending.push_back((id, job));
        Ok(id)
    }

    fn add(&mut self, function: Function, span: SrcSpan) -> Result<Id> {
        let id = narrow(self.functions.len(), span, "Too many bytecode functions.")?;
        self.functions.push(Some(function));
        Ok(id)
    }

    fn named(&mut self, module: &'a str, name: &'a str, span: SrcSpan) -> Result<Id> {
        let key = (module, name);
        if let Some(&id) = self.ids.get(&key) {
            return Ok(id);
        }
        let error = (
            span,
            "Cannot resolve the native function to a typed Gleam definition.",
        );
        let &module = self.modules.get(module).ok_or(error)?;
        let function = find_function(module, name).ok_or(error)?;
        let id = self.queue(Job::Named(module, name, function), span)?;
        let _ = self.ids.insert(key, id);
        Ok(id)
    }

    fn wrapper(
        &mut self,
        name: Name<'a>,
        arity: u16,
        intrinsic: Intrinsic,
        span: SrcSpan,
    ) -> Result<Id> {
        if let Some(&id) = self.ids.get(&name) {
            return Ok(id);
        }
        let registers = arity
            .checked_add(1)
            .ok_or((span, "Too many bytecode registers."))?;
        let function = Function {
            name: format!("{}.{}", name.0, name.1),
            arity,
            registers,
            code: vec![
                intrinsic.op(arity, (0..arity).collect(), span)?,
                Op::Return(arity),
            ],
        };
        let id = self.add(function, span)?;
        let _ = self.ids.insert(name, id);
        Ok(id)
    }
}

fn find_function<'a>(module: &'a Module, name: &str) -> Option<&'a TypedFunction> {
    module.ast.definitions.functions.iter().find(|function| {
        function
            .name
            .as_ref()
            .is_some_and(|(_, identifier)| identifier == name)
    })
}

#[derive(Clone, Copy)]
enum Intrinsic {
    Variant(u16),
    Bool(bool),
    Builtin(Builtin),
    IntToString,
}

impl Intrinsic {
    fn standard(module: &str, name: &str) -> Option<(Self, u16)> {
        let (builtin, arity) = match (module, name) {
            ("gleam/int", "to_string") => return Some((Self::IntToString, 1)),
            ("gleam/string", "trim") => (Builtin::Trim, 1),
            ("gleam/list", "map") => (Builtin::Map, 2),
            ("gleam/list", "filter") => (Builtin::Filter, 2),
            ("gleam/list", "reverse") => (Builtin::Reverse, 1),
            ("gleam/list", "length") => (Builtin::Length, 1),
            ("gleam/list", "fold") => (Builtin::Fold, 3),
            ("gleam/list", "any") => (Builtin::Any, 2),
            ("gleam/list", "all") => (Builtin::All, 2),
            ("gleam/list", "append") => (Builtin::Append, 2),
            ("gleam/list", "is_empty") => (Builtin::IsEmpty, 1),
            _ => return None,
        };
        Some((Self::Builtin(builtin), arity))
    }

    fn record((module, name): Name<'_>, tag: u16) -> Self {
        match (module, name) {
            ("gleam", "False") => Self::Bool(false),
            ("gleam", "True") => Self::Bool(true),
            _ => Self::Variant(tag),
        }
    }

    fn tag(self, span: SrcSpan) -> Result<u16> {
        match self {
            Self::Bool(value) => Ok(u16::from(value)),
            Self::Variant(tag) => Ok(tag),
            _ => Err((span, "Expected a native constructor tag.")),
        }
    }

    fn op(self, dst: Reg, args: Vec<Reg>, span: SrcSpan) -> Result<Op> {
        Ok(match self {
            Self::Variant(tag) => Op::MakeVariant(dst, tag, args),
            Self::Bool(value) => Op::Bool(dst, value),
            Self::Builtin(builtin) => Op::Builtin(dst, builtin, args),
            Self::IntToString => {
                let [src] = args.as_slice() else {
                    return Err((span, "Expected one integer argument."));
                };
                Op::IntToString(dst, *src)
            }
        })
    }
}

fn narrow(value: impl TryInto<u16>, span: SrcSpan, error: &'static str) -> Result<u16> {
    value.try_into().map_err(|_| (span, error))
}
