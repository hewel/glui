use std::{collections::HashMap, panic::AssertUnwindSafe, sync::Arc};

use super::backend::{Cancellation, Error, HostReply, Outcome};

type Handler = Arc<dyn Fn(&str, &Cancellation) -> Outcome<String> + Send + Sync>;

/// Statically linked operations available to packages with the `host` permission.
/// Clones share a snapshot; registering on one clone does not change another.
#[derive(Clone, Default)]
pub struct HostRegistry(Arc<HashMap<String, HashMap<String, Handler>>>);

impl HostRegistry {
    /// Register or replace an exact, case-sensitive module/operation pair.
    /// Handlers run on the bounded CPU lane, not on the window thread. Poll
    /// `cancelled()` during long operations. Input and reply are limited to
    /// 10 MiB each. Missing pairs return `NotFound` to the Gleam callback.
    pub fn register(
        &mut self,
        module: &str,
        operation: &str,
        handler: impl Fn(&str, &Cancellation) -> Result<String, Error> + Send + Sync + 'static,
    ) {
        Arc::make_mut(&mut self.0)
            .entry(module.into())
            .or_default()
            .insert(operation.into(), Arc::new(handler));
    }

    pub(super) fn lookup(&self, module: &str, operation: &str) -> Outcome<Handler> {
        self.0
            .get(module)
            .and_then(|ops| ops.get(operation))
            .cloned()
            .ok_or(Error::NotFound)
    }
}

pub(super) fn invoke(handler: Handler, payload: &str, scope: &Cancellation) -> Outcome<HostReply> {
    // A panicking extension must not disconnect the shared CPU lane.
    let result = std::panic::catch_unwind(AssertUnwindSafe(|| handler(payload, scope)))
        .map_err(|_| Error::Platform("host operation panicked".into()))?;
    let bytes = match &result {
        Ok(text)
        | Err(
            Error::InvalidRequest(text)
            | Error::Platform(text)
            | Error::Network(text)
            | Error::Io(text)
            | Error::Database(text)
            | Error::Clipboard(text),
        ) => text.len(),
        _ => 0,
    };
    if bytes > glui_vm::JSON_BYTE_LIMIT {
        return Err(Error::InvalidRequest("host reply exceeds 10 MiB".into()));
    }
    result.map(HostReply::Text)
}
