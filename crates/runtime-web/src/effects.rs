use crate::MemoryStorage;
use glui_runtime_core::{FileReader, Instant, StreamFormat, backend::*};
use std::sync::{Arc, Mutex, RwLock, mpsc::Receiver};

/// Host policy is an additional restriction on the package permissions
/// checked by the runtime before dispatch. Clipboard access is opt-in.
#[derive(Clone, Copy, Debug)]
pub struct WebCapabilities {
    pub memory_files: bool,
    pub clipboard_write: bool,
}

impl Default for WebCapabilities {
    fn default() -> Self {
        Self {
            memory_files: true,
            clipboard_write: false,
        }
    }
}

#[derive(Clone, Default)]
pub struct WebEffects {
    pub(crate) catalog: glui_runtime_core::SurfaceCatalog,
    storage: Arc<MemoryStorage>,
    capabilities: Arc<RwLock<WebCapabilities>>,
    wakeup: Wakeup,
}

impl WebEffects {
    pub fn new(storage: Arc<MemoryStorage>, capabilities: WebCapabilities) -> Self {
        Self {
            storage,
            capabilities: Arc::new(RwLock::new(capabilities)),
            wakeup: Wakeup::default(),
            catalog: Default::default(),
        }
    }

    pub fn set_capabilities(&self, capabilities: WebCapabilities) {
        *self.capabilities.write().unwrap() = capabilities;
    }

    pub(crate) fn replacement(&self, preserve: bool) -> Self {
        let storage = if preserve {
            self.storage.clone()
        } else {
            Arc::default()
        };
        Self {
            catalog: self.catalog.clone(),
            ..Self::new(storage, *self.capabilities.read().unwrap())
        }
    }

    pub(crate) fn reset_storage(&self) {
        self.storage.reset();
    }
}

// ProjectResources also checks the package's filesystem permission at mount.
impl FileReader for WebEffects {
    fn read(&self, path: &str, limit: usize) -> Option<Vec<u8>> {
        if !self.capabilities.read().unwrap().memory_files {
            return None;
        }
        self.storage.read(path, limit)
    }
}

struct Ready(Option<HostReply>);
impl HostPoll for Ready {
    fn poll(&mut self) -> Option<Outcome<HostReply>> {
        self.0.take().map(Ok)
    }
}

impl EffectBackend for WebEffects {
    fn wakeup(&self) -> &Wakeup {
        &self.wakeup
    }
    fn pending_io(&self) -> bool {
        false
    }
    fn network_available(&self) -> bool {
        // False queues the request for retry instead of delivering the denial.
        true
    }

    fn host_endpoint(
        &self,
        _: &str,
        _: &str,
        _: glui_runtime_core::PayloadKind,
    ) -> Outcome<glui_runtime_core::EndpointSpec> {
        Err(Error::Platform("host unavailable on the web".into()))
    }
    fn host_stream(
        &self,
        _: &str,
        _: &[u8],
        _: Option<&Arc<Cancellation>>,
    ) -> Outcome<glui_runtime_core::HostStream> {
        Err(Error::Platform("host unavailable on the web".into()))
    }
    fn post(
        &mut self,
        request: HostRequest,
        scope: Option<&Arc<Cancellation>>,
    ) -> Outcome<RequestId> {
        if cancelled(scope) {
            return Err(Error::Timeout);
        }
        let policy = *self.capabilities.read().unwrap();
        let storage = &self.storage;
        let reply = match request {
            HostRequest::Compute(module) => (module.invoke)()?,
            HostRequest::WriteClipboard(text) if policy.clipboard_write => {
                return clipboard(text, &self.wakeup);
            }
            HostRequest::WriteClipboard(_) | HostRequest::ReadClipboard => {
                return Err(Error::PermissionDenied);
            }
            HostRequest::Database(_)
            | HostRequest::Platform(_)
            | HostRequest::Host(..)
            | HostRequest::HostBytes(..)
            | HostRequest::Sidecar(_) => {
                return Err(Error::Platform(format!(
                    "{} unavailable on the web",
                    request.permission().unwrap()
                )));
            }
            _ if !policy.memory_files => return Err(Error::PermissionDenied),
            HostRequest::Read(local, path) => HostReply::Text(storage.read_text(local, &path)?),
            HostRequest::ListFiles(path) => HostReply::Files(storage.list(&path)?),
            HostRequest::Write(local, path, text) => {
                storage.write(local, path, text, false)?;
                HostReply::Unit
            }
            HostRequest::CreateFile(path, text) => {
                storage.write(false, path, text, true)?;
                HostReply::Unit
            }
            HostRequest::Remove(local, path) => {
                storage.remove(local, &path)?;
                HostReply::Unit
            }
            HostRequest::MakeDirectory(path) => {
                storage.mkdir(path)?;
                HostReply::Unit
            }
            HostRequest::RemoveDirectory(path) => {
                storage.rmdir(&path)?;
                HostReply::Unit
            }
        };
        Ok(Box::new(Ready(Some(reply))))
    }

