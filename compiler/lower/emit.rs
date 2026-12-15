use super::contract::{Projection, projection};
use super::scope::{CaptureSource, Frame, Operand, Parameter};
use super::{Binding, Intrinsic, ModelUse, Name, Reads, Result, ScopeEnv, Task, Worklist, narrow};
use crate::{
    ast::{
        AssignmentKind, BinOp, CallArg, Constant, ImplicitCallArgOrigin, TypedArg, TypedClause,
        TypedConstant, TypedExpr as Expr, TypedPattern, TypedStatement,
    },
    build::Module,
    strings::convert_string_escape_chars,
    type_::{ModuleValueConstructor, ValueConstructorVariant},
};
use ecow::EcoString;
use glui_bytecode::{Binary, Function, Id, Op, Reg};
use num_traits::ToPrimitive;
use src_span::SrcSpan;

#[path = "bits.rs"]
mod bits;
#[path = "matching.rs"]
mod matching;

enum CaseResult<'s, 'a> {
    Assign(Reg),
    Return,
    Select(&'s [Vec<&'a str>]),
}

pub(super) struct Emitter<'w, 'a> {
    work: &'w mut Worklist<'a>,
    reads: &'w mut Reads<'a>,
    frame: Frame<'w, 'a>,
}

impl<'w, 'a> Emitter<'w, 'a> {
    pub(super) fn new(
        work: &'w mut Worklist<'a>,
        reads: &'w mut Reads<'a>,
        parent: Option<&'w mut dyn CaptureSource<'a>>,
        source: &'a Module,
        args: &'a [TypedArg],
        span: SrcSpan,
    ) -> Result<Self> {
        Ok(Self {
            work,
            reads,
            frame: Frame::new(parent, source, args, span)?,
        })
    }

    pub(super) fn named(&mut self, function: &'a super::TypedFunction) -> Result<()> {
        for (_, operand) in &mut self.frame.locals {
            if let Operand::Register(reg) = *operand
                && projection(self.work, &function.arguments[usize::from(reg)].type_)
                    == Projection::Total
            {
                *operand = Operand::Param(Parameter::Named(reg));
            }
        }
        self.function_body(function.body.iter(), function.location)
    }

