use anyhow::{Context, Result};
use std::{
    fs::{self, File},
    io,
    path::Path,
};

// A clean stage needs source bodies, not cached interfaces. Keep only
// Gleam's manifest fingerprints so locked local dependencies stay offline.
fn stage_fingerprints(project: &Path, stage: &Path) -> Result<()> {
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
pub(crate) fn read_toml(path: &Path) -> Result<toml::Table> {
    let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))
}

pub(crate) fn dependency_path(path: &Path) -> Result<String> {
    let absolute = path
        .canonicalize()
        .with_context(|| format!("resolving dependency {}", path.display()))?;
    let path = absolute.to_str().context("non-UTF-8 dependency path")?;
    // Gleam joins relative paths onto these directories. Win32 verbatim
    // paths disable the usual handling of separators and parent components.
    #[cfg(windows)]
    {
        if let Some(share) = path.strip_prefix(r"\\?\UNC\") {
            return Ok(format!(r"\\{share}"));
        }
        if let Some(drive) = path.strip_prefix(r"\\?\") {
            return Ok(drive.to_owned());
        }
    }
    Ok(path.to_owned())
}

fn absolute_path(table: &mut toml::Table, project: &Path) -> Result<()> {
    if let Some(path) = table.get_mut("path") {
        let dep = path.as_str().context("dependency path must be a string")?;
        *path = dependency_path(&project.join(dep))?.into();
    }
    Ok(())
}

fn rebase_dependencies(config: &mut toml::Table, table: &str, project: &Path) -> Result<()> {
    if let Some(deps) = config.get_mut(table).and_then(toml::Value::as_table_mut) {
        for dependency in deps.iter_mut().filter_map(|(_, dep)| dep.as_table_mut()) {
            absolute_path(dependency, project)?;
        }
    }
    Ok(())
}

pub(crate) fn config(project: &Path) -> Result<toml::Table> {
    let mut config = read_toml(&project.join("gleam.toml"))?;
    for table in ["dependencies", "dev-dependencies"] {
        rebase_dependencies(&mut config, table, project)?;
    }
    Ok(config)
}

pub(crate) fn stage(
    project: &Path,
    config: &toml::Table,
    stage_source: impl FnOnce(&Path, &Path) -> Result<()>,
) -> Result<tempfile::TempDir> {
    let stage = tempfile::tempdir()?;
    let dir = stage.path();
    stage_source(&project.join("src"), &dir.join("src"))?;
    fs::write(dir.join("gleam.toml"), toml::to_string(config)?)?;
    let path = project.join("manifest.toml");
    if path.is_file() {
        let mut manifest = read_toml(&path)?;
        rebase_dependencies(&mut manifest, "requirements", project)?;
        if let Some(packages) = manifest
            .get_mut("packages")
            .and_then(toml::Value::as_array_mut)
        {
            for package in packages.iter_mut().filter_map(toml::Value::as_table_mut) {
                absolute_path(package, project)?;
            }
        }
        fs::write(dir.join("manifest.toml"), toml::to_string(&manifest)?)?;
    }
    stage_fingerprints(project, dir)?;
    Ok(stage)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rebases_parent_dependencies_without_verbatim_or_parent_components() -> Result<()> {
        let root = tempfile::tempdir()?;
        let project = root.path().join("examples");
        let library = root.path().join("packages/glui");
        fs::create_dir(&project)?;
        fs::create_dir_all(&library)?;
        let mut dependency = toml::Table::new();
        dependency.insert("path".into(), "../packages/glui".into());

        absolute_path(&mut dependency, &project.canonicalize()?)?;
        let path = dependency["path"].as_str().unwrap();
        assert!(!path.starts_with(r"\\?\"));
        let path = Path::new(path);
        assert!(path.is_absolute());
        assert!(
            !path
                .components()
                .any(|c| c == std::path::Component::ParentDir)
        );
        assert_eq!(path.canonicalize()?, library.canonicalize()?);
        Ok(())
    }
}
