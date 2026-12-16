use crate::time::Instant;
use std::{
    env, fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use anyrender_vello::wgpu;
use tempfile::NamedTempFile;

const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAGIC: &[u8; 4] = b"GPU1";

pub(super) fn renderer(device: &wgpu::Device, info: &wgpu::AdapterInfo) -> Option<vello::Renderer> {
    let perf = env::var("GLUI_PERF").ok();
    let start = matches!(perf.as_deref(), Some("1" | "json")).then(Instant::now);
    let path = cache_path(device, info);
    let data = path.as_deref().and_then(load);
    let cache = path.as_ref().map(|_| {
        // SAFETY: Only round-trip get_data() from the local user's private
        // cache, never application assets. Check integrity before passing bytes
        // to wgpu, which also checks adapter and driver compatibility.
        unsafe {
            device.create_pipeline_cache(&wgpu::PipelineCacheDescriptor {
                label: Some("Glui"),
                data: data.as_deref(),
                fallback: true,
            })
        }
    });
    let renderer = vello::Renderer::new(
        device,
        vello::RendererOptions {
            antialiasing_support: [vello::AaConfig::Msaa16].into_iter().collect(),
            pipeline_cache: cache.clone(),
            ..Default::default()
        },
    )
    .ok()?;
    // Vello builds all the requested permutations during initialization. A
    // failed write must not prevent presentation or force a software backend.
    if let (Some(path), Some(cache)) = (&path, cache)
        && let Some(updated) = cache.get_data()
        && Some(updated.as_slice()) != data.as_deref()
    {
        let _ = store(path, &updated);
    }
    if let Some(start) = start {
        if perf.as_deref() == Some("json") {
            eprintln!(
                "{}",
                serde_json::json!({
                    "type": "pipeline", "pipeline_cache": path.is_some(),
                    "loaded_bytes": data.as_ref().map_or(0, Vec::len),
                    "pipeline_us": start.elapsed().as_micros()
                })
            );
        } else {
            eprintln!(
                "Glui perf: pipeline_cache={} loaded_bytes={} pipeline_ms={:.2}",
                if path.is_some() {
                    "enabled"
                } else {
                    "unavailable"
                },
                data.as_ref().map_or(0, Vec::len),
                start.elapsed().as_secs_f64() * 1000.0
            );
        }
    }
    Some(renderer)
}

fn cache_path(device: &wgpu::Device, info: &wgpu::AdapterInfo) -> Option<PathBuf> {
    if !device.features().contains(wgpu::Features::PIPELINE_CACHE) {
        return None;
    }
    let key = wgpu::util::pipeline_cache_key(info)?;
    #[cfg(windows)]
    let root = env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    #[cfg(not(windows))]
    let root = env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))?;
    if !root.is_absolute() {
        return None;
    }
    let dir = root.join("glui").join("pipelines");
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(&dir).ok()?;
    let meta = dir.symlink_metadata().ok()?;
    (meta.is_dir() && private(&meta)).then(|| dir.join(key))
}

#[cfg(unix)]
fn private(meta: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: geteuid has no arguments or preconditions.
    meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o077 == 0
}

#[cfg(windows)]
fn private(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
}

fn load(path: &Path) -> Option<Vec<u8>> {
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    if !private(&path.symlink_metadata().ok()?) {
        return None;
    }
    let mut file = options.read(true).open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || !private(&meta) {
        return None;
    }
    let mut header = [0; 8];
    let size = usize::try_from(meta.len())
        .ok()?
        .checked_sub(header.len())?;
    if !(1..=MAX_BYTES).contains(&size) {
        return None;
    }
    file.read_exact(&mut header).ok()?;
    if &header[..4] != MAGIC {
        return None;
    }
    let mut bytes = vec![0; size];
    file.read_exact(&mut bytes).ok()?;
    (header[4..] == crc32fast::hash(&bytes).to_le_bytes()).then_some(bytes)
}

fn store(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if !(1..=MAX_BYTES).contains(&bytes.len()) {
        return Ok(());
    }
    let mut temp = NamedTempFile::new_in(path.parent().unwrap())?;
    temp.write_all(MAGIC)?;
    temp.write_all(&crc32fast::hash(bytes).to_le_bytes())?;
    temp.write_all(bytes)?;
    temp.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_damage_and_size_overruns_then_replaces_the_bad_entry() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cache");
        assert!(load(&path).is_none());
        store(&path, b"compiled").unwrap();
        let mut bytes = fs::read(&path).unwrap();
        bytes[8] ^= 1;
        fs::write(&path, bytes).unwrap();
        assert!(load(&path).is_none());
        let file = fs::File::options().write(true).open(&path).unwrap();
        file.set_len(MAX_BYTES as u64 + 9).unwrap();
        assert!(load(&path).is_none());
        file.set_len(5).unwrap();
        assert!(load(&path).is_none());
        drop(file);
        store(&path, b"rebuilt").unwrap();
        assert_eq!(load(&path).unwrap(), b"rebuilt");
    }

    #[cfg(unix)]
    #[test]
    fn rejects_shared_files_and_never_follows_cache_symlinks() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("original");
        let alias = dir.path().join("alias");
        store(&original, b"other").unwrap();
        symlink(&original, &alias).unwrap();
        assert!(load(&alias).is_none());
        store(&alias, b"local").unwrap();
        assert_eq!(load(&original).unwrap(), b"other");
        fs::set_permissions(&original, fs::Permissions::from_mode(0o666)).unwrap();
        assert!(load(&original).is_none());
    }
}
