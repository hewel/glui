#[cfg(test)]
use super::App;
use glui_runtime_core::app::trace::TraceSink;
pub(super) use glui_runtime_core::app::trace::Turn;
use serde::Serialize;
use std::{cell::RefCell, fs::OpenOptions, io::Write, path::PathBuf, rc::Rc};
#[derive(Serialize)]
struct Record<'a> {
    window: &'a str,
    turn: u64,
    #[serde(flatten)]
    data: &'a Turn,
}

struct Sink {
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
        Self {
            sink: Rc::new(RefCell::new(Sink {
                writer: Box::new(writer),
                turn: 0,
                line: Vec::new(),
            })),
            key: "main".into(),
            startup: Vec::new(),
        }
    }

    fn emit(&self, data: &Turn) {
        let Sink { writer, turn, line } = &mut *self.sink.borrow_mut();
        *turn += 1;
        line.clear();
        let record = Record {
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
