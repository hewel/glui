use std::{any::Any, rc::Rc};

/// A single visual lifetime. Generations are unique across registries and reloads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MountToken(pub(crate) u64);
impl MountToken {
    pub fn generation(self) -> u64 {
        self.0
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct SessionIdentity {
    pub authority: Rc<str>,
    pub window: Rc<str>,
    pub kind: Rc<str>,
    pub key: Rc<str>,
    pub version: u64,
}

/// Durable host data only. Never store VM values, callbacks, visual node IDs,
/// ports or window handles. The host must enforce this for its own data types.
pub struct SurfaceSession(Box<dyn Any + Send>);
impl SurfaceSession {
    pub fn new<T: Any + Send>(value: T) -> Self {
        Self(Box::new(value))
    }
    pub fn downcast<T: Any + Send>(self) -> Result<Box<T>, Self> {
        self.0.downcast().map_err(Self)
    }
}
