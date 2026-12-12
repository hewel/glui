//! Ordinary notifications run after the Blitz driver releases the document.
//! Only listeners requesting cancellation or capture need a synchronous reply.
//! Their mutations stay staged until the driver finishes all default actions.
use std::task::Context;

use anyhow::{Context as _, Result, ensure};
use blitz_dom::{DocGuard, DocGuardMut, Document, EventDriver, EventHandler, NodeId, local_name};
use blitz_traits::events::{DomEvent, DomEventData, EventState, UiEvent};

use crate::{
    Event, Mount, Request, Runtime, Target,
    host::nodes::Nodes,
    protocol::{Id, MAX_OPS, Op},
};

#[derive(Default)]
pub(super) struct Scheduler {
    pending: Vec<(Target, Event)>,
    staged: Vec<Op<'static>>,
    edited: Vec<Id>,
    blurred: Option<Target>,
    failure: Option<anyhow::Error>,
}

struct Capture<'a> {
    generation: u64,
    nodes: &'a Nodes,
    queue: &'a mut Scheduler,
    runtime: &'a mut Runtime,
    #[cfg(feature = "gui-bench")]
    transport: &'a mut crate::Transport,
}

impl Capture<'_> {
    fn target(&self, node: NodeId) -> Option<Target> {
        Some(Target {
            generation: self.generation,
            id: self.nodes.logical(node)?,
        })
    }

    fn stage(&mut self, request: Request<'_>) -> Result<Option<(Id, u32)>> {
        self.runtime.dispatch(
            #[cfg(feature = "gui-bench")]
            self.transport,
            request,
            |mut ops| {
                let reply = match ops.last() {
                    Some(&Op::Decide(id, flags)) if matches!(request, Request::Decide(..)) => {
                        ops.pop();
                        Some((id, flags))
                    }
                    _ => None,
                };
                ensure!(
                    self.queue.staged.len() + ops.len() <= MAX_OPS,
                    "event batch operation limit exceeded"
                );
                // A later event can collect or overwrite the VM's strings.
                self.queue
                    .staged
                    .extend(ops.into_iter().map(Op::into_owned));
                Ok(reply)
            },
        )
    }

    fn decide(
        &mut self,
        target: Target,
        event: Event,
        chain: &[NodeId],
        document: &mut dyn Document,
        state: &mut EventState,
    ) -> Result<()> {
        // Preserve JS event order if an earlier notification preceded a decision
        // in this native dispatch. Never expose intermediate trees to Blitz.
        if !self.queue.pending.is_empty() {
            let mut pending = std::mem::take(&mut self.queue.pending);
            for (prior, event) in pending.drain(..) {
                self.stage(Request::Event(prior.id, &event))?;
            }
            self.queue.pending = pending;
        }
        let reply = self.stage(Request::Decide(target.id, &event))?;
        if !self.queue.staged.is_empty() {
            self.nodes
                .preflight(&document.inner(), &self.queue.staged)
                .context("event preflight")?;
        }
        if let Some((id, flags)) = reply {
            let listener = self.nodes.native(id).context("unknown event listener")?;
            ensure!(
                chain.contains(&listener)
                    && self.nodes.subscriptions(listener) & (1 << (16 + event.kind())) != 0,
                "decision does not belong to this event"
            );
            ensure!((1..=3).contains(&flags), "invalid event decision");
            if flags & 2 != 0 {
                let Event::PointerDown(pointer) = event else {
                    anyhow::bail!("capture requires pointerdown")
                };
                document
                    .inner_mut()
                    .set_pointer_capture(listener, pointer.id);
            }
            if flags & 1 != 0 {
                state.prevent_default();
            }
        }
        Ok(())
    }
}

