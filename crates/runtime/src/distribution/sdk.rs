use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, bail, ensure};

use crate::staging::{self, read_toml};

mod installer;

const HELP: &str = "usage: glui new DIR
       glui {dev|preview|run|check|test|build|dump|inspect|bench|diagnostics} [--project DIR] [--entry MODULE]
       glui snapshot FILE [--project DIR] [--entry MODULE]
       glui package [--project DIR] [--entry MODULE] [--format bin|exe|app|appimage|deb|rpm] [--output PATH] [--sign IDENTITY]
       glui i18n --input DIR --output FILE --default LOCALE [--check]
       glui lsp [GLEAM LSP OPTIONS]
       glui hex-tarball --license SPDX [--license-file FILE] [--output FILE]
       glui toolchain {install SDK_DIRECTORY|list|current|use VERSION|remove VERSION}
       glui --version";

#[derive(Default)]
struct Options {
    project: Option<PathBuf>,
    entry: Option<String>,
    format: Option<String>,
    output: Option<PathBuf>,
    sign: Option<String>,
}

impl Options {
    fn parse(command: &str, args: Vec<OsString>) -> Result<Self> {
        let mut out = Self::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            let mut next = || {
                args.next()
                    .with_context(|| format!("missing value for {}", arg.to_string_lossy()))
            };
            match arg.to_str() {
                Some("--project") => out.project = Some(next()?.into()),
                Some("--entry") => out.entry = Some(utf8(next()?, "entry module")?),
                Some("--release") => (), // Every installed SDK ships optimized tools.
                Some("--format") if command == "package" => {
                    out.format = Some(utf8(next()?, "format")?)
                }
                Some("--sign") if command == "package" => {
                    out.sign = Some(utf8(next()?, "signing identity")?)
                }
                Some("--output") if matches!(command, "snapshot" | "package") => {
                    out.output = Some(next()?.into())
                }
                Some(value)
                    if command == "snapshot" && !value.starts_with('-') && out.output.is_none() =>
                {
                    out.output = Some(arg.into())
                }
                _ => bail!("unknown option {}\n{HELP}", arg.to_string_lossy()),
            }
        }
        Ok(out)
    }
}

struct Sdk {
    compiler: PathBuf,
    runtime: PathBuf,
    packages: PathBuf,
    templates: PathBuf,
}

impl Sdk {
    fn locate() -> Result<Self> {
        let exe = env::current_exe()?;
        if let Some(root) = env::var_os("GLUI_REPO") {
            let root = PathBuf::from(root);
            let compiler =
                env::var_os("GLUI_COMPILER").context("GLUI_REPO requires GLUI_COMPILER")?;
            return Ok(Self {
                compiler: PathBuf::from(compiler).canonicalize()?,
                runtime: exe,
                packages: root.join("packages"),
                templates: root.join("templates/starter"),
            });
        }
        let here = exe
            .parent()
            .context("SDK executable has no parent directory")?;
        let root = if here.join("sdk-version").is_file() {
            here.to_owned()
        } else {
            let home = home()?;
            let active = active_version(&home)?.context(
                "no active SDK; unpack an SDK and run `glui toolchain install SDK_DIRECTORY`",
            )?;
            home.join("versions").join(active)
        };
        sdk_version(&root)?;
        Ok(Self {
            compiler: root.join(binary("gluic")),
            runtime: root.join(binary("glui")),
            packages: root.join("packages"),
            templates: root.join("templates/starter"),
        })
    }
}

