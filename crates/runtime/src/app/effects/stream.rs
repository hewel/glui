//! Worker-side stream primitives. Protocol adapters own the slot for the
//! connection lifetime and translate deliveries on the VM thread.

use crate::time::Instant;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};

use super::platform::Slot;
use super::workers::{self, Cancellation, Error, Outcome, Wakeup, Workers};

const MAX_STREAM_ITEMS: usize = 32;
const MAX_STREAM_BYTES: usize = 512 * 1024;
const MAX_APP_BYTES: usize = 4 * 1024 * 1024;
const MAX_PROCESS_BYTES: usize = 16 * 1024 * 1024;
const MAX_TEXT_BATCH: usize = 32 * 1024;
pub(super) const MAX_EVENT: usize = 256 * 1024;
const DELIVERY_BYTES: usize = 64 * 1024;
const STREAM_CONCURRENCY: usize = 8;
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

pub(super) fn claim_slot() -> Outcome<Slot> {
    Slot::claim(&ACTIVE, STREAM_CONCURRENCY)
}

#[derive(Debug)]
pub(super) enum StreamItem {
    Connected(u16, Vec<(String, String)>),
    Reconnect(super::sse::Resume, Error),
    Text(String),
    Event {
        id: String,
        event: String,
        data: String,
    },
    Transferred(u16, Vec<(String, String)>, u64),
    Progress {
        transferred: u64,
        total: Option<u64>,
    },
    Terminal(Outcome<()>),
}

impl StreamItem {
    fn bytes(&self) -> usize {
        match self {
            Self::Connected(_, headers) | Self::Transferred(_, headers, _) => {
                headers.iter().map(|(k, v)| k.len() + v.len()).sum()
            }
            Self::Reconnect(resume, _) => resume.id.len(),
            Self::Text(text) => text.len(),
            Self::Event { id, event, data } => id.len() + event.len() + data.len(),
            Self::Progress { .. } | Self::Terminal(_) => 0,
        }
    }
}

#[derive(Default)]
pub(in crate::app) struct StreamBudget {
    delivered: bool,
    bytes: usize,
}

// All producers wait on the same predicate lock: draining an unrelated
// mailbox can free the last bytes needed by a different app. Always lock
// process before queue; never call out to the event loop while locked.
struct Process {
    bytes: Mutex<usize>,
    space: Condvar,
}

impl Process {
    const fn new() -> Self {
        Self {
            bytes: Mutex::new(0),
            space: Condvar::new(),
        }
    }
}

static PROCESS: Process = Process::new();

#[derive(Default)]
pub(super) struct Backlog(AtomicUsize);

#[derive(Default)]
struct Queue {
    items: VecDeque<StreamItem>,
    bytes: usize,
    terminal: Option<Outcome<()>>,
    closed: bool,
}

pub(super) struct Mailbox {
    process: &'static Process,
    app: Arc<Backlog>,
    queue: Mutex<Queue>,
    connection: Mutex<Option<(super::http::Lease, Slot)>>,
    wakeup: Wakeup,
    #[cfg(test)]
    waiting: std::sync::OnceLock<std::sync::mpsc::Sender<()>>,
}

impl Mailbox {
    fn refund(&self, process: &mut usize, bytes: usize) {
        *process -= bytes;
        self.app.0.fetch_sub(bytes, Relaxed);
        self.process.space.notify_all();
    }

    pub(super) fn cancel(&self) {
        // Drop the exclusive lease outside the process lock, interrupting socket I/O.
        self.connection.lock().unwrap().take();
        let mut process = self.process.bytes.lock().unwrap();
        let mut queue = self.queue.lock().unwrap();
        self.refund(&mut process, queue.bytes);
        *queue = Queue {
            closed: true,
            ..Queue::default()
        };
    }
}

pub(super) struct StreamTx(Arc<Mailbox>);
pub(super) struct StreamRx(Arc<Mailbox>, Arc<Cancellation>);

