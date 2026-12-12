use super::scope::{CaptureSource, Frame, Operand};
use super::{Intrinsic, Name, Reads, Result, Worklist, narrow};
use crate::{
    ast::{
        AssignmentKind, BinOp, CallArg, Constant, ImplicitCallArgOrigin, TypedArg, TypedClause,
        TypedConstant, TypedExpr as Expr, TypedPattern, TypedStatement,
    },
    strings::convert_string_escape_chars,
    type_::{ModuleValueConstructor, ValueConstructorVariant},
};
use ecow::EcoString;
use num_traits::ToPrimitive;
use src_span::SrcSpan;
use ui_bytecode::{Function, Op, Reg};

#[path = "matching.rs"]
mod matching;

pub(super) struct Emitter<'w, 'a> {
    work: &'w mut Worklist<'a>,
    reads: &'w mut Reads,
    project_model: bool,
    frame: Frame<'w, 'a>,
}

impl<'w, 'a> Emitter<'w, 'a> {
    pub(super) fn new(
        work: &'w mut Worklist<'a>,
        reads: &'w mut Reads,
        project_model: bool,
        parent: Option<&'w mut dyn CaptureSource<'a>>,
        args: &'a [TypedArg],
        span: SrcSpan,
    ) -> Result<Self> {
        Ok(Self {
            work,
            reads,
            project_model,
            frame: Frame::new(parent, args, span)?,
        })
    }

    pub(super) fn bind_model(&mut self) {
        // A discarded argument has no entry in the lexical environment.
        if let Some((_, operand)) = self.frame.locals.first_mut() {
            *operand = Operand::Model;
        }
    }

    pub(super) fn finish(self, name: String, span: SrcSpan) -> Result<(Function, Vec<Reg>)> {
        self.frame.finish(name, span)
    }

