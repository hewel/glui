use super::{
    DeliveryPolicy, EndpointLimits, EndpointSpec, ExecutionPolicy, HostSender, HostStream,
    MailboxBudget, MailboxLimits, PayloadKind, StreamLease,
    backend::*,
    dispatch::{Dispatch, Pool},
};
use std::{collections::HashMap, panic::AssertUnwindSafe, sync::Arc};

type Handler<T, R> = dyn Fn(&T, &Cancellation) -> Outcome<R> + Send + Sync;
enum Command {
    Text(Box<Handler<str, String>>),
    Bytes(Box<Handler<[u8], Vec<u8>>>),
}
struct Endpoint {
    command: Command,
    dispatch: Dispatch,
}
#[derive(Default, Clone)]
struct Service {
    actor: Arc<Pool>,
    operations: HashMap<String, Arc<Endpoint>>,
}
type Factory = dyn Fn(&[u8], HostSender) -> Outcome<Box<dyn StreamLease>> + Send + Sync;
struct Source {
    limits: MailboxLimits,
    policy: DeliveryPolicy,
    open: Box<Factory>,
}
#[derive(Default, Clone)]
struct Registry {
    surfaces: crate::SurfaceCatalog,
    modules: HashMap<String, Service>,
    sources: HashMap<String, Arc<Source>>,
    budget: MailboxBudget,
}

/// Clones share admission limits and a snapshot of the registered services.
#[derive(Clone, Default)]
pub struct HostRegistry(Arc<Registry>);
impl HostRegistry {
    pub fn register_surface(
        &mut self,
        kind: &str,
        factory: impl crate::SurfaceFactory + 'static,
    ) -> Outcome<()> {
        Arc::make_mut(&mut self.0).surfaces.register(kind, factory)
    }
    pub(super) fn surfaces(&self) -> crate::SurfaceCatalog {
        self.0.surfaces.clone()
    }
    /// Register or replace an exact text operation on the bounded host pool.
    /// Poll `cancelled()` during long operations. Input and reply are limited to 10 MiB each.
    pub fn register(
        &mut self,
        module: &str,
        operation: &str,
        handler: impl Fn(&str, &Cancellation) -> Result<String, Error> + Send + Sync + 'static,
    ) {
        self.register_with_limits(
            module,
            operation,
            EndpointLimits::default(),
            ExecutionPolicy::BoundedWorker,
            handler,
        )
        .expect("valid legacy limits");
    }
    pub fn register_with_limits(
        &mut self,
        module: &str,
        operation: &str,
        limits: EndpointLimits,
        policy: ExecutionPolicy,
        handler: impl Fn(&str, &Cancellation) -> Outcome<String> + Send + Sync + 'static,
    ) -> Outcome<()> {
        self.insert(
            module,
            operation,
            limits,
            policy,
            Command::Text(Box::new(handler)),
        )
    }
    pub fn register_bytes(
        &mut self,
        module: &str,
        operation: &str,
        limits: EndpointLimits,
        policy: ExecutionPolicy,
        handler: impl Fn(&[u8], &Cancellation) -> Outcome<Vec<u8>> + Send + Sync + 'static,
    ) -> Outcome<()> {
        self.insert(
            module,
            operation,
            limits,
            policy,
            Command::Bytes(Box::new(handler)),
        )
    }
    fn insert(
        &mut self,
        module: &str,
        operation: &str,
        limits: EndpointLimits,
        execution: ExecutionPolicy,
        command: Command,
    ) -> Outcome<()> {
        limits.validate()?;
        let payload = match command {
            Command::Text(_) => PayloadKind::Text,
            Command::Bytes(_) => PayloadKind::Bytes,
        };
        let service = Arc::make_mut(&mut self.0)
            .modules
            .entry(module.into())
            .or_default();
        let dispatch = Dispatch::new(
            EndpointSpec {
                limits,
                execution,
                payload,
            },
            service.actor.clone(),
        );
        service
            .operations
            .insert(operation.into(), Arc::new(Endpoint { command, dispatch }));
        Ok(())
    }
    /// Factories run during activation. Return promptly and offload long work;
    /// dropping the lease must signal shutdown without waiting for a worker.
    pub fn register_stream(
        &mut self,
        source: &str,
        limits: MailboxLimits,
        policy: DeliveryPolicy,
        factory: impl Fn(&[u8], HostSender) -> Outcome<Box<dyn StreamLease>> + Send + Sync + 'static,
    ) -> Outcome<()> {
        if source.starts_with("surface:") {
            return Err(Error::InvalidRequest("reserved surface stream".into()));
        }
        limits.validate()?;
        Arc::make_mut(&mut self.0).sources.insert(
            source.into(),
            Arc::new(Source {
                limits,
                policy,
                open: Box::new(factory),
            }),
        );
        Ok(())
    }
    fn lookup(&self, module: &str, operation: &str, kind: PayloadKind) -> Outcome<&Arc<Endpoint>> {
        self.0
            .modules
            .get(module)
            .and_then(|service| service.operations.get(operation))
            .filter(|ep| ep.dispatch.spec.payload == kind)
            .ok_or(Error::NotFound)
    }
    pub(super) fn spec(
        &self,
        module: &str,
        operation: &str,
        kind: PayloadKind,
    ) -> Outcome<EndpointSpec> {
        Ok(self.lookup(module, operation, kind)?.dispatch.spec)
    }
    pub(super) fn post(
        &self,
        request: HostRequest,
        scope: Option<&Arc<Cancellation>>,
        wakeup: Wakeup,
    ) -> Outcome<RequestId> {
        let (endpoint, size) = match &request {
            HostRequest::Host(m, op, data) => (self.lookup(m, op, PayloadKind::Text)?, data.len()),
            HostRequest::HostBytes(m, op, data) => {
                (self.lookup(m, op, PayloadKind::Bytes)?, data.len())
            }
            _ => unreachable!(),
        };
        let handler = endpoint.clone();
        endpoint.dispatch.post(size, scope, wakeup, move |token| {
            match (&handler.command, request) {
                (Command::Text(run), HostRequest::Host(_, _, data)) => {
                    run(&data, token).map(HostReply::Text)
                }
                (Command::Bytes(run), HostRequest::HostBytes(_, _, data)) => {
                    run(&data, token).map(HostReply::Bytes)
                }
                _ => unreachable!(),
            }
        })
    }
    pub(super) fn stream(
        &self,
        name: &str,
        config: &[u8],
        scope: Option<&Arc<Cancellation>>,
        wakeup: Wakeup,
    ) -> Outcome<HostStream> {
        let source = self.0.sources.get(name).ok_or(Error::NotFound)?;
        let (tx, rx) = HostStream::channel(
            source.limits,
            source.policy,
            self.0.budget.clone(),
            wakeup,
            scope,
        )?;
        let lease = std::panic::catch_unwind(AssertUnwindSafe(|| (source.open)(config, tx)))
            .map_err(|_| Error::Platform("host stream factory panicked".into()))??;
        Ok(rx.with_lease(lease))
    }
}
