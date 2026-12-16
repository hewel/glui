//! The transport owns the secret and all I/O. Only typed queries and public
//! projections cross the bounded bridge; App never leaves the event loop.
use super::{App, window::perf::Metrics};
use crate::InspectorConfig;
use crate::time::{Duration, Instant};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io,
    sync::{Weak, mpsc},
};

mod projection;
mod server;
#[cfg(all(test, unix))]
mod tests;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

const MAX_CLIENTS: usize = 4;
const MAX_RESPONSE_BYTES: usize = 512 * 1024;
const COMMANDS: [&str; 9] = [
    "hello",
    "windows.list",
    "tree.snapshot",
    "node.describe",
    "node.query",
    "focus.current",
    "scroll.position",
    "metrics.read",
    "wait.for",
];
type Reply = Result<Value, &'static str>;

#[derive(Clone, Copy)]
pub(super) struct Window<'a> {
    pub key: &'a str,
    pub app: &'a App,
    pub scale: f64,
    pub size: (u32, u32),
    pub focused: bool,
    pub perf: Option<&'a Metrics>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeRef {
    window_id: String,
    vm_incarnation: u64,
    #[serde(rename = "scene_revision")]
    _revision: Option<u64>, // Informational: stable node IDs survive scene updates.
    node_id: u64,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Condition {
    Revision {
        scene_revision_gt: u64,
    },
    Node {
        node_id: String,
    },
    Role {
        role: String,
        text_contains: Option<String>,
    },
    Focus {
        focused_id: String,
    },
    Idle {
        idle: bool,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    window_id: Option<String>,
    cursor: Option<String>,
    limit: Option<usize>,
    id: Option<String>,
    role: Option<String>,
    text_contains: Option<String>,
    focused: Option<bool>,
    visible_only: Option<bool>,
}

#[derive(Deserialize)]
#[serde(tag = "method", content = "params", deny_unknown_fields)]
enum Command {
    #[serde(rename = "hello")]
    Hello {},
    #[serde(rename = "windows.list")]
    Windows {},
    #[serde(rename = "tree.snapshot")]
    Tree {
        window_id: Option<String>,
        root_node_id: Option<u64>,
        max_depth: Option<usize>,
        cursor: Option<String>,
        limit: Option<usize>,
    },
    #[serde(rename = "node.query")]
    Query(Query),
    #[serde(rename = "node.describe")]
    Describe { r#ref: NodeRef },
    #[serde(rename = "scroll.position")]
    Scroll { r#ref: NodeRef },
    #[serde(rename = "focus.current")]
    Focus { window_id: Option<String> },
    #[serde(rename = "metrics.read")]
    Metrics { window_id: Option<String> },
    #[serde(rename = "wait.for")]
    Wait {
        window_id: Option<String>,
        condition: Condition,
        timeout_ms: u64,
    },
}

struct Request {
    command: Command,
    received: Instant,
    connected: Weak<()>,
    reply: mpsc::SyncSender<Reply>,
}

pub(super) struct InspectorHost {
    server: server::InspectorServer,
    incoming: mpsc::Receiver<Request>,
    waiting: Vec<Request>,
}

impl InspectorHost {
    pub(super) fn start(
        config: InspectorConfig,
        wake: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        let (tx, incoming) = mpsc::sync_channel(MAX_CLIENTS);
        Ok(Self {
            server: server::InspectorServer::start(config, tx, wake)?,
            incoming,
            waiting: Vec::new(),
        })
    }

    pub(super) fn tick<'a>(
        &mut self,
        windows: impl Iterator<Item = Window<'a>> + Clone,
    ) -> Option<Instant> {
        // One outstanding request per connection. No draining a producer that
        // can refill the queue indefinitely during a turn.
        self.waiting
            .extend(self.incoming.try_iter().take(MAX_CLIENTS));
        let mut next = None;
        self.waiting.retain(|request| {
            if request.connected.strong_count() == 0 {
                return false;
            }
            let reply = match request.evaluate(windows.clone()) {
                Ok(Outcome::Pending(deadline)) => {
                    next = Some(next.map_or(deadline, |at: Instant| at.min(deadline)));
                    return true;
                }
                Ok(Outcome::Ready(value)) => Ok(value),
                Err(code) => Err(code),
            };
            if request.reply.try_send(reply).is_ok() {
                self.server.wake();
            }
            false
        });
        next
    }
}

enum Outcome {
    Ready(Value),
    Pending(Instant),
}

impl Request {
    fn evaluate<'a>(
        &self,
        mut windows: impl Iterator<Item = Window<'a>> + Clone,
    ) -> Result<Outcome, &'static str> {
        use Command::*;
        let window = |key: Option<&str>| {
            windows
                .clone()
                .find(|w| w.key == key.unwrap_or("main"))
                .ok_or("not_found")
        };
        let result = match &self.command {
            Hello {} => {
                let app = windows
                    .clone()
                    .find(|w| w.key == "main")
                    .or_else(|| windows.next())
                    .ok_or("not_found")?
                    .app;
                json!({"protocol":1,"read_only":true,"application":app.namespace,"commands":COMMANDS})
            }
            Windows {} => json!({"windows":windows.map(Window::info).collect::<Vec<_>>()}),
            Tree {
                window_id,
                root_node_id,
                max_depth,
                cursor,
                limit,
            } => window(window_id.as_deref())?.page(
                cursor.as_deref(),
                *limit,
                *root_node_id,
                *max_depth,
                None,
            )?,
            Query(query) => window(query.window_id.as_deref())?.page(
                query.cursor.as_deref(),
                query.limit,
                None,
                None,
                Some(query),
            )?,
            Focus { window_id } => window(window_id.as_deref())?.focus(),
            Metrics { window_id } => window(window_id.as_deref())?.metrics(),
            Describe { r#ref: node } | Scroll { r#ref: node } => {
                let w = window(Some(&node.window_id))?;
                if node.vm_incarnation != w.app.vm_incarnation {
                    return Err("stale_ref");
                }
                w.describe(node.node_id, matches!(self.command, Scroll { .. }))?
            }
            Wait {
                window_id,
                timeout_ms,
                condition,
            } => {
                if !(1..=10000).contains(timeout_ms)
                    || matches!(condition, Condition::Idle { idle: false })
                {
                    return Err("invalid_params");
                }
                let w = window(window_id.as_deref())?;
                let deadline = self.received + Duration::from_millis(*timeout_ms);
                let matched = Instant::now() < deadline && w.matches(condition);
                if !matched && Instant::now() < deadline {
                    return Ok(Outcome::Pending(deadline));
                }
                json!({"matched":matched,"timed_out":!matched,"window_id":w.key,"vm_incarnation":w.app.vm_incarnation,"scene_revision":w.app.scene_revision})
            }
        };
        Ok(Outcome::Ready(result))
    }
}
