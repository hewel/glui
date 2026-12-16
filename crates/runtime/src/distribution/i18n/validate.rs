use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, ensure};

use super::{Catalog, parser::Kind};

// Equivalent to glui/i18n.parse. The second result marks the end of the
// resource tag (bundle lookup ignores extensions and private use).
pub(super) fn locale(raw: &str) -> Option<(String, usize)> {
    let mut tag = raw.to_ascii_lowercase();
    let mut parts = tag.split('-').peekable();
    if parts
        .clone()
        .any(|p| p.is_empty() || p.len() > 8 || !p.bytes().all(|b| b.is_ascii_alphanumeric()))
    {
        return None;
    }
    let alpha = |s: &str| s.bytes().all(|b| b.is_ascii_alphabetic());
    let lang = parts.next()?;
    if lang.len() < 2 || lang.len() == 4 || !alpha(lang) {
        return None;
    }
    let mut end = lang.len();
    let script = parts.next_if(|s| s.len() == 4 && alpha(s)).map(|_| end + 1);
    if script.is_some() {
        end += 5;
    }
    let region = parts
        .next_if(|s| {
            s.len() == 2 && alpha(s) || s.len() == 3 && s.bytes().all(|b| b.is_ascii_digit())
        })
        .map(|s| end + 1..end + 1 + s.len());
    if let Some(range) = &region {
        end = range.end;
    }
    let mut seen = BTreeSet::new();
    while let Some(s) =
        parts.next_if(|s| s.len() >= 5 || s.len() == 4 && s.as_bytes()[0].is_ascii_digit())
    {
        if !seen.insert(s) {
            return None;
        }
        end += 1 + s.len();
    }
    while let Some(key) = parts.next() {
        if key == "x" {
            parts.next()?;
            break;
        }
        if key.len() != 1 || !seen.insert(key) {
            return None;
        }
        parts.next_if(|s| s.len() > 1)?;
        while parts.next_if(|s| s.len() > 1).is_some() {}
    }
    if let Some(i) = script {
        tag[i..i + 1].make_ascii_uppercase();
    }
    if let Some(range) = region {
        tag[range].make_ascii_uppercase();
    }
    Some((tag, end))
}

fn ident(raw: &str) -> String {
    let mut id = raw.replace(['-', '.'], "_").to_ascii_lowercase();
    if matches!(
        id.as_str(),
        "as" | "assert"
            | "auto"
            | "case"
            | "const"
            | "delegate"
            | "derive"
            | "echo"
            | "else"
            | "fn"
            | "if"
            | "implement"
            | "import"
            | "let"
            | "macro"
            | "opaque"
            | "panic"
            | "pub"
            | "test"
            | "todo"
            | "type"
            | "use"
    ) {
        id.push('_');
    }
    id
}

pub(super) struct Accessor<'a> {
    pub function: String,
    pub args: BTreeMap<String, (&'a str, Kind)>,
}

pub(super) fn accessors(catalogs: &[Catalog]) -> Result<BTreeMap<&str, Accessor<'_>>> {
    let default = &catalogs[0].entries;
    let mut functions = BTreeSet::new();
    let mut types = BTreeMap::<&str, BTreeMap<&str, Kind>>::new();
    for catalog in catalogs {
        let file = catalog.path.display();
        for (key, entry) in &catalog.entries {
            let base = default.get(key);
            ensure!(
                base.is_some() || key.starts_with("glui-"),
                "{file}:{}: unknown key `{key}` in non-default locale",
                entry.at
            );
            let args = types.entry(key).or_default();
            for (name, kind, pos) in &entry.variables {
                if let Some(base) = base
                    && !std::ptr::eq(base, entry)
                {
                    ensure!(
                        base.variables.iter().any(|(n, _, _)| n == name),
                        "{file}:{pos}: unknown variable `${name}` for `{key}`"
                    );
                }
                let inferred = args.entry(name).or_insert(Kind::Text);
                if *kind != Kind::Text {
                    ensure!(
                        *inferred == Kind::Text || *inferred == *kind,
                        "{file}:{pos}: conflicting Integer and Select types for `${name}` in `{key}`"
                    );
                    *inferred = *kind;
                }
            }
        }
    }
    let mut result = BTreeMap::new();
    for (key, vars) in types {
        if key.starts_with("glui-") {
            continue;
        }
        let file = catalogs[0].path.display();
        let pos = default[key].at;
        let function = ident(key);
        ensure!(
            !matches!(function.as_str(), "supported" | "bundle" | "translator")
                && functions.insert(function.clone()),
            "{file}:{pos}: Gleam function collision for `{key}`: `{function}`"
        );
        let mut args = BTreeMap::new();
        for (name, kind) in vars {
            ensure!(
                args.insert(ident(name), (name, kind)).is_none(),
                "{file}:{pos}: Gleam parameter collision for `${name}` in `{key}`"
            );
        }
        result.insert(key, Accessor { function, args });
    }
    Ok(result)
}
