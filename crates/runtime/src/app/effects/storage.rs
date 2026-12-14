use std::env;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

#[cfg(unix)]
use cap_fs_ext::OpenOptionsExt;
use cap_fs_ext::{DirExt, FollowSymlinks, MetadataExt, OpenOptionsFollowExt};
#[cfg(unix)]
use cap_std::fs::DirBuilderExt;
use cap_std::fs::{Dir, DirBuilder, Metadata, OpenOptions};
use cap_std::{ambient_authority, time::SystemTime};

use super::MAX_TEXT;
use super::workers::{Cancellation, Error, Outcome, disconnected};

const TEMP_PREFIX: &str = ".glui-tmp-";
const HOST_STATE: &str = ".window-state";
const MAX_ENTRIES: usize = 2048;
const MAX_SCAN: usize = 8192;
static TEMP_ID: AtomicU64 = AtomicU64::new(0);

pub(crate) struct Storage {
    root: Option<PathBuf>,
    pub(super) namespace: String,
    lease: OnceLock<std::fs::File>,
    disk: Mutex<()>,
}

#[derive(Debug)]
pub(super) struct FileEntry {
    pub(super) name: String,
    pub(super) is_directory: bool,
    pub(super) size: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Stamp {
    modified: SystemTime,
    size: u64,
    #[cfg(unix)]
    identity: (u64, u64),
}

#[derive(PartialEq, Eq)]
pub(super) struct DatabaseStamp {
    pub(super) size: u64,
    modified: SystemTime,
    identity: (u64, u64),
}

pub(super) fn component(name: &str) -> bool {
    if name.is_empty()
        || name.len() > 255
        || name.ends_with(['.', ' '])
        || name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|'])
        || name.chars().any(char::is_control)
        || name
            .get(..TEMP_PREFIX.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(TEMP_PREFIX))
    {
        return false;
    }
    // Reject Windows device names on all platforms; files must remain portable.
    let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
    !["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"]
        .iter()
        .any(|device| stem.eq_ignore_ascii_case(device))
        && !stem.get(..3).is_some_and(|prefix| {
            (prefix.eq_ignore_ascii_case("COM") || prefix.eq_ignore_ascii_case("LPT"))
                && matches!(
                    &stem[3..],
                    "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
        })
}

pub(super) fn file_path(path: &str) -> bool {
    path.len() <= 4096 && path.split('/').all(component)
}

impl Storage {
    pub(super) fn new(namespace: &str) -> Self {
        let root = env::var_os("GLUI_DATA_DIR")
            .filter(|root| !root.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                env::var_os("XDG_DATA_HOME")
                    .map(PathBuf::from)
                    .filter(|root| root.is_absolute())
                    .map(|root| root.join("glui"))
            })
            .or_else(|| {
                #[cfg(target_os = "windows")]
                return env::var_os("LOCALAPPDATA").map(|path| PathBuf::from(path).join("glui"));
                #[cfg(target_os = "macos")]
                return env::var_os("HOME")
                    .map(|home| PathBuf::from(home).join("Library/Application Support/glui"));
                #[cfg(not(any(target_os = "windows", target_os = "macos")))]
                env::var_os("HOME")
                    .filter(|root| !root.is_empty())
                    .map(|home| PathBuf::from(home).join(".local/share/glui"))
            });
        Self::at(namespace, root)
    }

    pub(super) fn at(namespace: &str, root: Option<PathBuf>) -> Self {
        Self {
            root,
            namespace: namespace.to_owned(),
            lease: OnceLock::new(),
            disk: Mutex::new(()),
        }
    }

    /// Read a bounded regular image from this app's `files` sandbox.
    pub(in crate::app) fn read_image(&self, path: &str, limit: usize) -> Result<Vec<u8>, String> {
        (|| {
            let _lease = self.claim()?;
            let (dir, name) = self.parent(false, path, false)?;
            read_bytes(&dir, name, limit.min(MAX_TEXT))
        })()
        .map_err(storage_error)
    }

    /// Read a host-only record. An absent record is not an error.
    pub(in crate::app) fn read_host_state(
        &self,
        key: &str,
        limit: usize,
    ) -> Result<Option<Vec<u8>>, String> {
        if !component(key) {
            return Err(storage_error(Error::InvalidPath));
        }
        match self
            .directory(HOST_STATE, false)
            .and_then(|dir| read_bytes(&dir, key, limit.min(MAX_TEXT)))
        {
            Ok(bytes) => Ok(Some(bytes)),
            Err(Error::NotFound) => Ok(None),
            Err(err) => Err(storage_error(err)),
        }
    }

    /// Replace an app-scoped host-only record atomically.
    pub(in crate::app) fn write_host_state(&self, key: &str, bytes: &[u8]) -> Result<(), String> {
        if !component(key) || bytes.len() > MAX_TEXT {
            return Err(storage_error(Error::InvalidPath));
        }
        self.directory(HOST_STATE, true)
            .and_then(|dir| write_bytes(&dir, key, bytes, false))
            .map_err(storage_error)
    }

    // Different window runtimes can share this namespace and its writer lease.
    // In particular, DB read–modify–replace is one indivisible disk operation.
    pub(super) fn claim(&self) -> Outcome<MutexGuard<'_, ()>> {
        let guard = self
            .disk
            .lock()
            .map_err(|_| Error::Io("application storage was interrupted".into()))?;
        self.lock_namespace()?;
        Ok(guard)
    }

