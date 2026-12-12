use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use ui_vm::{Value, Vm};

mod storage;
mod subscriptions;
#[cfg(test)]
mod tests;
mod workers;

use storage::Storage;
use subscriptions::Subscriptions;
use workers::{Cancellation, Error, Http, Outcome, Pending, Reply, Request, Task, Workers};

const WORKER_POLL: Duration = Duration::from_millis(16);

pub(super) struct Effects {
    jobs: VecDeque<Job>,
    actions: Actions,
    subscriptions: Subscriptions,
    prefer_subscription: bool,
}

struct Actions {
    workers: Workers,
    named: HashMap<String, Weak<Cancellation>>,
    focus: Option<String>,
}

impl Effects {
    pub(super) fn new(namespace: &str) -> Result<Self> {
        Self::with_storage(Storage::new(namespace))
    }

    pub(super) fn at(namespace: &str, data_dir: &Path) -> Result<Self> {
        Self::with_storage(Storage::at(namespace, Some(data_dir.to_owned())))
    }

    pub(super) fn replacement(&self, namespace: &str) -> Result<Self> {
        let current = &self.actions.workers.storage;
        if current.namespace == namespace {
            Self::with_storage(current.as_ref().clone())
        } else {
            Self::new(namespace)
        }
    }

    pub(super) fn inherit_lifecycle(&mut self, previous: &Self) {
        self.subscriptions.background = previous.subscriptions.background;
    }

    fn with_storage(storage: Storage) -> Result<Self> {
        ensure!(
            storage::component(&storage.namespace),
            "invalid application data namespace"
        );
        Ok(Self {
            jobs: VecDeque::new(),
            actions: Actions {
                workers: Workers::new(storage),
                named: HashMap::new(),
                focus: None,
            },
            subscriptions: Subscriptions::default(),
            prefer_subscription: false,
        })
    }

    pub(super) fn submit(&mut self, effect: &Value) -> Result<()> {
        self.enqueue(Job::decode(effect)?, Instant::now());
        Ok(())
    }

    fn enqueue(&mut self, mut job: Job, now: Instant) {
        self.actions
            .named
            .retain(|_, scope| scope.strong_count() != 0);
        job.prepare(&mut self.actions, now, None);
        if !job.done() {
            self.jobs.push_back(job);
        }
    }

    pub(super) fn subscribe(&mut self, subscriptions: &Value) -> Result<()> {
        self.subscriptions
            .replace(subscriptions, &mut self.actions.workers, Instant::now())
    }

    pub(super) fn poll(&mut self, vm: &mut Vm) -> Result<Option<Value>> {
        let now = Instant::now();
        if self.prefer_subscription
            && let Some(message) = self.subscriptions.poll(&mut self.actions.workers, now)
        {
            self.prefer_subscription = false;
            return message.deliver(vm).map(Some);
        }
        if let Some(message) = self.poll_job(now) {
            self.prefer_subscription = true;
            return message.deliver(vm).map(Some);
        }
        if !self.prefer_subscription
            && let Some(message) = self.subscriptions.poll(&mut self.actions.workers, now)
        {
            return message.deliver(vm).map(Some);
        }
        Ok(None)
    }

    fn poll_job(&mut self, now: Instant) -> Option<Delivery> {
        for _ in 0..self.jobs.len() {
            let mut job = self.jobs.pop_front().expect("known queue length");
            job.prepare(&mut self.actions, now, None);
            let result = job.take(now);
            if !job.done() {
                self.jobs.push_back(job);
            }
            if result.is_some() {
                return result;
            }
        }
        None
    }

    pub(super) fn event(&mut self, vm: &mut Vm, name: &str, data: &str) -> Result<Vec<Value>> {
        self.subscriptions.event(vm, name, data)
    }

    pub(super) fn take_focus(&mut self) -> Option<String> {
        self.actions.focus.take()
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        let now = Instant::now();
        self.jobs
            .iter()
            .filter_map(|job| job.deadline(now))
            .chain(self.subscriptions.deadline(now))
            .chain(self.actions.focus.as_ref().map(|_| now))
            .chain(self.pending_io().then_some(now + WORKER_POLL))
            .min()
    }

    pub(super) fn is_idle(&self) -> bool {
        self.actions.focus.is_none() && self.jobs.iter().all(Job::done) && !self.pending_io()
    }

    pub(super) fn pending_io(&self) -> bool {
        self.actions.workers.pending_io()
    }
}

enum Job {
    Done,
    Batch(Vec<Job>),
    Sequence(VecDeque<Job>),
    Named(String, Box<Job>),
    Scoped(Arc<Cancellation>, Box<Job>),
    Cancel(String),
    Focus(String),
    Send(Value),
    After(Duration, Value),
    Timer(Instant, Value),
    Post(Task, Value),
    Waiting(Pending, Value),
    Request(Request, Value, Option<Instant>),
    Http(Http, Value, Instant),
    Respond(Outcome<Reply>, Value),
}

