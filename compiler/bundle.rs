use super::{Constant, Module, Result, Utf8Path, convert_string_escape_chars};
use crate::{
    ast::{TypedCustomType, TypedFunction},
    type_::{Type, collapse_links},
};
use glui_bytecode::Symbols;
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

pub(super) fn permissions(entry: &Module) -> Result<Vec<String>> {
    let Some(decl) = entry
        .ast
        .definitions
        .constants
        .iter()
        .find(|c| c.name == "permissions")
    else {
        // The original SDK exposed only these capabilities.
        return Ok(["filesystem", "network", "clipboard"]
            .map(String::from)
            .into());
    };
    let bad = (
        decl.location,
        "Expected pub const permissions = [\"filesystem\", ...] with literal capability names.",
    );
    let Constant::List {
        elements,
        tail: None,
        ..
    } = decl.value.as_ref()
    else {
        return Err(bad);
    };
    if !decl.publicity.is_public() {
        return Err(bad);
    }
    let mut grants = Vec::new();
    let mut first_namespaced_host = None;
    for value in elements {
        let Constant::String { value, location } = value else {
            return Err(bad);
        };
        let name = convert_string_escape_chars(value).to_string();
        let valid = if let Some(namespace) = name.strip_prefix("host:") {
            let _ = first_namespaced_host.get_or_insert(*location);
            (1..=64).contains(&namespace.len())
                && namespace
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        } else {
            matches!(
                name.as_str(),
                "filesystem"
                    | "database"
                    | "network"
                    | "clipboard"
                    | "notifications"
                    | "file_picker"
                    | "open_links"
                    | "menu"
                    | "tray"
                    | "global-shortcut"
                    | "file_drop"
                    | "host"
                    | "sidecar"
            )
        };
        if !valid {
            return Err((
                *location,
                "Unknown Glui permission. Check the native capabilities list.",
            ));
        }
        if grants.contains(&name) {
            return Err((*location, "Duplicate Glui permission."));
        }
        grants.push(name);
    }
    if let Some(location) = first_namespaced_host
        && !grants.iter().any(|grant| grant == "host")
    {
        return Err((
            location,
            "Namespaced host permissions (\"host:<name>\") also require \"host\".",
        ));
    }
    Ok(grants)
}

fn definition<'a>(modules: &[&'a Module], module: &str, name: &str) -> Option<&'a TypedCustomType> {
    modules
        .iter()
        .find(|m| m.name == module)?
        .ast
        .definitions
        .custom_types
        .iter()
        .find(|t| t.name == name)
}

pub(super) fn symbols(entry: &Module, modules: &[&Module], view: &TypedFunction) -> Symbols {
    let lookup = |index: usize| {
        let update = entry
            .ast
            .definitions
            .functions
            .iter()
            .find(|f| f.name.as_ref().is_some_and(|(_, n)| n == "update"))?;
        let ty = collapse_links(update.arguments.get(index)?.type_.clone());
        let Type::Named { module, name, .. } = ty.as_ref() else {
            return None;
        };
        definition(modules, module, name)
    };
    let names = |def: &TypedCustomType| {
        def.constructors
            .iter()
            .map(|c| c.name.to_string())
            .collect()
    };
    let model_fields = lookup(0)
        .filter(|t| t.constructors.len() == 1)
        .map(|t| {
            t.constructors[0]
                .arguments
                .iter()
                .enumerate()
                .map(|(i, arg)| {
                    arg.label
                        .as_ref()
                        .map_or_else(|| i.to_string(), |(_, name)| name.to_string())
                })
                .collect()
        })
        .unwrap_or_default();
    let prefix = entry.code.get(..view.location.start as usize).unwrap_or("");
    let line = 1 + prefix.bytes().filter(|&c| c == b'\n').count();
    Symbols {
        messages: lookup(1).map(names).unwrap_or_default(),
        effects: definition(modules, "glui/effect", "Effect")
            .map(names)
            .unwrap_or_default(),
        model_fields,
        view: format!("src/{}.gleam:{line}", entry.name),
    }
}

const FILE_ERROR: &str = "Cannot embed priv/: use readable regular files and UTF-8 portable names without symbolic links.";
const LIMIT_ERROR: &str =
    "Embedded priv/ resources exceed 32 MiB, 4096 files or 32 folders of nesting.";

const MAX_FILES: usize = 4096;
const MAX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_DEPTH: usize = 32;

