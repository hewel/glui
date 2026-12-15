use super::{
    Result,
    report::{ModelUse, Report},
    view::{Binding, ScopeEnv, Task},
};
use crate::{
    ast::{TypedArg, TypedFunction},
    build::Module,
};
use glui_bytecode::{Builtin, Function, Id, Native, Op, Program, Reg, Slot, SlotKind};
use src_span::SrcSpan;
use std::collections::{BTreeMap, VecDeque};

mod contract;
mod emit;
mod opt;
mod registers;
mod scope;
mod summaries;
#[cfg(test)]
mod tests;

use contract::{Contract, Projection};
use emit::Emitter;
use summaries::Reads;

pub(super) fn program<'a>(
    modules: &[&'a Module],
    entry: &'a Module,
    view: &'a TypedFunction,
    tasks: &[Task<'a>],
    error_module: &mut &'a Module,
    report: Option<&mut Report<'a>>,
) -> Result<Program> {
    *error_module = entry;
    let mut work = Worklist::new(modules);
    contract::verify_ui(&work, view.location)?;
    let contract = Contract::check(&work, entry, view)?;
    let init = work.named(entry.name.as_str(), "init", contract.init.location)?;
    let update = work.named(entry.name.as_str(), "update", contract.update.location)?;
    let subscriptions = contract
        .subscriptions
        .map(|function| work.named(entry.name.as_str(), "subscriptions", function.location))
        .transpose()?;
    let (functions, slots) = emit_jobs(
        work,
        view,
        tasks,
        contract.project_model,
        error_module,
        report,
    )?;
    let mut program = Program {
        functions,
        init,
        update,
        slots,
        subscriptions,
        effects: contract.effects,
        model_schema: contract.model_schema,
    };
    opt::program(&mut program);
    Ok(program)
}

fn emit_jobs<'a>(
    mut work: Worklist<'a>,
    view: &'a TypedFunction,
    tasks: &[Task<'a>],
    project_model: Projection,
    error_module: &mut &'a Module,
    report: Option<&mut Report<'a>>,
) -> Result<(Vec<Function>, Vec<Slot>)> {
    for (index, task) in tasks.iter().enumerate() {
        *error_module = task.slot.module;
        let _ = work.queue(Job::Slot(index), task.slot.expr.location())?;
    }
    let mut slot_entries = Vec::with_capacity(tasks.len());
    while let Some((id, job)) = work.pending.pop_front() {
        let function = match job {
            Job::Named(module, name, function) => {
                *error_module = module;
                if function.body_start.is_none() {
                    return Err((
                        function.location,
                        "Native functions need a Gleam body or a supported intrinsic.",
                    ));
                }
                let mut reads = Reads::default();
                let mut emitter = Emitter::new(
                    &mut work,
                    &mut reads,
                    None,
                    module,
                    &function.arguments,
                    function.location,
                )?;
                emitter.named(function)?;
                emitter
                    .finish(format!("{}.{name}", module.name), function.location)?
                    .0
            }
            Job::Slot(index) => {
                debug_assert_eq!(index, slot_entries.len());
                let task = &tasks[index];
                let scoped = &task.slot;
                *error_module = scoped.module;
                let mut reads = Reads::default();
                let mut emitter = Emitter::new(
                    &mut work,
                    &mut reads,
                    None,
                    scoped.module,
                    &view.arguments,
                    view.location,
                )?;
                emitter.task(task, project_model, error_module)?;
                let (function, _) =
                    emitter.finish(format!("view$slot{index}"), scoped.expr.location())?;
                if project_model == Projection::Total
                    && matches!(task.kind, super::view::TaskKind::Fragment(_))
                {
                    reads.singleton_callbacks(&function, scoped.expr);
                }
                slot_entries.push((id, reads));
                function
            }
        };
        let place = work.functions.get_mut(usize::from(id)).ok_or((
            view.location,
            "Invalid native bytecode function identifier.",
        ))?;
        *place = Some(function);
    }
    let mut functions = work
        .functions
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or((view.location, "A native bytecode function was not emitted."))?;
    if project_model == Projection::Total {
        summaries::singleton_rows(&functions, &mut slot_entries, tasks);
    }
    let slots = summaries::resolve(&mut functions, slot_entries, tasks, report);
    Ok((functions, slots))
}

type Name<'a> = (&'a str, &'a str);

#[derive(Clone, Copy)]
enum Job<'a> {
    Named(&'a Module, &'a str, &'a TypedFunction),
    Slot(usize),
}

struct Worklist<'a> {
    modules: BTreeMap<&'a str, &'a Module>,
    ids: BTreeMap<Name<'a>, Id>,
    pending: VecDeque<(Id, Job<'a>)>,
    int_key: Option<Id>,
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
            int_key: None,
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

    // Capture the key function once, not the item or renderer. Closure
    // captures precede explicit arguments in the VM's register layout.
    fn int_key(&mut self, span: SrcSpan) -> Result<Id> {
        if let Some(id) = self.int_key {
            return Ok(id);
        }
        let id = self.add(
            Function {
                name: "glui.$int_key".into(),
                arity: 2,
                registers: 4,
                code: vec![
                    Op::Apply(2, 0, vec![1]),
                    Op::IntToString(3, 2),
                    Op::Return(3),
                ],
                locations: Vec::new(),
            },
            span,
        )?;
        self.int_key = Some(id);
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
            locations: self
                .modules
                .get(name.0)
                .and_then(|module| {
                    let span = find_function(module, name.1)?.location;
                    Some((0, source_location(module, source_line(module, span))))
                })
                .into_iter()
                .collect(),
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
pub(super) enum Intrinsic {
    Variant(u16),
    Bool(bool),
    Builtin(Builtin),
    Native(Native),
    IntToString,
}

impl Intrinsic {
    pub(super) fn standard(module: &str, name: &str) -> Option<(Self, u16)> {
        if let Some(native) = Native::lookup(module, name) {
            return Some((Self::Native(native), native.arity().try_into().ok()?));
        }
        Some(match (module, name) {
            ("gleam/int", "to_string") => (Self::IntToString, 1),
            ("gleam/int", "compare") => (Self::Builtin(Builtin::IntCompare), 2),
            ("gleam/list", "reverse") => (Self::Builtin(Builtin::Reverse), 1),
            ("gleam/list", "length") => (Self::Builtin(Builtin::Length), 1),
            ("gleam/list", "append") => (Self::Builtin(Builtin::Append), 2),
            ("gleam/list", "is_empty") => (Self::Builtin(Builtin::IsEmpty), 1),
            ("gleam/list", "map") => (Self::Builtin(Builtin::Map), 2),
            ("gleam/list", "filter") => (Self::Builtin(Builtin::Filter), 2),
            ("gleam/list", "fold") => (Self::Builtin(Builtin::Fold), 3),
            ("gleam/list", "any") => (Self::Builtin(Builtin::Any), 2),
            ("gleam/list", "all") => (Self::Builtin(Builtin::All), 2),
            ("gleam/list", "sort") => (Self::Builtin(Builtin::Sort), 2),
            _ => return None,
        })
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
            Self::Native(native) => Op::Native(dst, native, args),
            Self::IntToString => {
                let [src] = args.as_slice() else {
                    return Err((span, "Expected one integer argument."));
                };
                Op::IntToString(dst, *src)
            }
        })
    }
}

fn source_line(module: &Module, span: SrcSpan) -> u32 {
    module.ast.type_info.line_numbers.line_number(span.start)
}

fn source_location(module: &Module, line: u32) -> String {
    // input_path can be in the compiler's ephemeral staged project.
    format!("{}.gleam:{line}", module.name)
}

fn narrow(value: impl TryInto<u16>, span: SrcSpan, error: &'static str) -> Result<u16> {
    value.try_into().map_err(|_| (span, error))
}