    // Lock before the first read, not just during rename, so another process
    // cannot publish a snapshot over state this app is still using.
    fn lock_namespace(&self) -> Outcome<()> {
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
        let lock = dir.open_with(".glui.lock", &options)?;
        let metadata = lock.metadata()?;
        if !metadata.is_file() || metadata.nlink() != 1 {
            return Err(Error::InvalidPath);
        }
        let lock = lock.into_std();
        lock.try_lock()
            .map_err(|e| Error::Io(format!("cannot lock application storage: {e}")))?;
        let _ = self.lease.set(lock);
        Ok(())
    }

    pub(super) fn read(&self, local: bool, path: &str) -> Outcome<String> {
        let (dir, name) = self.parent(local, path, false)?;
        String::from_utf8(read_bytes(&dir, name, MAX_TEXT)?)
            .map_err(|err| Error::Io(format!("file is not UTF-8: {err}")))
    }

    pub(super) fn write(&self, local: bool, path: &str, text: &str) -> Outcome<()> {
        self.write_text(local, path, text, false)
    }

    pub(super) fn create_file(&self, path: &str, text: &str) -> Outcome<()> {
        self.write_text(false, path, text, true)
    }

    fn write_text(&self, local: bool, path: &str, text: &str, exclusive: bool) -> Outcome<()> {
        if text.len() > MAX_TEXT {
            return Err(Error::Io("file exceeds the text size limit".into()));
        }
        let (dir, name) = self.parent(local, path, true)?;
        write_bytes(&dir, name, text.as_bytes(), exclusive)
    }

    pub(super) fn open_upload(&self, path: &str) -> Outcome<(cap_std::fs::File, u64)> {
        let _lease = self.claim()?;
        let (dir, name) = self.parent(false, path, false)?;
        let (file, metadata) = open_regular(&dir, name)?;
        validate_links(&dir, name, &metadata)?;
        Ok((file, metadata.len()))
    }

    pub(super) fn check_download(&self, path: &str) -> Outcome<()> {
        let _lease = self.claim()?;
        match self
            .parent(false, path, false)
            .and_then(|(dir, name)| regular(&dir, name))
        {
            Ok(_) | Err(Error::NotFound) => Ok(()),
            Err(error) => Err(error),
        }
    }

    pub(super) fn stage(&self) -> Outcome<(Staged, cap_std::fs::File)> {
        let dir = self.directory(".transfers", true)?;
        let (name, file) = temporary(&dir, &private_options())?;
        Ok((Staged { dir, name }, file))
    }