fn validate_segment(name: &str) -> Result<(), &'static str> {
    if name.is_empty() || name.starts_with('.') || name.contains([':', '\\', '\0']) {
        return Err(FILE_ERROR);
    }
    Ok(())
}

fn charge(remaining: &mut u64, bytes: usize) -> Result<(), &'static str> {
    *remaining = remaining.checked_sub(bytes as u64).ok_or(LIMIT_ERROR)?;
    Ok(())
}

/// Keys are already relative to priv/, with one portable name per segment.
pub(crate) fn validate_assets(assets: &BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    if assets.len() > MAX_FILES {
        return Err(LIMIT_ERROR.into());
    }
    let mut remaining = MAX_BYTES;
    for (path, bytes) in assets {
        for (depth, name) in path.split('/').enumerate() {
            if depth > MAX_DEPTH {
                return Err(LIMIT_ERROR.into());
            }
            validate_segment(name)?;
        }
        charge(&mut remaining, bytes.len())?;
    }
    Ok(())
}

pub(super) fn assets(root: &Utf8Path) -> Result<BTreeMap<String, Vec<u8>>, &'static str> {
    let root = std::env::var_os("GLUI_PRIV_DIR")
        .map_or_else(|| root.as_std_path().join("priv"), PathBuf::from);
    let mut output = BTreeMap::new();
    let mut remaining = MAX_BYTES;
    match fs::symlink_metadata(&root) {
        Ok(meta) if meta.is_dir() => collect(&root, "", &mut output, &mut remaining)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        _ => return Err(FILE_ERROR),
    }
    Ok(output)
}

fn collect(
    dir: &Path,
    prefix: &str,
    output: &mut BTreeMap<String, Vec<u8>>,
    remaining: &mut u64,
) -> Result<(), &'static str> {
    if prefix.bytes().filter(|&c| c == b'/').count() > MAX_DEPTH {
        return Err(LIMIT_ERROR);
    }
    for child in fs::read_dir(dir).map_err(|_| FILE_ERROR)? {
        let child = child.map_err(|_| FILE_ERROR)?;
        let name = child.file_name().into_string().map_err(|_| FILE_ERROR)?;
        if name.starts_with('.') {
            continue;
        }
        validate_segment(&name)?;
        let kind = child.file_type().map_err(|_| FILE_ERROR)?;
        let key = format!("{prefix}{name}");
        if kind.is_dir() {
            collect(&child.path(), &format!("{key}/"), output, remaining)?;
        } else if kind.is_file() {
            if output.len() >= MAX_FILES {
                return Err(LIMIT_ERROR);
            }
            let mut bytes = Vec::new();
            let _ = fs::File::open(child.path())
                .map_err(|_| FILE_ERROR)?
                .take(*remaining + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| FILE_ERROR)?;
            charge(remaining, bytes.len())?;
            let _ = output.insert(key, bytes);
        } else {
            return Err(FILE_ERROR);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_asset_paths() {
        for path in ["images/icons/按钮.png", "data/archive.tar.gz", "LICENSE"] {
            assert_eq!(validate_assets(&[(path.into(), vec![])].into()), Ok(()));
        }
        for path in [
            "",
            "../a",
            "a/../b",
            "/a",
            "a\\b",
            "C:/a",
            ".hidden",
            "a/.hidden/b",
            "a/./b",
            "a//b",
            "a/",
            "a\0b",
        ] {
            assert_eq!(
                validate_assets(&[(path.into(), vec![])].into()).unwrap_err(),
                FILE_ERROR,
                "{path:?}"
            );
        }
    }

    #[test]
    fn inclusive_asset_limits() {
        let nested = |depth| [(format!("{}file", "dir/".repeat(depth)), vec![])].into();
        assert_eq!(validate_assets(&nested(32)), Ok(()));
        assert_eq!(validate_assets(&nested(33)).unwrap_err(), LIMIT_ERROR);

        let mut files: BTreeMap<_, _> = (0..4096).map(|i| (i.to_string(), vec![])).collect();
        assert_eq!(validate_assets(&files), Ok(()));
        let _ = files.insert("extra".into(), vec![]);
        assert_eq!(validate_assets(&files).unwrap_err(), LIMIT_ERROR);

        let mut bytes = BTreeMap::from([("a".into(), vec![0; 32 * 1024 * 1024])]);
        assert_eq!(validate_assets(&bytes), Ok(()));
        let _ = bytes.insert("b".into(), vec![1]);
        assert_eq!(validate_assets(&bytes).unwrap_err(), LIMIT_ERROR);
    }
}
