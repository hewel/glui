use super::{Execution, Registers, read, target};
use crate::{Closure, Sequence, Value};
use anyhow::{Context, Result};
use glui_bytecode::{Builtin, Function, Id, Op, Program, Reg};
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq)]
enum IntKey {
    Identity,
    Field(u16),
    Function(Id),
}

// Match the verified operations, never function names. Only a symmetric,
// captureless projection of the two arguments can be evaluated once per item.
fn integer_order(program: &Program, function: &Function) -> Option<(IntKey, bool)> {
    if function.arity != 2 {
        return None;
    }
    let [
        prefix @ ..,
        Op::Builtin(dst, Builtin::IntCompare, args),
        Op::Return(ret),
    ] = function.code.as_slice()
    else {
        return None;
    };
    if dst != ret {
        return None;
    }
    let project = |op: &Op| match op {
        Op::Field(dst, src, field) => Some((*dst, *src, IntKey::Field(*field))),
        Op::Call(dst, id, args) if args.len() == 1 => Some((*dst, args[0], IntKey::Function(*id))),
        _ => None,
    };
    let (key, left, right) = match prefix {
        [] => (IntKey::Identity, args[0], args[1]),
        [a, b] => {
            let (x, left, key) = project(a)?;
            let (y, right, second) = project(b)?;
            // Register allocation may overwrite a parameter or reuse a result.
            if x == right || x == y || key != second || args.as_slice() != [x, y] {
                return None;
            }
            (key, left, right)
        }
        _ => return None,
    };
    if let IntKey::Function(id) = key {
        // General Gleam functions may call random or arbitrary closures. Only
        // hoist straight-line projections that cannot observe repeated calls.
        let [body @ .., Op::Return(_)] = program.functions[usize::from(id)].code.as_slice() else {
            return None;
        };
        if !body.iter().all(|op| {
            matches!(
                op,
                Op::Int(..)
                    | Op::Move(..)
                    | Op::Field(..)
                    | Op::Add(..)
                    | Op::Sub(..)
                    | Op::Mul(..)
                    | Op::Binary(..)
            )
        }) {
            return None;
        }
    }
    match (left, right) {
        (0, 1) => Some((key, false)),
        (1, 0) => Some((key, true)),
        _ => None,
    }
}

