use glui_runtime_core::{
    FileReader,
    backend::{Error, FileEntry, Outcome, component, file_path},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Mutex,
};

/// Volatile project data. Files and local values share a payload quota.
pub struct MemoryStorage {
    data: Mutex<Data>,
    quota: usize,
}

#[derive(Default)]
struct Data {
    files: BTreeMap<String, Vec<u8>>,
    directories: BTreeSet<String>,
    local: BTreeMap<String, Vec<u8>>,
    used: usize,
}

impl Default for MemoryStorage {
    fn default() -> Self {
        Self::new(4 * 1024 * 1024)
    }
}

impl MemoryStorage {
    pub fn new(quota: usize) -> Self {
        Self {
            data: Mutex::default(),
            quota,
        }
    }

    pub fn reset(&self) {
        *self.data.lock().unwrap() = Data::default();
    }

    pub(crate) fn read_text(&self, local: bool, path: &str) -> Outcome<String> {
        let data = self.data.lock().unwrap();
        let bytes = data.values(local, path)?.get(path).ok_or(Error::NotFound)?;
        String::from_utf8(bytes.clone()).map_err(|e| Error::Io(e.to_string()))
    }

    pub(crate) fn write(
        &self,
        local: bool,
        path: String,
        value: String,
        exclusive: bool,
    ) -> Outcome<()> {
        let mut data = self.data.lock().unwrap();
        if exclusive && (data.files.contains_key(&path) || data.directories.contains(&path)) {
            return Err(Error::AlreadyExists);
        }
        let old = data.values(local, &path)?.get(&path);
        let used = data.used - old.map_or(0, Vec::len) + value.len();
        if used > self.quota {
            return Err(Error::Io("memory storage byte quota exceeded".into()));
        }
        if old.is_none() {
            data.reserve(local, &path)?;
        }
        data.used = used;
        let values = if local {
            &mut data.local
        } else {
            &mut data.files
        };
        values.insert(path, value.into_bytes());
        Ok(())
    }

    pub(crate) fn remove(&self, local: bool, path: &str) -> Outcome<()> {
        let mut data = self.data.lock().unwrap();
        data.values(local, path)?;
        let values = if local {
            &mut data.local
        } else {
            &mut data.files
        };
        let value = values.remove(path).ok_or(Error::NotFound)?;
        data.used -= value.len();
        Ok(())
    }

    pub(crate) fn mkdir(&self, path: String) -> Outcome<()> {
        let mut data = self.data.lock().unwrap();
        if data.files.contains_key(&path) || data.directories.contains(&path) {
            return Err(Error::AlreadyExists);
        }
        data.values(false, &path)?;
        data.reserve(false, &path)?;
        data.directories.insert(path);
        Ok(())
    }

    pub(crate) fn rmdir(&self, path: &str) -> Outcome<()> {
        let mut data = self.data.lock().unwrap();
        data.directory(path)?;
        let prefix = format!("{path}/");
        if data
            .files
            .keys()
            .chain(&data.directories)
            .any(|key| key.starts_with(&prefix))
        {
            return Err(Error::Io("directory not empty".into()));
        }
        data.directories.remove(path);
        Ok(())
    }

    pub(crate) fn list(&self, path: &str) -> Outcome<Vec<FileEntry>> {
        let data = self.data.lock().unwrap();
        // As on desktop, only ListFiles accepts the empty sandbox root.
        let prefix = if path.is_empty() {
            String::new()
        } else {
            data.directory(path)?;
            format!("{path}/")
        };
        let mut entries = Vec::new();
        let dirs = data.directories.iter().map(|p| (p, true, 0));
        let files = data.files.iter().map(|(p, v)| (p, false, v.len() as u64));
        for (key, is_directory, size) in dirs.chain(files) {
            if let Some(name) = key.strip_prefix(&prefix).filter(|n| !n.contains('/')) {
                if entries.len() == 2048 {
                    return Err(Error::Io("directory exceeds the entry limit".into()));
                }
                entries.push(FileEntry {
                    name: name.into(),
                    is_directory,
                    size,
                });
            }
        }
        Ok(entries)
    }
}

fn parents(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/').map(|(i, _)| &path[..i])
}