    fn emit(&mut self, span: SrcSpan, op: impl FnOnce(Reg) -> Op) -> Result<Reg> {
        let dst = self.frame.register(span)?;
        self.frame.code.push(op(dst));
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
            TypedStatement::Assignment(assignment) => {
                if matches!(assignment.kind, AssignmentKind::Assert { .. }) {
                    return Err((
                        assignment.location,
                        "Native bytecode does not support let assert.",
                    ));
                }
                let value = self.expr(&assignment.value)?;
                self.pattern(&assignment.pattern, value, &mut None)?;
                Ok(value)
            }
            TypedStatement::Assert(_) => Err((
                statement.location(),
                "Native bytecode does not support assert.",
            )),
        }
    }

    pub(super) fn return_expr(&mut self, expr: &'a Expr) -> Result<()> {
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
            } => self.case(subjects, clauses, *location, None),
            Expr::Call {
                fun,
                arguments,
                location,
                ..
            } => {
                if let Some((module, name)) = fun.module_function_name()
                    && Intrinsic::standard(module, name).is_none()
                {
                    let id = self
                        .work
                        .named(module.as_str(), name.as_str(), fun.location())?;
                    let args = self.arguments(arguments)?;
                    self.frame.code.push(Op::TailCall(id, args));
                    Ok(())
                } else {
                    let value = self.call(fun, arguments, *location)?;
                    self.return_value(Operand::Register(value), *location)
                }
            }
            _ => {
                let value = self.expr(expr)?;
                self.return_value(value, expr.location())
            }
        }
    }

    fn return_value(&mut self, value: Operand, span: SrcSpan) -> Result<()> {
        let src = self.value(value, span)?;
        self.frame.code.push(Op::Return(src));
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
            Expr::String { value, .. } => self.text(value, span)?,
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
            Expr::List { elements, tail, .. } => {
                let elements = elements
                    .iter()
                    .map(|expr| self.read(expr))
                    .collect::<Result<Vec<_>>>()?;
                let tail = tail.as_deref().map(|expr| self.read(expr)).transpose()?;
                self.emit(span, |dst| Op::List(dst, elements, tail))?
            }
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
                let mut child = Emitter::new(
                    self.work,
                    self.reads,
                    self.project_model,
                    Some(&mut self.frame),
                    arguments,
                    span,
                )?;
                child.function_body(body.iter(), span)?;
                let (function, captures) = child.finish(format!("closure@{}", span.start), span)?;
                let id = self.work.add(function, span)?;
                self.emit(span, |dst| Op::Closure(dst, id, captures))?
            }
            Expr::Call { fun, arguments, .. } => self.call(fun, arguments, span)?,
            Expr::Case {
                subjects, clauses, ..
            } => {
                let dst = self.frame.register(span)?;
                self.case(subjects, clauses, span, Some(dst))?;
                dst
            }
            _ => return Err((span, "Unsupported expression in native bytecode.")),
        };
        Ok(Operand::Register(reg))
    }

    fn value(&mut self, operand: Operand, span: SrcSpan) -> Result<Reg> {
        match operand {
            Operand::Register(reg) => Ok(reg),
            Operand::Model => {
                *self.reads = None;
                self.frame.model(span)
            }
        }
    }

    fn read(&mut self, expr: &'a Expr) -> Result<Reg> {
        let value = self.expr(expr)?;
        self.value(value, expr.location())
    }

    fn field(&mut self, record: Operand, index: impl TryInto<u16>, span: SrcSpan) -> Result<Reg> {
        let index = narrow(index, span, "Field index is too large for bytecode.")?;
        if matches!(record, Operand::Model) && (!self.frame.is_closure() || self.project_model) {
            if let Some(reads) = self.reads.as_mut() {
                let _ = reads.insert(index);
            }
            return self.frame.model_field(index, span);
        }
        let src = self.value(record, span)?;
        self.emit(span, |dst| Op::Field(dst, src, index))
    }

    fn integer(&mut self, value: Option<i64>, span: SrcSpan) -> Result<Reg> {
        let value = value.ok_or((span, "Native integers must fit in i64."))?;
        self.emit(span, |dst| Op::Int(dst, value))
    }

    fn text(&mut self, value: &EcoString, span: SrcSpan) -> Result<Reg> {
        self.emit(span, |dst| {
            Op::Text(dst, convert_string_escape_chars(value).to_string())
        })
    }

    fn arguments(&mut self, arguments: &'a [CallArg<Expr>]) -> Result<Vec<Reg>> {
        // Inference has already placed labelled arguments in declaration order.
        arguments.iter().map(|arg| self.read(&arg.value)).collect()
    }

    fn call(
        &mut self,
        fun: &'a Expr,
        arguments: &'a [CallArg<Expr>],
        span: SrcSpan,
    ) -> Result<Reg> {
        if let Some((name, arity, tag)) = record_constructor(fun) {
            return self.intrinsic(Intrinsic::record(name, tag), arity, arguments, span);
        }
        if let Some((module, name)) = fun.module_function_name() {
            if let Some((intrinsic, arity)) = Intrinsic::standard(module, name) {
                return self.intrinsic(intrinsic, arity, arguments, span);
            }
            let id = self
                .work
                .named(module.as_str(), name.as_str(), fun.location())?;
            let args = self.arguments(arguments)?;
            return self.emit(span, |dst| Op::Call(dst, id, args));
        }
        let fun = self.read(fun)?;
        let args = self.arguments(arguments)?;
        self.emit(span, |dst| Op::Apply(dst, fun, args))
    }

    fn intrinsic(
        &mut self,
        intrinsic: Intrinsic,
        arity: u16,
        args: &'a [CallArg<Expr>],
        span: SrcSpan,
    ) -> Result<Reg> {
        if usize::from(arity) != args.len() {
            return Err((span, "Native intrinsic arity does not match its call."));
        }
        let args = self.arguments(args)?;
        self.emit_intrinsic(intrinsic, args, span)
    }

    fn emit_intrinsic(
        &mut self,
        intrinsic: Intrinsic,
        args: Vec<Reg>,
        span: SrcSpan,
    ) -> Result<Reg> {
        let dst = self.frame.register(span)?;
        self.frame.code.push(intrinsic.op(dst, args, span)?);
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
            Constant::String { value, .. } => self.text(value, span),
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
            self.frame.code.push(Op::Move(dst, right));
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
            _ => return Err((span, "Unsupported binary operator in native bytecode.")),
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
