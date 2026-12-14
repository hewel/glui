use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, bail, ensure};

use super::{binary, run, valid_entry, version};
use crate::distribution::embed;

struct Metadata<'a> {
    name: String,
    version: &'a str,
    id: String,
}

pub(super) fn package(
    runtime: &Path,
    bytecode: &Path,
    destination: &Path,
    config: &toml::Table,
    entry: &str,
    kind: &str,
    output: Option<&Path>,
    sign: Option<&str>,
) -> Result<()> {
    let host_os = env::consts::OS;
    let extension = match (kind, host_os) {
        ("bin", "windows") | ("exe", "windows") => "exe",
        ("bin", _) => "",
        ("app", "macos") => "app",
        ("appimage", "linux") => "AppImage",
        ("deb", "linux") => "deb",
        ("rpm", "linux") => "rpm",
        ("exe" | "app" | "appimage" | "deb" | "rpm", _) => {
            bail!("{kind} cannot be produced on {host_os}; build it on the target platform")
        }
        _ => bail!("unknown package format {kind:?}"),
    };
    let mut default = destination.to_owned();
    if kind == "exe" {
        let name = default
            .file_name()
            .context("missing installer name")?
            .to_string_lossy();
        default.set_file_name(format!("{name}-setup"));
    }
    default.set_extension(extension);
    let output = output.unwrap_or(&default);
    ensure!(
        kind == "bin" && extension.is_empty()
            || output
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(extension)),
        "expected a .{extension} output path"
    );
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    if kind == "bin" && sign.is_none() {
        embed(runtime, bytecode, output)?;
        println!("{}", output.display());
        return Ok(());
    }
    let name = config
        .get("name")
        .and_then(toml::Value::as_str)
        .context("gleam.toml needs a package name")?;
    valid_entry(name)?;
    let leaf = entry.rsplit('/').next().expect("validated entry");
    let id = if entry == "main" {
        name.to_owned()
    } else {
        format!("{name}.{entry}")
    }
    .replace('/', ".")
    .replace('_', "-");
    let metadata = Metadata {
        name: format!(
            "{}{}",
            name.replace('_', " "),
            if matches!(leaf, "main") {
                String::new()
            } else {
                format!(" {leaf}")
            }
        ),
        version: version(
            config
                .get("version")
                .and_then(toml::Value::as_str)
                .context("gleam.toml needs a version")?,
        )?,
        id,
    };
    let stage = tempfile::tempdir_in(parent)?;
    // Win32 packaging tools don't consistently accept canonicalize's \\?\ paths.
    let stage_path = std::path::absolute(stage.path())?;
    let payload = stage_path.join(binary("payload"));
    let artifact = stage_path.join(format!(
        "artifact.{}",
        if extension.is_empty() {
            "bin"
        } else {
            extension
        }
    ));
    if kind == "app" {
        // Sign the executable as part of its bundle so Info.plist and the
        // bundle identifier are part of the same code signature.
        ensure!(
            !output.exists(),
            "{} already exists; choose another app output",
            output.display()
        );
        mac_bundle(runtime, bytecode, &artifact, &metadata, sign)?;
    } else {
        embed(runtime, bytecode, &payload)?;
        match kind {
            "bin" => fs::rename(&payload, &artifact)?,
            "exe" => {
                if let Some(id) = sign {
                    windows_sign(&payload, id)?;
                }
                windows_installer(&stage_path, &metadata)?;
                fs::rename(stage_path.join("setup.exe"), &artifact)?;
            }
            "appimage" => appimage(&stage_path, &payload, &artifact, &metadata)?,
            "deb" => deb(&stage_path, &payload, &artifact, &metadata)?,
            "rpm" => rpm(&stage_path, &payload, &artifact, &metadata)?,
            _ => unreachable!(),
        }
        if let Some(id) = sign {
            match host_os {
                "windows" => windows_sign(&artifact, id)?,
                "macos" => mac_sign(&artifact, id)?,
                "linux" => gpg_sign(&artifact, &stage_path.join("signature"), id)?,
                _ => bail!("signing is not supported on {host_os}"),
            }
        }
    }
    if kind == "app" {
        fs::rename(&artifact, output)?;
    } else {
        tempfile::TempPath::try_from_path(&artifact)?.persist(output)?;
    }
    if sign.is_some() && host_os == "linux" {
        let mut signature = output.as_os_str().to_owned();
        signature.push(".asc");
        tempfile::TempPath::try_from_path(stage_path.join("signature"))?
            .persist(PathBuf::from(signature))?;
    }
    println!("{}", output.display());
    Ok(())
}

