use super::{
    MAX_EFFECTS, MAX_PENDING_BYTES, WORKER_POLL,
    backend::{Cancellation, Error, Interrupt, Outcome, StreamBudget, Wakeup},
};
use crate::Instant;
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeliveryPolicy {
    Ordered,
    Latest,
    Lossy,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MailboxLimits {
    pub max_items: usize,
    pub max_bytes: usize,
    pub max_event_bytes: usize,
}
impl Default for MailboxLimits {
    fn default() -> Self {
        Self {
            max_items: 32,
            max_bytes: 512 * 1024,
            max_event_bytes: 256 * 1024,
        }
    }
}
impl MailboxLimits {
    pub fn validate(self) -> Outcome<()> {
        if !(1..=MAX_EFFECTS).contains(&self.max_items)
            || self.max_bytes > MAX_PENDING_BYTES
            || self.max_event_bytes > self.max_bytes
            || self.max_event_bytes > glui_vm::JSON_BYTE_LIMIT
        {
            return Err(Error::InvalidRequest("invalid host mailbox limits".into()));
        }
        Ok(())
    }
}

#[derive(Debug, PartialEq)]
pub enum HostEvent {
    Ready,
    Data(Vec<u8>),
    Gap(u64),
    End,
    Failed(Error),
}

/// Dropped on removal or terminal delivery. Signal shutdown without joining workers.
pub trait StreamLease: Send {}
impl StreamLease for () {}

/// Aggregate data capacity shared by a family of mailboxes, including forks.
#[derive(Clone, Default)]
pub struct MailboxBudget(Arc<AtomicUsize>);
impl MailboxBudget {
    pub fn used(&self) -> usize {
        self.0.load(Relaxed)
    }
    fn replace(&self, old: usize, new: usize) -> bool {
        self.0
            .try_update(Relaxed, Relaxed, |used| {
                let next = used - old + new;
                (next <= MAX_PENDING_BYTES).then_some(next)
            })
            .is_ok()
    }
}

struct Item<T> {
    gaps: u64,
    data: T,
    bytes: usize,
}
struct Queue<T> {
    ready: bool,
    items: VecDeque<Item<T>>,
    bytes: usize,
    gaps: u64,
    terminal: Option<Outcome<()>>,
    closed: bool,
}
impl<T> Queue<T> {
    fn pending(&self) -> bool {
        self.ready || !self.items.is_empty() || self.terminal.is_some()
    }
}
struct Mailbox<T> {
    queue: Mutex<Queue<T>>,
    limits: MailboxLimits,
    policy: DeliveryPolicy,
    budget: MailboxBudget,
    wakeup: Wakeup,
}
impl<T: Send> Interrupt for Mailbox<T> {
    fn cancel(&self) {
        let mut q = self.queue.lock().unwrap();
        q.closed = true;
        q.ready = false;
        q.terminal = None;
        q.items.clear();
        self.budget.replace(q.bytes, 0);
        q.bytes = 0;
    }
}
impl<T> Mailbox<T> {
    fn push(&self, data: T, bytes: usize) -> Result<(), T> {
        let mut q = self.queue.lock().unwrap();
        if q.closed || bytes > self.limits.max_event_bytes {
            return Err(data);
        }
        let empty = !q.pending();
        let latest = self.policy == DeliveryPolicy::Latest;
        let old = if latest { q.bytes } else { 0 };
        if (!latest && q.items.len() >= self.limits.max_items)
            || q.bytes - old + bytes > self.limits.max_bytes
            || !self.budget.replace(old, bytes)
        {
            if self.policy != DeliveryPolicy::Lossy {
                return Err(data);
            }
            q.gaps = q.gaps.saturating_add(1);
            return Ok(());
        }
        if latest {
            q.items.clear();
        }
        q.bytes = q.bytes - old + bytes;
        let gaps = std::mem::take(&mut q.gaps);
        q.items.push_back(Item { gaps, data, bytes });
        drop(q);
        if empty {
            self.wakeup.wake();
        }
        Ok(())
    }
    fn finish(&self, result: Outcome<()>) {
        let mut q = self.queue.lock().unwrap();
        if q.closed {
            return;
        }
        let empty = !q.pending();
        q.closed = true;
        q.terminal = Some(result);
        drop(q);
        if empty {
            self.wakeup.wake();
        }
    }
}

pub struct HostSender(Arc<Mailbox<Vec<u8>>>);
impl HostSender {
    /// Ordered returns the original buffer when full. Lossy reports drops via Gap.
    pub fn try_send(&self, data: Vec<u8>) -> Result<(), Vec<u8>> {
        let bytes = data.len();
        self.0.push(data, bytes)
    }
    pub fn closed(&self) -> bool {
        self.0.queue.lock().unwrap().closed
    }
    pub fn end(&self) {
        self.0.finish(Ok(()));
    }
    pub fn fail(&self, error: Error) {
        self.0.finish(Err(error.bounded()));
    }
}
impl Drop for HostSender {
    fn drop(&mut self) {
        if !self.closed() {
            self.fail(Error::Platform("host stream disconnected".into()));
        }
    }
}

pub struct HostStream {
    mailbox: Arc<Mailbox<Vec<u8>>>,
    token: Arc<Cancellation>,
    lease: Option<Box<dyn StreamLease>>,
}
impl HostStream {
    pub fn channel(
        limits: MailboxLimits,
        policy: DeliveryPolicy,
        budget: MailboxBudget,
        wakeup: Wakeup,
        scope: Option<&Arc<Cancellation>>,
    ) -> Outcome<(HostSender, Self)> {
        limits.validate()?;
        let mailbox = Arc::new(Mailbox {
            limits,
            policy,
            budget,
            wakeup,
            queue: Mutex::new(Queue {
                ready: true,
                items: VecDeque::new(),
                bytes: 0,
                gaps: 0,
                terminal: None,
                closed: false,
            }),
        });
        let token = Cancellation::new(scope);
        token.register_stream(&(mailbox.clone() as Arc<dyn Interrupt>));
        mailbox.wakeup.wake();
        Ok((
            HostSender(mailbox.clone()),
            Self {
                mailbox,
                token,
                lease: None,
            },
        ))
    }
    pub fn with_lease(mut self, lease: Box<dyn StreamLease>) -> Self {
        self.lease = Some(lease);
        self
    }
    pub fn deadline(&self, now: Instant) -> Option<Instant> {
        if self.mailbox.queue.lock().unwrap().pending() {
            Some(now)
        } else {
            (!self.mailbox.wakeup.installed()).then_some(now + WORKER_POLL)
        }
    }
    pub fn poll_next(&self, budget: &mut StreamBudget) -> Option<HostEvent> {
        let mut q = self.mailbox.queue.lock().unwrap();
        if std::mem::take(&mut q.ready) {
            return Some(HostEvent::Ready);
        }
        if let Some(item) = q.items.front_mut() {
            if item.gaps != 0 {
                return Some(HostEvent::Gap(std::mem::take(&mut item.gaps)));
            }
            if !budget.admit(item.bytes) {
                return None;
            }
            let item = q.items.pop_front().unwrap();
            q.bytes -= item.bytes;
            self.mailbox.budget.replace(item.bytes, 0);
            return Some(HostEvent::Data(item.data));
        }
        if q.terminal.is_some() && q.gaps != 0 {
            return Some(HostEvent::Gap(std::mem::take(&mut q.gaps)));
        }
        q.terminal.take().map(|result| match result {
            Ok(()) => HostEvent::End,
            Err(error) => HostEvent::Failed(error),
        })
    }
}
impl Drop for HostStream {
    fn drop(&mut self) {
        self.token.cancel();
    }
}
