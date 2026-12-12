#[cfg(feature = "gui-bench")]
#[path = "src/runtime/candidates/artifact.rs"]
mod artifact;
#[path = "src/compile.rs"]
mod compile;

use compile::compile;
use std::{env, error::Error, fs};

fn main() -> Result<(), Box<dyn Error>> {
    let out = std::path::PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-env-changed=IBEX_BLITZ_APP");
    let app = env::var("IBEX_BLITZ_APP").unwrap_or_else(|_| "build/app.js".into());
    println!("cargo:rerun-if-changed={app}");
    let source = fs::read_to_string(&app)?;
    fs::write(out.join("app.ibc"), compile(&source, &app)?)?;
    println!(
        "cargo:rustc-env=IBEX_BLITZ_SOURCE={}",
        fs::canonicalize(app)?.display()
    );
    #[cfg(feature = "gui-bench")]
    build_bundles(&out)?;
    Ok(())
}

#[cfg(feature = "gui-bench")]
fn build_bundles(out: &std::path::Path) -> Result<(), Box<dyn Error>> {
    use std::fmt::Write;

    struct Input {
        name: &'static str,
        codec: &'static str,
        script: &'static str,
        css: &'static str,
        classes: &'static [&'static str],
        digest: &'static str,
    }

    // Bun records the source bindings. Verify them before binding the same metadata to IBC.
    let (version, protocol, inputs) = include!("build/artifacts.rs");
    #[cfg(feature = "frontends")]
    let inputs = inputs.into_iter().chain(include!("build/frontends.rs"));
    let mut declarations = String::new();
    for Input {
        name,
        codec,
        script,
        css,
        classes,
        digest,
    } in inputs
    {
        if artifact::digest(version, protocol, codec, script.as_bytes(), css, classes) != digest {
            return Err(format!("stale {name} bundle; run bun ./build.mjs --profile").into());
        }
        let code = compile(script, &format!("{name}.js"))?;
        let digest = artifact::digest(version, protocol, codec, &code, css, classes);
        fs::write(out.join(format!("{name}.ibc")), code)?;
        let key = name.to_ascii_uppercase().replace('-', "_");
        if name.starts_with("app-")
            || name.starts_with("workload")
            || matches!(
                name,
                "dashboard-plain" | "dashboard-phases" | "dashboard-host"
            )
        {
            writeln!(declarations, "#[cfg(test)]")?;
        }
        writeln!(
            declarations,
            r#"pub(super) const {key}: Bundle = Bundle {{
            codec: Codec::{codec}, code: include_bytes!("{name}.ibc"),
            css: {css:?}, classes: &{classes:?}, digest: "{digest}",
            #[cfg(test)] name: "{name}", #[cfg(test)] source_bytes: {},
        }};"#,
            script.len()
        )?;
    }
    fs::write(out.join("artifacts.rs"), declarations)?;
    for name in ["json", "timed"] {
        let path = format!("profile/{name}.js");
        println!("cargo:rerun-if-changed={path}");
        fs::write(
            out.join(format!("{name}.ibc")),
            compile(&fs::read_to_string(&path)?, &path)?,
        )?;
    }
    Ok(())
}