    pub(super) fn publish(
        &self,
        staged: Staged,
        path: &str,
        replace: bool,
        token: &Cancellation,
    ) -> Outcome<()> {
        // Recheck inside the same critical section as rename: a cancelled
        // worker waiting for the disk cannot publish over its successor.
        let _lease = self.claim()?;
        if token.cancelled() {
            return Err(disconnected());
        }
        let (dir, name) = self.parent(false, path, true)?;
        writable(&dir, name, !replace)?;
        if token.cancelled() {
            return Err(disconnected());
        }
        if replace {
            staged.dir.rename(&staged.name, &dir, name)?;
            sync(&dir)?;
        } else {
            // Reuse the recoverable two-link protocol for no-clobber creation.
            let temporary = exclusive_name(name);
            staged.dir.rename(&staged.name, &dir, &temporary)?;
            publish_exclusive(&dir, name, &temporary)?;
        }
        Ok(())
    }

    pub(super) fn open_database(&self, name: &str) -> Outcome<(cap_std::fs::File, DatabaseStamp)> {
        let dir = self.directory("database", false)?;
        let (file, metadata) = open_regular(&dir, name)?;
        validate_links(&dir, name, &metadata)?;
        let stamp = DatabaseStamp {
            size: metadata.len(),
            modified: metadata.modified()?,
            identity: (metadata.dev(), metadata.ino()),
        };
        Ok((file, stamp))
    }

    pub(super) fn write_database(&self, name: &str, bytes: &[u8]) -> Outcome<()> {
        let dir = self.directory("database", true)?;
        write_bytes(&dir, name, bytes, false)
    }

    pub(super) fn list(&self, path: &str) -> Outcome<Vec<FileEntry>> {
        if !path.is_empty() && !file_path(path) {
            return Err(Error::InvalidPath);
        }
        let mut dir = match self.directory("files", false) {
            Err(Error::NotFound) if path.is_empty() => return Ok(Vec::new()),
            other => other?,
        };
        if !path.is_empty() {
            for name in path.split('/') {
                dir = child(&dir, name, false)?;
            }
        }
        let mut entries = Vec::new();
        for (index, entry) in dir.entries()?.enumerate() {
            if index >= MAX_SCAN {
                return Err(Error::Io("directory exceeds the scan limit".into()));
            }
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if !component(&name) {
                continue;
            }
            let metadata = match dir.symlink_metadata(&name) {
                Ok(metadata) => metadata,
                Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
                Err(err) => return Err(err.into()),
            };
            let is_directory = metadata.is_dir();
            let size = if is_directory {
                0
            } else if metadata.is_file() {
                match owned_metadata(&dir, &name, metadata) {
                    Ok(metadata) => metadata.len(),
                    Err(Error::InvalidPath | Error::NotFound) => continue,
                    Err(error) => return Err(error),
                }
            } else {
                continue;
            };
            if entries.len() == MAX_ENTRIES {
                return Err(Error::Io("directory exceeds the entry limit".into()));
            }
            entries.push(FileEntry {
                name,
                is_directory,
                size,
            });
        }
        entries.sort_unstable_by(|a, b| {
            b.is_directory
                .cmp(&a.is_directory)
                .then_with(|| a.name.cmp(&b.name))
        });
        Ok(entries)
    }

    pub(super) fn make_directory(&self, path: &str) -> Outcome<()> {
        let (dir, name) = self.parent(false, path, true)?;
        create_dir(&dir, name)?;
        sync(&dir)?;
        Ok(())
    }

    pub(super) fn remove_directory(&self, path: &str) -> Outcome<()> {
        let (dir, name) = self.parent(false, path, false)?;
        drop(child(&dir, name, false)?);
        dir.remove_dir(name)?;
        sync(&dir)?;
        Ok(())
    }

