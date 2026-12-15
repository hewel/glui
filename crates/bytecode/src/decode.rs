use crate::Package;
use bincode::{ErrorKind, Options, de::read::BincodeRead};
use serde::{
    Deserialize,
    de::{self, Deserializer, SeqAccess, Visitor},
};
use std::{cell::Cell, fmt, io, marker::PhantomData};

// Leave room for a verifier-sized program, a full resource bundle, and the
// template and metadata. Charge logical backing storage, not on-wire sizes.
const DECODED_BYTES_LIMIT: usize = 96 * 1024 * 1024;
const COLLECTION_ELEMENTS_LIMIT: usize = 32 * 1024 * 1024;
const RESOURCE_BYTES_LIMIT: usize = 32 * 1024 * 1024;
const RESOURCE_FILES_LIMIT: usize = 4096;
const STORAGE_ERROR: &str = "expanded GLUI storage limit exceeded";
const ELEMENTS_ERROR: &str = "GLUI collection element limit exceeded";
const RESOURCES_ERROR: &str = "GLUI embedded resources exceed 32 MiB";

#[derive(Clone, Copy)]
struct Budget {
    storage: usize,
    elements: usize,
    resources: usize,
}

thread_local! {
    // Serde's field adapters do not accept a context. Scope the same ledger to
    // this synchronous, slice-backed decode; ordinary Serde users are unchanged.
    static BUDGET: Cell<Option<Budget>> = const { Cell::new(None) };
}

pub(super) fn options() -> impl Options {
    bincode::DefaultOptions::new()
        .with_little_endian()
        .with_varint_encoding()
}

pub(super) fn package(payload: &[u8]) -> bincode::Result<Package> {
    with_budget(
        payload,
        Budget {
            storage: DECODED_BYTES_LIMIT,
            elements: COLLECTION_ELEMENTS_LIMIT,
            resources: RESOURCE_BYTES_LIMIT,
        },
    )
}

fn with_budget(mut payload: &[u8], budget: Budget) -> bincode::Result<Package> {
    struct Restore<'a>(&'a Cell<Option<Budget>>, Option<Budget>);
    impl Drop for Restore<'_> {
        fn drop(&mut self) {
            self.0.set(self.1);
        }
    }

    BUDGET.with(|active| {
        let _restore = Restore(active, active.replace(Some(budget)));
        let package = options().deserialize_from_custom(Input(&mut payload))?;
        if !payload.is_empty() {
            return Err(ErrorKind::Custom("trailing GLUI package data".into()).into());
        }
        Ok(package)
    })
}

fn charge(storage: usize, elements: usize, resources: usize) -> Result<(), &'static str> {
    BUDGET.with(|active| {
        let mut budget = active.get().expect("missing GLUI decode budget");
        budget.resources = budget
            .resources
            .checked_sub(resources)
            .ok_or(RESOURCES_ERROR)?;
        budget.elements = budget
            .elements
            .checked_sub(elements)
            .ok_or(ELEMENTS_ERROR)?;
        budget.storage = budget.storage.checked_sub(storage).ok_or(STORAGE_ERROR)?;
        active.set(Some(budget));
        Ok(())
    })
}

// Bincode's generic stream reader may resize its temporary buffer from a
// declared string length. Lend a slice of the validated input instead, and
// charge all owned strings regardless of where they occur in the schema.
struct Input<'a, 'de>(&'a mut &'de [u8]);

impl<'de> Input<'_, 'de> {
    fn take(&mut self, len: usize) -> io::Result<&'de [u8]> {
        let (bytes, rest) = self
            .0
            .split_at_checked(len)
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        *self.0 = rest;
        Ok(bytes)
    }
}

impl io::Read for Input<'_, '_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let len = out.len().min(self.0.len());
        self.read_exact(&mut out[..len])?;
        Ok(len)
    }

    fn read_exact(&mut self, out: &mut [u8]) -> io::Result<()> {
        out.copy_from_slice(self.take(out.len())?);
        Ok(())
    }
}

impl<'de> BincodeRead<'de> for Input<'_, 'de> {
    fn forward_read_str<V: Visitor<'de>>(
        &mut self,
        len: usize,
        visitor: V,
    ) -> bincode::Result<V::Value> {
        let value = std::str::from_utf8(self.take(len)?).map_err(ErrorKind::InvalidUtf8Encoding)?;
        charge(len, 0, 0).map_err(<bincode::Error as de::Error>::custom)?;
        visitor.visit_borrowed_str(value)
    }

    fn get_byte_buffer(&mut self, len: usize) -> bincode::Result<Vec<u8>> {
        let bytes = self.take(len)?;
        charge(len, 0, 0).map_err(<bincode::Error as de::Error>::custom)?;
        Ok(bytes.to_vec())
    }

    fn forward_read_bytes<V: Visitor<'de>>(
        &mut self,
        len: usize,
        visitor: V,
    ) -> bincode::Result<V::Value> {
        visitor.visit_borrowed_bytes(self.take(len)?)
    }
}

