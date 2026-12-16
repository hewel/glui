//! One append-only stream for enabled JSON performance and renderer reports.
use serde_json::Value;
use std::{
    fs::OpenOptions,
    io::{self, Write},
    path::PathBuf,
    sync::{LazyLock, Mutex},
};

struct Sink {
    writer: Box<dyn Write + Send>,
    line: Vec<u8>,
}

fn open() -> io::Result<Sink> {
    let writer: Box<dyn Write + Send> = match std::env::var_os("GLUI_PERF_OUTPUT") {
        None => Box::new(io::stderr()),
        Some(path) => {
            let path = PathBuf::from(path);
            if !path.is_absolute() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("expected an absolute path, got {}", path.display()),
                ));
            }
            let file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .map_err(|error| {
                    io::Error::new(error.kind(), format!("{}: {error}", path.display()))
                })?;
            Box::new(file)
        }
    };
    Ok(Sink {
        writer,
        line: Vec::new(),
    })
}

pub(super) fn emit(mut record: Value) {
    static SINK: LazyLock<Mutex<Option<Sink>>> = LazyLock::new(|| {
        Mutex::new(
            open()
                .inspect_err(|error| eprintln!("GLUI_PERF_OUTPUT: {error}"))
                .ok(),
        )
    });
    let mut sink = SINK.lock().unwrap();
    let Some(Sink { writer, line }) = sink.as_mut() else {
        return;
    };
    record["schema_version"] = Value::from(1);
    line.clear();
    serde_json::to_writer(&mut *line, &record).expect("serializing telemetry");
    line.push(b'\n');
    if let Err(error) = writer.write_all(line) {
        eprintln!("GLUI_PERF_OUTPUT: {error}");
        *sink = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{env, path::Path, process::Command};

    #[test]
    fn telemetry_routes_complete_lines() {
        const CHILD: &str = "GLUI_TEST_TELEMETRY_CHILD";
        if env::var_os(CHILD).is_some() {
            std::thread::scope(|scope| {
                for kind in ["frame", "renderer"] {
                    scope.spawn(move || emit(json!({"type":kind,"window":"two\nlines"})));
                }
            });
            return;
        }
        let run = |path: Option<&Path>| {
            let mut cmd = Command::new(env::current_exe().unwrap());
            cmd.args(["telemetry_routes_complete_lines", "--nocapture"])
                .env(CHILD, "1")
                .env_remove("GLUI_PERF_OUTPUT");
            if let Some(path) = path {
                cmd.env("GLUI_PERF_OUTPUT", path);
            }
            let result = cmd.output().unwrap();
            assert!(result.status.success());
            String::from_utf8(result.stderr).unwrap()
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("perf.ndjson");
        assert!(run(Some(&path)).is_empty());
        for text in [std::fs::read_to_string(path).unwrap(), run(None)] {
            let mut records: Vec<Value> = text
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
            records.sort_by_key(|r| r["type"].to_string());
            assert_eq!(
                records,
                ["frame", "renderer"].map(|kind| json!({
                    "schema_version":1,"type":kind,"window":"two\nlines"
                }))
            );
        }
        for invalid in [Path::new("relative"), dir.path()] {
            let warning = run(Some(invalid));
            assert_eq!(warning.lines().count(), 1);
            assert!(warning.starts_with("GLUI_PERF_OUTPUT:"));
        }
    }
}
