use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
};

#[cfg(any(target_os = "macos", target_os = "windows"))]
use anyhow::bail;
use anyhow::{Context, Result, ensure};

mod sdk;

// A clean stage needs source bodies, not cached interfaces. Keep only
// Gleam's manifest fingerprints so locked local dependencies stay offline.
pub(crate) fn stage_fingerprints(project: &Path, stage: &Path) -> Result<()> {
    let source = project.join("build/packages");
    if !source.is_dir() {
        return Ok(());
    }
    let destination = stage.join("build/packages");
    std::fs::create_dir_all(&destination)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        if entry
            .path()
            .extension()
            .is_some_and(|ext| ext == "config_fingerprint")
            && entry.file_type()?.is_file()
        {
            let mut input = File::open(entry.path())?;
            let mut output = File::create(destination.join(entry.file_name()))?;
            let modified = input.metadata()?.modified()?;
            io::copy(&mut input, &mut output)?;
            output.set_modified(modified)?;
        }
    }
    Ok(())
}

const MARKER: [u8; 16] = *b"GleamUI.Embed.v1";
const RECORD: u64 = 24;
const MAX_PACKAGE: u64 = (ui_bytecode::PACKAGE_BYTES_LIMIT + ui_bytecode::HEADER.len()) as u64;

// Keep the macOS payload inside a real, signed Mach-O section. Appending an
// overlay beyond __LINKEDIT prevents codesign from processing the binary.
// GNU/LLVM assembly emits the reservation directly without a Rust allocation.
#[cfg(target_os = "macos")]
core::arch::global_asm!(
    ".section __DATA_CONST,__ggui",
    ".globl _ggui_reservation",
    ".no_dead_strip _ggui_reservation",
    "_ggui_reservation:",
    ".space {capacity}",
    capacity = const MAX_PACKAGE + RECORD,
);

/// Return the GGUI payload of this running executable, if it is packaged.
pub(crate) fn embedded() -> Result<Option<Vec<u8>>> {
    let mut file = File::open(std::env::current_exe().context("finding the current executable")?)?;
    let Some((offset, len)) = payload(&mut file)? else {
        return Ok(None);
    };
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = vec![0; len as usize];
    file.read_exact(&mut bytes)
        .context("reading embedded GGUI")?;
    Ok(Some(bytes))
}

/// Build a self-contained application from a native runtime and compiled GGUI.
/// Neither input is modified. On macOS the output receives a fresh ad-hoc seal.
pub(crate) fn embed(runtime: &Path, package: &Path, output: &Path) -> Result<()> {
    if let Ok(existing) = output.canonicalize() {
        ensure!(
            existing != runtime.canonicalize()? && existing != package.canonicalize()?,
            "output must not replace the runtime or bytecode input"
        );
    }
    let mut bin = File::open(runtime).with_context(|| format!("opening {}", runtime.display()))?;
    let mut bytecode =
        File::open(package).with_context(|| format!("opening {}", package.display()))?;
    let meta = bytecode.metadata()?;
    ensure!(
        meta.is_file() && bin.metadata()?.is_file(),
        "runtime and bytecode must be regular files"
    );
    let size = meta.len();
    ensure!(size <= MAX_PACKAGE, "GGUI package is too large");
    let mut magic = [0; ui_bytecode::HEADER.len()];
    bytecode
        .read_exact(&mut magic)
        .context("reading GGUI header")?;
    ensure!(
        magic == ui_bytecode::HEADER,
        "expected current GGUI bytecode; rebuild the application"
    );
    bytecode.rewind()?;
    ensure!(
        payload(&mut bin)?.is_none(),
        "use the bare SDK runtime, not a packaged application"
    );
    #[cfg(target_os = "macos")]
    let (position, capacity) = macho_section(&mut bin)?;
    #[cfg(not(target_os = "macos"))]
    let position = {
        let end = bin.metadata()?.len();
        ensure!(
            unsigned_end(&mut bin)? == end,
            "embed into an unsigned runtime before signing"
        );
        end
    };
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut pending = tempfile::NamedTempFile::new_in(parent)?;
    bin.rewind()?;
    io::copy(&mut bin, pending.as_file_mut())?;
    pending.as_file_mut().seek(SeekFrom::Start(position))?;
    #[cfg(target_os = "macos")]
    {
        ensure!(
            size + RECORD <= capacity,
            "GGUI payload exceeds the Mach-O section"
        );
        write_record(pending.as_file_mut(), size)?;
    }
    let copied = io::copy(&mut bytecode.take(size + 1), pending.as_file_mut())?;
    ensure!(copied == size, "GGUI package changed during embedding");
    #[cfg(not(target_os = "macos"))]
    write_record(pending.as_file_mut(), size)?;
    pending.as_file_mut().flush()?;
    pending
        .as_file()
        .set_permissions(bin.metadata()?.permissions())?;
    let pending = pending.into_temp_path();
    #[cfg(target_os = "macos")]
    sdk::run(
        std::process::Command::new("codesign")
            .args(["--force", "--sign", "-"])
            .arg(&*pending),
    )?;
    pending
        .persist(output)
        .with_context(|| format!("writing {}", output.display()))?;
    Ok(())
}

