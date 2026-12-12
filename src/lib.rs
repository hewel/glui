//! Synchronous Effect UI mounts backed by a private Ibex VM and persistent Blitz DOM.
#![forbid(unsafe_code)]

mod nodes;
mod protocol;
mod runtime;
mod window;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result, ensure};
use blitz_dom::{BaseDocument, DocumentConfig, NodeId, QualName, local_name, ns};
use blitz_html::HtmlDocument;
use blitz_traits::shell::Viewport;
use nodes::Nodes;
use protocol::Id;
use runtime::{Request, Runtime};

/// A bundled script registered with `start` from `bridge.ts`, plus native window settings.
pub struct App<'a> {
    pub script: &'a str,
    /// Loaded once as an author stylesheet, alongside Blitz's default UA styles.
    pub css: &'a str,
    pub title: &'a str,
    pub size: (u32, u32),
    /// Per synchronous request, including initial render and disposal.
    pub fuel: u64,
}

impl<'a> App<'a> {
    pub fn new(script: &'a str) -> Self {
        Self {
            script,
            css: "",
            title: "Effect UI · Ibex + Blitz",
            size: (420, 220),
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
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let generation = NEXT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| anyhow::anyhow!("mount generations exhausted"))?;
        let runtime = Runtime::new(self.script, self.fuel)
            .with_context(|| format!("initializing mount {generation}"))?;
        let mut document = HtmlDocument::from_html(
            "<!doctype html><html><head></head><body></body></html>",
            DocumentConfig {
                viewport: Some(Viewport {
                    window_size: self.size,
                    ..Viewport::default()
                }),
                ..DocumentConfig::default()
            },
        )
        .into_inner();
        if !self.css.is_empty() {
            let head = document.find_head_node().context("missing Blitz head")?.id;
            let mut dom = document.mutate();
            let style = dom.create_element(
                QualName::new(None, ns!(html), local_name!("style")),
                Vec::new(),
            );
            let text = dom.create_text_node(self.css);
            dom.append_children(style, &[text]);
            dom.append_children(head, &[style]);
        }
        let body = document.find_body_node().context("missing Blitz body")?.id;
        Ok(Mount {
            generation,
            document,
            runtime: Some(runtime),
            nodes: Nodes::new(body),
            pending: Vec::new(),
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

#[cfg(test)]
mod tests;

// gui-bench's payload generator resolves both modules from the crate root.
#[cfg(all(test, feature = "gui-bench"))]
#[path = "../profile/scene.rs"]
mod scene;
#[cfg(all(test, feature = "gui-bench"))]
use scene::{cli, dashboard};
