use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use anyrender_vello_cpu::VelloCpuWindowRenderer;
use blitz_dom::{
    BaseDocument, DocGuard, DocGuardMut, Document, DocumentConfig, DocumentMutator, EventDriver,
    EventHandler, Namespace, NodeId, QualName, ns,
};
use blitz_html::HtmlDocument;
use blitz_shell::{BlitzApplication, BlitzShellProxy, ControlFlow, EventLoop, WindowConfig};
use blitz_traits::events::{
    BlitzPointerEvent, BlitzPointerId, DomEvent, DomEventData, EventState, MouseEventButton,
    PointerCoords, UiEvent, UiEventData,
};
use blitz_traits::shell::Viewport;
use blitz_traits::time::Timestamp;
use serde_json::{Value, json};
use winit::dpi::LogicalSize;
use winit::window::WindowAttributes;

use crate::Runtime;

const SIZE: (u32, u32) = (420, 220);

pub fn run(runtime: Runtime, smoke: bool) -> Result<()> {
    let mut host = Host::new(runtime)?;
    host.turn(json!({ "type": "mount" }))?;
    let mut document = PrototypeDocument {
        host,
        window_error: None,
    };

    if smoke {
        let clicked = smoke_click(&mut document);
        let host = &mut document.host;
        let disposed = host.turn(json!({ "type": "dispose" }));
        let (button, text) = clicked?;
        disposed?;
        let body = host
            .document
            .find_body_node()
            .context("missing Blitz body")?;
        ensure!(
            body.children.is_empty()
                && host.nodes.logical.len() == 1
                && host.nodes.native.len() == 1
                && host.document.get_node(button).is_none()
                && host.document.get_node(text).is_none(),
            "disposing the Effect scope did not remove the mounted Blitz subtree"
        );
        println!(
            "Smoke passed: Blitz pointer click updated Count: 0 → Count: 1 in place; dispose removed the subtree."
        );
        return Ok(());
    }

    let error = Rc::new(RefCell::new(None));
    document.window_error = Some(Rc::clone(&error));
    run_window(document)?;
    error.take().map_or(Ok(()), Err)
}

fn run_window(document: PrototypeDocument) -> Result<()> {
    let event_loop = EventLoop::builder()
        .build()
        .context("creating native event loop")?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let (proxy, queue) = BlitzShellProxy::new(event_loop.create_proxy());
    let mut app = BlitzApplication::new(proxy, queue);
    let attributes = WindowAttributes::default()
        .with_title("Effect UI · Ibex + Blitz")
        .with_surface_size(LogicalSize::new(SIZE.0, SIZE.1));
    app.add_window(WindowConfig::with_attributes(
        Box::new(document),
        VelloCpuWindowRenderer::new(),
        attributes,
    ));
    event_loop
        .run_app(Box::new(app))
        .context("running Blitz window")
}

struct PrototypeDocument {
    host: Host,
    window_error: Option<Rc<RefCell<Option<anyhow::Error>>>>,
}

impl Drop for PrototypeDocument {
    fn drop(&mut self) {
        // The shell drops its document at window close. Dispose here so the
        // BaseDocument (which retains the native window) can drop with it.
        if let Some(error) = &self.window_error {
            let disposal_error = self.host.turn(json!({ "type": "dispose" })).err();
            *error.borrow_mut() = self.host.click_error.take().or(disposal_error);
        }
    }
}

impl Document for PrototypeDocument {
    fn inner(&self) -> DocGuard<'_> {
        DocGuard::Ref(&self.host.document)
    }

    fn inner_mut(&mut self) -> DocGuardMut<'_> {
        DocGuardMut::Ref(&mut self.host.document)
    }

    fn handle_ui_event(&mut self, event: UiEvent) {
        let host = &mut self.host;
        let mut target = None;
        EventDriver::new(&mut host.document, ClickTarget(&mut target)).handle_ui_event(event);

        // Apply JS mutations once Blitz has finished dispatch and its default actions.
        if let Some(id) = target.and_then(|node| host.nodes.native.get(&node).copied())
            && host.click_error.is_none()
            && let Err(error) = host.turn(json!({ "type": "click", "id": id }))
        {
            eprintln!("{error:#}");
            host.click_error = Some(error);
        }
    }
}

struct ClickTarget<'a>(&'a mut Option<NodeId>);

impl EventHandler for ClickTarget<'_> {
    fn handle_event(
        &mut self,
        _chain: &[NodeId],
        event: &mut DomEvent,
        _document: &mut dyn Document,
        _state: &mut EventState,
    ) {
        if !matches!(event.data, DomEventData::Click(_)) {
            return;
        }
        *self.0 = Some(event.target);
    }
}

struct Host {
    document: BaseDocument,
    runtime: Runtime,
    nodes: Nodes,
    click_error: Option<anyhow::Error>,
}

impl Host {
    fn new(runtime: Runtime) -> Result<Self> {
        let document = HtmlDocument::from_html(
            "<!doctype html><html><head></head><body></body></html>",
            DocumentConfig {
                viewport: Some(Viewport {
                    window_size: SIZE,
                    ..Viewport::default()
                }),
                ..DocumentConfig::default()
            },
        )
        .into_inner();
        let body = document.find_body_node().context("missing Blitz body")?.id;
        Ok(Self {
            document,
            runtime,
            nodes: Nodes {
                logical: HashMap::from([(0, body)]),
                native: HashMap::from([(body, 0)]),
            },
            click_error: None,
        })
    }

