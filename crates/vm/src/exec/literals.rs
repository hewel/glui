use super::{Closure, Sequence, Value, binary};
use glui_bytecode::{Function, Id, Op, Program, Reg};
use std::{collections::HashMap, num::NonZeroU16, rc::Rc};

// Additional preparation is optional. Limit both retained aggregate storage
// and speculative evaluation, independently of the verifier's program limits.
const FOLD_WORK_LIMIT: usize = 32 * 1024;
const AGGREGATE_LIMIT: usize = 64;
const LEAF_REGISTER_LIMIT: usize = 32;
const LEAF_CODE_LIMIT: usize = 16;
const LEAF_CHAIN_LIMIT: u8 = 4;

#[derive(Clone, Copy, Default)]
pub(super) struct Cost {
    pub(super) work: u32,
    pub(super) depth: u8,
}

impl Cost {
    fn add(&mut self, other: Self) {
        self.work += other.work;
        self.depth = self.depth.max(other.depth);
    }
}

pub(super) struct Literal {
    pub(super) value: Value,
    pub(super) cost: Cost,
}

#[derive(Default)]
pub(super) struct Literals {
    offsets: Box<[Option<NonZeroU16>]>,
    entries: Vec<Literal>,
}

impl Literals {
    pub(super) fn prepare(program: &Program) -> Vec<Self> {
        let mut folder = Folder {
            program,
            work: FOLD_WORK_LIMIT,
            text: HashMap::new(),
            closures: HashMap::new(),
            variants: HashMap::new(),
        };
        let mut registers = Constants::default();
        let mut targets = Vec::new();
        program
            .functions
            .iter()
            .map(|function| folder.function(function, &mut registers, &mut targets))
            .collect()
    }

    fn insert(&mut self, pc: usize, code_len: usize, value: Value, cost: Cost) {
        if self.offsets.is_empty() {
            self.offsets = vec![None; code_len].into_boxed_slice();
        }
        self.entries.push(Literal { value, cost });
        // A prepared instruction always falls through, so at most 65,535
        // entries fit in a verified function.
        self.offsets[pc] = NonZeroU16::new(self.entries.len() as u16);
    }

    pub(super) fn get(&self, pc: usize) -> Option<&Literal> {
        let index = self.offsets.get(pc).copied().flatten()?;
        self.entries.get(usize::from(index.get()) - 1)
    }
}

#[derive(Default)]
struct Constants {
    registers: Vec<Option<(usize, Value)>>,
    block: usize,
}

impl Constants {
    fn start_block(&mut self) {
        self.block += 1;
    }

    fn get(&self, reg: Reg) -> Option<&Value> {
        let (block, value) = self.registers[usize::from(reg)].as_ref()?;
        (*block == self.block).then_some(value)
    }

    fn set(&mut self, reg: Reg, value: Option<Value>) {
        self.registers[usize::from(reg)] = value.map(|value| (self.block, value));
    }
}

struct Folder<'p> {
    program: &'p Program,
    work: usize,
    text: HashMap<&'p str, Value>,
    closures: HashMap<Id, Value>,
    variants: HashMap<u16, Value>,
}

impl<'p> Folder<'p> {
    fn function(
        &mut self,
        function: &'p Function,
        registers: &mut Constants,
        targets: &mut Vec<bool>,
    ) -> Literals {
        let len = function.code.len();
        let mut result = Literals::default();
        let tracking = self.work != 0;
        if tracking {
            registers.start_block();
            let count = usize::from(function.registers);
            if registers.registers.len() < count {
                registers.registers.resize_with(count, || None);
            }
            targets.clear();
            targets.resize(len, false);
            for op in &function.code {
                match op {
                    Op::Jump(target) => targets[usize::from(*target)] = true,
                    Op::SwitchTag(_, cases, default) => {
                        for target in cases.iter().map(|&(_, target)| target).chain(*default) {
                            targets[usize::from(target)] = true;
                        }
                    }
                    _ => {}
                }
            }
        }
        for (pc, op) in function.code.iter().enumerate() {
            let Some(dst) = destination(op) else {
                registers.start_block();
                continue;
            };
            // Facts are local to one basic block, including at backward jump
            // targets. A dynamic write kills only its destination's fact.
            if tracking && targets[pc] {
                registers.start_block();
            }
            let folded = if tracking {
                self.value(op, &|reg| registers.get(reg), LEAF_CHAIN_LIMIT)
            } else {
                self.pooled(op).map(|value| (value, Cost::default()))
            };
            if let Some((value, cost)) = folded {
                if matches!(
                    op,
                    Op::Call(..)
                        | Op::List(..)
                        | Op::MakeVariant(..)
                        | Op::Text(..)
                        | Op::Closure(..)
                ) {
                    if tracking {
                        registers.set(dst, Some(value.clone()));
                    }
                    result.insert(pc, len, value, cost);
                } else if tracking {
                    registers.set(dst, Some(value));
                }
            } else if tracking {
                registers.set(dst, None);
            }
        }
        result
    }

