//! Collect notifications during native dispatch; run the VM only after the
//! driver has finished default actions and released the document. Blitz owns
//! the frame clock, redraw coalescing and the resolve / poll / paint loop.
use std::task::Context;

use blitz_dom::{DocGuard, DocGuardMut, Document, EventDriver, EventHandler, NodeId};
use blitz_traits::events::{DomEvent, DomEventData, EventState, UiEvent};

use crate::{Event, Mount, Target, host::nodes::Nodes};

#[derive(Default)]
pub(super) struct Scheduler {
    pending: Vec<(Target, Event)>,
}

struct Capture<'a> {
    generation: u64,
    nodes: &'a Nodes,
    queue: &'a mut Scheduler,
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
        self.queue.pending.push((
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
                queue: &mut self.scheduler,
            },
        );
        match event {
            Some(event) => driver.handle_ui_event(event),
            None => driver.flush_pending_events(),
        }
        let mut pending = std::mem::take(&mut self.scheduler.pending);
        for (target, event) in pending.drain(..) {
            // A previous notification in this batch may have removed the subtree.
            if self.nodes.native(target.id).is_none() {
                continue;
            }
            if let Err(error) = self.send(target, event) {
                self.error.replace(Some(error));
                self.document.shell_provider.request_window_close();
                break;
            }
        }
        self.scheduler.pending = pending;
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
    fn poll(&mut self, _: Option<Context<'_>>) -> bool {
        if self.runtime.is_none() || !self.document.has_pending_events() {
            return false;
        }
        self.dispatch(None);
        true
    }
}