    pub(super) fn remove(&self, local: bool, path: &str) -> Outcome<()> {
        let (dir, name) = self.parent(local, path, false)?;
        regular(&dir, name)?;
        dir.remove_file(name)?;
        sync(&dir)?;
        Ok(())
    }

    pub(super) fn watch_root(&self) -> Outcome<PathBuf> {
        let _lease = self.claim()?;
        self.directory("files", true)?;
        let root = self.root.as_ref().expect("storage opened");
        Ok(std::path::absolute(
            root.join(&self.namespace).join("files"),
        )?)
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
        let mut parent = self.directory(if local { "storage" } else { "files" }, create)?;
        let mut parts = path.split('/').peekable();
        while let Some(name) = parts.next() {
            if parts.peek().is_none() {
                return Ok((parent, name));
            }
            parent = child(&parent, name, create)?;
        }
        unreachable!("split always yields at least one component")
    }

    fn directory(&self, section: &str, create: bool) -> Outcome<Dir> {
        let root = self
            .root
            .as_ref()
            .ok_or_else(|| Error::Io("no app data directory configured".into()))?;
        if create {
            std::fs::create_dir_all(root)?;
        }
        let root = Dir::open_ambient_dir(root, ambient_authority())?;
        let namespace = child(&root, &self.namespace, create)?;
        child(&namespace, section, create)
    }
}

fn read_bytes(dir: &Dir, name: &str, limit: usize) -> Outcome<Vec<u8>> {
    let (file, metadata) = open_regular(dir, name)?;
    validate_links(dir, name, &metadata)?;
    if metadata.len() > limit as u64 {
        return Err(Error::Io("file exceeds the size limit".into()));
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(Error::Io("file exceeds the size limit".into()));
    }
    Ok(bytes)
}

pub(super) struct Staged {
    dir: Dir,
    name: String,
}

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = self.dir.remove_file(&self.name);
    }
}

fn writable(dir: &Dir, name: &str, exclusive: bool) -> Outcome<()> {
    match regular(dir, name) {
        Ok(_) if exclusive => return Err(Error::AlreadyExists),
        // Atomic replacement only needs directory access on Unix. Respect
        // read-only images even when rename would bypass their mode bits.
        Ok(metadata) if metadata.permissions().readonly() => return Err(Error::PermissionDenied),
        Ok(_) | Err(Error::NotFound) => (),
        Err(error) => return Err(error),
    }
    Ok(())
}

fn private_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    options
}

fn temporary(dir: &Dir, options: &OpenOptions) -> Outcome<(String, cap_std::fs::File)> {
    loop {
        let id = TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let temporary = format!("{TEMP_PREFIX}{}-{id}", std::process::id());
        match dir.open_with(&temporary, options) {
            Ok(file) => return Ok((temporary, file)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => (),
            Err(err) => return Err(err.into()),
        }
    }
}

fn write_bytes(dir: &Dir, name: &str, bytes: &[u8], exclusive: bool) -> Outcome<()> {
    writable(dir, name, exclusive)?;
    let options = private_options();
    if exclusive {
        return create_exclusive(dir, name, bytes, &options);
    }
    let (temporary, mut file) = temporary(dir, &options)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        dir.rename(&temporary, dir, name)?;
        sync(dir)
    })();
    if result.is_err() {
        let _ = dir.remove_file(&temporary);
    }
    result.map_err(Into::into)
}

fn create_exclusive(dir: &Dir, name: &str, bytes: &[u8], options: &OpenOptions) -> Outcome<()> {
    let temporary = exclusive_name(name);
    match dir.remove_file(&temporary) {
        Ok(()) => (),
        Err(err) if err.kind() == io::ErrorKind::NotFound => (),
        Err(err) => return Err(err.into()),
    }
    let mut file = dir.open_with(&temporary, options)?;
    let result = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(error) = result {
        let _ = dir.remove_file(&temporary);
        return Err(error.into());
    }
    publish_exclusive(dir, name, &temporary)
}