    fn pooled(&mut self, op: &'p Op) -> Option<Value> {
        Some(match op {
            Op::Text(_, text) => self
                .text
                .entry(text.as_str())
                .or_insert_with(|| Value::string(text.as_str()))
                .clone(),
            Op::Closure(_, id, captures) if captures.is_empty() => self
                .closures
                .entry(*id)
                .or_insert_with(|| Value::Closure(Rc::new(Closure::captureless(*id))))
                .clone(),
            Op::MakeVariant(_, tag, fields) if fields.is_empty() => self
                .variants
                .entry(*tag)
                .or_insert_with(|| Value::variant(*tag, Vec::new()).expect("nullary variant"))
                .clone(),
            _ => return None,
        })
    }

    fn reserve(&mut self, work: usize) -> Option<()> {
        self.work = self.work.checked_sub(work)?;
        Some(())
    }

    fn value<'v>(
        &mut self,
        op: &'p Op,
        get: &dyn Fn(Reg) -> Option<&'v Value>,
        call_limit: u8,
    ) -> Option<(Value, Cost)> {
        if let Some(value) = self.pooled(op) {
            return Some((value, Cost::default()));
        }
        let int = |reg| match get(reg)? {
            Value::Int(n) => Some(*n),
            _ => None,
        };
        let mut cost = Cost::default();
        let value = match op {
            Op::Int(_, n) => Value::Int(*n),
            Op::Float(_, n) => Value::Float(*n),
            Op::Bool(_, b) => Value::Bool(*b),
            Op::Move(_, src) => get(*src)?.clone(),
            Op::Add(_, a, b) => Value::Int(int(*a)?.checked_add(int(*b)?)?),
            Op::Sub(_, a, b) => Value::Int(int(*a)?.checked_sub(int(*b)?)?),
            Op::Mul(_, a, b) => Value::Int(int(*a)?.checked_mul(int(*b)?)?),
            Op::Binary(_, op, a, b) => binary(*op, get(*a)?, get(*b)?).ok()?,
            Op::MakeVariant(_, tag, fields) => {
                self.reserve_aggregate(fields, get)?;
                cost.work = fields.len() as u32;
                let fields = fields
                    .iter()
                    .map(|&reg| get(reg).expect("known field").clone())
                    .collect();
                Value::variant(*tag, fields).ok()?
            }
            Op::List(_, items, None) => {
                self.reserve_aggregate(items, get)?;
                cost.work = items.len() as u32;
                let sequence = match items.as_slice() {
                    [reg] => Sequence::prepend_one(get(*reg)?.clone(), None),
                    _ => Sequence::prepend(
                        items
                            .iter()
                            .map(|&reg| get(reg).expect("known item").clone())
                            .collect(),
                        None,
                    ),
                };
                Value::List(sequence.ok()?)
            }
            Op::Call(_, id, args) => {
                let (value, cost) = self.call(*id, args, get, call_limit)?;
                return Some((
                    value,
                    Cost {
                        depth: cost.depth + 1,
                        ..cost
                    },
                ));
            }
            _ => return None,
        };
        // Sharing a variant or list activates equality's identity shortcut.
        // Only propagate reflexive leaves, so NaNs cannot change that result.
        if matches!(value, Value::Float(n) if n.is_nan()) {
            return None;
        }
        Some((value, cost))
    }

    fn reserve_aggregate<'v>(
        &mut self,
        args: &[Reg],
        get: &dyn Fn(Reg) -> Option<&'v Value>,
    ) -> Option<()> {
        if args.len() > AGGREGATE_LIMIT || !args.iter().all(|&reg| get(reg).is_some()) {
            return None;
        }
        self.reserve(1 + args.len())
    }

    fn call<'v>(
        &mut self,
        id: Id,
        args: &[Reg],
        get: &dyn Fn(Reg) -> Option<&'v Value>,
        call_limit: u8,
    ) -> Option<(Value, Cost)> {
        let call_limit = call_limit.checked_sub(1)?;
        let program = self.program;
        let function = &program.functions[usize::from(id)];
        if usize::from(function.registers) > LEAF_REGISTER_LIMIT
            || function.code.len() > LEAF_CODE_LIMIT
            || !args.iter().all(|&reg| get(reg).is_some())
        {
            return None;
        }
        self.reserve(1 + args.len())?;
        let mut registers: [Option<Value>; LEAF_REGISTER_LIMIT] = std::array::from_fn(|_| None);
        for (slot, &reg) in registers.iter_mut().zip(args) {
            *slot = Some(get(reg).expect("known argument").clone());
        }
        let mut cost = Cost {
            work: u32::from(function.registers),
            depth: 0,
        };
        for op in &function.code {
            self.reserve(1)?;
            cost.work += 1;
            let get = |reg: Reg| registers[usize::from(reg)].as_ref();
            match op {
                Op::Return(reg) => return Some((get(*reg)?.clone(), cost)),
                Op::TailCall(id, args) => {
                    let next = program.functions[usize::from(*id)].registers;
                    let (value, tail) = self.call(*id, args, &get, call_limit)?;
                    // The tail transition charges the larger frame, not just
                    // the callee's register count included in `tail.work`.
                    cost.work += u32::from(function.registers.saturating_sub(next));
                    cost.add(tail);
                    return Some((value, cost));
                }
                // Specialization could otherwise rehash a large literal at
                // many call sites even though the program stores it once.
                Op::Text(_, text) => self.reserve(text.len())?,
                _ => {}
            }
            let dst = destination(op)?;
            let (value, extra) = self.value(op, &get, call_limit)?;
            cost.add(extra);
            registers[usize::from(dst)] = Some(value);
        }
        None
    }
}

