use super::{Result, narrow, source_line, source_location};
use crate::{ast::TypedArg, build::Module};
use src_span::SrcSpan;
use ui_bytecode::{BitSize, Function, Op, Reg};

#[derive(Clone, Copy)]
pub(super) enum Operand {
    Register(Reg),
    // Carry model aliases without treating them as whole-model reads. Closures can
    // capture an individual field, not a stale model containing unrelated fields.
    Model,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CaptureKey<'a> {
    Local(&'a str),
    Model,
    ModelField(u16),
}

struct Capture<'a> {
    key: CaptureKey<'a>,
    source: Reg,
}

pub(super) trait CaptureSource<'a> {
    fn resolve(&mut self, name: &'a str, span: SrcSpan) -> Result<Option<Operand>>;
    fn model(&mut self, span: SrcSpan) -> Result<Reg>;
    fn model_field(&mut self, field: u16, span: SrcSpan) -> Result<Reg>;
}

pub(super) struct Frame<'p, 'a> {
    parent: Option<&'p mut dyn CaptureSource<'a>>,
    captures: Vec<Capture<'a>>,
    pub(super) locals: Vec<(&'a str, Operand)>,
    pub(super) code: Vec<Op>,
    source: &'a Module,
    locations: Vec<(u16, u32)>,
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

    pub(super) fn source(&self) -> &'a Module {
        self.source
    }

    pub(super) fn push(&mut self, span: SrcSpan, op: Op) {
        let line = source_line(self.source, span);
        if self
            .locations
            .last()
            .is_none_or(|&(_, previous)| previous != line)
            && let Ok(pc) = self.code.len().try_into()
        {
            self.locations.push((pc, line));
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
                .map(|(pc, line)| (pc, source_location(self.source, line)))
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
            model_or_missing => Ok(model_or_missing),
        }
    }

    fn model(&mut self, span: SrcSpan) -> Result<Reg> {
        let key = CaptureKey::Model;
        if let Some(reg) = self.capture(key) {
            return Ok(reg);
        }
        let Some(parent) = &mut self.parent else {
            return Ok(0);
        };
        let source = parent.model(span)?;
        self.add_capture(key, source, span)
    }

    fn model_field(&mut self, field: u16, span: SrcSpan) -> Result<Reg> {
        let key = CaptureKey::ModelField(field);
        if let Some(reg) = self.capture(key) {
            return Ok(reg);
        }
        if let Some(parent) = &mut self.parent {
            let source = parent.model_field(field, span)?;
            return self.add_capture(key, source, span);
        }
        let reg = self.register(span)?;
        self.push(span, Op::Field(reg, 0, field));
        Ok(reg)
    }
}

fn capture_reg(index: usize) -> Reg {
    Reg::MAX - 1 - index as u16
}

fn remap(op: &mut Op, f: impl Fn(Reg) -> Reg) {
    let reg = |r: &mut Reg| *r = f(*r);
    let regs = |rs: &mut [Reg]| rs.iter_mut().for_each(reg);
    match op {
        Op::Int(dst, _)
        | Op::Float(dst, _)
        | Op::Bool(dst, _)
        | Op::Text(dst, _)
        | Op::SwitchTag(dst, _, _)
        | Op::Return(dst)
        | Op::PanicValue(dst) => reg(dst),
        Op::Move(dst, src)
        | Op::Field(dst, src, _)
        | Op::Not(dst, src)
        | Op::IntToString(dst, src)
        | Op::StripPrefix(dst, src, _) => {
            reg(dst);
            reg(src);
        }
        Op::Add(dst, left, right)
        | Op::Sub(dst, left, right)
        | Op::Mul(dst, left, right)
        | Op::Concat(dst, left, right)
        | Op::Eq(dst, left, right)
        | Op::Lt(dst, left, right)
        | Op::Le(dst, left, right)
        | Op::Binary(dst, _, left, right) => {
            reg(dst);
            reg(left);
            reg(right);
        }
        Op::Call(dst, _, args)
        | Op::Builtin(dst, _, args)
        | Op::Native(dst, _, args)
        | Op::MakeVariant(dst, _, args)
        | Op::Closure(dst, _, args) => {
            reg(dst);
            regs(args);
        }
        Op::List(dst, elements, tail) => {
            reg(dst);
            regs(elements);
            if let Some(tail) = tail {
                reg(tail);
            }
        }
        Op::Apply(dst, callee, args) => {
            reg(dst);
            reg(callee);
            regs(args);
        }
        Op::TailCall(_, args) => regs(args),
        Op::TailApply(callee, args) => {
            reg(callee);
            regs(args);
        }
        Op::BitArray(dst, segments) => {
            reg(dst);
            for segment in segments {
                reg(&mut segment.value);
                if let BitSize::Dynamic(size, _) = &mut segment.spec.size {
                    reg(size);
                }
            }
        }
        Op::BitTake(dst, src, spec) => {
            reg(dst);
            reg(src);
            if let BitSize::Dynamic(size, _) = &mut spec.size {
                reg(size);
            }
        }
        Op::Jump(_) | Op::Panic(_) => {}
    }
}
