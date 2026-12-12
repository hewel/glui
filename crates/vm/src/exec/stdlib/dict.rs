use super::{Execution, Value, error_nil, ok, target};
use anyhow::{Result, bail, ensure};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use ui_bytecode::{Native, Program};

/// The backing store for Gleam Dict (and, through its Gleam body, Set).
/// A compressed binary hash trie shares every branch outside the updated path.
#[derive(Debug, Default)]
pub struct Dict(Option<Rc<Node>>);

#[derive(Debug)]
struct Node {
    representative: u64,
    len: usize,
    item_depth: usize,
    contains_closure: bool,
    tree: Tree,
}

#[derive(Debug)]
enum Tree {
    Leaf(Vec<(Value, Value)>),
    Branch {
        bit: u64,
        left: Rc<Node>,
        right: Rc<Node>,
    },
}

impl Dict {
    pub(crate) fn depth(&self) -> usize {
        1 + self.0.as_ref().map_or(0, |node| node.item_depth)
    }

    pub(crate) fn contains_closure(&self) -> bool {
        self.0.as_ref().is_some_and(|node| node.contains_closure)
    }

    fn len(&self) -> usize {
        self.0.as_ref().map_or(0, |node| node.len)
    }

    pub(in crate::exec) fn equal(
        &self,
        other: &Self,
        vm: &mut Execution,
        nesting: usize,
    ) -> Result<bool> {
        if self.len() != other.len() {
            return Ok(false);
        }
        self.visit(&mut |hash, key, left| {
            let Some(right) = other.get_hashed(hash, key, vm, nesting)? else {
                return Ok(false);
            };
            vm.same(left, right, nesting)
        })
    }

    fn get<'a>(&'a self, key: &Value, vm: &mut Execution) -> Result<Option<&'a Value>> {
        self.get_hashed(hash(vm, key)?, key, vm, 0)
    }

    fn get_hashed<'a>(
        &'a self,
        hash: u64,
        key: &Value,
        vm: &mut Execution,
        nesting: usize,
    ) -> Result<Option<&'a Value>> {
        let Some(mut node) = self.0.as_deref() else {
            return Ok(None);
        };
        loop {
            vm.spend(1)?;
            match &node.tree {
                Tree::Leaf(entries) => {
                    if node.representative != hash {
                        return Ok(None);
                    }
                    for (stored, value) in entries {
                        if vm.same(stored, key, nesting)? {
                            return Ok(Some(value));
                        }
                    }
                    return Ok(None);
                }
                Tree::Branch { bit, left, right } => node = side(hash, *bit, left, right),
            }
        }
    }

    fn insert(&self, key: &Value, value: &Value, vm: &mut Execution) -> Result<Value> {
        self.insert_hashed(hash(vm, key)?, key, value, vm)?.value()
    }

    fn insert_hashed(
        &self,
        hash: u64,
        key: &Value,
        value: &Value,
        vm: &mut Execution,
    ) -> Result<Self> {
        let node = match &self.0 {
            Some(node) => node.insert(hash, key, value, vm)?,
            None => Node::leaf(hash, vec![(key.clone(), value.clone())]),
        };
        Ok(Self(Some(node)))
    }

    fn value(self) -> Result<Value> {
        ensure!(
            self.depth() <= super::super::VALUE_DEPTH_LIMIT,
            "value nesting limit exceeded"
        );
        Ok(Value::Dict(Rc::new(self)))
    }

    fn visit(&self, f: &mut impl FnMut(u64, &Value, &Value) -> Result<bool>) -> Result<bool> {
        self.0.as_deref().map_or(Ok(true), |node| node.visit(f))
    }
}

impl Node {
    fn leaf(hash: u64, entries: Vec<(Value, Value)>) -> Rc<Self> {
        let mut item_depth = 0;
        let mut contains_closure = false;
        for (key, value) in &entries {
            item_depth = item_depth.max(key.depth()).max(value.depth());
            contains_closure |= key.contains_closure() || value.contains_closure();
        }
        Rc::new(Self {
            representative: hash,
            len: entries.len(),
            item_depth,
            contains_closure,
            tree: Tree::Leaf(entries),
        })
    }

    fn branch(bit: u64, left: Rc<Self>, right: Rc<Self>) -> Rc<Self> {
        Rc::new(Self {
            representative: left.representative,
            len: left.len + right.len,
            item_depth: left.item_depth.max(right.item_depth),
            contains_closure: left.contains_closure || right.contains_closure,
            tree: Tree::Branch { bit, left, right },
        })
    }