fn publish_exclusive(dir: &Dir, name: &str, temporary: &str) -> Outcome<()> {
    let result = (|| {
        // The final name is published only if unused and points to complete
        // data. If interrupted before the unlink, the known staging name lets
        // later access repair the two-link state without following other links.
        dir.hard_link(temporary, dir, name)?;
        sync(dir)?;
        dir.remove_file(temporary)?;
        sync(dir)
    })();
    if result.is_err() {
        let _ = dir.remove_file(temporary);
    }
    result.map_err(Into::into)
}

pub(super) fn exclusive_name(name: &str) -> String {
    // Use a stable, short staging name even for a maximum-size filename.
    // The hash is not a security check; recovery verifies inode identity.
    let hash = name.bytes().fold(0xcbf29ce484222325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    });
    format!("{TEMP_PREFIX}exclusive-{hash:016x}")
}

fn regular(dir: &Dir, name: &str) -> Outcome<Metadata> {
    let metadata = dir.symlink_metadata(name)?;
    if !metadata.is_file() {
        return Err(Error::InvalidPath);
    }
    owned_metadata(dir, name, metadata)
}

fn owned_metadata(dir: &Dir, name: &str, metadata: Metadata) -> Outcome<Metadata> {
    // On Windows link count and file identity require an opened file handle.
    #[cfg(windows)]
    let metadata = {
        let _ = metadata;
        open_regular(dir, name)?.1
    };
    validate_links(dir, name, &metadata)?;
    Ok(metadata)
}

fn open_regular(dir: &Dir, name: &str) -> Outcome<(cap_std::fs::File, Metadata)> {
    if !dir.symlink_metadata(name)?.is_file() {
        return Err(Error::InvalidPath);
    }
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    #[cfg(unix)]
    options.custom_flags(libc::O_NONBLOCK);
    let file = dir.open_with(name, &options)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(Error::InvalidPath);
    }
    Ok((file, metadata))
}

fn validate_links(dir: &Dir, name: &str, metadata: &Metadata) -> Outcome<()> {
    match metadata.nlink() {
        1 => Ok(()),
        2 => {
            // A second name is accepted only when it is our reserved, same-
            // directory staging file and proven to be the exact same inode.
            let temporary = exclusive_name(name);
            let staged = match open_regular(dir, &temporary) {
                Ok((_, metadata)) => metadata,
                Err(Error::NotFound | Error::InvalidPath) => return Err(Error::InvalidPath),
                Err(err) => return Err(err),
            };
            if staged.nlink() != 2
                || staged.dev() != metadata.dev()
                || staged.ino() != metadata.ino()
            {
                return Err(Error::InvalidPath);
            }
            dir.remove_file(temporary)?;
            sync(dir)?;
            Ok(())
        }
        _ => Err(Error::InvalidPath),
    }
}

fn storage_error(error: Error) -> String {
    match error {
        Error::Io(message) => message,
        Error::NotFound => "file not found in application storage".into(),
        Error::InvalidPath => "invalid application storage path".into(),
        Error::PermissionDenied => "application storage access denied".into(),
        other => format!("{other:?}"),
    }
}

fn child(parent: &Dir, name: &str, create: bool) -> Outcome<Dir> {
    match parent.open_dir_nofollow(name) {
        Ok(dir) => return Ok(dir),
        Err(err) if create && err.kind() == io::ErrorKind::NotFound => (),
        Err(err) => return Err(err.into()),
    }
    match create_dir(parent, name) {
        Ok(()) => sync(parent)?,
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => (),
        Err(err) => return Err(err.into()),
    }
    Ok(parent.open_dir_nofollow(name)?)
}

fn create_dir(parent: &Dir, name: &str) -> io::Result<()> {
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    builder.mode(0o700);
    parent.create_dir_with(name, &builder)
}

#[cfg(unix)]
fn sync(dir: &Dir) -> io::Result<()> {
    dir.open(".")?.sync_all()
}

#[cfg(not(unix))]
fn sync(_dir: &Dir) -> io::Result<()> {
    Ok(())
}
