use super::{
    Result,
    bytecode::{Function, Id, Op, Program, Reg, Slot},
};
use crate::{
    analyse::Inferred,
    ast::{
        BinOp, CallArg, Pattern, TypedArg, TypedClause, TypedExpr as Expr, TypedFunction,
        TypedPattern, TypedStatement,
    },
    strings::convert_string_escape_chars,
    type_::{ModuleValueConstructor, ValueConstructor, ValueConstructorVariant},
};
use num_traits::ToPrimitive;
use src_span::SrcSpan;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn program(
    functions: &[TypedFunction],
    view: &TypedFunction,
    slots: &[&Expr],
) -> Result<Program> {
    let [view_model] = view.arguments.as_slice() else {
        return Err((view.location, "Expected one model argument on view."));
    };
    let mut work = Worklist {
        definitions: functions
            .iter()
            .filter_map(|function| Some((function.name.as_ref()?.1.as_str(), function)))
            .collect(),
        ids: BTreeMap::new(),
        pending: Vec::new(),
    };
    let (init_fn, _) =
        work.entry::<0>("init", view.location, "Export a public init() function.")?;
    let (update_fn, [update_model, update_message]) = work.entry::<2>(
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

    let init = work.require("init", init_fn)?;
    let update = work.require("update", update_fn)?;
    for &slot in slots {
        let _ = work.push(Pending::Slot(slot), slot.location())?;
    }

    // IDs are assigned when queued, before lowering any callees, including recursive ones.
    let mut functions = Vec::with_capacity(work.pending.len());
    let mut slot_entries = Vec::with_capacity(slots.len());
    while let Some(&pending) = work.pending.get(functions.len()) {
        let function = match pending {
            Pending::Function(name, function) => {
                if function.external_erlang.is_some() || function.external_javascript.is_some() {
                    return Err((
                        function.location,
                        "Native bytecode cannot use external functions.",
                    ));
                }
                let mut emitter = Emitter::new(&mut work, &function.arguments, function.location)?;
                let value = emitter.body(function.body.iter(), function.location)?;
                emitter.finish(name.to_owned(), value)
            }
            Pending::Slot(expr) => {
                let id = narrow(
                    functions.len(),
                    expr.location(),
                    "Too many bytecode functions.",
                )?;
                let mut emitter = Emitter::new(&mut work, &view.arguments, view.location)?;
                emitter.reads = Some(BTreeSet::new());
                let value = emitter.expr(expr)?;
                slot_entries.push(Slot {
                    function: id,
                    reads: emitter
                        .reads
                        .take()
                        .map(|fields| fields.into_iter().collect()),
                });
                emitter.finish(format!("view$slot{}", slot_entries.len() - 1), value)
            }
        };
        functions.push(function);
    }
    Ok(Program {
        functions,
        init,
        update,
        slots: slot_entries,
    })
}

#[derive(Clone, Copy)]
enum Pending<'a> {
    Function(&'a str, &'a TypedFunction),
    Slot(&'a Expr),
}

struct Worklist<'a> {
    definitions: BTreeMap<&'a str, &'a TypedFunction>,
    ids: BTreeMap<&'a str, Id>,
    pending: Vec<Pending<'a>>,
}