    fn insert(
        self: &Rc<Self>,
        hash: u64,
        key: &Value,
        value: &Value,
        vm: &mut Execution,
    ) -> Result<Rc<Self>> {
        vm.spend(1)?;
        let differences = self.representative ^ hash;
        let split = (1_u64 << 63)
            .checked_shr(differences.leading_zeros())
            .unwrap_or(0);
        match &self.tree {
            Tree::Branch { bit, left, right } if split <= *bit => {
                if hash & bit == 0 {
                    Ok(Self::branch(
                        *bit,
                        left.insert(hash, key, value, vm)?,
                        right.clone(),
                    ))
                } else {
                    Ok(Self::branch(
                        *bit,
                        left.clone(),
                        right.insert(hash, key, value, vm)?,
                    ))
                }
            }
            Tree::Leaf(existing) if split == 0 => {
                let mut matched = None;
                for (index, (stored, _)) in existing.iter().enumerate() {
                    if vm.same(stored, key, 0)? {
                        matched = Some(index);
                        break;
                    }
                }
                vm.spend(existing.len())?;
                let mut entries =
                    Vec::with_capacity(existing.len() + usize::from(matched.is_none()));
                entries.extend(existing.iter().cloned());
                if let Some(index) = matched {
                    entries[index].1 = value.clone();
                } else {
                    entries.push((key.clone(), value.clone()));
                }
                Ok(Self::leaf(hash, entries))
            }
            _ => {
                let new = Self::leaf(hash, vec![(key.clone(), value.clone())]);
                Ok(if hash & split == 0 {
                    Self::branch(split, new, self.clone())
                } else {
                    Self::branch(split, self.clone(), new)
                })
            }
        }
    }

    fn delete(
        self: &Rc<Self>,
        hash: u64,
        key: &Value,
        vm: &mut Execution,
    ) -> Result<Option<Rc<Self>>> {
        vm.spend(1)?;
        match &self.tree {
            Tree::Leaf(entries) if self.representative == hash => {
                for (index, (stored, _)) in entries.iter().enumerate() {
                    if vm.same(stored, key, 0)? {
                        if entries.len() == 1 {
                            return Ok(None);
                        }
                        vm.spend(entries.len() - 1)?;
                        let entries = entries[..index]
                            .iter()
                            .chain(&entries[index + 1..])
                            .cloned()
                            .collect();
                        return Ok(Some(Self::leaf(hash, entries)));
                    }
                }
                Ok(Some(self.clone()))
            }
            Tree::Leaf(_) => Ok(Some(self.clone())),
            Tree::Branch { bit, left, right } => {
                let left_side = hash & bit == 0;
                let (child, sibling) = if left_side {
                    (left, right)
                } else {
                    (right, left)
                };
                let node = match child.delete(hash, key, vm)? {
                    None => sibling.clone(),
                    Some(next) if Rc::ptr_eq(&next, child) => self.clone(),
                    Some(next) if left_side => Self::branch(*bit, next, right.clone()),
                    Some(next) => Self::branch(*bit, left.clone(), next),
                };
                Ok(Some(node))
            }
        }
    }

