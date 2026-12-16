use crate::time::{Duration, Instant};
use std::{
    cell::Cell,
    collections::{HashSet, VecDeque},
    sync::Arc,
};

use anyhow::{Result, bail, ensure};
use glui_bytecode::abi::{self, Effect};
use glui_vm::Value;

use super::backend::{
    self, Cancellation, EffectBackend, Error, HostReply, HostRequest, MAX_PARAMS, MAX_RESULT_BYTES,
    MAX_SQL, MAX_VALUE, Operation, Outcome, PlatformCommand, Redirects, Request, RequestId, Resume,
    SidecarRequest, SqlCommand, SqlValue, StreamBudget, StreamEvent, StreamRx, Transfer,
};
use super::{
    Actions, Delivery, MAX_DEPTH, MAX_EVENT_DATA, MAX_TEXT, PayloadKind, ScopePath, TaskIdentity,
    WORKER_POLL, markdown, saturating_add, variant,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use glui_bytecode::abi::SqlValue as SqlTag;

pub(super) struct Budget {
    pub(super) nodes: Cell<usize>,
    pub(super) bytes: Cell<usize>,
}

impl Budget {
    pub(super) fn reserve(&self, bytes: usize) -> Result<()> {
        self.charge(bytes)
            .map_err(|_| anyhow::anyhow!("effect payload budget exceeded"))
    }
    fn charge(&self, bytes: usize) -> Outcome<()> {
        let remaining = self
            .bytes
            .get()
            .checked_sub(bytes)
            .ok_or_else(|| Error::InvalidRequest("effect payload budget exceeded".into()))?;
        self.bytes.set(remaining);
        Ok(())
    }
}

pub enum Job {
    Done,
    Batch { children: Vec<Job>, next: usize },
    // The protocol supplies its own VM mapping; the scheduler only owns lifetime.
    StartStream(Outcome<Request>, abi::StreamFormat, Value),
    StartTransfer(Outcome<Transfer>, Value),
    Stream(StreamRx, Box<dyn Fn(StreamEvent) -> Delivery>),
    StreamFailed(Delivery),
    Sequence(VecDeque<Job>),
    Owned(TaskIdentity, Box<Job>),
    Scoped(Arc<Cancellation>, Box<Job>),
    Cancel(TaskIdentity),
    Focus(String),
    Scroll(super::Scroll),
    Window(String, String),
    Send(Value),
    After(Duration, Value),
    Timer(Instant, Value),
    Host(String, Box<Job>),
    Post(HostRequest, Value),
    Waiting(RequestId, Value),
    Request(Request, Value, Option<Instant>),
    Http(RequestId, Value, Instant),
    Respond(Outcome<HostReply>, Value),
}

impl Job {
    pub(super) fn decode(
        value: &Value,
        depth: usize,
        budget: &Budget,
        actions: &Actions<impl EffectBackend>,
        owners: &mut ScopePath,
    ) -> Result<Self> {
        let permissions = actions.permissions;
        let nodes = budget.nodes.get();
        ensure!(
            depth < MAX_DEPTH && nodes != 0,
            "effect tree exceeds the size limit"
        );
        budget.nodes.set(nodes - 1);
        let (tag, fields) = variant(value)?;
        let Some(tag) = Effect::get(tag) else {
            bail!("invalid Effect constructor {tag}/{}", fields.len())
        };
        let text = |v: &Value| -> Result<String> {
            let value = v.text()?;
            ensure!(
                value.len() <= MAX_EVENT_DATA,
                "effect identifier or window payload exceeds the size limit"
            );
            budget
                .charge(value.len())
                .map_err(|_| anyhow::anyhow!("effect payload budget exceeded"))?;
            Ok(value.to_owned())
        };
        let callback = |v: &Value| {
            ensure!(
                matches!(v, Value::Closure(_)),
                "expected an effect callback"
            );
            Ok(v.clone())
        };
        let post = |task: Outcome<HostRequest>, then: &Value| -> Result<Self> {
            let then = callback(then)?;
            Ok(
                match task.and_then(|task| {
                    if task
                        .permission()
                        .is_some_and(|name| !permissions.allows(name))
                    {
                        return Err(Error::PermissionDenied);
                    }
                    budget.charge(task.reply_budget())?;
                    Ok(task)
                }) {
                    Ok(task) => Self::Post(task, then),
                    Err(error) => Self::Respond(Err(error), then),
                },
            )
        };
        let path = |v| limited(v, 4096, Error::InvalidPath, budget);
        let input = |v, max| {
            limited(
                v,
                max,
                Error::InvalidRequest("effect input exceeds the size limit".into()),
                budget,
            )
        };
        Ok(match (tag, fields) {
            (Effect::None, []) => Self::Done,
            (Effect::Batch, [children]) => Self::Batch {
                children: children
                    .list_iter()?
                    .map(|child| Self::decode(child, depth + 1, budget, actions, owners))
                    .collect::<Result<_>>()?,
                next: 0,
            },
            (Effect::Sequence, [children]) => Self::Sequence(
                children
                    .list_iter()?
                    .map(|child| Self::decode(child, depth + 1, budget, actions, owners))
                    .collect::<Result<_>>()?,
            ),
            (Effect::Named, [key, child]) => Self::Owned(
                TaskIdentity {
                    path: owners.clone(),
                    key: Some(text(key)?),
                },
                Box::new(Self::decode(child, depth + 1, budget, actions, owners)?),
            ),
            (Effect::Cancel, [key]) => Self::Cancel(TaskIdentity {
                path: owners.clone(),
                key: Some(text(key)?),
            }),
            (Effect::Scope, [owner, child]) => {
                owners.push(text(owner)?.into());
                let id = TaskIdentity {
                    path: owners.clone(),
                    key: None,
                };
                let child = Self::decode(child, depth + 1, budget, actions, owners)?;
                owners.pop();
                Self::Owned(id, Box::new(child))
            }
            (Effect::CancelScope, [owner]) => {
                let mut path = owners.clone();
                path.push(text(owner)?.into());
                Self::Cancel(TaskIdentity { path, key: None })
            }
            (Effect::Send, [message]) => Self::Send(message.clone()),
            (Effect::After, [ms, message]) => Self::After(
                Duration::from_millis(ms.int()?.max(0) as u64),
                message.clone(),
            ),
            (Effect::Focus, [id]) => Self::Focus(text(id)?),
            (Effect::ScrollTo, [id, x, y]) => Self::Scroll(super::Scroll {
                id: text(id)?,
                offset: Some((x.int()?, y.int()?)),
            }),
            (Effect::ScrollIntoView, [id]) => Self::Scroll(super::Scroll {
                id: text(id)?,
                offset: None,
            }),
            (Effect::Download | Effect::Upload, [request, policy, file, options @ .., then])
                if fields.len() == tag.descriptor().arity() =>
            {
                let transfer = (|| {
                    Transfer::authorize(permissions)?;
                    let path = path(file)?;
                    let request = decode_request(request, Some(policy), budget)?;
                    match options {
                        [Value::Bool(replace)] => Ok(Transfer::Download(request, path, *replace)),
                        [] => Ok(Transfer::Upload(request, path)),
                        _ => Err(Error::InvalidRequest("expected a replace flag".into())),
                    }
                })();
                Self::StartTransfer(transfer, callback(then)?)
            }
            (Effect::HttpStream, [request, policy, format, then]) => {
                let (tag, fields) = variant(format)?;
                let Some(format) = abi::StreamFormat::decode(tag, fields.len()) else {
                    bail!("invalid stream format")
                };
                let request = if permissions.allows("network") {
                    decode_request(request, Some(policy), budget)
                } else {
                    Err(Error::PermissionDenied)
                };
                Self::StartStream(request, format, callback(then)?)
            }
            (Effect::Http | Effect::HttpWithRedirects, [request, policy @ .., then])
                if fields.len() == tag.descriptor().arity() =>
            {
                let then = callback(then)?;
                if !permissions.allows("network") {
                    return Ok(Self::Respond(Err(Error::PermissionDenied), then));
                }
                match decode_request(request, policy.first(), budget).and_then(|request| {
                    budget.charge(backend::MAX_HTTP_BODY + MAX_EVENT_DATA)?;
                    Ok(request)
                }) {
                    Ok(request) => Self::Request(request, then, None),
                    Err(error) => Self::Respond(Err(error), then),
                }
            }
            (Effect::Read | Effect::ReadFile, [name, then]) => post(
                path(name).map(|name| HostRequest::Read(tag == Effect::Read, name)),
                then,
            )?,
            (Effect::Persist | Effect::WriteFile, [name, body, then]) => post(
                (|| {
                    Ok(HostRequest::Write(
                        tag == Effect::Persist,
                        path(name)?,
                        input(body, MAX_TEXT)?,
                    ))
                })(),
                then,
            )?,
            (Effect::Remove | Effect::RemoveFile, [name, then]) => post(
                path(name).map(|name| HostRequest::Remove(tag == Effect::Remove, name)),
                then,
            )?,
            (Effect::ReadClipboard, [then]) => post(Ok(HostRequest::ReadClipboard), then)?,
            (Effect::WriteClipboard, [body, then]) => post(
                input(body, backend::MAX_CLIPBOARD).map(HostRequest::WriteClipboard),
                then,
            )?,
            (Effect::Window, [command, data]) => Self::Window(text(command)?, text(data)?),
            (Effect::ListFiles, [name, then]) => {
                post(path(name).map(HostRequest::ListFiles), then)?
            }
            (Effect::CreateFile, [name, body, then]) => post(
                (|| Ok(HostRequest::CreateFile(path(name)?, input(body, MAX_TEXT)?)))(),
                then,
            )?,
            (Effect::MakeDirectory, [name, then]) => {
                post(path(name).map(HostRequest::MakeDirectory), then)?
            }
            (Effect::RemoveDirectory, [name, then]) => {
                post(path(name).map(HostRequest::RemoveDirectory), then)?
            }
            (Effect::DbExecute | Effect::DbQuery, [name, sql, params, then]) => post(
                (|| {
                    Ok(HostRequest::Database(SqlCommand {
                        name: limited(name, 255, Error::InvalidPath, budget)?,
                        sql: input(sql, MAX_SQL)?,
                        params: sql_params(params, |bytes| budget.charge(bytes))?,
                        operation: if tag == Effect::DbExecute {
                            Operation::Execute
                        } else {
                            Operation::Query
                        },
                    }))
                })(),
                then,
            )?,
            (Effect::DbPage, [name, sql, offset, limit, then]) => {
                let (offset, limit) = (offset.int()?, limit.int()?);
                post(
                    (|| {
                        Ok(HostRequest::Database(SqlCommand {
                            name: limited(name, 255, Error::InvalidPath, budget)?,
                            sql: input(sql, MAX_SQL)?,
                            params: Vec::new(),
                            operation: Operation::Page { offset, limit },
                        }))
                    })(),
                    then,
                )?
            }
            (Effect::Notify, [title, body, then]) => post(
                (|| {
                    Ok(HostRequest::Platform(PlatformCommand::Notify(
                        input(title, 256)?,
                        input(body, 4096)?,
                    )))
                })(),
                then,
            )?,
            (Effect::PickFile, [then]) => {
                post(Ok(HostRequest::Platform(PlatformCommand::PickFile)), then)?
            }
            (Effect::OpenLink, [url, then]) => post(
                input(url, 8192).map(|url| HostRequest::Platform(PlatformCommand::OpenLink(url))),
                then,
            )?,
            (Effect::Markdown, [source, then]) => post(
                input(source, 128 * 1024).map(|source| {
                    HostRequest::Compute(backend::Module::register(
                        source,
                        |text| markdown::parse(&text),
                        HostReply::Text,
                        markdown::OUTPUT_LIMIT,
                    ))
                }),
                then,
            )?,
            (Effect::Host | Effect::HostBytes, [module, operation, payload, then]) => {
                let then = callback(then)?;
                let retained = then
                    .retained_bytes(budget.bytes.get(), 100_000)
                    .ok_or_else(|| anyhow::anyhow!("host callback exceeds effect budget"))?;
                budget.reserve(retained + 2 * size_of::<Job>())?;
                let module = module.text()?;
                if !actions.hosts.allows(module) {
                    return Ok(Self::Respond(Err(Error::PermissionDenied), then));
                }
                let operation = operation.text()?;
                let kind = if tag == Effect::Host {
                    PayloadKind::Text
                } else {
                    PayloadKind::Bytes
                };
                let invalid = || Error::InvalidRequest("invalid host payload or size".into());
                let spec = if module.len().max(operation.len()) > MAX_EVENT_DATA {
                    Err(invalid())
                } else {
                    actions
                        .backend
                        .host_endpoint(module, operation, kind)
                        .and_then(|spec| {
                            spec.limits.validate()?;
                            if spec.payload != kind {
                                return Err(Error::NotFound);
                            }
                            Ok(spec)
                        })
                };
                let Ok(spec) = spec else {
                    return Ok(Self::Respond(Err(spec.unwrap_err().bounded()), then));
                };
                let len = match (kind, payload) {
                    (PayloadKind::Text, text) => text.text()?.len(),
                    (PayloadKind::Bytes, Value::BitArray(bits)) if bits.len() % 8 == 0 => {
                        bits.len() / 8
                    }
                    _ => return Ok(Self::Respond(Err(invalid()), then)),
                };
                if len > spec.limits.max_request_bytes {
                    return Ok(Self::Respond(Err(invalid()), then));
                }
                // Aggregate exhaustion aborts the entire tree, unlike a recoverable endpoint error.
                budget.reserve(
                    2 * module.len() + operation.len() + len + spec.limits.max_reply_bytes,
                )?;
                let request = match payload {
                    Value::BitArray(bits) => HostRequest::HostBytes(
                        module.into(),
                        operation.into(),
                        bits.to_bytes_bounded(len).unwrap(),
                    ),
                    text => HostRequest::Host(module.into(), operation.into(), text.text()?.into()),
                };
                Self::Host(module.into(), Box::new(Self::Post(request, then)))
            }
            (Effect::Sidecar, [helper, body, ms, then]) => {
                if !permissions.allows("sidecar") {
                    return Ok(Self::Respond(Err(Error::PermissionDenied), callback(then)?));
                }
                let timeout = ms.int()?;
                post(
                    (|| {
                        let request = SidecarRequest::new(
                            input(helper, 64)?,
                            input(body, glui_vm::JSON_BYTE_LIMIT)?,
                            timeout,
                        )?;
                        Ok(HostRequest::Sidecar(request))
                    })(),
                    then,
                )?
            }
            _ => bail!("invalid Effect constructor {}/{}", tag as u16, fields.len()),
        })
    }

    pub(super) fn starts_pending<'a>(
        &'a self,
        canceled_keys: &mut Vec<&'a TaskIdentity>,
        credit: bool,
    ) -> bool {
        match self {
            Self::Done | Self::Focus(_) | Self::Scroll(_) | Self::Window(..) => false,
            Self::Cancel(key) => {
                if credit {
                    canceled_keys.push(key);
                }
                false
            }
            Self::Owned(key, child) => {
                if key.key.is_none() {
                    return child.starts_pending(canceled_keys, credit);
                }
                if credit {
                    canceled_keys.push(key);
                }
                // A named child may cancel its own scope, suppressing later
                // descendants. Do not count their capacity as reclaimed.
                child.starts_pending(canceled_keys, false)
            }
            Self::Batch { children, .. } => children.iter().fold(false, |pending, child| {
                child.starts_pending(canceled_keys, credit) || pending
            }),
            Self::Sequence(children) => children
                .iter()
                .any(|child| child.starts_pending(canceled_keys, credit)),
            _ => true,
        }
    }

    pub(super) fn done_after_cancel(&self, scopes: &HashSet<u64>) -> bool {
        match self {
            Self::Scoped(scope, child) => {
                scope.cancelled()
                    || scopes.contains(&scope.generation)
                    || child.done_after_cancel(scopes)
            }
            Self::Batch { children, .. } => {
                children.iter().all(|child| child.done_after_cancel(scopes))
            }
            Self::Sequence(children) => {
                children.iter().all(|child| child.done_after_cancel(scopes))
            }
            _ => self.done(),
        }
    }

    pub(super) fn revoke(&mut self, access: &super::host::HostAccess) {
        match self {
            Self::Host(name, _) if !access.allows(name) => *self = Self::Done,
            Self::Batch { children, .. } => children.iter_mut().for_each(|c| c.revoke(access)),
            Self::Sequence(children) => children.iter_mut().for_each(|c| c.revoke(access)),
            Self::Scoped(_, child) | Self::Owned(_, child) => child.revoke(access),
            _ => (),
        }
    }

    pub(super) fn done(&self) -> bool {
        match self {
            Self::Done => true,
            Self::Host(_, child) => child.done(),
            Self::Scoped(scope, child) => scope.cancelled() || child.done(),
            Self::Batch { children, .. } => children.iter().all(Self::done),
            Self::Stream(rx, _) => rx.cancelled(),
            Self::Sequence(children) => children.iter().all(Self::done),
            _ => false,
        }
    }

    pub(super) fn deadline(&self, now: Instant) -> Option<Instant> {
        match self {
            Self::Done => None,
            Self::Host(_, child) => child.deadline(now),
            Self::Batch { children, .. } => {
                children.iter().filter_map(|job| job.deadline(now)).min()
            }
            Self::Stream(rx, _) => rx.deadline(now),
            Self::Sequence(children) => children.front().and_then(|job| {
                if job.done() {
                    Some(now)
                } else {
                    job.deadline(now)
                }
            }),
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

    pub(super) fn prepare(
        &mut self,
        actions: &mut Actions<impl EffectBackend>,
        now: Instant,
        scope: Option<&Arc<Cancellation>>,
    ) {
        if backend::cancelled(scope) {
            *self = Self::Done;
            return;
        }
        match self {
            Self::Batch { children, next } => {
                for child in children.iter_mut() {
                    child.prepare(actions, now, scope);
                }
                // Compaction must not skip the successor of a completed child.
                let mut index = 0;
                let mut removed_before = 0;
                children.retain(|job| {
                    let done = job.done();
                    if done && index < *next {
                        removed_before += 1;
                    }
                    index += 1;
                    !done
                });
                *next -= removed_before;
                if *next == children.len() {
                    *next = 0;
                }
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
            Self::Host(name, child) => {
                if actions.hosts.allows(name) {
                    child.prepare(actions, now, scope);
                } else {
                    *self = Self::Done;
                }
                return;
            }
            Self::Scoped(scope, child) => {
                child.prepare(actions, now, Some(scope));
                return;
            }
            Self::Owned(..)
            | Self::Cancel(_)
            | Self::Focus(_)
            | Self::Scroll(_)
            | Self::Window(..)
            | Self::After(..)
            | Self::Post(..)
            | Self::StartStream(..)
            | Self::StartTransfer(..)
            | Self::Request(..) => (),
            _ => return,
        }
        *self = match std::mem::replace(self, Self::Done) {
            Self::Owned(key, mut child) => {
                let scope = actions.start(key, scope);
                child.prepare(actions, now, Some(&scope));
                Self::Scoped(scope, child)
            }
            Self::Cancel(key) => {
                actions.cancel(&key);
                Self::Done
            }
            Self::Focus(id) => {
                actions.focus = Some(super::ScopedMessage {
                    payload: id,
                    scope: scope.cloned(),
                });
                Self::Done
            }
            Self::Scroll(payload) => {
                actions.scrolls.push(super::ScopedMessage {
                    payload,
                    scope: scope.cloned(),
                });
                Self::Done
            }
            Self::Window(command, data) => {
                actions.window(command, data, scope);
                Self::Done
            }
            Self::After(duration, message) => Self::Timer(saturating_add(now, duration), message),
            Self::Post(task, then)
                if task
                    .permission()
                    .is_some_and(|p| !actions.permissions.allows(p)) =>
            {
                Self::Respond(Err(Error::PermissionDenied), then)
            }
            Self::Post(task, then) => match actions.backend.post(task, scope) {
                Ok(pending) => Self::Waiting(pending, then),
                Err(error) => Self::Respond(Err(error), then),
            },
            Self::StartTransfer(transfer, then) => {
                let rx = transfer.and_then(|transfer| {
                    Transfer::authorize(actions.permissions)?;
                    actions.backend.transfer(transfer, scope)
                });
                Self::stream(rx, then, super::reply::transfer_value)
            }
            Self::StartStream(request, format, then) => {
                let rx = request.and_then(|request| {
                    if !actions.permissions.allows("network") {
                        return Err(Error::PermissionDenied);
                    }
                    actions.backend.receive(request, format, None, scope)
                });
                Self::stream(rx, then, |item| super::reply::stream_value(item, false))
            }
            Self::Request(_, then, _) if !actions.permissions.allows("network") => {
                Self::Respond(Err(Error::PermissionDenied), then)
            }
            Self::Request(request, then, deadline) => {
                let until = deadline.unwrap_or_else(|| saturating_add(now, request.timeout));
                if now >= until {
                    Self::Respond(Err(Error::Timeout), then)
                } else if !actions.backend.network_available() {
                    Self::Request(request, then, Some(until))
                } else {
                    match actions.backend.http(request, until, scope) {
                        Ok(http) => Self::Http(http, then, until),
                        Err(error) => Self::Respond(Err(error), then),
                    }
                }
            }
            _ => unreachable!("only new jobs are started"),
        };
    }

    fn stream(
        rx: Outcome<StreamRx>,
        then: Value,
        encode: fn(StreamEvent) -> Result<Value>,
    ) -> Self {
        let deliver = move |item| Delivery::Response(then.clone(), encode(item));
        match rx {
            Ok(rx) => Self::Stream(rx, Box::new(deliver)),
            Err(error) => Self::StreamFailed(deliver(StreamEvent::Terminal(Err(error)))),
        }
    }

    pub(super) fn take(&mut self, now: Instant, budget: &mut StreamBudget) -> Option<Delivery> {
        let result = match self {
            Self::Batch { children, next } => {
                for _ in 0..children.len() {
                    let index = *next;
                    *next = (index + 1) % children.len();
                    if let Some(delivery) = children[index].take(now, budget) {
                        return Some(delivery);
                    }
                }
                return None;
            }
            Self::Sequence(children) => return children.front_mut()?.take(now, budget),
            Self::Host(_, child) => return child.take(now, budget),
            Self::Scoped(scope, child) if !scope.cancelled() => return child.take(now, budget),
            Self::Stream(rx, deliver) => {
                let item = rx.poll_next(budget)?;
                let terminal = matches!(
                    item,
                    StreamEvent::Terminal(_) | StreamEvent::Transferred(..)
                );
                let delivery = deliver(item);
                if terminal {
                    *self = Self::Done;
                }
                return Some(delivery);
            }
            Self::Waiting(pending, _) => Some(pending.poll()?),
            Self::Http(http, _, until) => Some(match http.poll() {
                Some(reply) => reply,
                None if now >= *until => Err(Error::Timeout),
                None => return None,
            }),
            Self::Timer(at, _) if now >= *at => None,
            Self::Send(_) | Self::Respond(..) | Self::StreamFailed(..) => None,
            _ => return None,
        };
        match std::mem::replace(self, Self::Done) {
            Self::Send(message) | Self::Timer(_, message) => Some(Delivery::Message(message)),
            Self::Respond(result, then) => Some(Delivery::response(then, result)),
            Self::StreamFailed(delivery) => Some(delivery),
            Self::Waiting(_, then) | Self::Http(_, then, _) => Some(Delivery::response(
                then,
                result.expect("worker returned a result"),
            )),
            _ => unreachable!("only ready jobs deliver messages"),
        }
    }
}

fn limited(value: &Value, limit: usize, error: Error, budget: &Budget) -> Outcome<String> {
    let text = value
        .text()
        .map_err(|_| Error::InvalidRequest("expected text".into()))?;
    if text.len() > limit {
        return Err(error);
    }
    budget.charge(text.len())?;
    Ok(text.to_owned())
}

fn decode_redirects(value: Option<&Value>) -> Outcome<Redirects> {
    use abi::RedirectPolicy as Policy;

    let Some(value) = value else {
        return Ok(Redirects::Manual);
    };
    let invalid = || Error::InvalidRequest("expected a redirect policy with 1 to 10 hops".into());
    let (tag, fields) = variant(value).map_err(|_| invalid())?;
    match (Policy::get(tag), fields) {
        (Some(Policy::Manual), []) => Ok(Redirects::Manual),
        (Some(policy @ (Policy::SameOrigin | Policy::Follow)), [limit]) => {
            let hops @ 1..=10 = limit.int().map_err(|_| invalid())? else {
                return Err(invalid());
            };
            Ok(Redirects::Follow {
                remaining: hops as u8,
                same_origin: policy == Policy::SameOrigin,
            })
        }
        _ => Err(invalid()),
    }
}

fn decode_request(value: &Value, policy: Option<&Value>, budget: &Budget) -> Outcome<Request> {
    fn invalid() -> Error {
        Error::InvalidRequest("invalid HTTP request or request exceeds its size limit".into())
    }
    let (tag, fields) = variant(value).map_err(|_| invalid())?;
    let (Some(abi::Request::Request), [method, url, headers, body, timeout]) =
        (abi::Request::get(tag), fields)
    else {
        return Err(invalid());
    };
    let headers = decode_headers(headers, budget)?;
    let timeout = timeout.int().map_err(|_| invalid())?;
    if !(1..=120_000).contains(&timeout) {
        return Err(Error::InvalidRequest(
            "HTTP timeout must be 1 to 120000 ms".into(),
        ));
    }
    Ok(Request {
        redirects: decode_redirects(policy)?,
        method: limited(method, 32, invalid(), budget)?,
        url: limited(url, 8192, invalid(), budget)?,
        headers,
        body: limited(body, backend::MAX_HTTP_BODY, invalid(), budget)?,
        timeout: Duration::from_millis(timeout as u64),
    })
}

fn decode_headers(headers: &Value, budget: &Budget) -> Outcome<Vec<(String, String)>> {
    let invalid =
        || Error::InvalidRequest("invalid HTTP headers or headers exceed the size limit".into());
    let headers = headers.list_iter().map_err(|_| invalid())?;
    if headers.len() > 64 {
        return Err(invalid());
    }
    headers
        .map(|header| {
            let (abi::TUPLE, [name, value]) = variant(header).map_err(|_| invalid())? else {
                return Err(invalid());
            };
            Ok((
                limited(name, 128, invalid(), budget)?,
                limited(value, 8192, invalid(), budget)?,
            ))
        })
        .collect()
}

pub(super) fn event_source(value: &Value, budget: &Budget) -> Outcome<(Request, Resume)> {
    let invalid = || Error::InvalidRequest("invalid EventSource".into());
    let (tag, fields) = variant(value).map_err(|_| invalid())?;
    let (Some(abi::EventSource::EventSource), [url, headers, policy, id, ms]) =
        (abi::EventSource::get(tag), fields)
    else {
        return Err(invalid());
    };
    let headers = decode_headers(headers, budget)?;
    let request = Request {
        redirects: decode_redirects(Some(policy))?,
        method: "GET".into(),
        url: limited(url, 8192, invalid(), budget)?,
        headers,
        body: String::new(),
        timeout: Duration::from_secs(15),
    };
    let resume = Resume {
        id: limited(id, 8192, invalid(), budget)?,
        ms: ms.int().map_err(|_| invalid())?,
    };
    Ok((request, resume))
}
pub(super) fn sql_params(
    value: &Value,
    charge_input: impl Fn(usize) -> Outcome<()>,
) -> Outcome<Vec<SqlValue>> {
    let list = value.list_iter().map_err(invalid)?;
    if list.len() > MAX_PARAMS {
        return Err(invalid("too many SQLite parameters"));
    }
    let mut budget = MAX_RESULT_BYTES;
    list.map(|value| {
        charge_input(std::mem::size_of::<SqlValue>())?;
        let (tag, fields) = super::variant(value).map_err(invalid)?;
        let tag = SqlTag::get(tag).ok_or_else(|| invalid("invalid SQL value"))?;
        match (tag, fields) {
            (SqlTag::SqlNull, []) => Ok(SqlValue::Null),
            (SqlTag::SqlInt, [value]) => Ok(SqlValue::Integer(value.int().map_err(invalid)?)),
            (SqlTag::SqlFloat, [value]) => {
                let number = value.float().map_err(invalid)?;
                if !number.is_finite() {
                    return Err(invalid("expected a finite SQLite float"));
                }
                Ok(SqlValue::Real(number))
            }
            (SqlTag::SqlText | SqlTag::SqlBlob, [value]) => {
                let text = parameter_text(value, &mut budget)?;
                charge_input(text.len())?;
                if tag == SqlTag::SqlText {
                    Ok(SqlValue::Text(text.to_owned()))
                } else {
                    Ok(SqlValue::Blob(STANDARD.decode(text).map_err(invalid)?))
                }
            }
            _ => Err(invalid("invalid native.SqlValue")),
        }
    })
    .collect()
}

fn parameter_text<'a>(value: &'a Value, budget: &mut usize) -> Outcome<&'a str> {
    let text = value.text().map_err(invalid)?;
    if text.len() > MAX_VALUE || text.len() > *budget {
        return Err(invalid("SQLite parameters exceed the size limit"));
    }
    *budget -= text.len();
    Ok(text)
}
fn invalid(error: impl std::fmt::Display) -> Error {
    Error::InvalidRequest(error.to_string())
}