pub(crate) fn serialize<T: serde::Serialize, S: serde::Serializer>(
    value: &T,
    s: S,
) -> Result<S::Ok, S::Error> {
    value.serialize(s)
}

pub(super) mod vec {
    pub(crate) use super::serialize;
    pub(crate) use super::vec as deserialize;
}

pub(super) mod reads {
    pub(crate) use super::reads as deserialize;
    pub(crate) use super::serialize;
}

pub(super) fn vec<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Vec<T>, D::Error> {
    if BUDGET.with(|active| active.get().is_none()) {
        return Vec::deserialize(d);
    }

    struct Sequence<T>(PhantomData<T>);
    impl<'de, T: Deserialize<'de>> Visitor<'de> for Sequence<T> {
        type Value = Vec<T>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a GLUI collection")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let len = seq
                .size_hint()
                .ok_or_else(|| de::Error::custom("missing GLUI sequence length"))?;
            let bytes = len
                .checked_mul(size_of::<T>())
                .ok_or_else(|| de::Error::custom(STORAGE_ERROR))?;
            charge(bytes, len, 0).map_err(de::Error::custom)?;
            let mut values = Vec::new();
            values.try_reserve_exact(len).map_err(de::Error::custom)?;
            while let Some(value) = seq.next_element()? {
                values.push(value);
            }
            Ok(values)
        }
    }

    d.deserialize_seq(Sequence(PhantomData))
}

pub(super) fn reads<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<u16>>, D::Error> {
    #[derive(Deserialize)]
    struct Reads(#[serde(deserialize_with = "vec")] Vec<u16>);

    Option::<Reads>::deserialize(d).map(|reads| reads.map(|reads| reads.0))
}

pub(super) mod assets {
    use super::*;
    use serde::{Serialize, Serializer, de::MapAccess, ser::SerializeMap};
    use std::collections::BTreeMap;

    pub(crate) fn serialize<S: Serializer>(
        assets: &BTreeMap<String, Vec<u8>>,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        if s.is_human_readable() {
            return assets.serialize(s);
        }

        struct Bytes<'a>(&'a [u8]);
        impl Serialize for Bytes<'_> {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_bytes(self.0)
            }
        }

        let mut map = s.serialize_map(Some(assets.len()))?;
        for (name, bytes) in assets {
            map.serialize_entry(name, &Bytes(bytes))?;
        }
        map.end()
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        d: D,
    ) -> Result<BTreeMap<String, Vec<u8>>, D::Error> {
        if BUDGET.with(|active| active.get().is_none()) {
            return BTreeMap::deserialize(d);
        }

        struct Assets;
        impl<'de> Visitor<'de> for Assets {
            type Value = BTreeMap<String, Vec<u8>>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a GLUI resource map")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let len = map
                    .size_hint()
                    .ok_or_else(|| de::Error::custom("missing GLUI resource count"))?;
                if len > RESOURCE_FILES_LIMIT {
                    return Err(de::Error::custom(
                        "GLUI contains more than 4096 embedded resources",
                    ));
                }
                // Include sparse tree nodes and their key/value slots; resource
                // names and contents themselves are charged separately.
                charge(len * 1024, len, 0).map_err(de::Error::custom)?;
                let mut assets = BTreeMap::new();
                while let Some((name, Bytes(bytes))) = map.next_entry()? {
                    assets.insert(name, bytes);
                }
                Ok(assets)
            }
        }

        struct Bytes(Vec<u8>);
        impl<'de> Deserialize<'de> for Bytes {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                struct Blob;
                impl<'de> Visitor<'de> for Blob {
                    type Value = Bytes;

                    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                        f.write_str("embedded resource bytes")
                    }

                    fn visit_borrowed_bytes<E: de::Error>(
                        self,
                        bytes: &'de [u8],
                    ) -> Result<Bytes, E> {
                        charge(bytes.len(), 0, bytes.len()).map_err(de::Error::custom)?;
                        Ok(Bytes(bytes.to_vec()))
                    }
                }
                d.deserialize_bytes(Blob)
            }
        }

        d.deserialize_map(Assets)
    }
}

#[cfg(test)]
mod tests;
