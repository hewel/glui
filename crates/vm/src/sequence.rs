use std::{cell::OnceCell, fmt, rc::Rc};

use anyhow::{Context, Result};

use crate::{Metadata, Value};

// A literal is one chunk, and a prepend or tail operation never copies an
// existing chunk. The slice API only materializes a linked list on demand.
pub struct Sequence {
    chunk: Option<Rc<Chunk>>,
    offset: usize,
    flat: OnceCell<Vec<Value>>,
}

struct Chunk {
    data: ChunkData,
    next: Sequence,
    len: usize,
}

enum ChunkData {
    One(Value, Metadata),
    Many(Vec<Value>, Vec<Metadata>),
}

impl Chunk {
    fn items(&self) -> &[Value] {
        match &self.data {
            ChunkData::One(value, _) => std::slice::from_ref(value),
            ChunkData::Many(values, _) => values,
        }
    }
}

impl Sequence {
    fn at(chunk: Option<Rc<Chunk>>, offset: usize) -> Self {
        Self {
            chunk,
            offset,
            flat: OnceCell::new(),
        }
    }

    fn copy_tail(tail: Option<&Self>) -> Self {
        tail.map_or_else(
            || Self::at(None, 0),
            |tail| Self::at(tail.chunk.clone(), tail.offset),
        )
    }

    pub(super) fn prepend_one(item: Value, tail: Option<&Self>) -> Result<Self> {
        let next = Self::copy_tail(tail);
        let len = next.len().checked_add(1).context("list length overflow")?;
        let mut metadata = next.metadata();
        metadata.include(&item)?;
        let chunk = Chunk {
            data: ChunkData::One(item, metadata),
            next,
            len,
        };
        Ok(Self::at(Some(Rc::new(chunk)), 0))
    }

    pub(super) fn prepend(mut items: Vec<Value>, tail: Option<&Self>) -> Result<Self> {
        match items.len() {
            0 => return Ok(Self::copy_tail(tail)),
            1 => return Self::prepend_one(items.pop().expect("one item"), tail),
            _ => {}
        }
        let next = Self::copy_tail(tail);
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
        let chunk = Chunk {
            data: ChunkData::Many(items, suffix),
            next,
            len,
        };
        Ok(Self::at(Some(Rc::new(chunk)), 0))
    }

    pub(super) fn metadata(&self) -> Metadata {
        match self.chunk.as_deref().map(|chunk| &chunk.data) {
            None => Metadata {
                depth: 1,
                contains_closure: false,
            },
            Some(ChunkData::One(_, metadata)) => *metadata,
            Some(ChunkData::Many(_, suffix)) => suffix[self.offset],
        }
    }

    pub(super) fn len(&self) -> usize {
        self.chunk
            .as_ref()
            .map_or(0, |chunk| chunk.len - self.offset)
    }

    pub(super) fn tail(&self) -> Result<Self> {
        let chunk = self
            .chunk
            .as_ref()
            .context("cannot read the tail of an empty list")?;
        if self.offset + 1 < chunk.items().len() {
            Ok(Self::at(Some(Rc::clone(chunk)), self.offset + 1))
        } else {
            Ok(Self::at(chunk.next.chunk.clone(), chunk.next.offset))
        }
    }

    pub(super) fn as_slice(&self) -> &[Value] {
        let Some(chunk) = self.chunk.as_ref() else {
            return &[];
        };
        if chunk.next.chunk.is_none() {
            return &chunk.items()[self.offset..];
        }
        self.flat.get_or_init(|| self.iter().cloned().collect())
    }

    pub(super) fn iter(&self) -> Iter<'_> {
        Iter {
            chunk: self.chunk.as_deref(),
            offset: self.offset,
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
        // List length is independent of value depth; don't recurse into the
        // rest of a long uniquely owned list while tearing down its chunks.
        let mut next = self.chunk.take();
        while let Some(chunk) = next {
            let Ok(mut chunk) = Rc::try_unwrap(chunk) else {
                break;
            };
            next = chunk.next.chunk.take();
        }
    }
}

pub(super) struct Iter<'a> {
    chunk: Option<&'a Chunk>,
    offset: usize,
}

impl Iter<'_> {
    pub(super) fn shares_remaining(&self, other: &Self) -> bool {
        self.offset == other.offset
            && std::ptr::eq(
                self.chunk.map_or(std::ptr::null(), std::ptr::from_ref),
                other.chunk.map_or(std::ptr::null(), std::ptr::from_ref),
            )
    }
}

impl<'a> Iterator for Iter<'a> {
    type Item = &'a Value;

    fn next(&mut self) -> Option<Self::Item> {
        let chunk = self.chunk?;
        let items = chunk.items();
        let item = &items[self.offset];
        self.offset += 1;
        if self.offset == items.len() {
            self.chunk = chunk.next.chunk.as_deref();
            self.offset = chunk.next.offset;
        }
        Some(item)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.chunk.map_or(0, |chunk| chunk.len - self.offset);
        (len, Some(len))
    }
}

impl ExactSizeIterator for Iter<'_> {}