impl Job {
    fn decode(value: &Value) -> Result<Self> {
        let (tag, fields) = variant(value)?;
        let text = |v: &Value| v.text().map(str::to_owned);
        let callback = |v: &Value| {
            ensure!(
                matches!(v, Value::Closure(_)),
                "expected an effect callback"
            );
            Ok(v.clone())
        };
        Ok(match (tag, fields) {
            (0, []) => Self::Done,
            (1, [children]) => Self::Batch(
                children
                    .list()?
                    .iter()
                    .map(Self::decode)
                    .collect::<Result<_>>()?,
            ),
            (2, [children]) => Self::Sequence(
                children
                    .list()?
                    .iter()
                    .map(Self::decode)
                    .collect::<Result<_>>()?,
            ),
            (3, [key, child]) => Self::Named(text(key)?, Box::new(Self::decode(child)?)),
            (4, [key]) => Self::Cancel(text(key)?),
            (5, [message]) => Self::Send(message.clone()),
            (6, [ms, message]) => Self::After(
                Duration::from_millis(ms.int()?.max(0) as u64),
                message.clone(),
            ),
            (7, [id]) => Self::Focus(text(id)?),
            (8, [request, then]) => Self::Request(decode_request(request)?, callback(then)?, None),
            (9 | 12, [path, then]) => {
                Self::Post(Task::Read(tag == 9, text(path)?), callback(then)?)
            }
            (10 | 13, [path, body, then]) => Self::Post(
                Task::Write(tag == 10, text(path)?, text(body)?),
                callback(then)?,
            ),
            (11 | 14, [path, then]) => {
                Self::Post(Task::Remove(tag == 11, text(path)?), callback(then)?)
            }
            (15, [then]) => Self::Post(Task::ReadClipboard, callback(then)?),
            (16, [body, then]) => Self::Post(Task::WriteClipboard(text(body)?), callback(then)?),
            _ => bail!("invalid Effect constructor {tag}/{}", fields.len()),
        })
    }

    fn done(&self) -> bool {
        match self {
            Self::Done => true,
            Self::Scoped(scope, child) => scope.cancelled() || child.done(),
            Self::Batch(children) => children.iter().all(Self::done),
            Self::Sequence(children) => children.iter().all(Self::done),
            _ => false,
        }
    }

    fn deadline(&self, now: Instant) -> Option<Instant> {
        match self {
            Self::Done => None,
            Self::Batch(children) => children.iter().filter_map(|job| job.deadline(now)).min(),
            Self::Sequence(children) => children.iter().find_map(|job| job.deadline(now)),
            Self::Scoped(scope, job) if !scope.cancelled() => job.deadline(now),
            Self::Scoped(..) => Some(now),
            Self::Timer(at, _) => Some(*at),
            Self::Waiting(..) => Some(now + WORKER_POLL),
            Self::Http(_, _, until) | Self::Request(_, _, Some(until)) => {
                Some((*until).min(now + WORKER_POLL))
            }
            _ => Some(now),
        }
    }

    fn prepare(&mut self, actions: &mut Actions, now: Instant, scope: Option<&Arc<Cancellation>>) {
        if workers::cancelled(scope) {
            *self = Self::Done;
            return;
        }
        match self {
            Self::Batch(children) => {
                for child in children.iter_mut() {
                    child.prepare(actions, now, scope);
                }
                children.retain(|job| !job.done());
                return;
            }
            Self::Sequence(children) => {
                while let Some(child) = children.front_mut() {
                    child.prepare(actions, now, scope);
                    if !child.done() {
                        break;
                    }
                    children.pop_front();
                }
                return;
            }
            Self::Scoped(scope, child) => {
                child.prepare(actions, now, Some(scope));
                return;
            }
            Self::Named(..)
            | Self::Cancel(_)
            | Self::Focus(_)
            | Self::After(..)
            | Self::Post(..)
            | Self::Request(..) => (),
            _ => return,
        }
        *self = match std::mem::replace(self, Self::Done) {
            Self::Named(key, mut child) => {
                let scope = Cancellation::new(scope);
                actions.cancel(&key);
                actions.named.insert(key, Arc::downgrade(&scope));
                child.prepare(actions, now, Some(&scope));
                Self::Scoped(scope, child)
            }
            Self::Cancel(key) => {
                actions.cancel(&key);
                Self::Done
            }
            Self::Focus(id) => {
                actions.focus = Some(id);
                Self::Done
            }
            Self::After(duration, message) => Self::Timer(saturating_add(now, duration), message),
            Self::Post(task, then) => match actions.workers.post(task, scope) {
                Ok(pending) => Self::Waiting(pending, then),
                Err(error) => Self::Respond(Err(error), then),
            },
            Self::Request(request, then, deadline) => {
                let until = deadline.unwrap_or_else(|| saturating_add(now, request.timeout));
                if request.timeout.is_zero() {
                    Self::Respond(
                        Err(Error::InvalidRequest(
                            "HTTP timeout must be positive".into(),
                        )),
                        then,
                    )
                } else if now >= until {
                    Self::Respond(Err(Error::Timeout), then)
                } else if !actions.workers.network_available() {
                    Self::Request(request, then, Some(until))
                } else {
                    match actions.workers.http(request, until) {
                        Ok(http) => Self::Http(http, then, until),
                        Err(error) => Self::Respond(Err(error), then),
                    }
                }
            }
            _ => unreachable!("only new jobs are started"),
        };
    }

