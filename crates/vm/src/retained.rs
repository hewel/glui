use std::{collections::HashSet, rc::Rc};

use crate::{Captures, Value};

impl Value {
    /// Estimated retained heap bytes, including backing allocations and Rc headers.
    /// Returns None if either the byte or traversal budget is exceeded.
    pub fn retained_bytes(&self, max_bytes: usize, max_visits: usize) -> Option<usize> {
        Self::retained_bytes_many([self], max_bytes, max_visits)
    }

    /// Count shared allocations once across all roots. Visits bound work even for
    /// repeated references and immediate values that add no heap bytes.
    pub fn retained_bytes_many<'a>(
        roots: impl IntoIterator<Item = &'a Self>,
        max_bytes: usize,
        max_visits: usize,
    ) -> Option<usize> {
        let mut budget = Budget {
            bytes: max_bytes,
            visits: max_visits,
            seen: HashSet::new(),
            pending: Vec::new(),
        };
        for root in roots {
            budget.visit()?;
            budget.value(root)?;
            while let Some(child) = budget.pending.pop() {
                budget.value(child)?;
            }
        }
        Some(max_bytes - budget.bytes)
    }
}

pub(crate) struct Budget<'a> {
    bytes: usize,
    visits: usize,
    seen: HashSet<*const ()>,
    pending: Vec<&'a Value>,
}

impl<'a> Budget<'a> {
    pub(crate) fn visit(&mut self) -> Option<()> {
        self.visits = self.visits.checked_sub(1)?;
        Some(())
    }

    pub(crate) fn charge(&mut self, bytes: usize) -> Option<()> {
        self.bytes = self.bytes.checked_sub(bytes)?;
        Some(())
    }

    pub(crate) fn first<T>(&mut self, rc: &Rc<T>) -> Option<bool> {
        if !self.seen.insert(Rc::as_ptr(rc).cast()) {
            return Some(false);
        }
        self.charge(size_of::<T>() + 2 * size_of::<usize>())?;
        Some(true)
    }

    pub(crate) fn buffer<T>(&mut self, items: &Vec<T>) -> Option<()> {
        self.charge(items.capacity() * size_of::<T>())
    }

    pub(crate) fn children(&mut self, values: &'a [Value]) -> Option<()> {
        self.visits = self.visits.checked_sub(values.len())?;
        self.pending.extend(values);
        Some(())
    }

    fn value(&mut self, value: &'a Value) -> Option<()> {
        match value {
            Value::Int(_) | Value::Bool(_) | Value::Float(_) => (),
            Value::Text(text) => {
                if self.first(text)? {
                    self.charge(text.capacity())?;
                }
            }
            Value::BitArray(bits) => {
                if self.first(bits)? {
                    bits.retain_storage(self)?;
                }
            }
            Value::Variant(v) => {
                if self.first(v)? {
                    self.buffer(&v.fields)?;
                    self.children(&v.fields)?;
                }
            }
            Value::Closure(c) => {
                if self.first(c)? {
                    if let Captures::Many(values) = &c.captures {
                        self.charge(size_of_val(&values[..]))?;
                    }
                    self.children(c.captures())?;
                }
            }
            Value::List(list) => list.retain_spine(self)?,
            Value::Dict(dict) => {
                if self.first(dict)? {
                    dict.retain_nodes(self)?;
                }
            }
        }
        Some(())
    }
}