fn destination(op: &Op) -> Option<Reg> {
    Some(match op {
        Op::Int(dst, _)
        | Op::Float(dst, _)
        | Op::Bool(dst, _)
        | Op::Eq(dst, ..)
        | Op::Lt(dst, ..)
        | Op::Le(dst, ..)
        | Op::Not(dst, ..)
        | Op::List(dst, ..)
        | Op::Closure(dst, ..)
        | Op::Apply(dst, ..)
        | Op::Builtin(dst, ..)
        | Op::Native(dst, ..)
        | Op::Text(dst, ..)
        | Op::Move(dst, ..)
        | Op::Field(dst, ..)
        | Op::Add(dst, ..)
        | Op::Sub(dst, ..)
        | Op::Mul(dst, ..)
        | Op::Binary(dst, ..)
        | Op::Concat(dst, ..)
        | Op::StripPrefix(dst, ..)
        | Op::BitArray(dst, ..)
        | Op::BitTake(dst, ..)
        | Op::IntToString(dst, ..)
        | Op::MakeVariant(dst, ..)
        | Op::Call(dst, ..) => *dst,
        Op::TailCall(..)
        | Op::TailApply(..)
        | Op::SwitchTag(..)
        | Op::Jump(..)
        | Op::Return(..)
        | Op::Panic(..)
        | Op::PanicValue(..) => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Vm, exec::CALL_DEPTH_LIMIT};

    fn function(name: &str, arity: u16, registers: u16, code: Vec<Op>) -> Function {
        Function {
            name: name.into(),
            arity,
            registers,
            code,
            locations: vec![],
        }
    }

    fn vm(init: Function, others: impl IntoIterator<Item = Function>) -> Vm {
        let mut functions = vec![
            init,
            function("equal", 2, 2, vec![Op::Eq(0, 0, 1), Op::Return(0)]),
        ];
        functions.extend(others);
        Vm::new(Program {
            functions,
            init: 0,
            update: 1,
            slots: vec![],
            effects: false,
            subscriptions: None,
            model_schema: String::new(),
        })
        .unwrap()
    }

    fn rows() -> Vm {
        let entry = function("init", 0, 1, vec![Op::Int(0, 0), Op::Return(0)]);
        let row = |name, size| {
            function(
                name,
                1,
                3,
                vec![
                    size,
                    Op::Call(1, 4, vec![1]),
                    Op::List(2, vec![1], None),
                    Op::MakeVariant(0, 0, vec![0, 1, 2]),
                    Op::Return(0),
                ],
            )
        };
        vm(
            entry,
            [
                row("static_row", Op::Int(1, 12)),
                row("dynamic_row", Op::Move(1, 0)),
                function("style", 1, 4, vec![Op::TailCall(5, vec![0])]),
                function(
                    "property",
                    1,
                    2,
                    vec![
                        Op::Text(1, "font_size".into()),
                        Op::MakeVariant(1, 10, vec![1, 0]),
                        Op::Return(1),
                    ],
                ),
            ],
        )
    }

    #[test]
    fn repeated_rows_reuse_a_style_call_and_list_without_reusing_row_data() {
        let mut vm = rows();
        let first = vm.call(2, &[&Value::Int(1)]).unwrap();
        let second = vm.call(2, &[&Value::Int(2)]).unwrap();
        assert_eq!(first.field(0).unwrap().int().unwrap(), 1);
        assert_eq!(second.field(0).unwrap().int().unwrap(), 2);

        let (Value::List(first_list), Value::List(second_list)) =
            (first.field(2).unwrap(), second.field(2).unwrap())
        else {
            panic!("expected two style lists");
        };
        assert!(first_list.iter().shares_remaining(&second_list.iter()));

        let property = first.field(1).unwrap();
        let (Value::Variant(call), Value::Variant(list_item)) =
            (property, first_list.iter().next().unwrap())
        else {
            panic!("expected property variants");
        };
        assert!(Rc::ptr_eq(call, list_item));
        assert_eq!(property.field(0).unwrap().text().unwrap(), "font_size");
        assert_eq!(property.field(1).unwrap().int().unwrap(), 12);
    }

    #[test]
    fn prepared_calls_keep_tail_frame_charges_and_limit_diagnostics() {
        let mut vm = rows();
        let arg = Value::Int(12);
        let mut remaining = [0; 2];
        for (slot, id) in remaining.iter_mut().zip([2, 3]) {
            vm.begin();
            vm.call(id, &[&arg]).unwrap();
            *slot = vm.execution.remaining;
        }
        assert_eq!(remaining[0], remaining[1]);

        // Reach the variant in the leaf but leave no work for it.
        for id in [2, 3] {
            vm.execution.remaining = 15;
            let error = format!("{:#}", vm.call(id, &[&arg]).unwrap_err());
            assert!(error.contains("`property` (instruction 1)"), "{error}");
            assert!(error.contains("execution budget exceeded"), "{error}");
        }

        vm.begin();
        let error = vm
            .execution
            .call(
                &vm.program,
                2,
                &[],
                std::iter::once(&arg),
                CALL_DEPTH_LIMIT - 1,
            )
            .unwrap_err();
        assert!(format!("{error:#}").contains("bytecode call depth limit exceeded"));
    }

    #[test]
    fn a_back_edge_does_not_reuse_the_first_iteration_values() {
        let mut vm = vm(
            function(
                "loop",
                0,
                5,
                vec![
                    Op::Int(0, 0),
                    Op::Int(1, 1),
                    Op::Int(2, 2),
                    Op::MakeVariant(3, 10, vec![0]),
                    Op::Closure(3, 2, vec![3]),
                    Op::Add(0, 0, 1),
                    Op::Lt(4, 0, 2),
                    Op::SwitchTag(4, vec![(1, 3)], Some(8)),
                    Op::Return(3),
                ],
            ),
            [function("capture", 1, 1, vec![Op::Return(0)])],
        );
        let closure = vm.call(0, &[]).unwrap();
        let variant = vm.apply(&closure, &[]).unwrap();
        assert_eq!(variant.field(0).unwrap().int().unwrap(), 1);
    }

    #[test]
    fn separately_constructed_aggregates_containing_nan_do_not_compare_equal() {
        let mut vm = vm(
            function(
                "init",
                0,
                1,
                vec![
                    Op::Float(0, f64::NAN),
                    Op::MakeVariant(0, 10, vec![0]),
                    Op::List(0, vec![0], None),
                    Op::Return(0),
                ],
            ),
            [],
        );
        let first = vm.call(0, &[]).unwrap();
        let second = vm.call(0, &[]).unwrap();
        assert!(matches!(
            vm.call(1, &[&first, &second]).unwrap(),
            Value::Bool(false)
        ));
    }
}