    pub(super) fn task(
        &mut self,
        task: &Task<'a>,
        project: Projection,
        error_module: &mut &'a Module,
    ) -> Result<()> {
        // A discarded argument has no entry in the lexical environment.
        if let Some((_, operand)) = self.frame.locals.first_mut() {
            *operand = Operand::Param(Parameter::Model(project));
        }
        let slot = &task.slot;
        self.frame
            .reserve_inputs(slot.inputs.len(), slot.expr.location())?;
        // Unlike the model, an input may be any variant. Treat it as a normal
        // register: matching must test its tag and it contributes no model reads.
        use super::super::view::{Local, input_key};
        use glui_bytecode::SlotInput;
        let input = |source| {
            let index = slot
                .inputs
                .binary_search_by_key(&input_key(&source), input_key)
                .unwrap();
            Operand::Register(1 + index as Reg)
        };
        match &slot.env {
            ScopeEnv::Body(body) => self.function_body(body.iter(), slot.expr.location()),
            ScopeEnv::NamedRow => {
                let span = slot.expr.location();
                let (module, name) = super::super::view::callee(slot.expr).unwrap();
                let id = self.work.named(module, name, span)?;
                // Register zero is the model, followed by the sole row input.
                self.frame.push(span, Op::TailCall(id, vec![1]));
                Ok(())
            }
            ScopeEnv::ScopedExpr(frames) => {
                for (index, frame) in frames.iter().enumerate() {
                    if index != 0 {
                        // All RHSs see the same caller, including closure captures.
                        let mut locals = Vec::with_capacity(frame.arguments.len());
                        for &(name, value, derived) in &frame.arguments {
                            let operand = match derived {
                                Some(id) => input(SlotInput::Derived(id)),
                                None => self.expr(value)?,
                            };
                            locals.push((name, operand));
                        }
                        self.frame.locals = locals;
                    }
                    *error_module = frame.module;
                    self.frame.set_source(frame.module);
                    for local in &frame.bindings {
                        let binding = match local {
                            Local::Let(binding) => binding,
                            &Local::Param {
                                name, owner, index, ..
                            } => {
                                self.frame
                                    .locals
                                    .push((name, input(SlotInput::Param { owner, index })));
                                continue;
                            }
                        };
                        if let Some(source) = binding.input {
                            let value = input(SlotInput::Derived(source.slot));
                            if let Some(name) = source.projected {
                                self.frame.locals.push((name, value));
                            } else {
                                self.pattern(&binding.assignment.pattern, value, &mut None)?;
                            }
                        } else {
                            let _ = self.assignment(binding)?;
                        }
                    }
                }
                *error_module = slot.module;
                self.frame.set_source(slot.module);
                use super::super::view::Output;
                use glui_bytecode::abi::{Attribute, TUPLE};
                let span = slot.expr.location();
                let (tag, fields) = match &slot.output {
                    Output::Value => return self.return_expr(slot.expr),
                    Output::StyleRun(items) => {
                        let list = self.list(items, None, span)?;
                        return self.return_value(Operand::Register(list), span);
                    }
                    Output::KeyedList { key, int_key } => {
                        let items = self.read(slot.expr)?;
                        let keys = self.keys(items, key, *int_key)?;
                        (TUPLE, vec![items, keys])
                    }
                    Output::Select(exports) => {
                        let Expr::Case {
                            subjects, clauses, ..
                        } = slot.expr
                        else {
                            unreachable!()
                        };
                        return self.case(subjects, clauses, span, CaseResult::Select(exports));
                    }
                    Output::Projection(pattern, name) => {
                        let value = self.expr(slot.expr)?;
                        self.pattern(pattern, value, &mut None)?;
                        let component = self
                            .frame
                            .resolve(name, span)?
                            .expect("live pattern binding");
                        return self.return_value(component, span);
                    }
                    Output::Flag => {
                        let flag = self.read(slot.expr)?;
                        let branch = self.check_tag(flag, 1, span)?;
                        let yes = self.emit(span, |dst| Op::Text(dst, "true".into()))?;
                        self.frame.push(span, Op::Return(yes));
                        self.patch_failures(&[branch], span)?;
                        let no = self.emit(span, |dst| Op::Text(dst, "false".into()))?;
                        self.frame.push(span, Op::Return(no));
                        return Ok(());
                    }
                    Output::Attribute(value) => (
                        Attribute::Attribute as u16,
                        vec![self.read(slot.expr)?, self.read(value)?],
                    ),
                    Output::Handler(capture, callback) => (
                        TUPLE,
                        vec![
                            self.read(slot.expr)?,
                            self.read(capture)?,
                            self.read(callback)?,
                        ],
                    ),
                };
                let result = self.emit(span, |dst| Op::MakeVariant(dst, tag, fields))?;
                self.return_value(Operand::Register(result), span)
            }
        }
    }

    fn keys(&mut self, items: Reg, key: &'a Expr, int_key: bool) -> Result<Reg> {
        let span = key.location();
        let callback = if super::super::view::identity(key) {
            if !int_key {
                return Ok(items);
            }
            let id =
                self.work
                    .wrapper(("gleam/int", "to_string"), 1, Intrinsic::IntToString, span)?;
            self.emit(span, |dst| Op::Closure(dst, id, Vec::new()))?
        } else {
            let callback = self.read(key)?;
            if int_key {
                let id = self.work.int_key(span)?;
                self.emit(span, |dst| Op::Closure(dst, id, vec![callback]))?
            } else {
                callback
            }
        };
        self.emit(span, |dst| {
            Op::Builtin(dst, glui_bytecode::Builtin::Map, vec![items, callback])
        })
    }

    pub(super) fn finish(self, name: String, span: SrcSpan) -> Result<(Function, Vec<Reg>)> {
        self.frame.finish(name, span)
    }

    fn emit(&mut self, span: SrcSpan, op: impl FnOnce(Reg) -> Op) -> Result<Reg> {
        let dst = self.frame.register(span)?;
        self.frame.push(span, op(dst));
        Ok(dst)
    }

    fn pc(&self, span: SrcSpan) -> Result<u16> {
        narrow(
            self.frame.code.len(),
            span,
            "Bytecode branch target is too large.",
        )
    }

