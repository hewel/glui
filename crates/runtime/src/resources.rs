//! Windows share a project's bundle. Decode jobs capture their inputs before
//! dispatch, so a reload cannot redirect work already in flight.
use std::{
    collections::BTreeMap,
    sync::{
        Arc, RwLock, Weak,
        atomic::{AtomicU64, Ordering},
    },
};

fn next_generation() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

pub(crate) trait FileReader: Send + Sync {
    fn read(&self, path: &str, limit: usize) -> Option<Vec<u8>>;
}

struct Bundle {
    generation: u64,
    files: Option<Weak<dyn FileReader>>,
    bytes: BTreeMap<String, Arc<Vec<u8>>>,
}

pub(crate) struct ProjectResources(RwLock<Bundle>);

impl ProjectResources {
    pub(crate) fn empty() -> Arc<Self> {
        Arc::new(Self(RwLock::new(Bundle {
            generation: next_generation(),
            files: None,
            bytes: BTreeMap::new(),
        })))
    }

    pub(crate) fn replace(
        &self,
        assets: BTreeMap<String, Vec<u8>>,
        files: Option<Arc<dyn FileReader>>,
    ) {
        let bytes = assets.into_iter().map(|(k, v)| (k, Arc::new(v))).collect();
        *self.0.write().unwrap() = Bundle {
            generation: next_generation(),
            files: files.as_ref().map(Arc::downgrade),
            bytes,
        };
    }

    pub(crate) fn generation(&self) -> u64 {
        self.0.read().unwrap().generation
    }

    pub(crate) fn bytes(&self, key: &str) -> Option<Arc<Vec<u8>>> {
        self.0.read().unwrap().bytes.get(key).cloned()
    }

    pub(crate) fn fonts(&self) -> Vec<Arc<Vec<u8>>> {
        self.0
            .read()
            .unwrap()
            .bytes
            .iter()
            .filter_map(|(key, bytes)| {
                let (_, ext) = key.rsplit_once('.')?;
                (ext.eq_ignore_ascii_case("ttf") || ext.eq_ignore_ascii_case("otf"))
                    .then(|| bytes.clone())
            })
            .collect()
    }

    /// Capture the current sandbox now, but defer disk I/O to the decode worker.
    pub(crate) fn read_file(&self, path: &Arc<str>) -> Option<FileRead> {
        Some(FileRead {
            storage: self.0.read().unwrap().files.as_ref()?.upgrade()?,
            path: Arc::clone(path),
        })
    }
}

#[derive(Clone)]
pub(crate) struct FileRead {
    storage: Arc<dyn FileReader>,
    path: Arc<str>,
}

impl FileRead {
    pub(crate) fn read(&self, limit: usize) -> Option<Vec<u8>> {
        self.storage.read(&self.path, limit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projects_do_not_alias_empty_or_conflicting_bundles() {
        let a = ProjectResources::empty();
        let b = ProjectResources::empty();
        assert_ne!(a.generation(), b.generation());
        a.replace([("logo.png".into(), vec![1])].into(), None);
        b.replace([("logo.png".into(), vec![2])].into(), None);
        assert_eq!(a.bytes("logo.png").unwrap().as_slice(), &[1]);
        assert_eq!(b.bytes("logo.png").unwrap().as_slice(), &[2]);
    }
}
