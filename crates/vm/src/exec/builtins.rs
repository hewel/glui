use super::{Execution, Registers, read, target};
use crate::{Closure, Sequence, Value};
use anyhow::Result;
use std::rc::Rc;
use ui_bytecode::{Builtin, Id, Program, Reg};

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
            Builtin::IsEmpty => return Ok(Value::Bool(items.len() == 0)),
            Builtin::Append => {
                let second = get(1);
                let tail = second.sequence_ref()?;
                if items.len() == 0 {
                    return Ok(second.clone());
                }
                if tail.len() == 0 {
                    return Ok(first.clone());
                }
                self.spend(items.len())?;
                let appended = if items.len() == 1 {
                    Sequence::prepend_one(
                        items.iter().next().expect("one item").clone(),
                        Some(tail),
                    )?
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
                        if items.len() == 0 {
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
            Builtin::Trim => unreachable!(),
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
        self.spend(items.len())?;
        let mut values: Vec<_> = items.iter().collect();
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
                    return Ok(original.clone());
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
                    if greater(self, a, b)? {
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
        Value::sequence(values.into_iter().cloned().collect())
    }

    pub(super) fn reverse_list(&mut self, prefix: &Value, tail: Option<&Value>) -> Result<Value> {
        let items = prefix.sequence_ref()?;
        let tail_items = tail.map(Value::sequence_ref).transpose()?;
        if items.len() == 0 {
            return Ok(tail.unwrap_or(prefix).clone());
        }
        if items.len() == 1 && tail_items.is_none_or(|tail| tail.len() == 0) {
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