impl<'a> Worklist<'a> {
    fn entry<const ARITY: usize>(
        &self,
        name: &str,
        location: SrcSpan,
        error: &'static str,
    ) -> Result<(&'a TypedFunction, &'a [TypedArg; ARITY])> {
        let function = self
            .definitions
            .get(name)
            .copied()
            .ok_or((location, error))?;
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

    fn push(&mut self, pending: Pending<'a>, location: SrcSpan) -> Result<Id> {
        let id = narrow(self.pending.len(), location, "Too many bytecode functions.")?;
        self.pending.push(pending);
        Ok(id)
    }

    fn require(&mut self, name: &'a str, function: &'a TypedFunction) -> Result<Id> {
        if let Some(&id) = self.ids.get(name) {
            return Ok(id);
        }
        let id = self.push(Pending::Function(name, function), function.location)?;
        let _ = self.ids.insert(name, id);
        Ok(id)
    }
}

struct Emitter<'w, 'a> {
    work: &'w mut Worklist<'a>,
    locals: Vec<(&'a str, Reg)>,
    arity: u16,
    registers: u16,
    code: Vec<Op>,
    // Tracked only for slots. Once register 0 is read as a whole, fields no longer suffice.
    reads: Option<BTreeSet<u16>>,
}

impl<'w, 'a> Emitter<'w, 'a> {
    fn new(work: &'w mut Worklist<'a>, args: &'a [TypedArg], location: SrcSpan) -> Result<Self> {
        let arity = narrow(
            args.len(),
            location,
            "Too many bytecode function arguments.",
        )?;
        let locals = args
            .iter()
            .zip(0..arity)
            .filter_map(|(arg, reg)| Some((arg.get_variable_name()?.as_str(), reg)))
            .collect();
        Ok(Self {
            work,
            locals,
            arity,
            registers: arity,
            code: Vec::new(),
            reads: None,
        })
    }

    fn finish(mut self, name: String, value: Reg) -> Function {
        self.code.push(Op::Return(value));
        Function {
            name,
            arity: self.arity,
            registers: self.registers,
            code: self.code,
        }
    }

    fn register(&mut self, location: SrcSpan) -> Result<Reg> {
        let reg = self.registers;
        self.registers = reg
            .checked_add(1)
            .ok_or((location, "Too many bytecode registers."))?;
        Ok(reg)
    }

    fn emit(&mut self, location: SrcSpan, op: impl FnOnce(Reg) -> Op) -> Result<Reg> {
        let dst = self.register(location)?;
        self.code.push(op(dst));
        Ok(dst)
    }

    fn body(
        &mut self,
        statements: impl IntoIterator<Item = &'a TypedStatement>,
        location: SrcSpan,
    ) -> Result<Reg> {
        let mut value = None;
        for statement in statements {
            let TypedStatement::Expression(expr) = statement else {
                return Err((
                    statement.location(),
                    "Native bytecode supports only expression statements.",
                ));
            };
            value = Some(self.expr(expr)?);
        }
        value.ok_or((location, "Expected a Gleam function body."))
    }

    fn local(&self, name: &str) -> Option<Reg> {
        self.locals
            .iter()
            .rev()
            .find_map(|&(local, reg)| (local == name).then_some(reg))
    }