fn tool(override_name: &str, default: &str) -> Command {
    Command::new(
        env::var_os(override_name)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| default.into()),
    )
}

fn mac_bundle(
    runtime: &Path,
    bytecode: &Path,
    artifact: &Path,
    data: &Metadata<'_>,
    sign: Option<&str>,
) -> Result<()> {
    let content = artifact.join("Contents");
    let exec = content.join("MacOS").join(&data.id);
    embed(runtime, bytecode, &exec)?;
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleIdentifier</key><string>dev.gleam-ui.{id}</string>
<key>CFBundleExecutable</key><string>{id}</string>
<key>CFBundleName</key><string>{name}</string>
<key>CFBundleDisplayName</key><string>{name}</string>
<key>CFBundleShortVersionString</key><string>{version}</string>
<key>CFBundleVersion</key><string>{version}</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
"#,
        id = data.id,
        name = data.name,
        version = data.version
    );
    fs::write(content.join("Info.plist"), plist)?;
    mac_sign(artifact, sign.unwrap_or("-"))
}

fn mac_sign(path: &Path, identity: &str) -> Result<()> {
    let mut codesign = Command::new("codesign");
    codesign.args(["--force", "--sign", identity]);
    if identity != "-" {
        codesign.args(["--options", "runtime", "--timestamp"]);
    }
    run(codesign.arg(path))?;
    run(Command::new("codesign")
        .args(["--verify", "--strict"])
        .arg(path))
}

fn windows_sign(path: &Path, identity: &str) -> Result<()> {
    ensure!(
        identity.len() == 40 && identity.bytes().all(|b| b.is_ascii_hexdigit()),
        "Windows signing requires the 40-character certificate thumbprint from the certificate store"
    );
    let mut sign = tool("GLEAM_UI_SIGNTOOL", "signtool.exe");
    sign.args(["sign", "/fd", "SHA256", "/sha1", identity]);
    if let Some(url) = env::var_os("GLEAM_UI_TIMESTAMP_URL") {
        sign.arg("/tr").arg(url).args(["/td", "SHA256"]);
    }
    run(sign.arg(path))?;
    run(tool("GLEAM_UI_SIGNTOOL", "signtool.exe")
        .args(["verify", "/pa"])
        .arg(path))
}

fn windows_installer(stage: &Path, data: &Metadata<'_>) -> Result<()> {
    let architecture = match env::consts::ARCH {
        "x86_64" => "x64compatible",
        "aarch64" => "arm64",
        "x86" => "x86compatible",
        arch => bail!("no Inno Setup architecture mapping for {arch}"),
    };
    ensure!(
        data.version
            .split('.')
            .all(|part| part.parse::<u16>().is_ok()),
        "Windows file-version fields must fit in 16 bits"
    );
    fs::write(
        stage.join("setup.iss"),
        format!(
            r#"[Setup]
AppId=dev.gleam-ui.{id}
AppName={name}
AppVersion={version}
VersionInfoVersion={version}.0
DefaultDirName={{localappdata}}\Programs\{id}
DefaultGroupName={name}
UninstallDisplayIcon={{app}}\{id}.exe
PrivilegesRequired=lowest
ArchitecturesAllowed={architecture}
OutputDir=.
OutputBaseFilename=setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Files]
Source: "payload.exe"; DestDir: "{{app}}"; DestName: "{id}.exe"; Flags: ignoreversion

[Icons]
Name: "{{autoprograms}}\{name}"; Filename: "{{app}}\{id}.exe"
"#,
            id = data.id,
            name = data.name,
            version = data.version
        ),
    )?;
    let mut compiler = tool("GLEAM_UI_ISCC", "ISCC.exe");
    run(compiler
        .current_dir(stage)
        .arg("/Qp")
        .arg(stage.join("setup.iss")))
}

fn desktop_tree(root: &Path, payload: &Path, data: &Metadata<'_>) -> Result<()> {
    let bin = root.join("usr/bin");
    let applications = root.join("usr/share/applications");
    let icons = root.join("usr/share/icons/hicolor/scalable/apps");
    for dir in [&bin, &applications, &icons] {
        fs::create_dir_all(dir)?;
    }
    fs::copy(payload, bin.join(&data.id))?;
    fs::write(
        applications.join(format!("{}.desktop", data.id)),
        format!(
            "[Desktop Entry]\nType=Application\nName={}\nExec={}\nIcon={}\nCategories=Utility;\nTerminal=false\n",
            data.name, data.id, data.id
        ),
    )?;
    fs::write(icons.join(format!("{}.svg", data.id)), ICON)?;
    Ok(())
}

const ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64"><rect x="4" y="4" width="56" height="56" rx="14" fill="#0f766e"/><path d="M32 11 37 26 53 32 37 38 32 53 27 38 11 32 27 26Z" fill="#fff7ed"/></svg>"##;

fn deb(stage: &Path, payload: &Path, artifact: &Path, data: &Metadata<'_>) -> Result<()> {
    let arch = match env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        "x86" => "i386",
        arch => bail!("no Debian architecture mapping for {arch}"),
    };
    let root = stage.join("debian-package");
    let control = root.join("DEBIAN");
    fs::create_dir_all(&control)?;
    desktop_tree(&root, payload, data)?;
    fs::write(
        control.join("control"),
        format!(
            "Package: {}\nVersion: {}\nSection: utils\nPriority: optional\nArchitecture: {arch}\nDepends: libc6, libgcc-s1\nMaintainer: {} package owner\nDescription: {} desktop application\n",
            data.id, data.version, data.name, data.name
        ),
    )?;
    run(Command::new("dpkg-deb")
        .args(["--build", "--root-owner-group"])
        .arg(root)
        .arg(artifact))
}

fn rpm(stage: &Path, payload: &Path, artifact: &Path, data: &Metadata<'_>) -> Result<()> {
    let sources = stage.join("SOURCES");
    fs::create_dir(&sources)?;
    desktop_tree(&sources, payload, data)?;
    let spec = stage.join("app.spec");
    fs::write(
        &spec,
        format!(
            r#"Name: {id}
Version: {version}
Release: 1
Summary: {name} desktop application
License: Unspecified
AutoReqProv: yes
%define debug_package %{{nil}}
%define __os_install_post %{{nil}}

%description
{name} desktop application

%install
mkdir -p "%{{buildroot}}"
cp -a "%{{_sourcedir}}"/usr "%{{buildroot}}/usr"

%files
/usr/bin/{id}
/usr/share/applications/{id}.desktop
/usr/share/icons/hicolor/scalable/apps/{id}.svg
"#,
            id = data.id,
            name = data.name,
            version = data.version
        ),
    )?;
    let rpms = stage.join("output");
    fs::create_dir(&rpms)?;
    run(Command::new("rpmbuild")
        .args(["-bb", "--define"])
        .arg(format!("_topdir {}", stage.display()))
        .arg("--define")
        .arg(format!("_rpmfilename {}.rpm", data.id))
        .arg("--define")
        .arg(format!("_rpmdir {}", rpms.display()))
        .arg(spec))?;
    fs::rename(rpms.join(format!("{}.rpm", data.id)), artifact)?;
    Ok(())
}

fn appimage(stage: &Path, payload: &Path, artifact: &Path, data: &Metadata<'_>) -> Result<()> {
    let root = stage.join("AppDir");
    desktop_tree(&root, payload, data)?;
    let desktop = format!("{}.desktop", data.id);
    let icon = format!("{}.svg", data.id);
    fs::copy(
        root.join("usr/share/applications").join(&desktop),
        root.join(desktop),
    )?;
    fs::copy(
        root.join("usr/share/icons/hicolor/scalable/apps")
            .join(&icon),
        root.join(icon),
    )?;
    let apprun = root.join("AppRun");
    fs::write(
        &apprun,
        format!(
            "#!/bin/sh\nset -eu\nexec \"$(dirname \"$0\")/usr/bin/{}\" \"$@\"\n",
            data.id
        ),
    )?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&apprun, fs::Permissions::from_mode(0o755))?;
    }
    let arch = match env::consts::ARCH {
        "x86" => "i686",
        arch => arch,
    };
    run(tool("GLEAM_UI_APPIMAGETOOL", "appimagetool")
        .env("ARCH", arch)
        .env("APPIMAGE_EXTRACT_AND_RUN", "1")
        .arg(root)
        .arg(artifact))
}

fn gpg_sign(artifact: &Path, signature: &Path, identity: &str) -> Result<()> {
    run(Command::new("gpg")
        .args([
            "--armor",
            "--detach-sign",
            "--local-user",
            identity,
            "--output",
        ])
        .arg(signature)
        .arg(artifact))?;
    run(Command::new("gpg")
        .arg("--verify")
        .arg(signature)
        .arg(artifact))
}