    fn scoped<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let scope = self.frame.locals.len();
        let result = f(self);
        self.frame.locals.truncate(scope);
        result
    }

    pub(super) fn function_body(
        &mut self,
        body: impl Iterator<Item = &'a TypedStatement>,
        span: SrcSpan,
    ) -> Result<()> {
        self.body(body, span, |this, statement| match statement {
            TypedStatement::Expression(expr) => this.return_expr(expr),
            TypedStatement::Use(use_) => this.return_expr(&use_.call),
            _ => {
                let value = this.statement(statement)?;
                this.return_value(value, statement.location())
            }
        })
    }

    fn body<T>(
        &mut self,
        body: impl Iterator<Item = &'a TypedStatement>,
        span: SrcSpan,
        end: impl FnOnce(&mut Self, &'a TypedStatement) -> Result<T>,
    ) -> Result<T> {
        self.scoped(|this| {
            let mut body = body.peekable();
            while let Some(statement) = body.next() {
                if body.peek().is_none() {
                    return end(this, statement);
                }
                let _ = this.statement(statement)?;
            }
            Err((span, "Expected a Gleam function or block body."))
        })
    }

    fn statement(&mut self, statement: &'a TypedStatement) -> Result<Operand> {
        match statement {
            TypedStatement::Expression(expr) => self.expr(expr),
            TypedStatement::Use(use_) => self.expr(&use_.call),
            TypedStatement::Assignment(assignment) => self.assignment(&Binding {
                module: self.frame.source(),
                assignment,
                input: None,
            }),
            TypedStatement::Assert(assert) => {
                let value = self.read(&assert.value)?;
                let test = self.check_tag(value, 1, assert.location)?;
                self.assertion_failure(
                    &[test],
                    assert.message.as_ref(),
                    assert.location,
                    "assert expression evaluated to False",
                )?;
                self.emit(assert.location, |dst| Op::MakeVariant(dst, 0, Vec::new()))
                    .map(Operand::Register)
            }
        }
    }

    fn assignment(&mut self, binding: &Binding<'a>) -> Result<Operand> {
        let assignment = binding.assignment;
        let value = self.expr(&assignment.value)?;
        if let AssignmentKind::Assert { message, .. } = &assignment.kind {
            let scope = self.frame.locals.len();
            let mut failures = Some(Vec::new());
            self.pattern(&assignment.pattern, value, &mut failures)?;
            let failures = failures.unwrap_or_default();
            if !failures.is_empty() {
                // The assertion message is typed outside of the pattern's scope.
                let bindings = if message.is_some() {
                    self.frame.locals.split_off(scope)
                } else {
                    Vec::new()
                };
                self.assertion_failure(
                    &failures,
                    message.as_ref(),
                    binding.id().span,
                    "let assert pattern did not match",
                )?;
                self.frame.locals.extend(bindings);
            }
        } else {
            self.pattern(&assignment.pattern, value, &mut None)?;
        }
        Ok(value)
    }

    fn return_expr(&mut self, expr: &'a Expr) -> Result<()> {
        match expr {
            Expr::Block {
                statements,
                location,
            } => self.function_body(statements.iter(), *location),
            Expr::Pipeline { .. } => self.pipeline(expr, Self::return_expr),
            Expr::Case {
                subjects,
                clauses,
                location,
                ..
            } => self.case(subjects, clauses, *location, CaseResult::Return),
            Expr::Call {
                fun,
                arguments,
                location,
                ..
            } => {
                if let Some((module, name)) = fun.module_function_name() {
                    if Intrinsic::standard(module, name).is_none() {
                        let id = self
                            .work
                            .named(module.as_str(), name.as_str(), fun.location())?;
                        let args = self.arguments(fun, arguments, Some(id))?;
                        self.frame.push(*location, Op::TailCall(id, args));
                        return Ok(());
                    }
                } else if record_constructor(fun).is_none() {
                    let callee = self.read(fun)?;
                    let args = self.arguments(fun, arguments, None)?;
                    self.frame.push(*location, Op::TailApply(callee, args));
                    return Ok(());
                }
                let value = self.call(fun, arguments, *location)?;
                self.return_value(Operand::Register(value), *location)
            }
            Expr::Panic {
                message, location, ..
            } => self.panic(message.as_deref(), *location, "panic"),
            Expr::Todo {
                message, location, ..
            } => self.panic(message.as_deref(), *location, "todo"),
            _ => {
                let value = self.expr(expr)?;
                self.return_value(value, expr.location())
            }
        }
    }

    fn return_value(&mut self, value: Operand, span: SrcSpan) -> Result<()> {
        let src = self.value(value, span)?;
        self.frame.push(span, Op::Return(src));
        Ok(())
    }

    fn panic(&mut self, message: Option<&'a Expr>, span: SrcSpan, default: &str) -> Result<()> {
        let op = match message {
            Some(message) => Op::PanicValue(self.read(message)?),
            None => Op::Panic(default.to_owned()),
        };
        self.frame.push(span, op);
        Ok(())
    }

    fn assertion_failure(
        &mut self,
        failures: &[usize],
        message: Option<&'a Expr>,
        span: SrcSpan,
        default: &str,
    ) -> Result<()> {
        if failures.is_empty() {
            return Ok(());
        }
        let success = self.frame.code.len();
        self.frame.push(span, Op::Jump(0));
        self.patch_failures(failures, span)?;
        self.panic(message, span, default)?;
        self.patch_jump(success, self.pc(span)?, span)
    }

    fn patch_jump(&mut self, index: usize, target: u16, span: SrcSpan) -> Result<()> {
        let Some(Op::Jump(at)) = self.frame.code.get_mut(index) else {
            return Err((span, "Expected a native bytecode jump."));
        };
        *at = target;
        Ok(())
    }

    fn pipeline<T>(
        &mut self,
        expr: &'a Expr,
        end: impl FnOnce(&mut Self, &'a Expr) -> Result<T>,
    ) -> Result<T> {
        let Expr::Pipeline {
            first_value,
            assignments,
            finally,
            ..
        } = expr
        else {
            return Err((expr.location(), "Expected a typed pipeline."));
        };
        self.scoped(|this| {
            for assignment in std::iter::once(first_value)
                .chain(assignments.iter().map(|(assignment, _)| assignment))
            {
                let value = this.expr(&assignment.value)?;
                this.frame.locals.push((assignment.name.as_str(), value));
            }
            end(this, finally)
        })
    }

    fn list(&mut self, items: &'a [Expr], tail: Option<&'a Expr>, span: SrcSpan) -> Result<Reg> {
        let items = items
            .iter()
            .map(|e| self.read(e))
            .collect::<Result<Vec<_>>>()?;
        let tail = tail.map(|expr| self.read(expr)).transpose()?;
        self.emit(span, |dst| Op::List(dst, items, tail))
    }

    fn expr(&mut self, expr: &'a Expr) -> Result<Operand> {
        let span = expr.location();
        let reg = match expr {
            Expr::Var {
                constructor, name, ..
            } => return self.reference(&constructor.variant, name.as_str(), span),
            Expr::ModuleSelect {
                module_name,
                constructor,
                ..
            } => match constructor {
                ModuleValueConstructor::Record {
                    name,
                    arity,
                    variant_index,
                    ..
                } => self.record(
                    (module_name.as_str(), name.as_str()),
                    *arity,
                    *variant_index,
                    span,
                )?,
                ModuleValueConstructor::Fn { module, name, .. } => {
                    self.function_ref((module.as_str(), name.as_str()), span)?
                }
                ModuleValueConstructor::Constant { literal, .. } => self.constant(literal, span)?,
            },
            Expr::Int { int_value, .. } => self.integer(int_value.to_i64(), span)?,
            Expr::Float { float_value, .. } => self.float(float_value.value(), span)?,
            Expr::String { value, .. } => self.text(value, span)?,
            Expr::BitArray { segments, .. } => self.bit_array(segments, span, Self::read)?,
            Expr::Block { statements, .. } => {
                return self.body(statements.iter(), span, Self::statement);
            }
            Expr::Pipeline { .. } => return self.pipeline(expr, Self::expr),
            Expr::RecordAccess { record, index, .. }
            | Expr::PositionalAccess { record, index, .. }
            | Expr::TupleIndex {
                tuple: record,
                index,
                ..
            } => {
                let record = self.expr(record)?;
                self.field(record, *index, span)?
            }
            Expr::Tuple { elements, .. } => {
                let fields = elements
                    .iter()
                    .map(|expr| self.read(expr))
                    .collect::<Result<Vec<_>>>()?;
                self.emit(span, |dst| Op::MakeVariant(dst, 0, fields))?
            }
            Expr::List { elements, tail, .. } => self.list(elements, tail.as_deref(), span)?,
            Expr::RecordUpdate {
                updated_record,
                constructor,
                arguments,
                ..
            } => self.record_update(updated_record, constructor, arguments, span)?,
            Expr::BinOp {
                operator,
                left,
                right,
                ..
            } => self.binary(
                *operator,
                span,
                |this| this.read(left),
                |this| this.read(right),
            )?,
            Expr::NegateBool { value, .. } => {
                let value = self.read(value)?;
                self.emit(span, |dst| Op::Not(dst, value))?
            }
            Expr::NegateInt { value, .. } => {
                if let Expr::Int { int_value, .. } = value.as_ref() {
                    self.integer(
                        int_value
                            .to_i128()
                            .and_then(i128::checked_neg)
                            .and_then(|value| i64::try_from(value).ok()),
                        span,
                    )?
                } else {
                    let value = self.read(value)?;
                    let zero = self.emit(span, |dst| Op::Int(dst, 0))?;
                    self.emit(span, |dst| Op::Sub(dst, zero, value))?
                }
            }
            Expr::Fn {
                arguments, body, ..
            } => {
                let source = self.frame.source();
                let mut child = Emitter::new(
                    self.work,
                    self.reads,
                    Some(&mut self.frame),
                    source,
                    arguments,
                    span,
                )?;
                child.function_body(body.iter(), span)?;
                let name = format!("{}.$lambda@{}", source.name, span.start);
                let (function, captures) = child.finish(name, span)?;
                let id = self.work.add(function, span)?;
                self.emit(span, |dst| Op::Closure(dst, id, captures))?
            }
            Expr::Call { fun, arguments, .. } => self.call(fun, arguments, span)?,
            Expr::Case {
                subjects, clauses, ..
            } => {
                let dst = self.frame.register(span)?;
                self.case(subjects, clauses, span, CaseResult::Assign(dst))?;
                dst
            }
            Expr::Panic { .. } | Expr::Todo { .. } => {
                self.return_expr(expr)?;
                // There is no value on this path. Reserve a register for
                // structurally valid, unreachable instructions after the panic.
                self.frame.register(span)?
            }
            _ => return Err((span, "Unsupported expression in native bytecode.")),
        };
        Ok(Operand::Register(reg))
    }

    fn value(&mut self, operand: Operand, span: SrcSpan) -> Result<Reg> {
        self.materialize(operand, span, ModelUse::Value)
    }

    fn materialize(
        &mut self,
        operand: Operand,
        span: SrcSpan,
        reason: ModelUse<'a>,
    ) -> Result<Reg> {
        match operand {
            Operand::Register(reg) => Ok(reg),
            Operand::ParamField(param, index) => self.field(Operand::Param(param), index, span),
            Operand::Param(param) => {
                if let Parameter::Model(_) = param {
                    // Nested closures share this state. Keep the first loss of precision.
                    let _ = self
                        .reads
                        .whole
                        .get_or_insert((reason, self.frame.source(), span));
                }
                self.frame.parameter(param.reg(), None, span)
            }
        }
    }

    fn read(&mut self, expr: &'a Expr) -> Result<Reg> {
        let value = self.expr(expr)?;
        self.value(value, expr.location())
    }

    fn field(&mut self, record: Operand, index: impl TryInto<u16>, span: SrcSpan) -> Result<Reg> {
        let index = narrow(index, span, "Field index is too large for bytecode.")?;
        if let Operand::Param(param) = record
            && (!self.frame.is_closure() || param.projectable())
        {
            if matches!(param, Parameter::Model(_)) && self.reads.whole.is_none() {
                let _ = self.reads.fields.insert(index);
            }
            return self.frame.parameter(param.reg(), Some(index), span);
        }
        let src = self.materialize(record, span, ModelUse::VariantMatch)?;
        self.emit(span, |dst| Op::Field(dst, src, index))
    }

    fn integer(&mut self, value: Option<i64>, span: SrcSpan) -> Result<Reg> {
        let value = value.ok_or((span, "Native integers must fit in i64."))?;
        self.emit(span, |dst| Op::Int(dst, value))
    }

    fn float(&mut self, value: f64, span: SrcSpan) -> Result<Reg> {
        self.emit(span, |dst| Op::Float(dst, value))
    }

    fn text(&mut self, value: &EcoString, span: SrcSpan) -> Result<Reg> {
        self.emit(span, |dst| {
            Op::Text(dst, convert_string_escape_chars(value).to_string())
        })
    }

    fn arguments(
        &mut self,
        fun: &'a Expr,
        arguments: &'a [CallArg<Expr>],
        direct: Option<Id>,
    ) -> Result<Vec<Reg>> {
        // Inference has already placed labelled arguments in declaration order.
        arguments
            .iter()
            .enumerate()
            .map(|(index, arg)| {
                let operand = self.expr(&arg.value)?;
                let span = arg.value.location();
                // Inside a lambda, passing the model captures it even if the
                // callee only projects fields. Never narrow that capture.
                if let (Operand::Param(Parameter::Model(Projection::Total)), Some(id)) =
                    (operand, direct)
                    && !self.frame.is_closure()
                    && self.reads.whole.is_none()
                {
                    self.reads.calls.push((
                        id,
                        index,
                        (ModelUse::Arg(fun), self.frame.source(), span),
                    ));
                    return Ok(0);
                }
                self.materialize(operand, span, ModelUse::Arg(fun))
            })
            .collect()
    }

    fn call(
        &mut self,
        fun: &'a Expr,
        arguments: &'a [CallArg<Expr>],
        span: SrcSpan,
    ) -> Result<Reg> {
        if let Some((name, arity, tag)) = record_constructor(fun) {
            return self.intrinsic(fun, Intrinsic::record(name, tag), arity, arguments, span);
        }
        if let Some((module, name)) = fun.module_function_name() {
            if let Some((intrinsic, arity)) = Intrinsic::standard(module, name) {
                return self.intrinsic(fun, intrinsic, arity, arguments, span);
            }
            let id = self
                .work
                .named(module.as_str(), name.as_str(), fun.location())?;
            let args = self.arguments(fun, arguments, Some(id))?;
            return self.emit(span, |dst| Op::Call(dst, id, args));
        }
        let callee = self.read(fun)?;
        let args = self.arguments(fun, arguments, None)?;
        self.emit(span, |dst| Op::Apply(dst, callee, args))
    }

    fn intrinsic(
        &mut self,
        fun: &'a Expr,
        intrinsic: Intrinsic,
        arity: u16,
        args: &'a [CallArg<Expr>],
        span: SrcSpan,
    ) -> Result<Reg> {
        if usize::from(arity) != args.len() {
            return Err((span, "Native intrinsic arity does not match its call."));
        }
        let args = self.arguments(fun, args, None)?;
        self.emit_intrinsic(intrinsic, args, span)
    }

    fn emit_intrinsic(
        &mut self,
        intrinsic: Intrinsic,
        args: Vec<Reg>,
        span: SrcSpan,
    ) -> Result<Reg> {
        let dst = self.frame.register(span)?;
        self.frame.push(span, intrinsic.op(dst, args, span)?);
        Ok(dst)
    }

    fn reference(
        &mut self,
        constructor: &'a ValueConstructorVariant,
        binding: &'a str,
        span: SrcSpan,
    ) -> Result<Operand> {
        let reg = match constructor {
            ValueConstructorVariant::LocalVariable { .. } => {
                return self
                    .frame
                    .resolve(binding, span)?
                    .ok_or((span, "Unbound variable in native bytecode."));
            }
            ValueConstructorVariant::ModuleFn { module, name, .. } => {
                self.function_ref((module.as_str(), name.as_str()), span)?
            }
            ValueConstructorVariant::Record {
                module,
                name,
                arity,
                variant_index,
                ..
            } => self.record(
                (module.as_str(), name.as_str()),
                *arity,
                *variant_index,
                span,
            )?,
            ValueConstructorVariant::ModuleConstant { literal, .. } => {
                self.constant(literal, span)?
            }
        };
        Ok(Operand::Register(reg))
    }

    fn function_ref(&mut self, name: Name<'a>, span: SrcSpan) -> Result<Reg> {
        let id = match Intrinsic::standard(name.0, name.1) {
            Some((intrinsic, arity)) => self.work.wrapper(name, arity, intrinsic, span)?,
            None => self.work.named(name.0, name.1, span)?,
        };
        self.emit(span, |dst| Op::Closure(dst, id, Vec::new()))
    }

    fn record(&mut self, name: Name<'a>, arity: u16, tag: u16, span: SrcSpan) -> Result<Reg> {
        let intrinsic = Intrinsic::record(name, tag);
        if arity == 0 {
            self.emit_intrinsic(intrinsic, Vec::new(), span)
        } else {
            let id = self.work.wrapper(name, arity, intrinsic, span)?;
            self.emit(span, |dst| Op::Closure(dst, id, Vec::new()))
        }
    }

    fn record_update(
        &mut self,
        record: &'a Expr,
        constructor: &'a Expr,
        arguments: &'a [CallArg<Expr>],
        span: SrcSpan,
    ) -> Result<Reg> {
        let Some((name, arity, tag)) = record_constructor(constructor) else {
            return Err((span, "Expected a constructor in a native record update."));
        };
        if arguments.len() != usize::from(arity) {
            return Err((
                span,
                "Native record update does not supply all constructor fields.",
            ));
        }
        let record = self.expr(record)?;
        let mut fields = Vec::with_capacity(arguments.len());
        for argument in arguments {
            let field = if argument.implicit == Some(ImplicitCallArgOrigin::RecordUpdate) {
                match &argument.value {
                    Expr::RecordAccess { index, .. } | Expr::PositionalAccess { index, .. } => {
                        self.field(record, *index, argument.location)?
                    }
                    _ => {
                        return Err((
                            argument.location,
                            "Expected a field access for a spread record field.",
                        ));
                    }
                }
            } else {
                self.read(&argument.value)?
            };
            fields.push(field);
        }
        let intrinsic = Intrinsic::record(name, tag);
        self.emit_intrinsic(intrinsic, fields, span)
    }

    fn constant(&mut self, constant: &'a TypedConstant, span: SrcSpan) -> Result<Reg> {
        match constant {
            Constant::Int { int_value, .. } => self.integer(int_value.to_i64(), span),
            Constant::Float { float_value, .. } => self.float(float_value.value(), span),
            Constant::String { value, .. } => self.text(value, span),
            Constant::BitArray { segments, .. } => {
                self.bit_array(segments, span, |this, literal| this.constant(literal, span))
            }
            Constant::Tuple { elements, .. } => {
                let fields = elements
                    .iter()
                    .map(|constant| self.constant(constant, span))
                    .collect::<Result<Vec<_>>>()?;
                self.emit(span, |dst| Op::MakeVariant(dst, 0, fields))
            }
            Constant::List { elements, tail, .. } => {
                let elements = elements
                    .iter()
                    .map(|constant| self.constant(constant, span))
                    .collect::<Result<Vec<_>>>()?;
                let tail = tail
                    .as_deref()
                    .map(|c| self.constant(c, span))
                    .transpose()?;
                self.emit(span, |dst| Op::List(dst, elements, tail))
            }
            Constant::BinaryOperator {
                operator,
                left,
                right,
                ..
            } => self.binary(
                *operator,
                span,
                |this| this.constant(left, span),
                |this| this.constant(right, span),
            ),
            Constant::Var {
                name,
                constructor: Some(constructor),
                ..
            } => {
                let value = self.reference(&constructor.variant, name.as_str(), span)?;
                self.value(value, span)
            }
            Constant::Record {
                record_constructor: Some(constructor),
                arguments,
                ..
            } => {
                let ValueConstructorVariant::Record {
                    name,
                    module,
                    arity,
                    variant_index,
                    ..
                } = &constructor.variant
                else {
                    return Err((span, "Expected a native constant constructor."));
                };
                let name = (module.as_str(), name.as_str());
                if let Some(arguments) = arguments {
                    let fields = arguments
                        .iter()
                        .map(|arg| self.constant(&arg.value, span))
                        .collect::<Result<Vec<_>>>()?;
                    let intrinsic = Intrinsic::record(name, *variant_index);
                    self.emit_intrinsic(intrinsic, fields, span)
                } else {
                    self.record(name, *arity, *variant_index, span)
                }
            }
            _ => Err((span, "Unsupported constant in native bytecode.")),
        }
    }

    fn binary(
        &mut self,
        operator: BinOp,
        span: SrcSpan,
        left: impl FnOnce(&mut Self) -> Result<Reg>,
        right: impl FnOnce(&mut Self) -> Result<Reg>,
    ) -> Result<Reg> {
        let left = left(self)?;
        if matches!(operator, BinOp::And | BinOp::Or) {
            let dst = self.emit(span, |dst| Op::Move(dst, left))?;
            let test = self.check_tag(left, u16::from(operator == BinOp::And), span)?;
            let right = right(self)?;
            self.frame.push(span, Op::Move(dst, right));
            self.patch_failures(&[test], span)?;
            return Ok(dst);
        }
        let (op, swap, negate): (fn(Reg, Reg, Reg) -> Op, bool, bool) = match operator {
            BinOp::AddInt => (Op::Add, false, false),
            BinOp::SubInt => (Op::Sub, false, false),
            BinOp::MultInt => (Op::Mul, false, false),
            BinOp::Concatenate => (Op::Concat, false, false),
            BinOp::Eq => (Op::Eq, false, false),
            BinOp::NotEq => (Op::Eq, false, true),
            BinOp::LtInt => (Op::Lt, false, false),
            BinOp::LtEqInt => (Op::Le, false, false),
            BinOp::GtInt => (Op::Lt, true, false),
            BinOp::GtEqInt => (Op::Le, true, false),
            BinOp::DivInt => (|dst, a, b| Op::Binary(dst, Binary::Div, a, b), false, false),
            BinOp::RemainderInt => (|dst, a, b| Op::Binary(dst, Binary::Rem, a, b), false, false),
            BinOp::AddFloat => (
                |dst, a, b| Op::Binary(dst, Binary::FAdd, a, b),
                false,
                false,
            ),
            BinOp::SubFloat => (
                |dst, a, b| Op::Binary(dst, Binary::FSub, a, b),
                false,
                false,
            ),
            BinOp::MultFloat => (
                |dst, a, b| Op::Binary(dst, Binary::FMul, a, b),
                false,
                false,
            ),
            BinOp::DivFloat => (
                |dst, a, b| Op::Binary(dst, Binary::FDiv, a, b),
                false,
                false,
            ),
            BinOp::LtFloat => (|dst, a, b| Op::Binary(dst, Binary::FLt, a, b), false, false),
            BinOp::LtEqFloat => (|dst, a, b| Op::Binary(dst, Binary::FLe, a, b), false, false),
            BinOp::GtFloat => (|dst, a, b| Op::Binary(dst, Binary::FLt, a, b), true, false),
            BinOp::GtEqFloat => (|dst, a, b| Op::Binary(dst, Binary::FLe, a, b), true, false),
            BinOp::And | BinOp::Or => unreachable!("logical operators already lowered"),
        };
        let right = right(self)?;
        let (left, right) = if swap { (right, left) } else { (left, right) };
        let value = self.emit(span, |dst| op(dst, left, right))?;
        if negate {
            self.emit(span, |dst| Op::Not(dst, value))
        } else {
            Ok(value)
        }
    }
}

fn record_constructor(expr: &Expr) -> Option<(Name<'_>, u16, u16)> {
    match expr {
        Expr::Var { constructor, .. } => match &constructor.variant {
            ValueConstructorVariant::Record {
                module,
                name,
                arity,
                variant_index,
                ..
            } => Some(((module.as_str(), name.as_str()), *arity, *variant_index)),
            _ => None,
        },
        Expr::ModuleSelect {
            module_name,
            constructor:
                ModuleValueConstructor::Record {
                    name,
                    arity,
                    variant_index,
                    ..
                },
            ..
        } => Some((
            (module_name.as_str(), name.as_str()),
            *arity,
            *variant_index,
        )),
        _ => None,
    }
}
