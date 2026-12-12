use super::{Execution, Registers, read, target};
use crate::{Closure, Value};
use anyhow::Result;
use std::rc::Rc;
use ui_bytecode::{Builtin, Function, Program, Reg};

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
        let items = first.list()?;
        let result = match builtin {
            Builtin::Length => return Ok(Value::Int(i64::try_from(items.len())?)),
            Builtin::IsEmpty => return Ok(Value::Bool(items.is_empty())),
            Builtin::Append => {
                let second = get(1);
                let tail = second.list()?;
                if items.is_empty() {
                    return Ok(second.clone());
                }
                if tail.is_empty() {
                    return Ok(first.clone());
                }
                self.spend(items.len())?;
                self.spend(tail.len())?;
                let mut values = Vec::with_capacity(items.len() + tail.len());
                values.extend_from_slice(items);
                values.extend_from_slice(tail);
                values
            }
            Builtin::Reverse => {
                if items.len() < 2 {
                    return Ok(first.clone());
                }
                self.spend(items.len())?;
                items.iter().rev().cloned().collect()
            }
            Builtin::Fold => {
                let (closure, function) = callback(program, get(2), 2)?;
                let initial = get(1);
                let Some((head, rest)) = items.split_first() else {
                    return Ok(initial.clone());
                };
                self.spend(items.len())?;
                let mut acc = self.call(
                    program,
                    function,
                    &closure.captures,
                    [initial, head].into_iter(),
                    depth + 1,
                )?;
                for item in rest {
                    acc = self.call(
                        program,
                        function,
                        &closure.captures,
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
                        &closure.captures,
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
                        for item in items {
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
                                values = Some(items[..index].to_vec());
                            }
                        }
                        match values {
                            Some(values) => values,
                            None => return Ok(first.clone()),
                        }
                    }
                    Builtin::Any | Builtin::All => {
                        let short_circuit = matches!(builtin, Builtin::Any);
                        for item in items {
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
}

fn callback<'p, 'v>(
    program: &'p Program,
    value: &'v Value,
    args: usize,
) -> Result<(&'v Closure, &'p Function)> {
    let closure = value.closure()?;
    let target = target(program, closure.function, closure.captures.len() + args)?;
    Ok((closure, target))
}
