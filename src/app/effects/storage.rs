use std::env;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
#[cfg(unix)]
use cap_fs_ext::{OpenOptionsExt, OsMetadataExt};
#[cfg(unix)]
use cap_std::fs::DirBuilderExt;
use cap_std::fs::{Dir, DirBuilder, Metadata, OpenOptions};
use cap_std::{ambient_authority, time::SystemTime};

use super::workers::{Error, Outcome};

const TEMP_PREFIX: &str = ".gleam-ui-tmp-";
const TEXT_LIMIT: u64 = 16 * 1024 * 1024;
static TEMP_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Clone)]
pub(super) struct Storage {
    pub(super) root: Option<PathBuf>,
    pub(super) namespace: String,
    lease: Arc<OnceLock<std::fs::File>>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Stamp {
    modified: SystemTime,
    size: u64,
    #[cfg(unix)]
    identity: (u64, u64),
}

pub(super) fn component(name: &str) -> bool {
    !matches!(name, "" | "." | "..")
        && !name.contains(['\\', '/', ':', '\0'])
        && !name.starts_with(TEMP_PREFIX)
}

pub(super) fn file_path(path: &str) -> bool {
    path.split('/').all(component)
}

impl Storage {
    pub(super) fn new(namespace: &str) -> Self {
        let root = env::var_os("GLEAM_UI_DATA_DIR")
            .filter(|root| !root.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                env::var_os("XDG_DATA_HOME")
                    .map(PathBuf::from)
                    .filter(|root| root.is_absolute())
                    .map(|root| root.join("gleam-ui"))
            })
            .or_else(|| {
                env::var_os("HOME")
                    .filter(|root| !root.is_empty())
                    .map(|home| PathBuf::from(home).join(".local/share/gleam-ui"))
            });
        Self::at(namespace, root)
    }

    pub(super) fn at(namespace: &str, root: Option<PathBuf>) -> Self {
        Self {
            root,
            namespace: namespace.to_owned(),
            lease: Arc::default(),
        }
    }

    // All reads, writes and removals share a single ordered worker. Lock
    // before the first read, not just during rename: a second app could
    // otherwise persist a stale snapshot over the first app's changes.
    pub(super) fn claim(&self) -> Outcome<()> {
        if self.lease.get().is_some() {
            return Ok(());
        }
        let root = self
            .root
            .as_ref()
            .ok_or_else(|| Error::Io("no app data directory configured".into()))?;
        std::fs::create_dir_all(root)?;
        let root = Dir::open_ambient_dir(root, ambient_authority())?;
        let dir = child(&root, &self.namespace, true)?;
        let mut options = OpenOptions::new();
        options.write(true).create(true).follow(FollowSymlinks::No);
        #[cfg(unix)]
        options.mode(0o600).custom_flags(libc::O_NONBLOCK);
        let lock = dir.open_with(".gleam-ui.lock", &options)?.into_std();
        if !lock.metadata()?.is_file() {
            return Err(Error::InvalidPath);
        }
        lock.try_lock()
            .map_err(|e| Error::Io(format!("cannot lock application storage: {e}")))?;
        let _ = self.lease.set(lock);
        Ok(())
    }

    pub(super) fn read(&self, local: bool, path: &str) -> Outcome<String> {
        let (dir, name) = self.parent(local, path, false)?;
        regular(&dir, name)?;
        let mut options = OpenOptions::new();
        options.read(true).follow(FollowSymlinks::No);
        #[cfg(unix)]
        options.custom_flags(libc::O_NONBLOCK);
        let file = dir.open_with(name, &options)?;
        if !file.metadata()?.is_file() {
            return Err(Error::InvalidPath);
        }
        let mut text = String::new();
        file.take(TEXT_LIMIT + 1).read_to_string(&mut text)?;
        if text.len() as u64 > TEXT_LIMIT {
            return Err(Error::Io("file exceeds the text size limit".into()));
        }
        Ok(text)
    }

