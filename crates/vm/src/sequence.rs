use std::{
    cell::OnceCell,
    fmt,
    mem::ManuallyDrop,
    rc::{Rc, Weak},
};

use anyhow::{Context, Result};

use crate::{Metadata, Value};

// Leave four bytes for Value's discriminant on 64-bit targets. An ordinary
// struct would pad this handle to 16 bytes before the discriminant is added.
#[repr(packed(4))]
pub struct Sequence {
    node: Rc<Node>,
    offset: u32,
}

/// Non-owning identity of a list suffix. Keeps the allocation address reserved
/// without keeping any of the list's values alive.
pub struct SequenceWeak(Weak<Node>, u32);

impl SequenceWeak {
    pub fn matches(&self, seq: &Sequence) -> bool {
        self.1 == seq.offset
            && std::ptr::eq(self.0.as_ptr(), seq.with_rc(Rc::as_ptr))
            && self.is_alive()
    }

    pub fn is_alive(&self) -> bool {
        self.0.strong_count() > 0
    }
}

struct Node {
    part: Part,
    flat: OnceCell<Vec<Value>>,
}

enum Part {
    Empty,
    One {
        value: Value,
        metadata: Metadata,
        next: Sequence,
        len: usize,
    },
    Many(Box<Chunk>),
}

struct Chunk {
    items: Vec<Value>,
    suffix: Vec<Metadata>,
    next: Sequence,
    len: usize,
}

thread_local! {
    static EMPTY: Sequence = Sequence::new(Part::Empty);
}

impl Clone for Sequence {
    fn clone(&self) -> Self {
        Self {
            node: self.with_rc(Rc::clone),
            offset: self.offset,
        }
    }
}

impl Sequence {
    // Never form a reference to the potentially unaligned Rc field. The
    // aligned temporary borrows the strong count; only the field drops it.
    fn with_rc<T>(&self, f: impl FnOnce(&Rc<Node>) -> T) -> T {
        // SAFETY: node is initialized, self lives through the callback, and
        // the copy cannot be dropped, mutated or borrowed beyond this call.
        let node = ManuallyDrop::new(unsafe { (&raw const self.node).read_unaligned() });
        f(&node)
    }

    /// Process-local lookup key. Validate hits with `SequenceWeak::matches`.
    pub fn cache_key(&self) -> (usize, u32) {
        (self.with_rc(Rc::as_ptr) as usize, self.offset)
    }

    pub fn downgrade(&self) -> SequenceWeak {
        SequenceWeak(self.with_rc(Rc::downgrade), self.offset)
    }

    fn node(&self) -> &Node {
        // SAFETY: self owns a strong reference for the returned lifetime.
        unsafe { &*self.with_rc(Rc::as_ptr) }
    }

    fn new(part: Part) -> Self {
        Self {
            node: Rc::new(Node {
                part,
                flat: OnceCell::new(),
            }),
            offset: 0,
        }
    }

    fn shared_tail(tail: Option<&Self>) -> Self {
        tail.cloned().unwrap_or_else(|| EMPTY.with(Clone::clone))
    }

