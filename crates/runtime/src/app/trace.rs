#[cfg(test)]
use super::App;
use glui_runtime_core::app::trace::TraceSink;
pub(super) use glui_runtime_core::app::trace::Turn;
use serde::Serialize;
use std::{cell::RefCell, fs::OpenOptions, io::Write, path::PathBuf, rc::Rc};
#[derive(Serialize)]
struct Record<'a> {
    schema_version: u8,
    #[serde(rename = "type")]
    kind: &'static str,
    session: &'a str,
    window: &'a str,
    turn: u64,
    #[serde(flatten)]
    data: &'a Turn,
}

struct Sink {
    session: String,
    writer: Box<dyn Write>,
    turn: u64,
    line: Vec<u8>,
}

pub(super) struct SlotTrace {
    sink: Rc<RefCell<Sink>>,
    key: String,
    startup: Vec<Turn>,
}

pub(super) fn from_env() -> Option<Box<dyn TraceSink>> {
    let path = PathBuf::from(std::env::var_os("GLUI_SLOT_TRACE")?);
    if path.as_os_str() == "-" {
        return Some(Box::new(SlotTrace::new(std::io::stderr())));
    }
    if !path.is_absolute() {
        if !path.as_os_str().is_empty() {
            eprintln!(
                "GLUI_SLOT_TRACE: expected an absolute path or -, got {}",
                path.display()
            );
        }
        return None;
    }
    match OpenOptions::new().create(true).append(true).open(path) {
        Ok(file) => Some(Box::new(SlotTrace::new(file))),
        Err(error) => {
            eprintln!("GLUI_SLOT_TRACE: {error}");
            None
        }
    }
}

impl SlotTrace {
    fn new(writer: impl Write + 'static) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let session = format!(
            "{}-{nanos}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        Self {
            sink: Rc::new(RefCell::new(Sink {
                session,
                writer: Box::new(writer),
                turn: 0,
                line: Vec::new(),
            })),
            key: "main".into(),
            startup: Vec::new(),
        }
    }

    fn emit(&self, data: &Turn) {
        let Sink {
            session,
            writer,
            turn,
            line,
        } = &mut *self.sink.borrow_mut();
        *turn += 1;
        line.clear();
        let record = Record {
            schema_version: 1,
            kind: "slot_trace",
            session,
            window: &self.key,
            turn: *turn,
            data,
        };
        serde_json::to_writer(&mut *line, &record).expect("serializing slot counters");
        line.push(b'\n');
        // Diagnostics must not fail an already committed update.
        if let Err(error) = writer.write_all(line) {
            eprintln!("GLUI_SLOT_TRACE: {error}");
            *writer = Box::new(std::io::sink());
        }
    }
}

impl TraceSink for SlotTrace {
    fn record(&mut self, data: Turn, startup: bool) {
        if startup {
            self.startup.push(data);
        } else {
            self.emit(&data);
        }
    }
    fn window(&self, key: &str) -> Box<dyn TraceSink> {
        Box::new(Self {
            sink: self.sink.clone(),
            key: key.into(),
            startup: Vec::new(),
        })
    }

    fn commit_startup(&mut self) {
        for data in std::mem::take(&mut self.startup) {
            self.emit(&data);
        }
    }
}
#[cfg(test)]
pub(super) trait TraceTest {
    fn attach_trace(&mut self) -> anyhow::Result<tempfile::NamedTempFile>;
}
#[cfg(test)]
mod tests;

#[test]
fn appended_trace_sessions() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let open = || SlotTrace::new(OpenOptions::new().append(true).open(file.path()).unwrap());
    let first = open();
    first.emit(&Turn::default());
    first.window("editor").record(Turn::default(), false);
    open().emit(&Turn::default());
    let text = std::fs::read_to_string(file.path()).unwrap();
    let records: Vec<serde_json::Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    for record in &records {
        assert_eq!(record["schema_version"], 1);
        assert_eq!(record["type"], "slot_trace");
        assert!(!record["session"].as_str().unwrap().is_empty());
    }
    assert_eq!(records[0]["session"], records[1]["session"]);
    assert_eq!(records[1]["window"], "editor");
    assert_eq!(records[1]["turn"], 2);
    assert_ne!(records[1]["session"], records[2]["session"]);
    assert_eq!(records[2]["turn"], 1);
}
