use crate::{
    Result,
    build::{Module, Package, ProjectCompiler},
    io::{BeamCompilerIO, CommandExecutor, FileSystemReader, FileSystemWriter},
};
use std::{collections::HashSet, io::BufRead};

/// The normal Gleam cache stores interfaces, not the typed bodies needed for
/// bytecode. Keep those bodies for the life of a development compiler only.
pub(in super::super) fn compile<IO>(
    compiler: &mut ProjectCompiler<IO>,
    entry: &str,
    dependencies: &[Module],
) -> Result<Package>
where
    IO: CommandExecutor + FileSystemWriter + FileSystemReader + BeamCompilerIO + Clone,
{
    let root = compiler.paths.root().to_path_buf();
    if std::env::var_os("GLEAM_UI_DEV").is_none() {
        let package = compiler.compile_root_package().into_result()?;
        super::lower(entry, &package.modules, dependencies, &root, &compiler.io)?;
        return Ok(package);
    }
    let interfaces = compiler.importable_modules.clone();
    let origins = compiler.defined_modules.clone();
    let mut retained = Vec::<Module>::new();
    let mut requests = std::io::stdin().lock().lines();
    loop {
        let result = compiler
            .compile_root_package()
            .into_result()
            .and_then(|mut package| {
                let cached: HashSet<_> = package.cached_module_names.iter().collect();
                retained.retain(|m| cached.contains(&m.name));
                eprintln!(
                    "Gleam UI: compiled {} module(s), reused {}",
                    package.modules.len(),
                    retained.len()
                );
                package.modules.append(&mut retained);
                super::lower(entry, &package.modules, dependencies, &root, &compiler.io)?;
                Ok(package)
            });
        let package = match result {
            Ok(package) => package,
            Err(error) => {
                compiler
                    .io
                    .write(&root.join("diagnostic.txt"), &error.pretty_string())?;
                println!("@gleam-ui:error");
                return Err(error);
            }
        };
        // The reader owns the staged package until its next request.
        println!("@gleam-ui:ready");
        if !matches!(requests.next(), Some(Ok(_))) {
            return Ok(package);
        }
        retained = package.modules;
        compiler.reset_state_for_new_compile_run();
        compiler.warnings.reset_count();
        compiler.importable_modules = interfaces.clone();
        compiler.defined_modules = origins.clone();
    }
}