impl Execution {
    pub(super) fn builtin(
        &mut self,
        program: &Program,
        builtin: &Builtin,
        args: &[Reg],
        registers: &Registers,
        depth: usize,
    ) -> Result<Value> {
        let get = |arg: usize| read(registers, args[arg]);
        let first = get(0);
        if let Builtin::IntCompare = builtin {
            let tag = match first.int()?.cmp(&get(1).int()?) {
                std::cmp::Ordering::Less => 0,
                std::cmp::Ordering::Equal => 1,
                std::cmp::Ordering::Greater => 2,
            };
            return Value::variant(tag, vec![]);
        }
        if let Builtin::Trim = builtin {
            let text = first.text()?;
            self.spend(text.len())?;
            // gleam/string uses Unicode Pattern_White_Space, not White_Space.
            let trimmed = text.trim_matches(|ch| {
                matches!(
                    ch,
                    '\u{0009}'
                        ..='\u{000d}'
                            | ' '
                            | '\u{0085}'
                            | '\u{200e}'
                            | '\u{200f}'
                            | '\u{2028}'
                            | '\u{2029}'
                )
            });
            if trimmed.len() == text.len() {
                return Ok(first.clone());
            }
            self.spend(trimmed.len())?;
            return Ok(Value::Text(Rc::new(trimmed.to_owned())));
        }
        let items = first.sequence_ref()?;
        let result = match builtin {
            Builtin::Length => return Ok(Value::Int(i64::try_from(items.len())?)),
            Builtin::IsEmpty => return Ok(Value::Bool(items.is_empty())),
            Builtin::Append => {
                let second = get(1);
                let tail = second.sequence_ref()?;
                if items.is_empty() {
                    return Ok(second.clone());
                }
                if tail.is_empty() {
                    return Ok(first.clone());
                }
                self.spend(items.len())?;
                let appended = if items.len() == 1 {
                    Sequence::prepend_one(items.head().expect("one item").clone(), Some(tail))?
                } else {
                    Sequence::prepend(items.iter().cloned().collect(), Some(tail))?
                };
                return Ok(Value::List(appended));
            }
            Builtin::Reverse => return self.reverse_list(first, None),
            Builtin::Sort => {
                let (closure, function) = callback(program, get(1), 2)?;
                return self.sort(program, first, items, closure, function, depth);
            }
            Builtin::Fold => {
                let (closure, function) = callback(program, get(2), 2)?;
                let mut iter = items.iter();
                let initial = get(1);
                let Some(head) = iter.next() else {
                    return Ok(initial.clone());
                };
                self.spend(items.len())?;
                let mut acc = self.call(
                    program,
                    function,
                    closure.captures(),
                    [initial, head].into_iter(),
                    depth + 1,
                )?;
                for item in iter {
                    acc = self.call(
                        program,
                        function,
                        closure.captures(),
                        [&acc, item].into_iter(),
                        depth + 1,
                    )?;
                }
                return Ok(acc);
            }
            Builtin::Map | Builtin::Filter | Builtin::Any | Builtin::All => {
                let (closure, function) = callback(program, get(1), 1)?;
                let apply = |vm: &mut Self, item| {
                    vm.call(
                        program,
                        function,
                        closure.captures(),
                        std::iter::once(item),
                        depth + 1,
                    )
                };
                match builtin {
                    Builtin::Map => {
                        if items.is_empty() {
                            return Ok(first.clone());
                        }
                        self.spend(items.len())?;
                        let mut values = Vec::with_capacity(items.len());
                        for item in items.iter() {
                            values.push(apply(self, item)?);
                        }
                        values
                    }
                    Builtin::Filter => {
                        self.spend(items.len())?;
                        let mut values: Option<Vec<Value>> = None;
                        for (index, item) in items.iter().enumerate() {
                            if apply(self, item)?.bool()? {
                                if let Some(values) = &mut values {
                                    values.push(item.clone());
                                }
                            } else if values.is_none() {
                                values = Some(items.iter().take(index).cloned().collect());
                            }
                        }
                        match values {
                            Some(values) => values,
                            None => return Ok(first.clone()),
                        }
                    }
                    Builtin::Any | Builtin::All => {
                        let short_circuit = matches!(builtin, Builtin::Any);
                        for item in items.iter() {
                            self.spend(1)?;
                            if apply(self, item)?.bool()? == short_circuit {
                                return Ok(Value::Bool(short_circuit));
                            }
                        }
                        return Ok(Value::Bool(!short_circuit));
                    }
                    _ => unreachable!(),
                }
            }
            Builtin::Trim | Builtin::IntCompare => unreachable!(),
        };
        Value::sequence(result)
    }

    // A natural merge sort like gleam/list's, but move references rather than
    // constructing cons cells. Comparisons can fail, so stop immediately on a
    // trap or exhausted budget instead of feeding a partial order to sort_by.
    fn sort(
        &mut self,
        program: &Program,
        original: &Value,
        items: &Sequence,
        closure: &Closure,
        function: Id,
        depth: usize,
    ) -> Result<Value> {
        if items.len() < 2 {
            return Ok(original.clone());
        }
        self.spend(items.len())?;
        let compare = &program.functions[usize::from(function)];
        if depth + 1 < super::CALL_DEPTH_LIMIT
            && let Some((key, descending)) = integer_order(program, compare)
        {
            // Keep keys in input order. Compute them on first comparison, so
            // a trap is reported at the same call site as the original closure.
            let mut rows: Vec<_> = items.iter().map(|v| (v, None)).collect();
            let mut project = |vm: &mut Self, i: usize, pc| -> Result<i64> {
                let (value, cached) = &mut rows[i];
                if let Some(n) = *cached {
                    return Ok(n);
                }
                let n = match key {
                    IntKey::Identity => value.int(),
                    IntKey::Field(index) => vm.field(value, index).and_then(|v| v.int()),
                    IntKey::Function(id) if vm.leaves[usize::from(id)] => vm
                        .call_leaf(program, id, |_| *value, depth + 2)
                        .and_then(|v| v.int()),
                    IntKey::Function(id) => vm
                        .call(program, id, &[], std::iter::once(*value), depth + 2)
                        .and_then(|v| v.int()),
                }
                .with_context(|| super::site(compare, pc))?;
                *cached = Some(n);
                Ok(n)
            };
            let sorted = self.merge_runs((0..items.len()).collect(), |vm, a, b| {
                vm.spend(1)?;
                let (left, right) = if descending { (b, a) } else { (a, b) };
                Ok(project(vm, left, 0)?
                    > project(vm, right, usize::from(key != IntKey::Identity))?)
            })?;
            return match sorted {
                Some(indices) => {
                    Value::sequence(indices.into_iter().map(|i| rows[i].0.clone()).collect())
                }
                None => Ok(original.clone()),
            };
        }
        let greater = |vm: &mut Self, a: &Value, b: &Value| -> Result<bool> {
            let order = vm.call(
                program,
                function,
                closure.captures(),
                [a, b].into_iter(),
                depth + 1,
            )?;
            match order {
                // gleam/order.{Lt, Eq, Gt}
                Value::Variant(v) if v.fields.is_empty() && v.tag <= 2 => Ok(v.tag == 2),
                _ => anyhow::bail!("list.sort comparator must return an Order"),
            }
        };
        match self.merge_runs(items.iter().collect(), greater)? {
            Some(rows) => Value::sequence(rows.into_iter().cloned().collect()),
            None => Ok(original.clone()),
        }
    }