fn write_record(file: &mut File, length: u64) -> Result<()> {
    file.write_all(&MARKER)?;
    file.write_all(&length.to_le_bytes())?;
    Ok(())
}

fn record(file: &mut File, offset: u64) -> Result<Option<u64>> {
    file.seek(SeekFrom::Start(offset))?;
    let mut record = [0u8; RECORD as usize];
    file.read_exact(&mut record)?;
    if record[..16] != MARKER {
        return Ok(None);
    }
    let length = u64::from_le_bytes(record[16..].try_into().unwrap());
    ensure!(
        (ui_bytecode::HEADER.len() as u64..=MAX_PACKAGE).contains(&length),
        "invalid embedded GGUI length"
    );
    Ok(Some(length))
}

#[cfg(not(target_os = "macos"))]
fn payload(file: &mut File) -> Result<Option<(u64, u64)>> {
    let end = unsigned_end(file)?;
    // Authenticode may add up to seven zero bytes before the certificate table.
    let signed = end != file.metadata()?.len();
    for pad in 0..=if signed { 7 } else { 0 } {
        let Some(footer) = end.checked_sub(RECORD + pad) else {
            break;
        };
        if let Some(len) = record(file, footer)? {
            let offset = footer
                .checked_sub(len)
                .context("embedded GGUI extends before the file")?;
            return Ok(Some((offset, len)));
        }
    }
    Ok(None)
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn unsigned_end(file: &mut File) -> Result<u64> {
    Ok(file.metadata()?.len())
}

#[cfg(target_os = "windows")]
fn unsigned_end(file: &mut File) -> Result<u64> {
    let end = file.metadata()?.len();
    let mut dos = [0; 64];
    file.rewind()?;
    file.read_exact(&mut dos)?;
    ensure!(&dos[..2] == b"MZ", "expected a Windows PE executable");
    let pe = u32::from_le_bytes(dos[60..64].try_into().unwrap()) as u64;
    file.seek(SeekFrom::Start(pe))?;
    let mut header = [0; 26];
    file.read_exact(&mut header)?;
    ensure!(&header[..4] == b"PE\0\0", "invalid Windows PE executable");
    let header_size = u16::from_le_bytes(header[20..22].try_into().unwrap()) as u64;
    let directories = match &header[24..26] {
        [0x0b, 0x01] => 96,
        [0x0b, 0x02] => 112,
        _ => bail!("unsupported Windows PE format"),
    };
    let entry = directories + 8 * 4;
    if entry + 8 > header_size {
        return Ok(end);
    }
    file.seek(SeekFrom::Start(pe + 24 + entry))?;
    let mut table = [0; 8];
    file.read_exact(&mut table)?;
    let offset = u32::from_le_bytes(table[..4].try_into().unwrap()) as u64;
    let length = u32::from_le_bytes(table[4..].try_into().unwrap()) as u64;
    if offset == 0 && length == 0 {
        return Ok(end);
    }
    ensure!(
        offset != 0 && length != 0 && offset + length == end,
        "malformed PE certificate table"
    );
    Ok(offset)
}

#[cfg(target_os = "macos")]
fn payload(file: &mut File) -> Result<Option<(u64, u64)>> {
    let (section, capacity) = macho_section(file)?;
    let Some(len) = record(file, section)? else {
        return Ok(None);
    };
    ensure!(
        len + RECORD <= capacity,
        "embedded GGUI exceeds its Mach-O section"
    );
    Ok(Some((section + RECORD, len)))
}

#[cfg(target_os = "macos")]
fn macho_section(file: &mut File) -> Result<(u64, u64)> {
    fn u32_at(bytes: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
    }
    let end = file.metadata()?.len();
    let mut header = [0; 32];
    file.rewind()?;
    file.read_exact(&mut header)?;
    ensure!(
        u32_at(&header, 0) == 0xfeedfacf,
        "expected a thin 64-bit macOS runtime"
    );
    let command_end = 32 + u64::from(u32_at(&header, 20));
    ensure!(command_end <= end, "truncated Mach-O load commands");
    let mut offset = 32;
    for _ in 0..u32_at(&header, 16) {
        ensure!(offset + 8 <= command_end, "truncated Mach-O load command");
        file.seek(SeekFrom::Start(offset))?;
        let mut command = [0; 8];
        file.read_exact(&mut command)?;
        let size = u64::from(u32_at(&command, 4));
        ensure!(
            size >= 8 && offset + size <= command_end,
            "invalid Mach-O load command size"
        );
        if u32_at(&command, 0) == 0x19 && size >= 72 {
            let mut segment = [0; 64];
            file.read_exact(&mut segment)?;
            let sections = u64::from(u32_at(&segment, 56));
            ensure!(72 + 80 * sections <= size, "invalid Mach-O section count");
            for _ in 0..sections {
                let mut section = [0; 80];
                file.read_exact(&mut section)?;
                if &section[..16] == b"__ggui\0\0\0\0\0\0\0\0\0\0" {
                    let capacity = u64::from_le_bytes(section[40..48].try_into().unwrap());
                    let start = u64::from(u32_at(&section, 48));
                    ensure!(
                        capacity >= RECORD && start != 0 && start <= end && capacity <= end - start,
                        "invalid Mach-O GGUI section"
                    );
                    return Ok((start, capacity));
                }
            }
        }
        offset += size;
    }
    bail!("missing Mach-O GGUI reservation; use the matching SDK runtime")
}

/// Dispatch executable-level SDK commands, leaving runtime options untouched.
pub(crate) fn command() -> Option<Result<()>> {
    let mut args = std::env::args_os();
    let executable = args.next()?;
    let first = args.next();
    let cli = Path::new(&executable)
        .file_stem()
        .is_some_and(|name| name.eq_ignore_ascii_case("gleam-ui"));
    if cli
        && first.as_deref().is_none_or(|arg| {
            arg != "--dev" && Path::new(arg).extension().is_none_or(|ext| ext != "gui")
        })
    {
        match std::env::current_exe()
            .map_err(anyhow::Error::from)
            .and_then(|path| payload(&mut File::open(path)?))
        {
            Ok(None) => return Some(sdk::command(first.into_iter().chain(args).collect())),
            Ok(Some(_)) => (),
            Err(error) => return Some(Err(error)),
        }
    }
    match first.as_deref()?.to_str()? {
        "--sdk" => Some(sdk::command(args.collect())),
        "--version" if args.next().is_none() => {
            println!("gleam-vm {}", env!("CARGO_PKG_VERSION"));
            Some(Ok(()))
        }
        "--embed" => Some((|| {
            let [runtime, package, output]: [_; 3] = args
                .collect::<Vec<_>>()
                .try_into()
                .ok()
                .context("usage: gleam-vm --embed RUNTIME FILE.gui OUTPUT")?;
            embed(Path::new(&runtime), Path::new(&package), Path::new(&output))
        })()),
        _ => None,
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn embedded_bytes_are_independent_of_the_input_files() -> Result<()> {
        let work = tempfile::tempdir()?;
        let input = work.path().join("program.gui");
        let app = work.path().join("app");
        let bytes = [ui_bytecode::HEADER, b"payload"].concat();
        std::fs::write(&input, &bytes)?;
        embed(&std::env::current_exe()?, &input, &app)?;
        std::fs::remove_file(input)?;
        let mut file = File::open(app)?;
        let (offset, length) = payload(&mut file)?.context("missing payload")?;
        file.seek(SeekFrom::Start(offset))?;
        let mut actual = Vec::new();
        file.take(length).read_to_end(&mut actual)?;
        assert_eq!(actual, bytes);
        Ok(())
    }
}