    fn visit(&self, f: &mut impl FnMut(u64, &Value, &Value) -> Result<bool>) -> Result<bool> {
        match &self.tree {
            Tree::Leaf(entries) => {
                for (key, value) in entries {
                    if !f(self.representative, key, value)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            Tree::Branch { left, right, .. } => Ok(left.visit(f)? && right.visit(f)?),
        }
    }

    fn map(&self, f: &mut impl FnMut(&Value, &Value) -> Result<Value>) -> Result<Rc<Self>> {
        Ok(match &self.tree {
            Tree::Leaf(entries) => {
                let mut mapped = Vec::with_capacity(entries.len());
                for (key, value) in entries {
                    mapped.push((key.clone(), f(key, value)?));
                }
                Self::leaf(self.representative, mapped)
            }
            Tree::Branch { bit, left, right } => Self::branch(*bit, left.map(f)?, right.map(f)?),
        })
    }
}

fn side<'a, T>(hash: u64, bit: u64, left: &'a T, right: &'a T) -> &'a T {
    if hash & bit == 0 { left } else { right }
}

fn hash(vm: &mut Execution, value: &Value) -> Result<u64> {
    let mut hasher = DefaultHasher::new();
    hash_into(vm, value, &mut hasher)?;
    Ok(hasher.finish())
}

fn hash_into(vm: &mut Execution, value: &Value, hasher: &mut DefaultHasher) -> Result<()> {
    vm.spend(1)?;
    std::mem::discriminant(value).hash(hasher);
    match value {
        Value::Int(value) => value.hash(hasher),
        Value::Float(value) => (if *value == 0.0 { 0 } else { value.to_bits() }).hash(hasher),
        Value::Bool(value) => value.hash(hasher),
        Value::Text(text) => {
            vm.spend(text.len())?;
            text.hash(hasher);
        }
        Value::Variant(variant) => {
            variant.tag.hash(hasher);
            variant.fields.len().hash(hasher);
            for value in &variant.fields {
                hash_into(vm, value, hasher)?;
            }
        }
        Value::List(_) => {
            for value in value.list_iter()? {
                hash_into(vm, value, hasher)?;
            }
            // Terminate lists distinctly when they occur inside another sequence.
            0xff_u8.hash(hasher);
        }
        Value::Closure(closure) => {
            closure.function.hash(hasher);
            closure.captures.len().hash(hasher);
            for value in &closure.captures {
                hash_into(vm, value, hasher)?;
            }
        }
        Value::BitArray(bits) => {
            vm.spend(bits.len())?;
            bits.len().hash(hasher);
            // Hash logical bit content regardless of where the slice begins.
            for index in 0..bits.len() {
                bits.bit(index).hash(hasher);
            }
        }
        Value::Dict(dict) => {
            dict.len().hash(hasher);
            let mut combined = 0;
            dict.visit(&mut |key_hash, _, value| {
                let mut entry = DefaultHasher::new();
                key_hash.hash(&mut entry);
                hash_into(vm, value, &mut entry)?;
                combined ^= entry.finish();
                Ok(true)
            })?;
            combined.hash(hasher);
        }
    }
    Ok(())
}

fn dict(value: &Value) -> Result<&Rc<Dict>> {
    let Value::Dict(dict) = value else {
        bail!("expected a dictionary")
    };
    Ok(dict)
}

impl Execution {
    pub(super) fn native_dict<'a>(
        &mut self,
        program: &Program,
        op: Native,
        get: impl Fn(usize) -> &'a Value,
        depth: usize,
    ) -> Result<Value> {
        use Native::*;
        match op {
            DictNew => Dict::default().value(),
            DictSize => Ok(Value::Int(i64::try_from(dict(get(0))?.len())?)),
            DictHasKey => Ok(Value::Bool(dict(get(1))?.get(get(0), self)?.is_some())),
            DictGet => match dict(get(0))?.get(get(1), self)? {
                Some(value) => ok(value.clone()),
                None => error_nil(),
            },
            DictInsert => dict(get(2))?.insert(get(0), get(1), self),
            DictDelete => {
                let original = dict(get(1))?;
                let Some(root) = &original.0 else {
                    return Ok(get(1).clone());
                };
                let key = get(0);
                let updated = root.delete(hash(self, key)?, key, self)?;
                if updated.as_ref().is_some_and(|next| Rc::ptr_eq(root, next)) {
                    Ok(get(1).clone())
                } else {
                    Dict(updated).value()
                }
            }
            DictFold => {
                let closure = get(0).closure()?;
                let function = target(program, closure.function, closure.captures.len() + 3)?;
                let mut accumulator = get(1).clone();
                dict(get(2))?.visit(&mut |_, key, value| {
                    accumulator = self.call(
                        program,
                        function,
                        &closure.captures,
                        [key, value, &accumulator].into_iter(),
                        depth + 1,
                    )?;
                    Ok(true)
                })?;
                Ok(accumulator)
            }
            DictMap => {
                let closure = get(0).closure()?;
                let function = target(program, closure.function, closure.captures.len() + 2)?;
                let root = dict(get(1))?
                    .0
                    .as_ref()
                    .map(|node| {
                        node.map(&mut |key, value| {
                            self.call(
                                program,
                                function,
                                &closure.captures,
                                [key, value].into_iter(),
                                depth + 1,
                            )
                        })
                    })
                    .transpose()?;
                Dict(root).value()
            }
            DictUpdate => {
                let key = get(0);
                let dict = dict(get(3))?;
                let hash = hash(self, key)?;
                let updated;
                let value = match dict.get_hashed(hash, key, self, 0)? {
                    Some(value) => {
                        let closure = get(1).closure()?;
                        let function =
                            target(program, closure.function, closure.captures.len() + 1)?;
                        updated = self.call(
                            program,
                            function,
                            &closure.captures,
                            std::iter::once(value),
                            depth + 1,
                        )?;
                        &updated
                    }
                    None => get(2),
                };
                dict.insert_hashed(hash, key, value, self)?.value()
            }
            _ => unreachable!("not a dictionary instruction"),
        }
    }
}
