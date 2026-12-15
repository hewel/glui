use super::*;
use crate::{
    analyse::Inferred,
    ast::{Pattern, TypedClauseGuard},
};

impl<'a> Emitter<'_, 'a> {
    pub(super) fn case(
        &mut self,
        subjects: &'a [Expr],
        clauses: &'a [TypedClause],
        span: SrcSpan,
        result: CaseResult<'_, 'a>,
    ) -> Result<()> {
        let subjects = subjects
            .iter()
            .map(|subject| self.expr(subject))
            .collect::<Result<Vec<_>>>()?;
        let candidates = clauses.iter().enumerate().flat_map(|(index, clause)| {
            clause
                .patterns()
                .map(move |patterns| (index, clause, patterns))
        });
        let mut exits = Vec::new();
        let mut failures = Some(Vec::new());
        for (index, clause, patterns) in candidates {
            self.patch_failures(failures.as_deref().unwrap_or_default(), clause.location)?;
            if let Some(failures) = &mut failures {
                failures.clear();
            }
            if patterns.len() != subjects.len() {
                return Err((
                    clause.location,
                    "Native case pattern count does not match the subjects.",
                ));
            }
            self.scoped(|this| {
                for (pattern, &operand) in patterns.iter().zip(&subjects) {
                    this.pattern(pattern, operand, &mut failures)?;
                }
                if let Some(guard) = &clause.guard {
                    let src = this.guard(guard)?;
                    this.test(src, 1, guard.location(), &mut failures)?;
                }
                match result {
                    CaseResult::Select(exports) => {
                        let tag = narrow(index, clause.location, "Too many branch arms.")?;
                        let fields = exports[index]
                            .iter()
                            .map(|name| {
                                let value = this
                                    .frame
                                    .resolve(name, clause.location)?
                                    .expect("live clause binding");
                                this.value(value, clause.location)
                            })
                            .collect::<Result<Vec<_>>>()?;
                        let result =
                            this.emit(clause.location, |dst| Op::MakeVariant(dst, tag, fields))?;
                        this.frame.push(clause.location, Op::Return(result));
                    }
                    CaseResult::Assign(dst) => {
                        let value = this.read(&clause.then)?;
                        this.frame
                            .push(clause.then.location(), Op::Move(dst, value));
                    }
                    CaseResult::Return => this.return_expr(&clause.then)?,
                }
                Ok(())
            })?;
            if failures.as_ref().is_none_or(Vec::is_empty) {
                // This pattern and guard always succeed; later clauses are unreachable.
                break;
            }
            if matches!(result, CaseResult::Assign(_)) {
                exits.push(self.frame.code.len());
                self.frame.push(clause.location, Op::Jump(0));
            }
        }
        let failures = failures.unwrap_or_default();
        if !failures.is_empty() || clauses.is_empty() {
            self.patch_failures(&failures, span)?;
            self.panic(None, span, "No case clause matched")?;
        }
        if !exits.is_empty() {
            let end = self.pc(span)?;
            for jump in exits {
                self.patch_jump(jump, end, span)?;
            }
        }
        Ok(())
    }

    pub(super) fn check_tag(&mut self, src: Reg, tag: u16, span: SrcSpan) -> Result<usize> {
        let success = narrow(
            self.frame.code.len() + 1,
            span,
            "Bytecode branch target is too large.",
        )?;
        let at = self.frame.code.len();
        self.frame
            .push(span, Op::SwitchTag(src, vec![(tag, success)], None));
        Ok(at)
    }

    pub(super) fn patch_failures(&mut self, failures: &[usize], span: SrcSpan) -> Result<()> {
        if !failures.is_empty() {
            let target = self.pc(span)?;
            for &index in failures {
                let Some(Op::SwitchTag(_, _, fallback)) = self.frame.code.get_mut(index) else {
                    return Err((span, "Expected a native case branch."));
                };
                *fallback = Some(target);
            }
        }
        Ok(())
    }

    pub(super) fn test(
        &mut self,
        src: Reg,
        tag: u16,
        span: SrcSpan,
        failures: &mut Option<Vec<usize>>,
    ) -> Result<()> {
        if let Some(failures) = failures {
            failures.push(self.check_tag(src, tag, span)?);
        }
        Ok(())
    }

    // `None` means an irrefutable let pattern: Gleam already verified that it matches.
    pub(super) fn pattern(
        &mut self,
        pattern: &'a TypedPattern,
        operand: Operand,
        failures: &mut Option<Vec<usize>>,
    ) -> Result<()> {
        let span = pattern.location();
        match pattern {
            Pattern::Discard { .. } => Ok(()),
            Pattern::Variable { name, .. } => {
                self.frame.locals.push((name.as_str(), operand));
                Ok(())
            }
            Pattern::Assign { name, pattern, .. } => {
                self.pattern(pattern, operand, failures)?;
                self.frame.locals.push((name.as_str(), operand));
                Ok(())
            }
            Pattern::Constructor {
                constructor: Inferred::Known(constructor),
                arguments,
                ..
            } => {
                if failures.is_some() && !matches!(operand, Operand::Param(p) if p.projectable()) {
                    let src = self.materialize(operand, span, ModelUse::VariantMatch)?;
                    let tag = Intrinsic::record(
                        (constructor.module.as_str(), constructor.name.as_str()),
                        constructor.constructor_index,
                    )
                    .tag(span)?;
                    self.test(src, tag, span, failures)?;
                }
                // Labelled fields, including generated spread discards, are in declaration order.
                for (index, arg) in arguments.iter().enumerate() {
                    self.pattern_field(&arg.value, operand, index, failures)?;
                }
                Ok(())
            }
            Pattern::Tuple { elements, .. } => {
                for (index, pattern) in elements.iter().enumerate() {
                    self.pattern_field(pattern, operand, index, failures)?;
                }
                Ok(())
            }
            Pattern::List { elements, tail, .. } => {
                let mut list = operand;
                for (index, head) in elements.iter().enumerate() {
                    // A list test depends on shape, not on a fixed model field.
                    let src = self.materialize(list, span, ModelUse::Pattern)?;
                    self.test(src, 1, head.location(), failures)?;
                    self.pattern_field(head, Operand::Register(src), 0, failures)?;
                    if index + 1 != elements.len()
                        || tail.is_none()
                        || tail
                            .as_ref()
                            .is_some_and(|t| !matches!(t.pattern, Pattern::Discard { .. }))
                    {
                        list = Operand::Register(self.emit(span, |dst| Op::Field(dst, src, 1))?);
                    }
                }
                if let Some(tail) = tail {
                    self.pattern(&tail.pattern, list, failures)?;
                } else if failures.is_some() {
                    let src = self.materialize(list, span, ModelUse::Pattern)?;
                    self.test(src, 0, span, failures)?;
                }
                Ok(())
            }
            Pattern::Int { int_value, .. } => {
                if failures.is_some() {
                    let expected = self.integer(int_value.to_i64(), span)?;
                    self.literal_pattern(operand, expected, span, failures)?;
                }
                Ok(())
            }
            Pattern::String { value, .. } => {
                if failures.is_some() {
                    let expected = self.text(value, span)?;
                    self.literal_pattern(operand, expected, span, failures)?;
                }
                Ok(())
            }
            Pattern::Float { float_value, .. } => {
                if failures.is_some() {
                    let expected = self.float(float_value.value(), span)?;
                    self.literal_pattern(operand, expected, span, failures)?;
                }
                Ok(())
            }
            Pattern::StringPrefix {
                left_side_string,
                left_side_assignment,
                right_side_assignment,
                ..
            } => {
                let prefix = convert_string_escape_chars(left_side_string);
                let name = right_side_assignment.assigned_name();
                if failures.is_some() || name.is_some() {
                    let subject = self.materialize(operand, span, ModelUse::Pattern)?;
                    let result = self.emit(span, |dst| {
                        Op::StripPrefix(dst, subject, prefix.to_string())
                    })?;
                    self.test(result, 1, span, failures)?;
                    if let Some(name) = name {
                        let value = self.field(Operand::Register(result), 0, span)?;
                        self.frame.locals.push((name, Operand::Register(value)));
                    }
                }
                if let Some(alias) = left_side_assignment {
                    let value = self.emit(span, |dst| Op::Text(dst, prefix.to_string()))?;
                    self.frame
                        .locals
                        .push((alias.name.as_str(), Operand::Register(value)));
                }
                Ok(())
            }
            Pattern::BitArray { segments, .. } => {
                self.bit_pattern(segments, operand, span, failures)
            }
            _ => Err((span, "Unsupported pattern in native bytecode.")),
        }
    }

    fn pattern_field(
        &mut self,
        pattern: &'a TypedPattern,
        src: Operand,
        index: usize,
        failures: &mut Option<Vec<usize>>,
    ) -> Result<()> {
        if !matches!(pattern, Pattern::Discard { .. }) {
            let field = if let Operand::Param(param) = src
                && param.projectable()
            {
                Operand::ParamField(
                    param,
                    narrow(
                        index,
                        pattern.location(),
                        "Field index is too large for bytecode.",
                    )?,
                )
            } else {
                Operand::Register(self.field(src, index, pattern.location())?)
            };
            self.pattern(pattern, field, failures)?;
        }
        Ok(())
    }

    pub(super) fn literal_pattern(
        &mut self,
        operand: Operand,
        expected: Reg,
        span: SrcSpan,
        failures: &mut Option<Vec<usize>>,
    ) -> Result<()> {
        let src = self.materialize(operand, span, ModelUse::Pattern)?;
        let matches = self.emit(span, |dst| Op::Eq(dst, src, expected))?;
        self.test(matches, 1, span, failures)
    }

    fn guard(&mut self, guard: &'a TypedClauseGuard) -> Result<Reg> {
        let span = guard.location();
        match guard {
            TypedClauseGuard::Block { value, .. } => self.guard(value),
            TypedClauseGuard::BinaryOperator {
                operator,
                left,
                right,
                ..
            } => self.binary(
                *operator,
                span,
                |this| this.guard(left),
                |this| this.guard(right),
            ),
            TypedClauseGuard::Not { expression, .. } => {
                let src = self.guard(expression)?;
                self.emit(span, |dst| Op::Not(dst, src))
            }
            TypedClauseGuard::Var { .. } => {
                let value = self.guard_container(guard)?;
                self.value(value, span)
            }
            TypedClauseGuard::TupleIndex { tuple, index, .. } => {
                let operand = self.guard_container(tuple)?;
                self.field(operand, *index, span)
            }
            TypedClauseGuard::FieldAccess {
                container,
                index: Some(index),
                ..
            } => {
                let operand = self.guard_container(container)?;
                self.field(operand, *index, span)
            }
            TypedClauseGuard::ModuleSelect { literal, .. }
            | TypedClauseGuard::Constant(literal) => self.constant(literal, span),
            _ => Err((span, "Unsupported case guard in native bytecode.")),
        }
    }

    fn guard_container(&mut self, guard: &'a TypedClauseGuard) -> Result<Operand> {
        match guard {
            TypedClauseGuard::Block { value, .. } => self.guard_container(value),
            TypedClauseGuard::Var { name, .. } => {
                let span = guard.location();
                self.frame
                    .resolve(name.as_str(), span)?
                    .ok_or((span, "Unbound variable in native case guard."))
            }
            _ => self.guard(guard).map(Operand::Register),
        }
    }
}