    fn take(&mut self, now: Instant) -> Option<Delivery> {
        let result = match self {
            Self::Batch(children) => return children.iter_mut().find_map(|child| child.take(now)),
            Self::Sequence(children) => return children.front_mut()?.take(now),
            Self::Scoped(scope, child) if !scope.cancelled() => return child.take(now),
            Self::Waiting(pending, _) => Some(try_reply(&pending.rx)?),
            Self::Http(http, _, until) => Some(match try_reply(&http.rx) {
                Some(reply) => reply,
                None if now >= *until => Err(Error::Timeout),
                None => return None,
            }),
            Self::Timer(at, _) if now >= *at => None,
            Self::Send(_) | Self::Respond(..) => None,
            _ => return None,
        };
        match std::mem::replace(self, Self::Done) {
            Self::Send(message) | Self::Timer(_, message) => Some(Delivery::Message(message)),
            Self::Respond(result, then) => Some(Delivery::Response(then, result)),
            Self::Waiting(_, then) | Self::Http(_, then, _) => Some(Delivery::Response(
                then,
                result.expect("worker returned a result"),
            )),
            _ => unreachable!("only ready jobs deliver messages"),
        }
    }
}

impl Actions {
    fn cancel(&mut self, key: &str) {
        if let Some(scope) = self.named.remove(key).and_then(|scope| scope.upgrade()) {
            scope.cancel();
        }
    }
}

fn try_reply(rx: &Receiver<Outcome<Reply>>) -> Option<Outcome<Reply>> {
    match rx.try_recv() {
        Ok(reply) => Some(reply),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => Some(Err(workers::disconnected())),
    }
}

fn variant(value: &Value) -> Result<(u16, &[Value])> {
    match value {
        Value::Variant(value) => Ok((value.tag, &value.fields)),
        _ => bail!("expected a host SDK variant"),
    }
}

fn decode_request(value: &Value) -> Result<Request> {
    let (0, [method, url, headers, body, timeout]) = variant(value)? else {
        bail!("invalid effect.Request");
    };
    let headers = headers
        .list()?
        .iter()
        .map(|header| {
            let (0, [name, value]) = variant(header)? else {
                bail!("invalid effect.Request header");
            };
            Ok((name.text()?.to_owned(), value.text()?.to_owned()))
        })
        .collect::<Result<_>>()?;
    Ok(Request {
        method: method.text()?.to_owned(),
        url: url.text()?.to_owned(),
        headers,
        body: body.text()?.to_owned(),
        timeout: Duration::from_millis(timeout.int()?.max(0) as u64),
    })
}

fn saturating_add(now: Instant, mut duration: Duration) -> Instant {
    loop {
        if let Some(at) = now.checked_add(duration) {
            return at;
        }
        duration /= 2;
    }
}

enum Delivery {
    Message(Value),
    Response(Value, Outcome<Reply>),
    Invoke(Value, Value),
}

impl Delivery {
    fn deliver(self, vm: &mut Vm) -> Result<Value> {
        match self {
            Self::Message(message) => Ok(message),
            Self::Invoke(then, data) => vm
                .apply(&then, &[&data])
                .context("running subscription callback"),
            Self::Response(then, result) => vm
                .apply(&then, &[&result_value(result)?])
                .context("running effect callback"),
        }
    }
}

fn result_value(result: Outcome<Reply>) -> Result<Value> {
    let reply = match result {
        Ok(Reply::Unit) => Value::variant(0, vec![])?,
        Ok(Reply::Text(text)) => Value::string(text),
        Ok(Reply::Http(reply)) => {
            let headers = reply
                .headers
                .into_iter()
                .map(|(name, value)| {
                    Value::variant(0, vec![Value::string(name), Value::string(value)])
                })
                .collect::<Result<_>>()?;
            Value::variant(
                0,
                vec![
                    Value::Int(i64::from(reply.status)),
                    Value::sequence(headers)?,
                    Value::string(reply.body),
                ],
            )?
        }
        Err(error) => {
            let (tag, detail) = match error {
                Error::NotFound => (0, None),
                Error::InvalidPath => (1, None),
                Error::PermissionDenied => (2, None),
                Error::Timeout => (3, None),
                Error::Network(message) => (4, Some(message)),
                Error::Io(message) => (5, Some(message)),
                Error::Clipboard(message) => (6, Some(message)),
                Error::InvalidRequest(message) => (7, Some(message)),
            };
            let error = Value::variant(tag, detail.into_iter().map(Value::string).collect())?;
            return Value::variant(1, vec![error]);
        }
    };
    Value::variant(0, vec![reply])
}
