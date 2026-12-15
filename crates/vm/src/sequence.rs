use std::{cell::OnceCell, fmt, rc::Rc};

use anyhow::{Context, Result};

use crate::{Metadata, Value};

// A cons cell is a single allocation. A literal is a contiguous chunk whose
// slices share values and suffix metadata; neither operation copies a tail.
pub struct Sequence {
    part: Part,
    flat: OnceCell<Vec<Value>>,
}

enum Part {
    Empty,
    One {
        value: Value,
        metadata: Metadata,
        next: Rc<Sequence>,
        len: usize,
    },
    Many(Rc<Chunk>, usize),
}

struct Chunk {
    items: Vec<Value>,
    suffix: Vec<Metadata>,
    next: Rc<Sequence>,
    len: usize,
}

thread_local! {
    static EMPTY: Rc<Sequence> = Sequence::new(Part::Empty);
}

impl Sequence {
    fn new(part: Part) -> Rc<Self> {
        Rc::new(Self {
            part,
            flat: OnceCell::new(),
        })
    }

    fn shared_tail(tail: Option<&Rc<Self>>) -> Rc<Self> {
        tail.map_or_else(|| EMPTY.with(Rc::clone), Rc::clone)
    }

    pub(super) fn prepend_one(item: Value, tail: Option<&Rc<Self>>) -> Result<Rc<Self>> {
        let next = Self::shared_tail(tail);
        let len = next.len().checked_add(1).context("list length overflow")?;
        let mut metadata = next.metadata();
        metadata.include(&item)?;
        Ok(Self::new(Part::One {
            value: item,
            metadata,
            next,
            len,
        }))
    }

    pub(super) fn prepend(mut items: Vec<Value>, tail: Option<&Rc<Self>>) -> Result<Rc<Self>> {
        match items.len() {
            0 => return Ok(Self::shared_tail(tail)),
            1 => return Self::prepend_one(items.pop().expect("one item"), tail),
            _ => {}
        }
        let next = Self::shared_tail(tail);
        let len = items
            .len()
            .checked_add(next.len())
            .context("list length overflow")?;
        let mut suffix = vec![Metadata::default(); items.len()];
        let mut metadata = next.metadata();
        for (item, entry) in items.iter().zip(&mut suffix).rev() {
            metadata.include(item)?;
            *entry = metadata;
        }
        Ok(Self::new(Part::Many(
            Rc::new(Chunk {
                items,
                suffix,
                next,
                len,
            }),
            0,
        )))
    }

    pub(super) fn metadata(&self) -> Metadata {
        match &self.part {
            Part::Empty => Metadata {
                depth: 1,
                contains_closure: false,
            },
            Part::One { metadata, .. } => *metadata,
            Part::Many(chunk, offset) => chunk.suffix[*offset],
        }
    }

    pub(super) fn len(&self) -> usize {
        match &self.part {
            Part::Empty => 0,
            Part::One { len, .. } => *len,
            Part::Many(chunk, offset) => chunk.len - offset,
        }
    }

    pub(super) fn tail(&self) -> Result<Rc<Self>> {
        match &self.part {
            Part::Empty => anyhow::bail!("cannot read the tail of an empty list"),
            Part::One { next, .. } => Ok(Rc::clone(next)),
            Part::Many(chunk, offset) if offset + 1 < chunk.items.len() => {
                Ok(Self::new(Part::Many(Rc::clone(chunk), offset + 1)))
            }
            Part::Many(chunk, _) => Ok(Rc::clone(&chunk.next)),
        }
    }

    pub(super) fn as_slice(&self) -> &[Value] {
        match &self.part {
            Part::Empty => &[],
            Part::One { value, next, .. } if next.len() == 0 => std::slice::from_ref(value),
            Part::Many(chunk, offset) if chunk.next.len() == 0 => &chunk.items[*offset..],
            _ => self.flat.get_or_init(|| self.iter().cloned().collect()),
        }
    }

