use ibex_compile::{CompileError, CompileOptions, compile_source};

pub fn compile(script: &str, filename: &str) -> Result<Vec<u8>, CompileError> {
    compile_source(
        script,
        &CompileOptions {
            filename: filename.into(),
            is_typescript: false,
            ..Default::default()
        },
    )
}
