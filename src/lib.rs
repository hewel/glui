//! Framework-independent native mounts backed by a private Ibex VM and persistent Blitz DOM.
#![forbid(unsafe_code)]

mod compile;
mod host;
mod protocol;
mod runtime;
mod scheduler;
mod window;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result, ensure};
use blitz_dom::{BaseDocument, NodeId};
use host::nodes::Nodes;
use protocol::Id;
use runtime::{Request, Runtime, Script};
use scheduler::Scheduler;

#[cfg(feature = "gui-bench")]
pub use runtime::candidates::Program;
#[cfg(feature = "gui-bench")]
use runtime::candidates::Transport;

/// A bundled native application that registers `blitzTurn`, plus window settings.
pub struct App<'a> {
    script: Script<'a>,
    /// Loaded once as an author stylesheet, alongside Blitz's default UA styles.
    pub css: &'a str,
    pub title: &'a str,
    pub size: (u32, u32),
    pub decorations: bool,
    /// Per synchronous request, including initial render and disposal.
    pub fuel: u64,
}

impl<'a> App<'a> {
    /// Compile dynamic JavaScript when the app is mounted.
    pub fn new(script: &'a str) -> Self {
        Self::with_script(Script::Source(script))
    }

    /// Load an Ibex module built with the matching compiler. Invalid bytecode fails at mount.
    pub fn from_bytecode(code: &'a [u8]) -> Self {
        Self::with_script(Script::Bytecode(code))
    }

    fn with_script(script: Script<'a>) -> Self {
        Self {
            script,
            css: "",
            title: "Ibex + Blitz",
            size: (420, 220),
            decorations: true,
            fuel: 5_000_000,
        }
    }

    /// Create a fresh realm and tree. A failed turn is terminal; recovery means a new mount.
    pub fn mount(&self) -> Result<Mount> {
        let mut mount = self.initialize()?;
        mount.turn(Request::Mount)?;
        Ok(mount)
    }

    fn initialize(&self) -> Result<Mount> {
        self.initialize_with(|_| Ok(()))
    }

    fn initialize_with(&self, sample: impl FnMut(&'static str) -> Result<()>) -> Result<Mount> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let generation = NEXT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| anyhow::anyhow!("mount generations exhausted"))?;
        #[cfg(feature = "gui-bench")]
        let transport =
            Transport::new(self).with_context(|| format!("validating mount {generation}"))?;
        let runtime = Runtime::initialize(self.script, self.fuel, sample)
            .with_context(|| format!("initializing mount {generation}"))?;
        let (document, body) = host::document(self.size, self.css);
        Ok(Mount {
            generation,
            #[cfg(feature = "gui-bench")]
            transport,
            document,
            runtime: Some(runtime),
            nodes: Nodes::new(body),
            scheduler: Scheduler::default(),
            error: Rc::default(),
        })
    }
}

/// Capture at event creation, not delivery: native slots and logical IDs can recur on remount.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    generation: u64,
    id: Id,
}

/// Notifications delivered after native event dispatch, not cancellable default actions.
pub enum Event {
    Click,
    Input(String),
    Scroll { top: f64, height: i32 },
}

/// A Blitz document and its single UI-thread runtime. Drop closes a healthy mount.
pub struct Mount {
    #[cfg(feature = "gui-bench")]
    transport: Transport,
    generation: u64,
    document: BaseDocument,
    runtime: Option<Runtime>,
    nodes: Nodes,
    scheduler: Scheduler,
    error: Rc<RefCell<Option<anyhow::Error>>>,
}

impl Mount {
    pub fn document(&self) -> &BaseDocument {
        &self.document
    }

    pub fn target(&self, node: NodeId) -> Option<Target> {
        self.runtime.as_ref()?;
        Some(Target {
            generation: self.generation,
            id: self.nodes.logical(node)?,
        })
    }

    /// Reject stale targets before entering the VM. Returns the number of committed operations.
    pub fn send(&mut self, target: Target, event: Event) -> Result<usize> {
        ensure!(
            self.generation == target.generation && self.nodes.native(target.id).is_some(),
            "stale event for mount {}",
            self.generation
        );
        self.turn(Request::Event(target.id, &event))
    }

    /// Return the first asynchronous error reported through Blitz's `Document` callbacks.
    pub fn take_error(&self) -> Option<anyhow::Error> {
        self.error.take()
    }

    /// Unmount the renderer once. A failed or paused VM is dropped without another JS call.
    pub fn dispose(&mut self) -> Result<()> {
        if self.runtime.is_some() {
            self.turn(Request::Dispose)?;
        }
        Ok(())
    }

    fn turn(&mut self, request: Request<'_>) -> Result<usize> {
        let result = self
            .publish(request)
            .with_context(|| format!("mount {}: {}", self.generation, request.name()));
        if result.is_err() || matches!(request, Request::Dispose) {
            self.runtime = None;
        }
        result
    }

    fn publish(&mut self, request: Request<'_>) -> Result<usize> {
        let runtime = self.runtime.as_mut().context("mount closed")?;
        #[cfg(feature = "gui-bench")]
        let frame;
        #[cfg(feature = "gui-bench")]
        let ops = if let Some(frames) = &mut self.transport.frames {
            frame = frames.call(runtime, request, false).context("frame")?;
            frame.decode().context("decode frame")?
        } else {
            self.transport.array_turn(runtime, request)?
        };
        #[cfg(not(feature = "gui-bench"))]
        let ops = runtime.turn(request)?;
        host::publish(
            &mut self.nodes,
            &mut self.document,
            &ops,
            matches!(request, Request::Dispose),
        )
    }
}

impl Drop for Mount {
    fn drop(&mut self) {
        if let Err(error) = self.dispose() {
            eprintln!("{error:#}");
            self.error.replace(Some(error));
        }
    }
}

#[cfg(all(test, feature = "gui-bench"))]
mod pointer;
#[cfg(test)]
mod tests;

// gui-bench's payload generator resolves both modules from the crate root.
#[cfg(all(test, feature = "gui-bench"))]
#[path = "../profile/scene.rs"]
mod scene;
#[cfg(all(test, feature = "gui-bench"))]
use scene::{cli, dashboard};