    fn turn(&mut self, request: Value) -> Result<()> {
        let ops = self.runtime.turn(request)?;
        if !ops.is_empty() {
            let mut document = self.document.mutate();
            for op in ops {
                self.nodes
                    .apply(&mut document, &op)
                    .with_context(|| format!("applying Blitz op {op}"))?;
            }
        }
        Ok(())
    }
}

struct Nodes {
    logical: HashMap<u64, NodeId>,
    native: HashMap<NodeId, u64>,
}

impl Nodes {
    fn resolve(&self, id: &Value) -> Result<NodeId> {
        let id = id.as_u64().context("expected a numeric logical id")?;
        self.logical
            .get(&id)
            .copied()
            .with_context(|| format!("unknown logical id {id}"))
    }

    fn apply(&mut self, document: &mut DocumentMutator<'_>, op: &Value) -> Result<()> {
        let [Value::String(kind), args @ ..] = op.as_array().map(Vec::as_slice).unwrap_or_default()
        else {
            bail!("expected operation tuple");
        };
        match (kind.as_str(), args) {
            ("el" | "text", [id, Value::String(value)]) => {
                let id = id.as_u64().context("expected a numeric logical id")?;
                ensure!(
                    !self.logical.contains_key(&id),
                    "logical id {id} already exists"
                );
                let node = if kind == "el" {
                    document.create_element(
                        QualName::new(None, ns!(html), value.as_str().into()),
                        Vec::new(),
                    )
                } else {
                    document.create_text_node(value)
                };
                self.logical.insert(id, node);
                self.native.insert(node, id);
            }
            ("setText", [id, Value::String(text)]) => {
                document.set_node_text(self.resolve(id)?, text);
            }
            ("attr", [id, Value::String(name), value]) => {
                let node = self.resolve(id)?;
                let name = QualName::new(None, Namespace::default(), name.as_str().into());
                match value {
                    Value::String(value) => document.set_attribute(node, name, value),
                    Value::Null => document.clear_attribute(node, name),
                    _ => bail!("expected attribute string or null"),
                }
            }
            ("insert", [parent, id, before]) => {
                let parent = self.resolve(parent)?;
                let node = self.resolve(id)?;
                ensure!(self.native[&node] != 0, "cannot move logical root");
                if before.is_null() {
                    document.append_children(parent, &[node]);
                } else {
                    let anchor = self.resolve(before)?;
                    ensure!(
                        document.parent_id(anchor) == Some(parent),
                        "anchor is not a child of the insert parent"
                    );
                    if anchor != node {
                        document.insert_nodes_before(anchor, &[node]);
                    }
                }
            }
            ("remove", [id]) => {
                let node = self.resolve(id)?;
                ensure!(self.native[&node] != 0, "cannot remove logical root");
                document.remove_and_drop_node_with(node, &mut |dropped| {
                    if let Some(id) = self.native.remove(&dropped) {
                        self.logical.remove(&id);
                    }
                });
            }
            _ => bail!("unrecognized operation or invalid arguments"),
        }
        Ok(())
    }
}

fn counter(document: &BaseDocument, expected: &str) -> Result<(NodeId, NodeId)> {
    let button = document
        .get_element_by_id("increment")
        .context("missing increment button")?;
    let node = document.get_node(button).context("missing increment node")?;
    ensure!(
        node.element_data()
            .is_some_and(|element| &*element.name.local == "button"),
        "increment is not a button"
    );
    let &[text] = node.children.as_slice() else {
        bail!("expected one button text child");
    };
    let label = document
        .get_node(text)
        .and_then(|node| node.text_data())
        .context("missing button text")?;
    ensure!(
        label.content == expected,
        "expected {expected:?}, got {:?}",
        label.content
    );
    Ok((button, text))
}

fn smoke_click(document: &mut PrototypeDocument) -> Result<(NodeId, NodeId)> {
    let (identity, rect) = {
        let mut dom = document.inner_mut();
        dom.resolve_at_time_origin();
        let identity = counter(&dom, "Count: 0")?;
        let rect = dom
            .get_client_bounding_rect(identity.0)
            .context("button has no layout")?;
        ensure!(rect.width > 0.0 && rect.height > 0.0, "button has empty layout");
        (identity, rect)
    };

    let x = (rect.x + rect.width / 2.0) as f32;
    let y = (rect.y + rect.height / 2.0) as f32;
    let mut pointer = BlitzPointerEvent {
        id: BlitzPointerId::mouse(),
        is_primary: true,
        coords: PointerCoords {
            page_x: x,
            page_y: y,
            screen_x: x,
            screen_y: y,
            client_x: x,
            client_y: y,
        },
        button: MouseEventButton::Main,
        buttons: MouseEventButton::Main.into(),
        mods: Default::default(),
        details: Default::default(),
        element: Default::default(),
        active_pointers: Default::default(),
    };
    document.handle_ui_event(UiEvent::new(
        UiEventData::PointerDown(pointer.clone()),
        Timestamp::ZERO,
    ));
    pointer.buttons = Default::default();
    document.handle_ui_event(UiEvent::new(
        UiEventData::PointerUp(pointer),
        Timestamp::ZERO + Duration::from_millis(1),
    ));

    let host = &mut document.host;
    if let Some(error) = host.click_error.take() {
        return Err(error);
    }
    ensure!(
        counter(&host.document, "Count: 1")? == identity,
        "click replaced the native button or text node"
    );
    Ok(identity)
}
