use super::{Projection, Result, narrow, registers::remap, source_line, source_location};
use crate::{ast::TypedArg, build::Module};
use glui_bytecode::{Function, Op, Reg};
use src_span::SrcSpan;

// Only root frame arguments have stable identities across nested lambdas.
#[derive(Clone, Copy)]
pub(super) enum Parameter {
    Model(Projection),
    Named(Reg),
}

impl Parameter {
    pub(super) fn reg(self) -> Reg {
        match self {
            Self::Model(_) => 0,
            Self::Named(reg) => reg,
        }
    }

    pub(super) fn projectable(self) -> bool {
        matches!(self, Self::Named(_) | Self::Model(Projection::Total))
    }
}

#[derive(Clone, Copy)]
pub(super) enum Operand {
    Register(Reg),
    Param(Parameter),
    // Defer destructured fields so unused siblings are never captured.
    ParamField(Parameter, u16),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CaptureKey<'a> {
    Local(&'a str),
    Param(Reg, Option<u16>),
}

struct Capture<'a> {
    key: CaptureKey<'a>,
    source: Reg,
}

pub(super) trait CaptureSource<'a> {
    fn resolve(&mut self, name: &'a str, span: SrcSpan) -> Result<Option<Operand>>;
    fn parameter(&mut self, reg: Reg, field: Option<u16>, span: SrcSpan) -> Result<Reg>;
}

pub(super) struct Frame<'p, 'a> {
    parent: Option<&'p mut dyn CaptureSource<'a>>,
    captures: Vec<Capture<'a>>,
    pub(super) locals: Vec<(&'a str, Operand)>,
    pub(super) code: Vec<Op>,
    source: &'a Module,
    locations: Vec<(u16, &'a Module, u32)>,
    arity: u16,
    registers: u16,
}

impl<'p, 'a> Frame<'p, 'a> {
    pub(super) fn new(
        parent: Option<&'p mut dyn CaptureSource<'a>>,
        source: &'a Module,
        args: &'a [TypedArg],
        span: SrcSpan,
    ) -> Result<Self> {
        let arity = narrow(args.len(), span, "Too many bytecode function arguments.")?;
        let locals = args
            .iter()
            .zip(0..arity)
            .filter_map(|(arg, reg)| {
                Some((arg.get_variable_name()?.as_str(), Operand::Register(reg)))
            })
            .collect();
        Ok(Self {
            parent,
            captures: Vec::new(),
            locals,
            code: Vec::new(),
            source,
            locations: Vec::new(),
            arity,
            registers: arity,
        })
    }

    pub(super) fn reserve_inputs(&mut self, count: usize, span: SrcSpan) -> Result<()> {
        debug_assert_eq!(self.registers, self.arity);
        self.arity = narrow(
            usize::from(self.arity) + count,
            span,
            "Too many slot arguments.",
        )?;
        self.registers = self.arity;
        Ok(())
    }

    pub(super) fn source(&self) -> &'a Module {
        self.source
    }

    pub(super) fn set_source(&mut self, source: &'a Module) {
        self.source = source;
    }

    pub(super) fn push(&mut self, span: SrcSpan, op: Op) {
        let line = source_line(self.source, span);
        if self.locations.last().is_none_or(|&(_, module, previous)| {
            previous != line || !std::ptr::eq(module, self.source)
        }) && let Ok(pc) = self.code.len().try_into()
        {
            self.locations.push((pc, self.source, line));
        }
        self.code.push(op);
    }

    pub(super) fn is_closure(&self) -> bool {
        self.parent.is_some()
    }

    pub(super) fn register(&mut self, span: SrcSpan) -> Result<Reg> {
        let reg = self.registers;
        self.ensure_register(span)?;
        self.registers += 1;
        Ok(reg)
    }

    fn ensure_register(&self, span: SrcSpan) -> Result<()> {
        if usize::from(self.registers) + self.captures.len() >= usize::from(Reg::MAX) {
            return Err((span, "Too many bytecode registers."));
        }
        Ok(())
    }

    fn capture(&self, key: CaptureKey<'a>) -> Option<Reg> {
        self.captures
            .iter()
            .position(|capture| capture.key == key)
            .map(capture_reg)
    }

    fn add_capture(&mut self, key: CaptureKey<'a>, source: Reg, span: SrcSpan) -> Result<Reg> {
        self.ensure_register(span)?;
        let reg = capture_reg(self.captures.len());
        self.captures.push(Capture { key, source });
        Ok(reg)
    }

    pub(super) fn finish(mut self, name: String, span: SrcSpan) -> Result<(Function, Vec<Reg>)> {
        if self.code.len() > usize::from(u16::MAX) + 1 {
            return Err((
                span,
                "Native function contains too many bytecode instructions.",
            ));
        }
        let count = self.captures.len() as u16;
        if count != 0 {
            // Captures are discovered while emitting the body. Give them temporary
            // registers at the high end, then move the capture segment before args.
            let first_capture = Reg::MAX - count;
            for op in &mut self.code {
                remap(op, |reg| {
                    if reg >= first_capture {
                        Reg::MAX - 1 - reg
                    } else {
                        count + reg
                    }
                });
            }
        }
        let function = Function {
            name,
            arity: self.arity + count,
            registers: self.registers + count,
            code: self.code,
            locations: self
                .locations
                .into_iter()
                .map(|(pc, module, line)| (pc, source_location(module, line)))
                .collect(),
        };
        Ok((
            function,
            self.captures
                .into_iter()
                .map(|capture| capture.source)
                .collect(),
        ))
    }
}

impl<'a> CaptureSource<'a> for Frame<'_, 'a> {
    fn resolve(&mut self, name: &'a str, span: SrcSpan) -> Result<Option<Operand>> {
        if let Some((_, operand)) = self.locals.iter().rev().find(|(local, _)| *local == name) {
            return Ok(Some(*operand));
        }
        let key = CaptureKey::Local(name);
        if let Some(reg) = self.capture(key) {
            return Ok(Some(Operand::Register(reg)));
        }
        let Some(parent) = &mut self.parent else {
            return Ok(None);
        };
        match parent.resolve(name, span)? {
            Some(Operand::Register(source)) => self
                .add_capture(key, source, span)
                .map(Operand::Register)
                .map(Some),
            deferred => Ok(deferred),
        }
    }

    fn parameter(&mut self, reg: Reg, field: Option<u16>, span: SrcSpan) -> Result<Reg> {
        let key = CaptureKey::Param(reg, field);
        if let Some(capture) = self.capture(key) {
            return Ok(capture);
        }
        if let Some(parent) = &mut self.parent {
            let source = parent.parameter(reg, field, span)?;
            return self.add_capture(key, source, span);
        }
        // Emit at the current closure creation site, not across sibling branches.
        let Some(index) = field else {
            return Ok(reg);
        };
        let dst = self.register(span)?;
        self.push(span, Op::Field(dst, reg, index));
        Ok(dst)
    }
}

fn capture_reg(index: usize) -> Reg {
    Reg::MAX - 1 - index as u16
}