impl Data {
    fn values(&self, local: bool, path: &str) -> Outcome<&BTreeMap<String, Vec<u8>>> {
        if local {
            return component(path)
                .then_some(&self.local)
                .ok_or(Error::InvalidPath);
        }
        if !file_path(path)
            || self.directories.contains(path)
            || parents(path).any(|p| self.files.contains_key(p))
        {
            return Err(Error::InvalidPath);
        }
        Ok(&self.files)
    }

    fn directory(&self, path: &str) -> Outcome<()> {
        if self.directories.contains(path) {
            return Ok(());
        }
        self.values(false, path)?;
        Err(if self.files.contains_key(path) {
            Error::InvalidPath
        } else {
            Error::NotFound
        })
    }

    fn reserve(&mut self, local: bool, path: &str) -> Outcome<()> {
        // Empty files and directories must also have a finite cost.
        let count = self.files.len() + self.local.len() + self.directories.len();
        let missing = parents(path)
            .filter(|p| !self.directories.contains(*p))
            .count();
        if count + missing + 1 > 8192 {
            return Err(Error::Io("memory storage entry limit exceeded".into()));
        }
        if !local && missing != 0 {
            for parent in parents(path) {
                if !self.directories.contains(parent) {
                    self.directories.insert(parent.into());
                }
            }
        }
        Ok(())
    }
}

impl FileReader for MemoryStorage {
    fn read(&self, path: &str, limit: usize) -> Option<Vec<u8>> {
        let data = self.data.lock().unwrap();
        let bytes = data.files.get(path)?;
        (bytes.len() <= limit).then(|| bytes.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_paths_and_directory_lifecycle() -> Outcome<()> {
        let store = MemoryStorage::default();
        for path in [
            "", "../x", "/abs", "a\\b", ".", "a//b", "a/./b", "a/../b", "a\0b", "b\n", "NUL",
        ] {
            assert_eq!(
                store.write(false, path.into(), "x".into(), false),
                Err(Error::InvalidPath)
            );
            assert_eq!(store.mkdir(path.into()), Err(Error::InvalidPath));
        }
        let file = "review/preview.txt";
        store.write(false, file.into(), "hello".into(), true)?;
        assert_eq!(store.read_text(false, file)?, "hello");
        assert_eq!(store.read(file, 4), None);
        assert_eq!(store.read(file, 5).unwrap(), b"hello");
        for path in [file, "review"] {
            assert_eq!(
                store.write(false, path.into(), String::new(), true),
                Err(Error::AlreadyExists)
            );
        }
        assert_eq!(
            store.mkdir(format!("{file}/child")),
            Err(Error::InvalidPath)
        );
        store.mkdir("review/z".into())?;
        store.mkdir("review/a".into())?;
        assert_eq!(store.list("")?[0].name, "review");
        let entries = store.list("review")?;
        assert_eq!(
            entries
                .iter()
                .map(|e| (e.name.as_str(), e.is_directory, e.size))
                .collect::<Vec<_>>(),
            [("a", true, 0), ("z", true, 0), ("preview.txt", false, 5)]
        );
        store.rmdir("review/a")?;
        store.rmdir("review/z")?;
        assert!(matches!(store.rmdir("review"), Err(Error::Io(_))));
        store.remove(false, file)?;
        assert!(store.list("review")?.is_empty());
        store.rmdir("review")?;
        assert_eq!(store.rmdir("review"), Err(Error::NotFound));
        Ok(())
    }

    #[test]
    fn independent_keys_share_quota_and_failed_writes_are_atomic() -> Outcome<()> {
        let store = MemoryStorage::new(4);
        store.write(true, "key".into(), "kv".into(), false)?;
        assert_eq!(store.read("key", 4), None);
        assert_eq!(store.read_text(true, "dir/key"), Err(Error::InvalidPath));
        store.write(false, "key".into(), "é".into(), false)?;
        for key in ["key", "dir/file"] {
            assert!(matches!(
                store.write(false, key.into(), "abc".into(), false),
                Err(Error::Io(_))
            ));
        }
        assert_eq!(store.list("")?.len(), 1);
        assert_eq!(store.read_text(false, "key")?, "é");
        assert_eq!(store.read_text(true, "key")?, "kv");
        store.remove(true, "key")?;
        store.write(false, "key".into(), "four".into(), false)?;
        assert_eq!(store.read_text(false, "key")?, "four");
        Ok(())
    }
}
