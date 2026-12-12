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