    fn http(&self, _: Request, _: Instant, _: Option<&Arc<Cancellation>>) -> Outcome<RequestId> {
        Err(Error::PermissionDenied)
    }
    fn receive(
        &self,
        _: Request,
        _: StreamFormat,
        _: Option<Resume>,
        _: Option<&Arc<Cancellation>>,
    ) -> Outcome<StreamRx> {
        Err(Error::PermissionDenied)
    }
    fn transfer(&self, _: Transfer, _: Option<&Arc<Cancellation>>) -> Outcome<StreamRx> {
        Err(Error::PermissionDenied)
    }
    fn monitor(&self, _: Arc<Mutex<FileChange>>) -> Outcome<Receiver<Outcome<MonitorLease>>> {
        Err(Error::PermissionDenied)
    }
    fn watch(&mut self, _: Arc<str>) -> Outcome<Receiver<Outcome<Option<Stamp>>>> {
        Err(Error::PermissionDenied)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn clipboard(_: String, _: &Wakeup) -> Outcome<RequestId> {
    Err(Error::Clipboard("browser clipboard unavailable".into()))
}

#[cfg(target_arch = "wasm32")]
fn clipboard(text: String, wakeup: &Wakeup) -> Outcome<RequestId> {
    use std::{cell::Cell, rc::Rc};
    use wasm_bindgen::prelude::*;
    use wasm_bindgen_futures::{JsFuture, spawn_local};

    // Catch synchronous exceptions as well as rejected promises. The generated
    // web-sys getter assumes clipboard exists even on insecure origins.
    #[wasm_bindgen(inline_js = "
        export function writeClipboard(text) {
            if (!window.isSecureContext || !window.navigator.clipboard?.writeText)
                throw new Error('Clipboard unavailable in this context');
            return window.navigator.clipboard.writeText(text);
        }")]
    extern "C" {
        #[wasm_bindgen(catch, js_name = writeClipboard)]
        fn write_clipboard(text: &str) -> Result<js_sys::Promise, JsValue>;
    }
    fn failure(error: JsValue) -> Error {
        Error::Clipboard(format!("{error:?}"))
    }
    struct Pending(Rc<Cell<Option<Outcome<HostReply>>>>);
    impl HostPoll for Pending {
        fn poll(&mut self) -> Option<Outcome<HostReply>> {
            self.0.take()
        }
    }

    // Start inside the user gesture. Only delivery runs in a later microtask.
    let promise = write_clipboard(&text).map_err(failure)?;
    let pending = Pending(Rc::default());
    let slot = Rc::downgrade(&pending.0);
    let wakeup = wakeup.clone();
    spawn_local(async move {
        let result = JsFuture::from(promise)
            .await
            .map(|_| HostReply::Unit)
            .map_err(failure);
        if let Some(slot) = slot.upgrade() {
            slot.set(Some(result));
            wakeup.wake();
        }
    });
    Ok(Box::new(pending))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_and_unavailable_are_distinct() {
        let mut backend = WebEffects::default();
        let write = || HostRequest::WriteClipboard("copy".into());
        assert!(matches!(
            backend.post(write(), None),
            Err(Error::PermissionDenied)
        ));
        backend.set_capabilities(WebCapabilities {
            memory_files: false,
            clipboard_write: true,
        });
        assert!(matches!(
            backend.post(write(), None),
            Err(Error::Clipboard(_))
        ));
        assert!(matches!(
            backend.post(HostRequest::Platform(PlatformCommand::PickFile), None),
            Err(Error::Platform(_))
        ));
        assert!(matches!(
            backend.post(
                HostRequest::Sidecar(
                    SidecarRequest::new("helper".into(), String::new(), 100).unwrap()
                ),
                None
            ),
            Err(Error::Platform(_))
        ));
        assert!(matches!(
            backend.post(
                HostRequest::Database(SqlCommand {
                    name: "db".into(),
                    sql: String::new(),
                    params: vec![],
                    operation: Operation::Execute
                }),
                None
            ),
            Err(Error::Platform(_))
        ));
    }
}