    pub(super) fn iter(&self) -> Iter<'_> {
        Iter {
            sequence: self,
            index: 0,
        }
    }

    pub(super) fn retained_items(&self) -> impl Iterator<Item = &Value> {
        std::iter::successors(Some(self), |seq| match &seq.part {
            Part::Empty => None,
            Part::One { next, .. } => Some(next.as_ref()),
            Part::Many(chunk, _) => Some(chunk.next.as_ref()),
        })
        .flat_map(|seq| {
            let items = match &seq.part {
                Part::Empty => &[],
                Part::One { value, .. } => std::slice::from_ref(value),
                Part::Many(chunk, _) => chunk.items.as_slice(),
            };
            items.iter().chain(seq.flat.get().into_iter().flatten())
        })
    }

    pub(super) fn retain_spine<'a>(
        self: &'a Rc<Self>,
        budget: &mut crate::retained::Budget<'a>,
    ) -> Option<()> {
        let mut seq = self;
        while budget.first(seq)? {
            if let Some(flat) = seq.flat.get() {
                budget.buffer(flat)?;
                budget.children(flat)?;
            }
            seq = match &seq.part {
                Part::Empty => break,
                Part::One { value, next, .. } => {
                    budget.children(std::slice::from_ref(value))?;
                    next
                }
                Part::Many(chunk, _) => {
                    budget.visit()?;
                    if !budget.first(chunk)? {
                        break;
                    }
                    budget.buffer(&chunk.items)?;
                    budget.buffer(&chunk.suffix)?;
                    budget.children(&chunk.items)?;
                    &chunk.next
                }
            };
            budget.visit()?;
        }
        Some(())
    }

    fn take_rest(&mut self) -> Option<Rc<Self>> {
        if let Some(flat) = self.flat.get_mut() {
            flat.iter_mut().for_each(crate::drop_deep);
        }
        match std::mem::replace(&mut self.part, Part::Empty) {
            Part::Empty => None,
            Part::One {
                mut value, next, ..
            } => {
                crate::drop_deep(&mut value);
                Some(next)
            }
            Part::Many(chunk, _) => Rc::into_inner(chunk).map(|mut chunk| {
                // A suffix can still own a deeper prefix of the shared chunk.
                chunk.items.iter_mut().for_each(crate::drop_deep);
                chunk.next
            }),
        }
    }
}

impl fmt::Debug for Sequence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

impl Drop for Sequence {
    fn drop(&mut self) {
        // List length is independent of value depth; don't recurse through a
        // long uniquely owned spine. Stop at the first still-shared chunk.
        let mut next = self.take_rest();
        while let Some(sequence) = next.and_then(Rc::into_inner) {
            let mut sequence = sequence;
            next = sequence.take_rest();
        }
    }
}

pub(super) struct Iter<'a> {
    sequence: &'a Sequence,
    index: usize,
}

impl Iter<'_> {
    pub(super) fn shares_remaining(&self, other: &Self) -> bool {
        if std::ptr::eq(self.sequence, other.sequence) {
            return self.index == other.index;
        }
        match (&self.sequence.part, &other.sequence.part) {
            (Part::Many(a, start), Part::Many(b, end)) => {
                Rc::ptr_eq(a, b) && start + self.index == end + other.index
            }
            (Part::Empty, Part::Empty) => true,
            _ => false,
        }
    }
}

impl<'a> Iterator for Iter<'a> {
    type Item = &'a Value;

    fn next(&mut self) -> Option<Self::Item> {
        match &self.sequence.part {
            Part::Empty => None,
            Part::One { value, next, .. } => {
                self.sequence = next;
                Some(value)
            }
            Part::Many(chunk, offset) => {
                let item = &chunk.items[offset + self.index];
                self.index += 1;
                if offset + self.index == chunk.items.len() {
                    self.index = 0;
                    self.sequence = &chunk.next;
                }
                Some(item)
            }
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.sequence.len() - self.index;
        (len, Some(len))
    }
}

impl ExactSizeIterator for Iter<'_> {}
