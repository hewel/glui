//! Each native event loop runs one project. Workers receive immutable handles;
//! replacing a bundle never changes an in-flight decode's input bytes.
use crate::app::effects::storage::Storage;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    sync::{Arc, Weak},
};

#[derive(Default)]
struct Assets {
    generation: u64,
    files: Weak<Storage>,
    bytes: BTreeMap<String, Arc<Vec<u8>>>,
}

thread_local! {
    static ACTIVE: RefCell<Assets> = RefCell::default();
}

pub(crate) fn storage() -> Option<Arc<Storage>> {
    ACTIVE.with_borrow(|a| a.files.upgrade())
}

pub(crate) fn install(bundle: BTreeMap<String, Vec<u8>>, files: Option<Arc<Storage>>) {
    // Never hold the app's storage lease open after the last window closes.
    let files = files.as_ref().map(Arc::downgrade).unwrap_or_default();
    ACTIVE.with_borrow_mut(|active| {
        if active.files.ptr_eq(&files)
            && bundle.len() == active.bytes.len()
            && bundle
                .iter()
                .all(|(k, v)| active.bytes.get(k).is_some_and(|b| b.as_ref() == v))
        {
            return;
        }
        active.generation += 1;
        active.files = files;
        active.bytes = bundle
            .into_iter()
            .map(|(key, value)| (key, Arc::new(value)))
            .collect();
    });
}

pub(crate) fn generation() -> u64 {
    ACTIVE.with_borrow(|a| a.generation)
}

pub(crate) fn get(name: &str) -> Option<Arc<Vec<u8>>> {
    ACTIVE.with_borrow(|a| a.bytes.get(name).cloned())
}

pub(crate) fn fonts() -> Vec<Arc<Vec<u8>>> {
    ACTIVE.with_borrow(|a| {
        a.bytes
            .iter()
            .filter_map(|(key, bytes)| {
                let (_, ext) = key.rsplit_once('.')?;
                (ext.eq_ignore_ascii_case("ttf") || ext.eq_ignore_ascii_case("otf"))
                    .then(|| bytes.clone())
            })
            .collect()
    })
}