    fn merge_runs<T: Copy>(
        &mut self,
        mut values: Vec<T>,
        mut greater: impl FnMut(&mut Self, T, T) -> Result<bool>,
    ) -> Result<Option<Vec<T>>> {
        let mut ends = Vec::new();
        let mut start = 0;
        while start < values.len() {
            let mut end = start + 1;
            if end < values.len() {
                let descending = greater(self, values[start], values[end])?;
                end += 1;
                while end < values.len()
                    && greater(self, values[end - 1], values[end])? == descending
                {
                    end += 1;
                }
                if descending {
                    // Strictly descending runs never reverse equal elements.
                    values[start..end].reverse();
                } else if start == 0 && end == values.len() {
                    return Ok(None);
                }
            }
            ends.push(end);
            start = end;
        }

        let mut merged = Vec::new();
        while ends.len() > 1 {
            self.spend(values.len())?;
            merged.reserve(values.len());
            let mut start = 0;
            let pairs = ends.len() / 2;
            for pair in 0..pairs {
                let mid = ends[2 * pair];
                let end = ends[2 * pair + 1];
                let (mut left, mut right) = (&values[start..mid], &values[mid..end]);
                while let ([a, ..], [b, ..]) = (left, right) {
                    if greater(self, *a, *b)? {
                        merged.push(*b);
                        right = &right[1..];
                    } else {
                        merged.push(*a);
                        left = &left[1..];
                    }
                }
                merged.extend_from_slice(left);
                merged.extend_from_slice(right);
                ends[pair] = end;
                start = end;
            }
            if start < values.len() {
                merged.extend_from_slice(&values[start..]);
                ends[pairs] = values.len();
            }
            ends.truncate(ends.len().div_ceil(2));
            std::mem::swap(&mut values, &mut merged);
            merged.clear();
        }
        Ok(Some(values))
    }

    pub(super) fn reverse_list(&mut self, prefix: &Value, tail: Option<&Value>) -> Result<Value> {
        let items = prefix.sequence_ref()?;
        let tail_items = tail.map(Value::sequence_ref).transpose()?;
        if items.is_empty() {
            return Ok(tail.unwrap_or(prefix).clone());
        }
        if items.len() == 1 && tail_items.is_none_or(|tail| tail.is_empty()) {
            return Ok(prefix.clone());
        }
        self.spend(items.len())?;
        let mut values: Vec<_> = items.iter().cloned().collect();
        values.reverse();
        Ok(Value::List(Sequence::prepend(values, tail_items)?))
    }
}

fn callback<'v>(program: &Program, value: &'v Value, args: usize) -> Result<(&'v Closure, Id)> {
    let closure = value.closure()?;
    target(program, closure.function, closure.captures().len() + args)?;
    Ok((closure, closure.function))
}
