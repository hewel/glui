//! Endpoint admission is shared across registry snapshots and window forks.
use super::{EndpointSpec, ExecutionPolicy, backend::*, workers};
use std::{
    panic::AssertUnwindSafe,
    sync::{
        Arc, Mutex,
        mpsc::{self, SyncSender, TrySendError},
    },
    thread,
};

type Task = Box<dyn FnOnce() + Send>;

#[derive(Default)]
pub(super) struct Pool(Mutex<Option<SyncSender<Task>>>);
static HOST: Pool = Pool(Mutex::new(None));

fn busy() -> Error {
    Error::Platform("host busy: queue or endpoint limit reached".into())
}

impl Pool {
    fn post(&self, name: &str, workers: usize, task: Task) -> Outcome<()> {
        let mut sender = self.0.lock().unwrap();
        if sender.is_none() {
            let (tx, rx) = mpsc::sync_channel::<Task>(64);
            let rx = Arc::new(Mutex::new(rx));
            for _ in 0..workers {
                let rx = rx.clone();
                thread::Builder::new().name(name.into()).spawn(move || {
                    loop {
                        let next = rx.lock().unwrap().recv();
                        let Ok(run) = next else { break };
                        run();
                    }
                })?;
            }
            *sender = Some(tx);
        }
        sender
            .as_ref()
            .unwrap()
            .try_send(task)
            .map_err(|e| match e {
                TrySendError::Full(_) => busy(),
                TrySendError::Disconnected(_) => workers::disconnected(),
            })
    }
}

#[derive(Default)]
struct Usage {
    count: usize,
    bytes: usize,
}

pub(super) struct Dispatch {
    pub spec: EndpointSpec,
    service: Arc<Pool>,
    usage: Arc<Mutex<Usage>>,
}

struct Permit {
    usage: Arc<Mutex<Usage>>,
    bytes: usize,
}
impl Drop for Permit {
    fn drop(&mut self) {
        let mut usage = self.usage.lock().unwrap();
        usage.count -= 1;
        usage.bytes -= self.bytes;
    }
}

// A cancelled queue slot retains neither the payload nor its permit. A running
// handler owns its payload until it returns, but cannot deliver a stale reply.
struct Queued {
    task: Mutex<Option<Task>>,
    permit: Mutex<Option<Permit>>,
}
impl Interrupt for Queued {
    fn cancel(&self) {
        self.permit.lock().unwrap().take();
        self.task.lock().unwrap().take();
    }
}

impl Dispatch {
    pub fn new(spec: EndpointSpec, service: Arc<Pool>) -> Self {
        Self {
            spec,
            service,
            usage: Default::default(),
        }
    }
    fn claim(&self, bytes: usize) -> Outcome<Permit> {
        let limits = self.spec.limits;
        if bytes > limits.max_request_bytes {
            return Err(Error::InvalidRequest(
                "host request exceeds size limit".into(),
            ));
        }
        let mut usage = self.usage.lock().unwrap();
        if usage.count >= limits.max_in_flight || bytes > limits.max_queued_bytes - usage.bytes {
            return Err(busy());
        }
        usage.count += 1;
        usage.bytes += bytes;
        Ok(Permit {
            usage: self.usage.clone(),
            bytes,
        })
    }
    pub fn post(
        &self,
        bytes: usize,
        scope: Option<&Arc<Cancellation>>,
        wakeup: Wakeup,
        invoke: impl FnOnce(&Cancellation) -> Outcome<HostReply> + Send + 'static,
    ) -> Outcome<RequestId> {
        let permit = self.claim(bytes)?;
        let cancellation = Cancellation::new(scope);
        let token = cancellation.clone();
        let (tx, rx) = mpsc::channel();
        let limit = self.spec.limits.max_reply_bytes;
        let queued = Arc::new(Queued {
            task: Mutex::new(None),
            permit: Mutex::new(Some(permit)),
        });
        let admission = Arc::downgrade(&queued);
        let task = move || {
            if token.cancelled() {
                return;
            }
            let result = std::panic::catch_unwind(AssertUnwindSafe(|| invoke(&token)))
                .unwrap_or_else(|_| Err(Error::Platform("host operation panicked".into())));
            let size = match &result {
                Ok(HostReply::Text(text)) => text.len(),
                Ok(HostReply::Bytes(bytes)) => bytes.len(),
                Err(error) => error.detail_bytes(),
                _ => unreachable!(),
            };
            let result = if size > limit {
                Err(Error::InvalidRequest(
                    "host reply exceeds size limit".into(),
                ))
            } else {
                result
            };
            if let Some(slot) = admission.upgrade() {
                slot.permit.lock().unwrap().take();
            }
            if !token.cancelled() && tx.send(result).is_ok() {
                wakeup.wake();
            }
        };
        *queued.task.lock().unwrap() = Some(Box::new(task));
        cancellation.register_stream(&(queued.clone() as Arc<dyn Interrupt>));
        let run: Task = Box::new(move || {
            let task = queued.task.lock().unwrap().take();
            if let Some(task) = task {
                task();
            }
        });
        match self.spec.execution {
            ExecutionPolicy::ShortCpu => workers::short_cpu(run)?,
            ExecutionPolicy::BoundedWorker => HOST.post("glui-host", 4, run)?,
            ExecutionPolicy::Service => self.service.post("glui-service", 1, run)?,
        }
        Ok(Box::new(workers::Pending::interactive(rx, cancellation)))
    }
}