pub(super) fn command(args: Vec<OsString>) -> Result<()> {
    let mut args = args.into_iter();
    let command = args.next().unwrap_or_else(|| "help".into());
    let command = command.to_str().context("command is not UTF-8")?;
    // Keep the stable PATH launcher independent of a particular SDK release.
    // Management stays local; all app commands use the selected version's CLI.
    if command != "toolchain" && env::var_os("GLUI_REPO").is_none() {
        let exe = env::current_exe()?;
        let directory = exe
            .parent()
            .context("SDK executable has no parent directory")?;
        if !directory.join("sdk-version").is_file() {
            let home = home()?;
            if let Ok(bin) = home.join("bin").canonicalize()
                && directory.canonicalize()? == bin
                && let Some(active) = active_version(&home)?
            {
                let root = home.join("versions").join(active);
                sdk_version(&root)?;
                return run(Command::new(root.join(binary("glui")))
                    .arg(command)
                    .args(args));
            }
        }
    }
    match command {
        "help" | "--help" | "-h" => {
            println!("{HELP}");
            return Ok(());
        }
        "version" | "--version" if args.len() == 0 => {
            println!("glui {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        "toolchain" => return toolchain(args.collect()),
        "new" => {
            let [path]: [_; 1] = args.collect::<Vec<_>>().try_into().ok().context(HELP)?;
            return scaffold(&Sdk::locate()?, Path::new(&path));
        }
        "lsp" => return run(Command::new(Sdk::locate()?.compiler).arg("lsp").args(args)),
        "i18n" => return super::i18n::command(args),
        "hex-tarball" => return hex_tarball(args),
        "dev" | "preview" | "run" | "check" | "test" | "build" | "dump" | "inspect"
        | "snapshot" | "bench" | "diagnostics" | "package" => (),
        _ => bail!("unknown SDK command {command}\n{HELP}"),
    }
    let options = Options::parse(command, args.collect())?;
    ensure!(
        command != "snapshot" || options.output.is_some(),
        "snapshot requires an output file"
    );
    let sdk = Sdk::locate()?;
    let project = options
        .project
        .as_deref()
        .unwrap_or_else(|| Path::new("."))
        .canonicalize()?;
    let entry = valid_entry(options.entry.as_deref().unwrap_or("main"))?;
    if matches!(command, "dev" | "preview") {
        return run(Command::new(&sdk.runtime)
            .arg("--dev")
            .arg(&sdk.compiler)
            .arg(&project)
            .arg(entry));
    }
    let config = staging::config(&project)?;
    let build = env::var_os("GLUI_BUILD_OUTPUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| project.join("build/native"));
    if command == "test" && options.entry.is_none() {
        let mut scenarios = Vec::new();
        let tests = project.join("test");
        if tests.is_dir() {
            collect_scenarios(&tests, &tests, &mut scenarios)?;
        }
        scenarios.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        if !scenarios.is_empty() {
            for (entry, scenario) in &scenarios {
                let file = compile(
                    &sdk,
                    &project,
                    &config,
                    &build,
                    valid_entry(entry)?,
                    false,
                    false,
                )?
                .unwrap();
                run(Command::new(&sdk.runtime)
                    .arg(file)
                    .arg("--smoke")
                    .arg(scenario))?;
            }
            return Ok(());
        }
    }
    let Some(file) = compile(
        &sdk,
        &project,
        &config,
        &build,
        entry,
        command == "check",
        command == "diagnostics",
    )?
    else {
        return Ok(());
    };
    if command == "build" {
        println!("{}", file.display());
        return Ok(());
    }
    if command == "package" {
        return installer::package(
            &sdk.runtime,
            &file,
            &build.join("dist").join(entry),
            &config,
            entry,
            options.format.as_deref().unwrap_or("bin"),
            options.output.as_deref(),
            options.sign.as_deref(),
        );
    }
    let mut runtime = Command::new(&sdk.runtime);
    runtime.arg(file);
    match command {
        "run" => (),
        "test" => {
            runtime.arg("--smoke");
            let scenario = project.join("test").join(entry).with_extension("smoke");
            if scenario.is_file() {
                runtime.arg(scenario);
            }
        }
        "snapshot" => {
            runtime
                .arg("--snapshot")
                .arg(options.output.expect("validated snapshot output"));
        }
        mode => {
            runtime.arg(format!("--{mode}"));
        }
    }
    run(&mut runtime)
}

fn binary(name: &str) -> OsString {
    let mut out = OsString::from(name);
    out.push(env::consts::EXE_SUFFIX);
    out
}

pub(super) fn run(command: &mut Command) -> Result<()> {
    let program = command.get_program().to_owned();
    let status = command
        .status()
        .with_context(|| format!("starting {}", program.to_string_lossy()))?;
    ensure!(
        status.success(),
        "{} exited with {status}",
        program.to_string_lossy()
    );
    Ok(())
}

fn compile(
    sdk: &Sdk,
    project: &Path,
    config: &toml::Table,
    build: &Path,
    entry: &str,
    check: bool,
    diagnostics: bool,
) -> Result<Option<PathBuf>> {
    let stage = staging::stage(project, config, copy_tree)?;
    let dir = stage.path();
    let mut compiler = Command::new(&sdk.compiler);
    compiler
        .arg("check")
        .current_dir(dir)
        .env("GLUI_ENTRY", entry)
        .env("GLUI_PRIV_DIR", project.join("priv"))
        .env_remove("GLUI_DEV");
    if diagnostics {
        compiler.env("GLUI_DIAGNOSTICS", "1");
    }
    run(&mut compiler)?;
    if check {
        return Ok(None);
    }
    let output = build.join(entry).with_extension("glui");
    let parent = output.parent().context("output has no directory")?;
    fs::create_dir_all(parent)?;
    let mut pending = tempfile::NamedTempFile::new_in(parent)?;
    std::io::copy(
        &mut fs::File::open(dir.join("application.glui"))?,
        &mut pending,
    )?;
    pending.persist(&output)?;
    Ok(Some(output))
}

fn hex_tarball(mut args: impl Iterator<Item = OsString>) -> Result<()> {
    let mut licence = None;
    let mut licence_file = None;
    let mut output = None;
    while let Some(option) = args.next() {
        let value = args
            .next()
            .with_context(|| format!("missing value for {}", option.to_string_lossy()))?;
        match option.to_str() {
            Some("--license") => licence = Some(utf8(value, "SPDX license")?),
            Some("--license-file") => licence_file = Some(PathBuf::from(value)),
            Some("--output") => output = Some(PathBuf::from(value)),
            _ => bail!("unknown hex-tarball option {}", option.to_string_lossy()),
        }
    }
    let licence = licence
        .filter(|s| !s.trim().is_empty())
        .context("Hex export requires an owner-authorized SPDX license: pass --license SPDX")?;
    let sdk = Sdk::locate()?;
    let work = tempfile::tempdir()?;
    let stage = work.path();
    let library = sdk.packages.join("glui");
    copy_tree(&library.join("src"), &stage.join("src"))?;
    let mut config = read_toml(&library.join("gleam.toml"))?;
    config.insert("licences".into(), toml::Value::Array(vec![licence.into()]));
    let name = config
        .get("name")
        .and_then(toml::Value::as_str)
        .context("SDK package name missing")?;
    let ver = config
        .get("version")
        .and_then(toml::Value::as_str)
        .context("SDK package version missing")?;
    valid_entry(name)?;
    let ver = version(ver)?;
    let filename = format!("{name}-{ver}.tar");
    fs::write(stage.join("gleam.toml"), toml::to_string(&config)?)?;
    fs::copy(library.join("manifest.toml"), stage.join("manifest.toml"))?;
    if let Some(licence_file) = licence_file {
        fs::copy(licence_file, stage.join("LICENSE"))?;
    }
    run(Command::new(&sdk.compiler)
        .args(["export", "hex-tarball"])
        .current_dir(stage)
        .env_remove("GLUI_ENTRY")
        .env_remove("GLUI_DEV"))?;
    let output = output.unwrap_or_else(|| PathBuf::from(&filename));
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let mut tarball = tempfile::NamedTempFile::new_in(parent)?;
    std::io::copy(
        &mut fs::File::open(stage.join("build").join(filename))?,
        &mut tarball,
    )?;
    tarball.persist(&output)?;
    println!("{}", output.display());
    Ok(())
}

fn utf8(value: OsString, what: &str) -> Result<String> {
    value
        .into_string()
        .map_err(|_| anyhow::anyhow!("{what} must be UTF-8"))
}

fn valid_entry(name: &str) -> Result<&str> {
    ensure!(
        name.split('/')
            .all(|part| part.starts_with(|c: char| c.is_ascii_lowercase())
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')),
        "invalid Gleam module name {name:?}"
    );
    Ok(name)
}

fn version(text: &str) -> Result<&str> {
    let number = |part: &str| {
        !part.is_empty()
            && (part.len() == 1 || !part.starts_with('0'))
            && part.bytes().all(|b| b.is_ascii_digit())
            && part.parse::<u32>().is_ok()
    };
    ensure!(
        text.split('.').count() == 3 && text.split('.').all(number),
        "expected a stable version MAJOR.MINOR.PATCH, got {text:?}"
    );
    Ok(text)
}

fn collect_scenarios(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        if kind.is_dir() {
            collect_scenarios(root, &path, out)?;
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "smoke") {
            let name = path.strip_prefix(root)?.with_extension("");
            let bits = name
                .iter()
                .map(|bit| bit.to_str().context("test scenario path must be UTF-8"))
                .collect::<Result<Vec<_>>>()?;
            out.push((bits.join("/"), path));
        }
    }
    Ok(())
}

// Older SDKs shipped only the core package.
fn sdk_packages(root: &Path) -> impl Iterator<Item = &'static str> {
    std::iter::once("glui").chain(root.join("glui_shadcn").exists().then_some("glui_shadcn"))
}

fn scaffold(sdk: &Sdk, project: &Path) -> Result<()> {
    let name = project
        .file_name()
        .and_then(OsStr::to_str)
        .context("missing project directory name")?
        .to_ascii_lowercase()
        .replace('-', "_");
    valid_entry(&name)?;
    let source = fs::read(sdk.templates.join("src/main.gleam"))?;
    let scenario = fs::read(sdk.templates.join("test/main.smoke"))?;
    let mut config: toml::Table = toml::from_str(&format!(
        "name = \"{name}\"\nversion = \"0.1.0\"\n\n[dependencies]\ngleam_stdlib = \"1.3.1\"\n"
    ))?;
    let dependencies = config["dependencies"].as_table_mut().unwrap();
    for package in sdk_packages(&sdk.packages) {
        let mut path = toml::Table::new();
        let dependency = staging::dependency_path(&sdk.packages.join(package))?;
        path.insert("path".into(), dependency.into());
        dependencies.insert(package.into(), path.into());
    }
    fs::create_dir(project)
        .with_context(|| format!("creating {} (must not already exist)", project.display()))?;
    fs::create_dir(project.join("src"))?;
    fs::create_dir(project.join("test"))?;
    fs::write(project.join("gleam.toml"), toml::to_string(&config)?)?;
    fs::write(project.join("src/main.gleam"), source)?;
    fs::write(project.join("test/main.smoke"), scenario)?;
    fs::write(project.join(".gitignore"), "/build/\n")?;
    println!(
        "Created {name}. Run `glui dev --project {}`.",
        project.display()
    );
    Ok(())
}

fn copy_tree(source: &Path, destination: &Path) -> Result<()> {
    fs::create_dir(destination)?;
    for entry in fs::read_dir(source).with_context(|| format!("reading {}", source.display()))? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let dest = destination.join(entry.file_name());
        if kind.is_file() {
            fs::copy(entry.path(), dest)?;
        } else if kind.is_dir() {
            copy_tree(&entry.path(), &dest)?;
        } else {
            bail!(
                "expected a regular file or directory: {}",
                entry.path().display()
            );
        }
    }
    Ok(())
}

fn home() -> Result<PathBuf> {
    if let Some(path) = env::var_os("GLUI_HOME") {
        return Ok(path.into());
    }
    if cfg!(target_os = "windows") {
        return Ok(PathBuf::from(
            env::var_os("LOCALAPPDATA").context("set LOCALAPPDATA or GLUI_HOME")?,
        )
        .join("Glui"));
    }
    if let Some(path) = env::var_os("XDG_DATA_HOME").filter(|path| Path::new(path).is_absolute()) {
        return Ok(PathBuf::from(path).join("glui"));
    }
    Ok(
        PathBuf::from(env::var_os("HOME").context("set HOME or GLUI_HOME")?)
            .join(".local/share/glui"),
    )
}

fn sdk_version(path: &Path) -> Result<String> {
    let metadata = path.join("sdk-version");
    let tag = fs::read_to_string(&metadata)
        .with_context(|| format!("reading SDK metadata {}", metadata.display()))?;
    let (ver, platform) = tag.trim().split_once(' ').context("invalid sdk-version")?;
    ensure!(
        platform == format!("{}-{}", env::consts::OS, env::consts::ARCH),
        "SDK is for {platform}, expected {}-{}",
        env::consts::OS,
        env::consts::ARCH
    );
    Ok(version(ver)?.into())
}

fn active_version(home: &Path) -> Result<Option<String>> {
    match fs::read_to_string(home.join("current")) {
        Ok(contents) => Ok(Some(version(contents.trim())?.into())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).context("reading active SDK version"),
    }
}

fn activate(home: &Path, ver: &str) -> Result<()> {
    let installed = home.join("versions").join(ver);
    ensure!(
        sdk_version(&installed)? == ver,
        "installed SDK version does not match its directory"
    );
    let mut current = tempfile::NamedTempFile::new_in(home)?;
    writeln!(current, "{ver}")?;
    current.persist(home.join("current"))?;
    Ok(())
}

fn toolchain(args: Vec<OsString>) -> Result<()> {
    let home = home()?;
    let versions = home.join("versions");
    match args.as_slice() {
        [verb, path] if verb == "install" => {
            let source = PathBuf::from(path).canonicalize()?;
            let ver = sdk_version(&source)?;
            let packages = source.join("packages");
            for name in sdk_packages(&packages) {
                let package = packages.join(name);
                ensure!(
                    package.join("gleam.toml").is_file()
                        && package.join("manifest.toml").is_file()
                        && package.join("src").is_dir(),
                    "incomplete SDK package: {name}"
                );
            }
            ensure!(
                source.join(binary("glui")).is_file()
                    && source.join(binary("gluic")).is_file()
                    && source.join("templates/starter/src/main.gleam").is_file()
                    && source.join("templates/starter/test/main.smoke").is_file(),
                "incomplete SDK directory"
            );
            fs::create_dir_all(&versions)?;
            let destination = versions.join(&ver);
            ensure!(
                !destination.exists(),
                "SDK {ver} is already installed; use `glui toolchain use {ver}`"
            );
            ensure!(
                !versions.canonicalize()?.starts_with(&source),
                "SDK installation directory cannot be inside the SDK source"
            );
            let pending = tempfile::tempdir_in(&versions)?;
            let contents = pending.path().join("sdk");
            copy_tree(&source, &contents)?;
            let bin = home.join("bin");
            fs::create_dir_all(&bin)?;
            let launcher = bin.join(binary("glui"));
            if !launcher.exists() {
                let temporary = tempfile::NamedTempFile::new_in(&bin)?;
                fs::copy(source.join(binary("glui")), temporary.path())?;
                temporary.persist_noclobber(&launcher)?;
            }
            fs::rename(contents, destination)?;
            if active_version(&home)?.is_none() {
                activate(&home, &ver)?;
            }
            println!("Installed SDK {ver}. Add {} to PATH.", bin.display());
        }
        [verb] if verb == "list" => {
            let active = active_version(&home)?;
            if versions.is_dir() {
                let mut names = fs::read_dir(versions)?
                    .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
                    .filter(|name| version(name).is_ok())
                    .collect::<Vec<_>>();
                names.sort_unstable();
                for name in names {
                    let indicator = if active.as_deref() == Some(&name) {
                        "*"
                    } else {
                        " "
                    };
                    println!("{indicator} {name}");
                }
            }
        }
        [verb] if verb == "current" => {
            println!("{}", active_version(&home)?.context("no active SDK")?);
        }
        [verb, ver] if verb == "use" => {
            activate(
                &home,
                version(ver.to_str().context("version must be UTF-8")?)?,
            )?;
        }
        [verb, ver] if verb == "remove" => {
            let ver = version(ver.to_str().context("version must be UTF-8")?)?;
            ensure!(
                active_version(&home)?.as_deref() != Some(ver),
                "select another version before removing the active SDK"
            );
            let directory = versions.join(ver);
            ensure!(
                sdk_version(&directory)? == ver,
                "installed SDK version does not match its directory"
            );
            fs::remove_dir_all(directory)?;
        }
        _ => bail!("{HELP}"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staged_projects_resolve_only_their_sdk_packages() -> Result<()> {
        let root = tempfile::tempdir()?;
        let sdk = Sdk {
            compiler: root.path().join("gluic"),
            runtime: root.path().join("glui"),
            packages: root.path().join("packages"),
            templates: Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/starter"),
        };
        fs::create_dir_all(sdk.packages.join("glui"))?;
        let core = root.path().join("core");
        scaffold(&sdk, &core)?;
        fs::create_dir(sdk.packages.join("glui_shadcn"))?;
        let styled = root.path().join("styled");
        scaffold(&sdk, &styled)?;

        for (project, has_shadcn) in [(&core, false), (&styled, true)] {
            let config = staging::config(project)?;
            let stage = staging::stage(project, &config, copy_tree)?;
            let staged = read_toml(&stage.path().join("gleam.toml"))?;
            let deps = staged["dependencies"].as_table().unwrap();
            assert_eq!(deps.contains_key("glui_shadcn"), has_shadcn);
            assert_eq!(
                deps["glui"]["path"].as_str().unwrap(),
                staging::dependency_path(&sdk.packages.join("glui"))?
            );
            if has_shadcn {
                let sibling = Path::new(deps["glui_shadcn"]["path"].as_str().unwrap());
                assert_eq!(
                    sibling.canonicalize()?,
                    sdk.packages.join("glui_shadcn").canonicalize()?
                );
                assert_eq!(
                    sibling.join("../glui").canonicalize()?,
                    sdk.packages.join("glui").canonicalize()?
                );
            }
        }
        Ok(())
    }
}