impl Workers {
    pub(super) fn start_stream(
        &self,
        scope: Option<&Arc<Cancellation>>,
        run: impl FnOnce(&ureq::Agent, &StreamTx, &Cancellation) -> Outcome<StreamItem> + Send + 'static,
    ) -> Outcome<StreamRx> {
        let slot = claim_slot()?;
        let lease = self.idle_http.lease()?;
        let agent = lease.agent().clone();
        let (tx, rx) = self.stream(scope);
        let token = rx.1.clone();
        *tx.0.connection.lock().unwrap() = Some((lease, slot));
        std::thread::Builder::new()
            .name("glui-stream".into())
            .spawn(move || {
                let result = run(&agent, &tx, &token);
                tx.0.connection.lock().unwrap().take();
                let _ = tx.send(result.unwrap_or_else(|error| StreamItem::Terminal(Err(error))));
            })?;
        Ok(rx)
    }

    pub(super) fn stream(&self, scope: Option<&Arc<Cancellation>>) -> (StreamTx, StreamRx) {
        channel(&PROCESS, self.streams.clone(), self.wakeup.clone(), scope)
    }
}

fn channel(
    process: &'static Process,
    app: Arc<Backlog>,
    wakeup: Wakeup,
    scope: Option<&Arc<Cancellation>>,
) -> (StreamTx, StreamRx) {
    let mailbox = Arc::new(Mailbox {
        process,
        app,
        wakeup,
        queue: Mutex::default(),
        connection: Mutex::default(),
        #[cfg(test)]
        waiting: Default::default(),
    });
    let token = Cancellation::new(scope);
    token.register_stream(&mailbox);
    (StreamTx(mailbox.clone()), StreamRx(mailbox, token))
}

impl StreamTx {
    pub(super) fn send(&self, item: StreamItem) -> Outcome<()> {
        match item {
            StreamItem::Text(text) if text.len() > MAX_TEXT_BATCH => {
                let mut rest = text.as_str();
                while !rest.is_empty() {
                    let (chunk, tail) = rest.split_at(rest.floor_char_boundary(MAX_TEXT_BATCH));
                    self.push(StreamItem::Text(chunk.to_owned()))?;
                    rest = tail;
                }
                Ok(())
            }
            StreamItem::Event { .. } if item.bytes() > MAX_EVENT => Err(Error::InvalidRequest(
                "stream event exceeds the size limit".into(),
            )),
            _ => self.push(item),
        }
    }

    fn push(&self, item: StreamItem) -> Outcome<()> {
        let mailbox = &self.0;
        let bytes = item.bytes();
        let mut process = mailbox.process.bytes.lock().unwrap();
        loop {
            let mut queue = mailbox.queue.lock().unwrap();
            if queue.closed {
                return Err(workers::disconnected());
            }
            let empty = queue.items.is_empty();
            if let StreamItem::Terminal(result) = item {
                queue.terminal = Some(result);
                queue.closed = true;
                mailbox.process.space.notify_all();
            } else {
                if matches!(item, StreamItem::Progress { .. })
                    && let Some(progress) = queue
                        .items
                        .iter_mut()
                        .find(|entry| matches!(entry, StreamItem::Progress { .. }))
                {
                    *progress = item;
                    return Ok(());
                }
                let merge = matches!((&item, queue.items.back()),
                    (StreamItem::Text(_), Some(StreamItem::Text(last))) if last.len() + bytes <= MAX_TEXT_BATCH);
                if (!merge && queue.items.len() == MAX_STREAM_ITEMS)
                    || queue.bytes + bytes > MAX_STREAM_BYTES
                    || mailbox.app.0.load(Relaxed) + bytes > MAX_APP_BYTES
                    || *process + bytes > MAX_PROCESS_BYTES
                {
                    drop(queue);
                    #[cfg(test)]
                    if let Some(waiting) = mailbox.waiting.get() {
                        let _ = waiting.send(());
                    }
                    process = mailbox.process.space.wait(process).unwrap();
                    continue;
                }
                if merge
                    && let (Some(StreamItem::Text(last)), StreamItem::Text(text)) =
                        (queue.items.back_mut(), &item)
                {
                    last.push_str(text);
                } else {
                    if matches!(item, StreamItem::Transferred(..)) {
                        queue.closed = true;
                    }
                    queue.items.push_back(item);
                }
                queue.bytes += bytes;
                *process += bytes;
                mailbox.app.0.fetch_add(bytes, Relaxed);
            }
            drop(queue);
            drop(process);
            if empty {
                mailbox.wakeup.wake();
            }
            return Ok(());
        }
    }
}