    fn expr(&mut self, expr: &'a Expr) -> Result<Reg> {
        let span = expr.location();
        match expr {
            Expr::Var {
                name,
                constructor:
                    ValueConstructor {
                        variant: ValueConstructorVariant::LocalVariable { .. },
                        ..
                    },
                ..
            } => {
                let reg = self
                    .local(name.as_str())
                    .ok_or((span, "Unbound variable in native bytecode."))?;
                if reg == 0 {
                    self.reads = None;
                }
                Ok(reg)
            }
            Expr::Int { int_value, .. } => {
                let value = int_value
                    .to_i64()
                    .ok_or((span, "Native integers must fit in i64."))?;
                self.emit(span, |dst| Op::Int(dst, value))
            }
            Expr::String { value, .. } => self.emit(span, |dst| {
                Op::Text(dst, convert_string_escape_chars(value).to_string())
            }),
            Expr::RecordAccess { record, index, .. } => {
                let index = narrow(
                    *index,
                    span,
                    "Record field index is too large for bytecode.",
                )?;
                let model_access = matches!(record.as_ref(), Expr::Var { name, constructor: ValueConstructor { variant: ValueConstructorVariant::LocalVariable { .. }, .. }, .. } if self.local(name.as_str()) == Some(0));
                let src = if model_access && let Some(reads) = &mut self.reads {
                    let _ = reads.insert(index);
                    0
                } else {
                    self.expr(record)?
                };
                self.emit(span, |dst| Op::Field(dst, src, index))
            }
            Expr::BinOp {
                operator,
                left,
                right,
                ..
            } => {
                let op: fn(Reg, Reg, Reg) -> Op = match operator {
                    BinOp::AddInt => Op::Add,
                    BinOp::SubInt => Op::Sub,
                    BinOp::MultInt => Op::Mul,
                    BinOp::Concatenate => Op::Concat,
                    _ => return Err((span, "Native bytecode supports only +, -, *, and <>.")),
                };
                let left = self.expr(left)?;
                let right = self.expr(right)?;
                self.emit(span, |dst| op(dst, left, right))
            }
            Expr::NegateInt { value, .. } => {
                if let Expr::Int { int_value, .. } = value.as_ref() {
                    let value = int_value
                        .to_i128()
                        .and_then(i128::checked_neg)
                        .and_then(|value| i64::try_from(value).ok())
                        .ok_or((span, "Native integers must fit in i64."))?;
                    self.emit(span, |dst| Op::Int(dst, value))
                } else {
                    let value = self.expr(value)?;
                    let zero = self.emit(span, |dst| Op::Int(dst, 0))?;
                    self.emit(span, |dst| Op::Sub(dst, zero, value))
                }
            }
            Expr::Call { fun, arguments, .. } => self.call(fun, arguments, span),
            Expr::Case {
                subjects, clauses, ..
            } => self.case(subjects, clauses, span),
            Expr::Block { statements, .. } => self.body(statements.iter(), span),
            _ => match record_constructor(expr) {
                Some((tag, 0)) => self.emit(span, |dst| Op::MakeVariant(dst, tag, Vec::new())),
                _ => Err((span, "Unsupported expression in native bytecode.")),
            },
        }
    }

    fn call(
        &mut self,
        fun: &'a Expr,
        arguments: &'a [CallArg<Expr>],
        span: SrcSpan,
    ) -> Result<Reg> {
        if let Some((tag, arity)) = record_constructor(fun) {
            if arguments.len() != usize::from(arity) {
                return Err((span, "Constructor arity does not match its bytecode call."));
            }
            let fields = self.arguments(arguments)?;
            return self.emit(span, |dst| Op::MakeVariant(dst, tag, fields));
        }
        if matches!(fun, Expr::ModuleSelect { .. })
            && fun
                .module_function_name()
                .is_some_and(|(module, name)| module == "gleam/int" && name == "to_string")
            && let [argument] = arguments
        {
            let value = self.expr(&argument.value)?;
            return self.emit(span, |dst| Op::IntToString(dst, value));
        }
        // The analyser registers all local functions before inference, shadowing unqualified
        // imports. Use the source binding name as well as the resolved declaration, so an
        // imported alias cannot be mistaken for a local definition of its original name.
        if let Expr::Var {
            name: binding,
            constructor:
                ValueConstructor {
                    variant: ValueConstructorVariant::ModuleFn { name, location, .. },
                    ..
                },
            ..
        } = fun
            && binding == name
            && let Some(&function) = self.work.definitions.get(binding.as_str())
            && function.location == *location
        {
            let id = self.work.require(binding.as_str(), function)?;
            let args = self.arguments(arguments)?;
            return self.emit(span, |dst| Op::Call(dst, id, args));
        }
        Err((
            fun.location(),
            "Native bytecode calls must target a local function, a constructor, or gleam/int.to_string.",
        ))
    }

    fn arguments(&mut self, arguments: &'a [CallArg<Expr>]) -> Result<Vec<Reg>> {
        // The typed AST has already placed labelled arguments in declaration order.
        arguments.iter().map(|arg| self.expr(&arg.value)).collect()
    }

