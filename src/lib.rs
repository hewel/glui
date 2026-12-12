//! Synchronous Effect UI mounts backed by a private Ibex VM and persistent Blitz DOM.
#![forbid(unsafe_code)]

mod compile;
mod nodes;
mod protocol;
mod runtime;
mod window;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result, ensure};
use blitz_dom::{BaseDocument, DocumentConfig, NodeId, QualName, local_name, ns};
use blitz_traits::shell::Viewport;
use nodes::Nodes;
use protocol::Id;
use runtime::{Request, Runtime};

#[cfg(feature = "gui-bench")]
pub use runtime::candidates::Program;
#[cfg(feature = "gui-bench")]
use runtime::candidates::Transport;

#[derive(Clone, Copy)]
enum Script<'a> {
    Source(&'a str),
    Bytecode(&'a [u8]),
    #[cfg(feature = "gui-bench")]
    Program(&'a Program),
}

/// A bundled script registered with `start` from `bridge.ts`, plus native window settings.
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
            title: "Effect UI · Ibex + Blitz",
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
        let (document, body) = new_document(
            DocumentConfig {
                #[cfg(feature = "parallel-layout")]
                font_ctx: Some(layout_fonts()),
                viewport: Some(Viewport {
                    window_size: self.size,
                    ..Viewport::default()
                }),
                ..DocumentConfig::default()
            },
            self.css,
        );
        Ok(Mount {
            generation,
            #[cfg(feature = "gui-bench")]
            transport,
            document,
            runtime: Some(runtime),
            nodes: Nodes::new(body),
            pending: Vec::new(),
            error: Rc::default(),
        })
    }
}

#[cfg(feature = "parallel-layout")]
fn layout_fonts() -> blitz_dom::FontContext {
    use fontique::{Blob, Script};
    use std::sync::Arc;

    let mut fonts = blitz_dom::FontContext::new();
    // Supplying our own context bypasses Blitz's registration of the marker font.
    fonts
        .collection
        .register_fonts(Blob::new(Arc::new(blitz_dom::BULLET_FONT) as _), None);

    // Blitz clones this cache for each worker. Resolve Latin, numbers/punctuation
    // and Fontique's unconditional Han fallback once, before the clones would
    // contend on the system-font lock. Leave the system's choices intact.
    for script in [*b"Latn", *b"Zyyy", *b"Hani"] {
        fonts
            .collection
            .fallback_families(Script::from_bytes(script))
            .next();
    }
    fonts
}

// The host owns a fixed, standards-mode shell. Only the body receives bridge operations.
fn new_document(config: DocumentConfig, css: &str) -> (BaseDocument, NodeId) {
    let mut document = BaseDocument::new(config);
    let root = document.root_node().id;
    let mut dom = document.mutate();
    let tag = |name| QualName::new(None, ns!(html), name);
    let html = dom.create_element(tag(local_name!("html")), Vec::new());
    let head = dom.create_element(tag(local_name!("head")), Vec::new());
    let body = dom.create_element(tag(local_name!("body")), Vec::new());
    dom.append_children(root, &[html]);
    dom.append_children(html, &[head, body]);
    if !css.is_empty() {
        let style = dom.create_element(tag(local_name!("style")), Vec::new());
        let text = dom.create_text_node(css);
        dom.append_children(style, &[text]);
        dom.append_children(head, &[style]);
    }
    drop(dom);
    (document, body)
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
    pending: Vec<(Target, Event)>,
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

    /// Close the Effect scope once. A failed or paused VM is dropped without another JS call.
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
            self.pending.clear();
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
        let remaining = if ops.is_empty() {
            self.nodes.len()
        } else {
            self.nodes
                .preflight(&self.document, &ops)
                .context("preflight")?
        };
        if matches!(request, Request::Dispose) {
            ensure!(remaining == 1, "preflight: incomplete disposal");
        }
        if !ops.is_empty() {
            self.nodes
                .replay(&mut self.document, &ops)
                .context("replay")?;
        }
        Ok(ops.len())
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
