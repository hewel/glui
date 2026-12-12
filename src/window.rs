use std::rc::Rc;
use std::task::Context as TaskContext;

use anyhow::{Context, Result};
use blitz_dom::{DocGuard, DocGuardMut, Document, EventDriver, EventHandler, NodeId};
use blitz_shell::{BlitzApplication, BlitzShellProxy, ControlFlow, EventLoop, WindowConfig};
use blitz_traits::events::{DomEvent, DomEventData, EventState, UiEvent};
use winit::dpi::LogicalSize;
use winit::window::WindowAttributes;

use crate::{App, Event, Mount, Nodes, Target};

#[cfg(feature = "gpu")]
mod renderer;

impl App<'_> {
    /// Run a native window on the calling UI thread. Prefer hardware Vello and
    /// fall back to CPU rendering without remounting the document.
    pub fn run(&self) -> Result<()> {
        let mount = self.mount()?;
        let error = Rc::clone(&mount.error);
        let event_loop = EventLoop::builder()
            .build()
            .context("creating native event loop")?;
        event_loop.set_control_flow(ControlFlow::Wait);
        let (proxy, queue) = BlitzShellProxy::new(event_loop.create_proxy());
        let mut app = BlitzApplication::new(proxy, queue);
        let attributes = WindowAttributes::default()
            .with_title(self.title)
            .with_decorations(self.decorations)
            .with_surface_size(LogicalSize::new(self.size.0, self.size.1));
        #[cfg(feature = "gpu")]
        let renderer = renderer::Renderer::new(
            event_loop.owned_display_handle(),
            app.proxy.clone(),
            mount.document().id(),
        );
        #[cfg(not(feature = "gpu"))]
        let renderer = anyrender_vello_cpu::VelloCpuWindowRenderer::new();
        app.add_window(WindowConfig::with_attributes(
            Box::new(mount),
            renderer,
            attributes,
        ));
        let result = event_loop.run_app(Box::new(app));
        if let Some(error) = error.take() {
            return Err(error);
        }
        result.context("running Blitz window")
    }
}

struct Capture<'a> {
    generation: u64,
    nodes: &'a Nodes,
    pending: &'a mut Vec<(Target, Event)>,
}

impl EventHandler for Capture<'_> {
    fn handle_event(
        &mut self,
        _chain: &[NodeId],
        event: &mut DomEvent,
        _document: &mut dyn Document,
        _state: &mut EventState,
    ) {
        let Some(id) = self.nodes.logical(event.target) else {
            return;
        };
        let notification = match &event.data {
            DomEventData::Click(_) => Event::Click,
            DomEventData::Input(input) => Event::Input(input.value.clone()),
            DomEventData::Scroll(scroll) => Event::Scroll {
                top: scroll.scroll_top,
                height: scroll.client_height,
            },
            _ => return,
        };
        self.pending.push((
            Target {
                generation: self.generation,
                id,
            },
            notification,
        ));
    }
}

impl Mount {
    fn dispatch(&mut self, event: Option<UiEvent>) {
        if self.runtime.is_none() {
            return;
        }
        let mut driver = EventDriver::new(
            &mut self.document,
            Capture {
                generation: self.generation,
                nodes: &self.nodes,
                pending: &mut self.pending,
            },
        );
        match event {
            Some(event) => driver.handle_ui_event(event),
            None => driver.flush_pending_events(),
        }
        // Don't borrow the VM or mutate the tree during native dispatch or default actions.
        let mut pending = std::mem::take(&mut self.pending);
        for (target, event) in pending.drain(..) {
            // An earlier notification in the same dispatch may have removed this subtree.
            if self.nodes.native(target.id).is_none() {
                continue;
            }
            if let Err(error) = self.send(target, event) {
                self.error.replace(Some(error));
                self.document.shell_provider.request_window_close();
                break;
            }
        }
        self.pending = pending;
    }
}

impl Document for Mount {
    fn inner(&self) -> DocGuard<'_> {
        DocGuard::Ref(&self.document)
    }
    fn inner_mut(&mut self) -> DocGuardMut<'_> {
        DocGuardMut::Ref(&mut self.document)
    }
    fn handle_ui_event(&mut self, event: UiEvent) {
        self.dispatch(Some(event));
    }
    fn poll(&mut self, _: Option<TaskContext<'_>>) -> bool {
        if self.runtime.is_none() || !self.document.has_pending_events() {
            return false;
        }
        self.dispatch(None);
        true
    }
}