    fn case(
        &mut self,
        subjects: &'a [Expr],
        clauses: &'a [TypedClause],
        span: SrcSpan,
    ) -> Result<Reg> {
        let [subject] = subjects else {
            return Err((span, "Native bytecode requires exactly one case subject."));
        };
        let subject = self.expr(subject)?;
        if let [clause] = clauses
            && matches!(case_pattern(clause)?, Pattern::Discard { .. })
        {
            return self.expr(&clause.then);
        }
        let dst = self.register(span)?;
        let dispatch = self.code.len();
        self.code.push(Op::SwitchTag(subject, Vec::new(), None));
        let mut tags = Vec::new();
        let mut fallback = None;
        let mut jumps = Vec::new();
        for (index, clause) in clauses.iter().enumerate() {
            let pattern = case_pattern(clause)?;
            let target = narrow(
                self.code.len(),
                clause.location,
                "Bytecode case target is too large.",
            )?;
            let scope = self.locals.len();
            match pattern {
                Pattern::Constructor {
                    constructor: Inferred::Known(constructor),
                    arguments,
                    ..
                } => {
                    if fallback.is_none() {
                        tags.push((constructor.constructor_index, target));
                    }
                    for (index, argument) in arguments.iter().enumerate() {
                        match &argument.value {
                            Pattern::Discard { .. } => {}
                            Pattern::Variable { name, location, .. } => {
                                let field = narrow(
                                    index,
                                    *location,
                                    "Pattern field index is too large for bytecode.",
                                )?;
                                let value =
                                    self.emit(*location, |dst| Op::Field(dst, subject, field))?;
                                self.locals.push((name.as_str(), value));
                            }
                            pattern => {
                                return Err((
                                    pattern.location(),
                                    "Constructor patterns may only bind or discard payload fields.",
                                ));
                            }
                        }
                    }
                }
                Pattern::Discard { .. } => {
                    let _ = fallback.get_or_insert(target);
                }
                _ => {
                    return Err((
                        pattern.location(),
                        "Native bytecode cases require constructor patterns or a wildcard.",
                    ));
                }
            }
            let value = self.expr(&clause.then)?;
            self.locals.truncate(scope);
            self.code.push(Op::Move(dst, value));
            if index + 1 < clauses.len() {
                jumps.push(self.code.len());
                self.code.push(Op::Jump(0));
            }
        }
        let branch = match (tags.is_empty(), fallback) {
            (true, Some(target)) => Op::Jump(target),
            (true, None) => return Err((span, "Expected at least one case clause.")),
            (false, _) => Op::SwitchTag(subject, tags, fallback),
        };
        *self
            .code
            .get_mut(dispatch)
            .expect("reserved the case dispatch") = branch;
        if !jumps.is_empty() {
            let end = narrow(self.code.len(), span, "Bytecode case exit is too large.")?;
            for jump in jumps {
                *self
                    .code
                    .get_mut(jump)
                    .expect("reserved the case exit jump") = Op::Jump(end);
            }
        }
        Ok(dst)
    }
}

fn case_pattern(clause: &TypedClause) -> Result<&TypedPattern> {
    if let [pattern] = clause.pattern.as_slice()
        && clause.guard.is_none()
        && clause.alternative_patterns.is_empty()
    {
        Ok(pattern)
    } else {
        Err((
            clause.location,
            "Native bytecode cases do not support guards or alternative patterns.",
        ))
    }
}

fn record_constructor(expr: &Expr) -> Option<(u16, u16)> {
    match expr {
        Expr::Var {
            constructor:
                ValueConstructor {
                    variant:
                        ValueConstructorVariant::Record {
                            variant_index,
                            arity,
                            ..
                        },
                    ..
                },
            ..
        }
        | Expr::ModuleSelect {
            constructor:
                ModuleValueConstructor::Record {
                    variant_index,
                    arity,
                    ..
                },
            ..
        } => Some((*variant_index, *arity)),
        _ => None,
    }
}

fn narrow(value: impl TryInto<u16>, location: SrcSpan, error: &'static str) -> Result<u16> {
    value.try_into().map_err(|_| (location, error))
}
