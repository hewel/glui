use std::borrow::Cow;

use anyhow::{Context, Result, anyhow, bail, ensure};

pub(crate) mod direct;
#[cfg(any(test, feature = "gui-bench"))]
pub(crate) mod json;
#[cfg(feature = "gui-bench")]
pub(crate) mod schema {
    include!("../build/schema.rs");
}

pub(crate) use direct::decode;
#[cfg(any(test, feature = "gui-bench"))]
pub(crate) use json::decode_json;

pub(crate) type Id = u32;
pub(crate) const MAX_OPS: usize = 65_536;
const MAX_STRING_BYTES: usize = 1 << 20;
const MAX_BATCH_STRING_BYTES: usize = 8 << 20;
const MAX_FIELDS: usize = 4;
const MAX_OPCODE_BYTES: usize = "scrollIntoView".len();

#[derive(Debug, Eq)]
pub(crate) enum Name<'a> {
    Dynamic(Cow<'a, str>),
    #[cfg(feature = "gui-bench")]
    Known(&'static blitz_dom::LocalName),
}

impl<'a> From<&'a str> for Name<'a> {
    fn from(name: &'a str) -> Self {
        Self::Dynamic(Cow::Borrowed(name))
    }
}

impl std::ops::Deref for Name<'_> {
    type Target = str;

    fn deref(&self) -> &str {
        match self {
            Self::Dynamic(name) => name,
            #[cfg(feature = "gui-bench")]
            Self::Known(name) => name,
        }
    }
}