impl Drop for StreamTx {
    fn drop(&mut self) {
        if !self.0.queue.lock().unwrap().closed {
            let _ = self.push(StreamItem::Terminal(Err(workers::disconnected())));
        }
    }
}

impl StreamRx {
    #[cfg(test)]
    pub(super) fn on_block(&self, waiting: std::sync::mpsc::Sender<()>) {
        self.0.waiting.set(waiting).unwrap();
    }

    pub(super) fn cancelled(&self) -> bool {
        self.1.cancelled()
    }

    pub(super) fn deadline(&self, now: Instant) -> Option<Instant> {
        let queue = self.0.queue.lock().unwrap();
        if queue.closed || !queue.items.is_empty() {
            Some(now)
        } else {
            (!self.0.wakeup.installed()).then_some(now + super::WORKER_POLL)
        }
    }

    pub(super) fn poll_next(&self, budget: &mut StreamBudget) -> Option<StreamItem> {
        let mut process = self.0.process.bytes.lock().unwrap();
        let mut queue = self.0.queue.lock().unwrap();
        let Some(front) = queue.items.front() else {
            return queue.terminal.take().map(StreamItem::Terminal);
        };
        let bytes = front.bytes();
        // Only an indivisible event can exceed a whole fresh turn.
        if budget.delivered && budget.bytes + bytes > DELIVERY_BYTES {
            return None;
        }
        budget.delivered = true;
        budget.bytes += bytes;
        queue.bytes -= bytes;
        self.0.refund(&mut process, bytes);
        queue.items.pop_front()
    }
}