impl EventHandler for Capture<'_> {
    fn handle_event(
        &mut self,
        chain: &[NodeId],
        event: &mut DomEvent,
        document: &mut dyn Document,
        state: &mut EventState,
    ) {
        if self.queue.failure.is_some() {
            return;
        }
        let Some(target) = self.target(event.target) else {
            return;
        };
        let notification = match &event.data {
            DomEventData::Click(p) => Event::PointerClick(p.clone()),
            DomEventData::KeyDown(k) => Event::KeyDown(k.clone()),
            DomEventData::KeyUp(k) => Event::KeyUp(k.clone()),
            DomEventData::PointerDown(p) => Event::PointerDown(p.clone()),
            DomEventData::PointerMove(p) => Event::PointerMove(p.clone()),
            DomEventData::PointerUp(p) => Event::PointerUp(p.clone()),
            DomEventData::PointerCancel(p) => Event::PointerCancel(p.clone()),
            DomEventData::GotPointerCapture(p) => Event::GotPointerCapture(p.clone()),
            DomEventData::LostPointerCapture(p) => Event::LostPointerCapture(p.clone()),
            DomEventData::Blur(_) => {
                self.queue.blurred = Some(target);
                Event::Blur(
                    document
                        .inner()
                        .get_focussed_node_id()
                        .and_then(|n| self.target(n)),
                )
            }
            DomEventData::FocusOut(_) => Event::FocusOut(
                document
                    .inner()
                    .get_focussed_node_id()
                    .and_then(|n| self.target(n)),
            ),
            DomEventData::Focus(_) => Event::Focus(self.queue.blurred),
            DomEventData::FocusIn(_) => Event::FocusIn(self.queue.blurred.take()),
            DomEventData::Input(input) => {
                let doc = document.inner();
                let Some(el) = doc
                    .get_node(event.target)
                    .and_then(|node| node.element_data())
                else {
                    return;
                };
                self.queue.edited.push(target.id);
                if let Some(checked) = el.checkbox_input_checked() {
                    Event::Change {
                        checked,
                        value: el.attr(local_name!("value")).unwrap_or("on").into(),
                    }
                } else {
                    Event::Input(input.value.clone())
                }
            }
            DomEventData::Scroll(scroll) => Event::Scroll(scroll.clone()),
            _ => return,
        };
        let bit = 1 << notification.kind();
        if bit < (1 << 13) {
            let mask = chain
                .iter()
                .fold(0, |mask, &node| mask | self.nodes.subscriptions(node));
            if mask & (bit << 16) != 0 {
                if let Err(error) = self.decide(target, notification, chain, document, state) {
                    self.queue.failure = Some(error);
                    state.prevent_default();
                }
                return;
            }
            if bit != 1 && mask & bit == 0 {
                return;
            }
        }
        self.queue.pending.push((target, notification));
    }
}

impl Mount {
    fn dispatch(&mut self, event: Option<UiEvent>) {
        let Some(runtime) = self.runtime.as_mut() else {
            return;
        };
        let mut driver = EventDriver::new(
            &mut self.document,
            Capture {
                generation: self.generation,
                nodes: &self.nodes,
                queue: &mut self.scheduler,
                runtime,
                #[cfg(feature = "gui-bench")]
                transport: &mut self.transport,
            },
        );
        match event {
            Some(event) => driver.handle_ui_event(event),
            None => driver.flush_pending_events(),
        }
        if let Err(error) = self.finish_dispatch() {
            self.runtime = None;
            self.error.replace(Some(error));
            self.document.shell_provider.request_window_close();
        }
    }

    fn finish_dispatch(&mut self) -> Result<()> {
        if let Some(error) = self.scheduler.failure.take() {
            return Err(error);
        }
        if !self.scheduler.staged.is_empty() {
            // Preflight ran before the last synchronous reply. Native default
            // actions can change the document, so revalidate on publication.
            crate::host::publish(
                &mut self.nodes,
                &mut self.document,
                &self.scheduler.staged,
                false,
            )?;
            self.scheduler.staged.clear();
        }
        let mut pending = std::mem::take(&mut self.scheduler.pending);
        for (target, event) in pending.drain(..) {
            if self.nodes.native(target.id).is_some() {
                self.send(target, event)?;
            }
        }
        self.scheduler.pending = pending;
        for id in self.scheduler.edited.drain(..) {
            self.nodes.reconcile(&mut self.document, id);
        }
        Ok(())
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