impl PartialEq for Name<'_> {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl Name<'_> {
    fn into_owned(self) -> Name<'static> {
        match self {
            Self::Dynamic(name) => Name::Dynamic(Cow::Owned(name.into_owned())),
            #[cfg(feature = "gui-bench")]
            Self::Known(name) => Name::Known(name),
        }
    }

    pub(crate) fn local(&self) -> blitz_dom::LocalName {
        match self {
            Self::Dynamic(name) => name.as_ref().into(),
            #[cfg(feature = "gui-bench")]
            Self::Known(name) => (*name).clone(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Op<'a> {
    Element(Id, Name<'a>),
    Text(Id, Cow<'a, str>),
    SetText(Id, Cow<'a, str>),
    Attr(Id, Name<'a>, Option<Cow<'a, str>>),
    #[cfg(feature = "gui-bench")]
    Variable(Id, Cow<'a, str>, Option<Cow<'a, str>>),
    Insert(Id, Id, Option<Id>),
    Remove(Id),
    Prop(Id, Name<'a>, Option<Cow<'a, str>>),
    ScrollTo(Id, u32, u32),
    Focus(Id),
    ScrollIntoView(Id),
    Listen(Id, u32),
    Decide(Id, u32),
}

impl Op<'_> {
    pub(crate) fn into_owned(self) -> Op<'static> {
        fn own(s: Cow<'_, str>) -> Cow<'static, str> {
            Cow::Owned(s.into_owned())
        }

        match self {
            Self::Element(id, name) => Op::Element(id, name.into_owned()),
            Self::Text(id, text) => Op::Text(id, own(text)),
            Self::SetText(id, text) => Op::SetText(id, own(text)),
            Self::Attr(id, name, value) => Op::Attr(id, name.into_owned(), value.map(own)),
            #[cfg(feature = "gui-bench")]
            Self::Variable(id, name, value) => Op::Variable(id, own(name), value.map(own)),
            Self::Insert(parent, id, anchor) => Op::Insert(parent, id, anchor),
            Self::Remove(id) => Op::Remove(id),
            Self::Prop(id, name, value) => Op::Prop(id, name.into_owned(), value.map(own)),
            Self::ScrollTo(id, x, y) => Op::ScrollTo(id, x, y),
            Self::Focus(id) => Op::Focus(id),
            Self::ScrollIntoView(id) => Op::ScrollIntoView(id),
            Self::Listen(id, mask) => Op::Listen(id, mask),
            Self::Decide(id, flags) => Op::Decide(id, flags),
        }
    }
}

pub(crate) trait Tuple<'a> {
    fn len(&self) -> usize;
    fn number(&self, field: usize) -> Option<f64>;
    fn is_null(&self, field: usize) -> bool;
    fn string(&mut self, field: usize, max_bytes: usize) -> Result<Cow<'a, str>>;
}

pub(crate) struct Batch<'a> {
    pub(crate) ops: Vec<Op<'a>>,
    string_bytes_left: usize,
}

impl<'a> Batch<'a> {
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            ops: Vec::with_capacity(capacity),
            string_bytes_left: MAX_BATCH_STRING_BYTES,
        }
    }

    fn push(&mut self, tuple: impl Tuple<'a>) -> Result<()> {
        self.push_direct(tuple, None)
    }

    fn push_direct(
        &mut self,
        tuple: impl Tuple<'a>,
        classes: Option<&'static [&'static str]>,
    ) -> Result<()> {
        let op = self
            .decode_tuple(tuple, classes)
            .map_err(|err| anyhow!("operation {}: {err:#}", self.ops.len()))?;
        self.ops.push(op);
        Ok(())
    }

    #[cfg(feature = "gui-bench")]
    pub(crate) fn push_numeric(&mut self, tuple: impl Tuple<'a>) -> Result<()> {
        let op = self
            .numeric(tuple)
            .map_err(|err| anyhow!("operation {}: {err:#}", self.ops.len()))?;
        self.ops.push(op);
        Ok(())
    }

    #[cfg(feature = "gui-bench")]
    fn numeric_name(
        &mut self,
        tuple: &mut impl Tuple<'a>,
        field: usize,
        table: &'static [blitz_dom::LocalName],
    ) -> Result<Name<'a>> {
        if tuple.number(field).is_none() {
            return self.read_name(tuple, field);
        }
        let index = read_id(tuple, field)?;
        Ok(Name::Known(
            table
                .get(index as usize)
                .context("name index out of bounds")?,
        ))
    }

    fn decode_tuple(
        &mut self,
        mut tuple: impl Tuple<'a>,
        classes: Option<&'static [&'static str]>,
    ) -> Result<Op<'a>> {
        ensure!(
            tuple.len() != 0 && tuple.len() <= MAX_FIELDS,
            "invalid tuple length"
        );
        let kind = self.read_string(&mut tuple, 0, MAX_OPCODE_BYTES)?;
        #[cfg(not(feature = "gui-bench"))]
        let _ = classes;
        #[cfg(feature = "gui-bench")]
        if let Some(classes) = classes {
            match kind.as_ref() {
                "styleId" => {
                    ensure!(tuple.len() == 3, "invalid style ID tuple");
                    let id = read_id(&tuple, 1)?;
                    let style = read_id(&tuple, 2)?;
                    let class = classes.get(style as usize).context("unknown style ID")?;
                    ensure!(
                        class.len() <= self.string_bytes_left,
                        "expanded class limit exceeded"
                    );
                    self.string_bytes_left -= class.len();
                    static CLASS: blitz_dom::LocalName = blitz_dom::local_name!("class");
                    return Ok(Op::Attr(
                        id,
                        Name::Known(&CLASS),
                        Some(Cow::Borrowed(class)),
                    ));
                }
                "var" => {
                    ensure!(tuple.len() == 4, "invalid variable tuple");
                    let id = read_id(&tuple, 1)?;
                    let name = self.read_string(&mut tuple, 2, MAX_STRING_BYTES)?;
                    ensure!(
                        name.starts_with("--")
                            && name.len() > 2
                            && name
                                .bytes()
                                .skip(2)
                                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')),
                        "invalid CSS variable"
                    );
                    return Ok(Op::Variable(id, name, self.optional_string(&mut tuple, 3)?));
                }
                _ => {}
            }
        }
        let arity = match kind.as_ref() {
            "el" | "text" | "setText" | "listen" | "decide" => 3,
            "attr" | "insert" | "prop" | "scrollTo" => 4,
            "remove" | "focus" | "scrollIntoView" => 2,
            _ => bail!("field 0: unknown opcode"),
        };
        ensure!(
            tuple.len() == arity,
            "wrong tuple length (expected {arity})"
        );
        let id = read_id(&tuple, 1)?;
        Ok(match kind.as_ref() {
            "el" => Op::Element(id, self.read_name(&mut tuple, 2)?),
            "text" => Op::Text(id, self.read_string(&mut tuple, 2, MAX_STRING_BYTES)?),
            "setText" => Op::SetText(id, self.read_string(&mut tuple, 2, MAX_STRING_BYTES)?),
            "attr" => {
                let name = self.read_name(&mut tuple, 2)?;
                Op::Attr(id, name, self.optional_string(&mut tuple, 3)?)
            }
            "insert" => Op::Insert(id, read_id(&tuple, 2)?, read_anchor(&tuple, 3)?),
            "remove" => Op::Remove(id),
            "prop" => {
                let name = self.read_name(&mut tuple, 2)?;
                Op::Prop(id, name, self.optional_string(&mut tuple, 3)?)
            }
            "scrollTo" => Op::ScrollTo(id, read_u32(&tuple, 2)?, read_u32(&tuple, 3)?),
            "focus" => Op::Focus(id),
            "scrollIntoView" => Op::ScrollIntoView(id),
            "listen" => Op::Listen(id, read_u32(&tuple, 2)?),
            "decide" => Op::Decide(id, read_u32(&tuple, 2)?),
            _ => unreachable!("opcode validated by arity check"),
        })
    }

    fn read_string(
        &mut self,
        tuple: &mut impl Tuple<'a>,
        field: usize,
        max_bytes: usize,
    ) -> Result<Cow<'a, str>> {
        let value = tuple
            .string(field, max_bytes.min(self.string_bytes_left))
            .with_context(|| format!("field {field}"))?;
        self.string_bytes_left -= value.len();
        Ok(value)
    }

    fn optional_string(
        &mut self,
        tuple: &mut impl Tuple<'a>,
        field: usize,
    ) -> Result<Option<Cow<'a, str>>> {
        if tuple.is_null(field) {
            Ok(None)
        } else {
            self.read_string(tuple, field, MAX_STRING_BYTES).map(Some)
        }
    }

    fn read_name(&mut self, tuple: &mut impl Tuple<'a>, field: usize) -> Result<Name<'a>> {
        let name = self.read_string(tuple, field, MAX_STRING_BYTES)?;
        // Use an ASCII subset of XML names for the bridge's HTML local names.
        let mut bytes = name.bytes();
        ensure!(
            bytes
                .next()
                .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
                && bytes
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':')),
            "field {field}: invalid name"
        );
        Ok(Name::Dynamic(name))
    }
}

fn read_anchor<'a>(tuple: &impl Tuple<'a>, field: usize) -> Result<Option<Id>> {
    if tuple.is_null(field) {
        Ok(None)
    } else {
        read_id(tuple, field).map(Some)
    }
}

fn read_id<'a>(tuple: &impl Tuple<'a>, field: usize) -> Result<Id> {
    u32_field(tuple, field).with_context(|| format!("field {field}: expected a u32 logical id"))
}

fn read_u32<'a>(tuple: &impl Tuple<'a>, field: usize) -> Result<u32> {
    u32_field(tuple, field).with_context(|| format!("field {field}: expected a u32"))
}

fn u32_field<'a>(tuple: &impl Tuple<'a>, field: usize) -> Option<u32> {
    tuple
        .number(field)
        .filter(|n| (0.0..=f64::from(u32::MAX)).contains(n) && n.fract() == 0.0)
        .map(|n| n as u32)
}