impl Drop for StreamRx {
    fn drop(&mut self) {
        self.1.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::StreamItem::*;
    use super::*;
    use crate::time::Duration;
    use std::{sync::mpsc, thread};

    fn event(bytes: usize) -> StreamItem {
        Event {
            id: String::new(),
            event: String::new(),
            data: "x".repeat(bytes),
        }
    }

    fn next(rx: &StreamRx) -> StreamItem {
        rx.poll_next(&mut StreamBudget::default()).unwrap()
    }

    // Signal under the predicate lock immediately before waiting. No sleeps
    // or assumptions about which side of the channel gets scheduled first.
    fn blocked(tx: StreamTx) -> mpsc::Receiver<Outcome<()>> {
        let (waiting, wait) = mpsc::channel();
        tx.0.waiting.set(waiting).unwrap();
        let (done, result) = mpsc::channel();
        thread::spawn(move || {
            let sent = tx.send(event(1));
            drop(tx);
            done.send(sent).unwrap();
        });
        wait.recv_timeout(Duration::from_secs(2)).unwrap();
        result
    }

    #[test]
    fn item_and_byte_limits_resume_on_consume_and_interrupt_on_parent_cancel() {
        static POOL: Process = Process::new();
        for (count, size) in [(MAX_STREAM_ITEMS, 1), (2, MAX_EVENT)] {
            for cancel in [false, true] {
                let app = Arc::<Backlog>::default();
                let parent = Cancellation::new(None);
                let scope = Cancellation::new(Some(&parent));
                let (tx, rx) = channel(&POOL, app.clone(), Wakeup::default(), Some(&scope));
                for _ in 0..count {
                    tx.send(event(size)).unwrap();
                }
                let result = blocked(tx);
                assert_eq!(*POOL.bytes.lock().unwrap(), size * count);
                assert_eq!(app.0.load(Relaxed), size * count);
                if cancel {
                    parent.cancel();
                    assert_eq!(app.0.load(Relaxed), 0);
                    assert!(rx.poll_next(&mut StreamBudget::default()).is_none());
                } else {
                    assert_eq!(next(&rx).bytes(), size);
                }
                assert_eq!(
                    result
                        .recv_timeout(Duration::from_secs(2))
                        .unwrap()
                        .is_err(),
                    cancel
                );
                let expected = if cancel { 0 } else { (count - 1) * size + 1 };
                assert_eq!(app.0.load(Relaxed), expected);
                assert_eq!(*POOL.bytes.lock().unwrap(), expected);
                drop(rx);
                assert_eq!(*POOL.bytes.lock().unwrap(), 0);
                assert_eq!(app.0.load(Relaxed), 0);
            }
        }
    }

    #[test]
    fn shared_limits_wake_other_mailboxes_on_drop() {
        static POOL: Process = Process::new();
        for apps in [1, MAX_PROCESS_BYTES / MAX_APP_BYTES] {
            let mut full = Vec::new();
            let app = Arc::<Backlog>::default();
            for i in 0..apps {
                let owner = if i == 0 { app.clone() } else { Arc::default() };
                for _ in 0..MAX_APP_BYTES / MAX_STREAM_BYTES {
                    let (tx, rx) = channel(&POOL, owner.clone(), Wakeup::default(), None);
                    tx.send(event(MAX_EVENT)).unwrap();
                    tx.send(event(MAX_EVENT)).unwrap();
                    full.push(rx);
                }
            }
            let waiting = if apps == 1 {
                app.clone()
            } else {
                Arc::default()
            };
            let (tx, rx) = channel(&POOL, waiting, Wakeup::default(), None);
            let result = blocked(tx);
            assert_eq!(*POOL.bytes.lock().unwrap(), apps * MAX_APP_BYTES);
            full.pop();
            result
                .recv_timeout(Duration::from_secs(2))
                .unwrap()
                .unwrap();
            assert_eq!(next(&rx).bytes(), 1);
            assert!(matches!(next(&rx), Terminal(Err(_))));
            drop(full);
            assert_eq!(*POOL.bytes.lock().unwrap(), 0);
        }
    }

    #[test]
    fn coalescing_full_terminal_and_edge_wakes() {
        let wakes = Arc::new(AtomicUsize::new(0));
        let wakeup = Wakeup::default();
        let count = wakes.clone();
        wakeup.install(move || {
            count.fetch_add(1, Relaxed);
        });
        let (tx, rx) = channel(&PROCESS, Arc::default(), wakeup, None);
        tx.send(Text("x".repeat(MAX_TEXT_BATCH - 2))).unwrap();
        tx.send(Text("é".into())).unwrap();
        tx.send(Text("z".into())).unwrap();
        assert!(matches!(next(&rx), Text(s) if s.len() == MAX_TEXT_BATCH && s.ends_with('é')));
        assert!(matches!(next(&rx), Text(s) if s == "z"));
        assert_eq!(wakes.load(Relaxed), 1);
        tx.send(Progress {
            transferred: 1,
            total: None,
        })
        .unwrap();
        for n in 1..MAX_STREAM_ITEMS {
            tx.send(event(n)).unwrap();
        }
        tx.send(Progress {
            transferred: 9,
            total: Some(10),
        })
        .unwrap();
        tx.send(Terminal(Err(Error::Timeout))).unwrap();
        assert!(tx.send(Terminal(Ok(()))).is_err());
        assert!(tx.send(event(1)).is_err());
        assert!(matches!(
            next(&rx),
            Progress {
                transferred: 9,
                total: Some(10)
            }
        ));
        for n in 1..MAX_STREAM_ITEMS {
            assert_eq!(next(&rx).bytes(), n);
        }
        assert!(matches!(next(&rx), Terminal(Err(Error::Timeout))));
        assert!(rx.poll_next(&mut StreamBudget::default()).is_none());
        assert_eq!(wakes.load(Relaxed), 2);
    }

    #[test]
    fn utf8_batches_and_indivisible_events_respect_turn_budget() {
        let (tx, rx) = channel(&PROCESS, Arc::default(), Wakeup::default(), None);
        let text = "x".repeat(MAX_TEXT_BATCH - 1) + "é";
        tx.send(Text(text)).unwrap();
        tx.send(event(DELIVERY_BYTES - MAX_TEXT_BATCH - 1)).unwrap();
        assert!(tx.send(event(MAX_EVENT + 1)).is_err());
        tx.send(event(MAX_EVENT)).unwrap();
        let mut budget = StreamBudget::default();
        assert_eq!(
            rx.poll_next(&mut budget).unwrap().bytes(),
            MAX_TEXT_BATCH - 1
        );
        assert!(matches!(rx.poll_next(&mut budget), Some(Text(s)) if s == "é"));
        assert_eq!(
            rx.poll_next(&mut budget).unwrap().bytes(),
            DELIVERY_BYTES - MAX_TEXT_BATCH - 1
        );
        assert!(rx.poll_next(&mut budget).is_none());
        assert_eq!(next(&rx).bytes(), MAX_EVENT);
    }
}