    pub(super) fn prepend_one(item: Value, tail: Option<&Self>) -> Result<Self> {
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

    pub(super) fn prepend(mut items: Vec<Value>, tail: Option<&Self>) -> Result<Self> {
        match items.len() {
            0 => return Ok(Self::shared_tail(tail)),
            1 => return Self::prepend_one(items.pop().expect("one item"), tail),
            _ => {}
        }
        // Value::sequence also accepts host-provided vectors, outside VM budgets.
        u32::try_from(items.len()).context("list length overflow")?;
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
        Ok(Self::new(Part::Many(Box::new(Chunk {
            items,
            suffix,
            next,
            len,
        }))))
    }

    pub(super) fn metadata(&self) -> Metadata {
        match &self.node().part {
            Part::Empty => Metadata {
                depth: 1,
                contains_closure: false,
            },
            Part::One { metadata, .. } => *metadata,
            Part::Many(chunk) => chunk.suffix[self.offset as usize],
        }
    }

    pub(super) fn len(&self) -> usize {
        self.node().len() - self.offset as usize
    }

    pub(super) fn is_empty(&self) -> bool {
        matches!(self.node().part, Part::Empty)
    }

    pub(super) fn head(&self) -> Option<&Value> {
        match &self.node().part {
            Part::Empty => None,
            Part::One { value, .. } => Some(value),
            Part::Many(chunk) => Some(&chunk.items[self.offset as usize]),
        }
    }

    pub(super) fn tail(&self) -> Result<Self> {
        match &self.node().part {
            Part::Empty => anyhow::bail!("cannot read the tail of an empty list"),
            Part::One { next, .. } => Ok(next.clone()),
            Part::Many(chunk) if self.offset as usize + 1 < chunk.items.len() => {
                let mut tail = self.clone();
                tail.offset += 1;
                Ok(tail)
            }
            Part::Many(chunk) => Ok(chunk.next.clone()),
        }
    }

    pub(super) fn as_slice(&self) -> &[Value] {
        let node = self.node();
        let offset = self.offset as usize;
        match &node.part {
            Part::Empty => &[],
            Part::One { value, next, .. } if next.is_empty() => std::slice::from_ref(value),
            Part::Many(chunk) if chunk.next.is_empty() => &chunk.items[offset..],
            _ => {
                // The first reader may itself be a suffix. Cache the whole node.
                let flat = node
                    .flat
                    .get_or_init(|| Iter { node, index: 0 }.cloned().collect());
                &flat[offset..]
            }
        }
    }

    pub(super) fn iter(&self) -> Iter<'_> {
        Iter {
            node: self.node(),
            index: self.offset as usize,
        }
    }

    pub(super) fn retained_items(&self) -> impl Iterator<Item = &Value> {
        std::iter::successors(Some(self.node()), |node| match &node.part {
            Part::Empty => None,
            Part::One { next, .. } => Some(next.node()),
            Part::Many(chunk) => Some(chunk.next.node()),
        })
        .flat_map(|node| {
            let items = match &node.part {
                Part::Empty => &[],
                Part::One { value, .. } => std::slice::from_ref(value),
                Part::Many(chunk) => chunk.items.as_slice(),
            };
            items.iter().chain(node.flat.get().into_iter().flatten())
        })
    }

    pub(super) fn retain_spine<'a>(
        &'a self,
        budget: &mut crate::retained::Budget<'a>,
    ) -> Option<()> {
        let mut sequence = self;
        while sequence.with_rc(|rc| budget.first(rc))? {
            let node = sequence.node();
            if let Some(flat) = node.flat.get() {
                budget.buffer(flat)?;
                budget.children(flat)?;
            }
            sequence = match &node.part {
                Part::Empty => break,
                Part::One { value, next, .. } => {
                    budget.children(std::slice::from_ref(value))?;
                    next
                }
                Part::Many(chunk) => {
                    budget.visit()?;
                    budget.charge(size_of::<Chunk>())?;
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
}

impl Node {
    fn len(&self) -> usize {
        match &self.part {
            Part::Empty => 0,
            Part::One { len, .. } => *len,
            Part::Many(chunk) => chunk.len,
        }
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
                Some(next.node)
            }
            Part::Many(mut chunk) => {
                // A suffix can still own a deeper prefix of the shared chunk.
                chunk.items.iter_mut().for_each(crate::drop_deep);
                Some(chunk.next.node)
            }
        }
    }
}

impl fmt::Debug for Sequence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        // List length is independent of value depth; don't recurse through a
        // long uniquely owned spine. Stop at the first still-shared node.
        let mut next = self.take_rest();
        while let Some(mut node) = next.and_then(Rc::into_inner) {
            next = node.take_rest();
        }
    }
}

pub(super) struct Iter<'a> {
    node: &'a Node,
    index: usize,
}

impl Iter<'_> {
    pub(super) fn shares_remaining(&self, other: &Self) -> bool {
        std::ptr::eq(self.node, other.node) && self.index == other.index
    }
}

impl<'a> Iterator for Iter<'a> {
    type Item = &'a Value;

    fn next(&mut self) -> Option<Self::Item> {
        match &self.node.part {
            Part::Empty => None,
            Part::One { value, next, .. } => {
                *self = next.iter();
                Some(value)
            }
            Part::Many(chunk) => {
                let item = &chunk.items[self.index];
                self.index += 1;
                if self.index == chunk.items.len() {
                    *self = chunk.next.iter();
                }
                Some(item)
            }
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.node.len() - self.index;
        (len, Some(len))
    }
}

impl ExactSizeIterator for Iter<'_> {}