    pub(super) fn write(&self, local: bool, path: &str, text: &str) -> Outcome<()> {
        if text.len() as u64 > TEXT_LIMIT {
            return Err(Error::Io("file exceeds the text size limit".into()));
        }
        let (dir, name) = self.parent(local, path, true)?;
        match regular(&dir, name) {
            Ok(_) | Err(Error::NotFound) => (),
            Err(error) => return Err(error),
        }
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        options.mode(0o600);
        let (temporary, mut file) = loop {
            let id = TEMP_ID.fetch_add(1, Ordering::Relaxed);
            let temporary = format!("{TEMP_PREFIX}{}-{id}", std::process::id());
            match dir.open_with(&temporary, &options) {
                Ok(file) => break (temporary, file),
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => (),
                Err(err) => return Err(err.into()),
            }
        };
        let result = (|| {
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            drop(file);
            dir.rename(&temporary, &dir, name)?;
            sync(&dir)
        })();
        if result.is_err() {
            let _ = dir.remove_file(&temporary);
        }
        result.map_err(Into::into)
    }

    pub(super) fn remove(&self, local: bool, path: &str) -> Outcome<()> {
        let (dir, name) = self.parent(local, path, false)?;
        regular(&dir, name)?;
        dir.remove_file(name)?;
        sync(&dir)?;
        Ok(())
    }

    pub(super) fn stamp(&self, path: &str) -> Outcome<Option<Stamp>> {
        let metadata = match self
            .parent(false, path, false)
            .and_then(|(dir, name)| regular(&dir, name))
        {
            Ok(metadata) => metadata,
            Err(Error::NotFound) => return Ok(None),
            Err(error) => return Err(error),
        };
        Ok(Some(Stamp {
            modified: metadata.modified()?,
            size: metadata.len(),
            #[cfg(unix)]
            identity: (metadata.dev(), metadata.ino()),
        }))
    }

    fn parent<'p>(&self, local: bool, path: &'p str, create: bool) -> Outcome<(Dir, &'p str)> {
        if !(if local {
            component(path)
        } else {
            file_path(path)
        }) {
            return Err(Error::InvalidPath);
        }
        let root = self
            .root
            .as_ref()
            .ok_or_else(|| Error::Io("no app data directory configured".into()))?;
        if create {
            std::fs::create_dir_all(root)?;
        }
        let root = Dir::open_ambient_dir(root, ambient_authority())?;
        let namespace = child(&root, &self.namespace, create)?;
        let mut parent = child(&namespace, if local { "storage" } else { "files" }, create)?;
        let mut parts = path.split('/').peekable();
        while let Some(name) = parts.next() {
            if parts.peek().is_none() {
                return Ok((parent, name));
            }
            parent = child(&parent, name, create)?;
        }
        unreachable!("split always yields at least one component")
    }
}

fn regular(dir: &Dir, name: &str) -> Outcome<Metadata> {
    let metadata = dir.symlink_metadata(name)?;
    if !metadata.is_file() {
        return Err(Error::InvalidPath);
    }
    Ok(metadata)
}

fn child(parent: &Dir, name: &str, create: bool) -> Outcome<Dir> {
    match parent.open_dir_nofollow(name) {
        Ok(dir) => return Ok(dir),
        Err(err) if create && err.kind() == io::ErrorKind::NotFound => (),
        Err(err) => return Err(err.into()),
    }
    let builder = {
        let builder = DirBuilder::new();
        #[cfg(unix)]
        let builder = {
            let mut builder = builder;
            builder.mode(0o700);
            builder
        };
        builder
    };
    match parent.create_dir_with(name, &builder) {
        Ok(()) => sync(parent)?,
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => (),
        Err(err) => return Err(err.into()),
    }
    Ok(parent.open_dir_nofollow(name)?)
}

#[cfg(unix)]
fn sync(dir: &Dir) -> io::Result<()> {
    dir.open(".")?.sync_all()
}

#[cfg(not(unix))]
fn sync(_dir: &Dir) -> io::Result<()> {
    Ok(())
}
