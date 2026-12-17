//! Hosted leaves. Only the factory and port cross threads; all lifecycle calls run on the UI thread.
pub(crate) mod draw;
mod frame;
mod input;
mod semantics;
mod session;
mod text;
pub use crate::app::surfaces::SurfaceStatus;
pub use crate::backend::Outcome;
use crate::{HostError, HostSender, Instant, Wakeup};
pub use draw::{
    CellMetrics, GridCluster, GridFont, GridFontSpec, GridStyle, SurfaceDraw, SurfaceDrawBuilder,
    TextFragment, TextService,
};
pub(crate) use frame::Accepted;
pub use frame::{AlphaMode, PixelDamage, PixelFrame, SurfaceFrame, SurfaceImageMeta};
pub use input::*;
pub use kurbo::{Affine, Line, Point, Rect};
pub use peniko::Color;
pub use semantics::*;
pub use session::*;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
pub use text::*;

pub trait SurfaceFactory: Send + Sync {
    /// Opt in to attachment across compatible reloads. Change this when the state format changes.
    fn session_version(&self) -> Option<u64> {
        None
    }
    /// Pure admission check. A successful check does not guarantee activation.
    fn validate(&self, props: &[u8]) -> Outcome<()>;
    /// Activate after commit. Report resource failures from `prepare`.
    fn mount(&self, ctx: MountContext<'_>) -> Box<dyn HostedSurface>;
}
pub trait HostedSurface {
    fn focusable(&self) -> bool {
        false
    }
    fn input(&mut self, _event: SurfaceInput<'_>) -> InputDisposition {
        InputDisposition::Unhandled
    }
    /// Override the node cursor at a content-local pixel position. During capture
    /// the position may be outside the surface. Invalidate to refresh without motion.
    fn cursor(&self, _local_px: Point) -> Option<Cursor> {
        None
    }
    fn text_client(&mut self) -> Option<&mut dyn TextClient> {
        None
    }
    fn semantics(&mut self) -> Option<&mut dyn SurfaceSemantics> {
        None
    }
    fn detach_session(&mut self) -> Option<SurfaceSession> {
        None
    }
    fn set_props(&mut self, props: &[u8]);
    fn geometry_changed(&mut self, geometry: &SurfaceGeometry);
    /// None keeps the previous frame. Revisions increase across resizes.
    fn prepare(
        &mut self,
        ctx: &mut PrepareContext<'_>,
    ) -> Result<Option<SurfaceFrame>, PrepareError>;
    /// Called when a candidate frame is rejected for exceeding a resource budget.
    /// The mount stays alive and retains its previous frame; invalidate to retry.
    fn frame_rejected(&mut self, _limit: FrameLimit) {}
    fn unmount(&mut self);
}
#[derive(Clone, Default)]
pub struct SurfaceCatalog(Arc<HashMap<String, Arc<dyn SurfaceFactory>>>);
impl SurfaceCatalog {
    pub fn register(&mut self, kind: &str, factory: impl SurfaceFactory + 'static) -> Outcome<()> {
        if kind.is_empty() || kind.len() > crate::app::effects::MAX_EVENT_DATA - 8 {
            return Err(invalid("invalid surface kind"));
        }
        Arc::make_mut(&mut self.0).insert(kind.into(), Arc::new(factory));
        Ok(())
    }
    pub(crate) fn get(&self, kind: &str) -> Option<&Arc<dyn SurfaceFactory>> {
        self.0.get(kind)
    }
}
pub struct MountContext<'a> {
    pub session: Option<SurfaceSession>,
    pub kind: &'a str,
    pub key: &'a str,
    pub props: &'a [u8],
    pub port: SurfacePort,
    pub generation: u64,
    pub window: &'a str,
    pub authority: &'a str,
}
pub const MAX_COMMANDS: usize = 16384;
pub const MAX_GLYPHS: usize = 262_144;
pub const MAX_CLIP_DEPTH: usize = 64;
pub const MAX_BYTES: usize = 64 << 20;
pub const AGGREGATE_BYTES: usize = 128 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameLimits {
    pub max_commands: usize,
    pub max_glyphs: usize,
    pub max_clip_depth: usize,
    pub max_frame_bytes: usize,
    /// Aggregate space including the current frame's share, before the per-frame cap.
    pub available_bytes: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameLimit {
    Commands,
    Glyphs,
    ClipDepth,
    FrameBytes,
    AggregateBytes,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PrepareError {
    /// Reject only this candidate frame.
    Limit(FrameLimit),
    /// Retire the mount and close its port.
    Fatal(HostError),
}
impl From<HostError> for PrepareError {
    fn from(error: HostError) -> Self {
        Self::Fatal(error)
    }
}
impl From<FrameLimit> for PrepareError {
    fn from(limit: FrameLimit) -> Self {
        Self::Limit(limit)
    }
}

pub struct PrepareContext<'a> {
    pub geometry: &'a SurfaceGeometry,
    pub generation: u64,
    pub now: Instant,
    pub text: TextService<'a>,
    pub limits: FrameLimits,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceGeometry {
    pub content_size_px: (u32, u32),
    pub scale_factor: f64,
    pub local_to_window: Affine,
    pub visible_clip: Rect,
    pub visible: bool,
    pub size_epoch: u64,
}

#[derive(Default)]
pub(crate) struct Pending {
    pub dirty: bool,
    pub deadline: Option<Instant>,
    pub visible: bool,
    pub closed: bool,
    pub senders: Vec<HostSender>,
}
#[derive(Clone)]
pub struct SurfacePort {
    pub(crate) pending: Arc<Mutex<Pending>>,
    pub(crate) wake: Wakeup,
}
impl SurfacePort {
    pub fn invalidate(&self) {
        let mut p = self.pending.lock().unwrap();
        if p.closed || p.dirty {
            return;
        }
        p.dirty = true;
        if p.visible {
            drop(p);
            self.wake.wake()
        }
    }
    pub fn request_frame_at(&self, deadline: Instant) {
        let mut p = self.pending.lock().unwrap();
        if p.closed || p.deadline.is_some_and(|d| d <= deadline) {
            return;
        }
        p.deadline = Some(deadline);
        if p.visible && !p.dirty {
            drop(p);
            self.wake.wake()
        }
    }
    pub fn emit(&self, event: Vec<u8>) -> Outcome<()> {
        let mut p = self.pending.lock().unwrap();
        if p.closed {
            return Err(HostError::NotFound);
        }
        if event.len() > crate::MailboxLimits::default().max_event_bytes {
            return Err(invalid("surface event too large"));
        }
        p.senders.retain(|s| !s.closed());
        let Some((last, others)) = p.senders.split_last() else {
            return Err(HostError::NotFound);
        };
        let full = |_| HostError::Platform("surface mailbox full or closed".into());
        for tx in others {
            tx.try_send(event.clone()).map_err(full)?;
        }
        last.try_send(event).map_err(full)
    }
    pub(crate) fn close(&self) {
        let mut p = self.pending.lock().unwrap();
        p.closed = true;
        for tx in p.senders.drain(..) {
            tx.end()
        }
    }
}
fn invalid(reason: &str) -> HostError {
    HostError::InvalidRequest(reason.into())
}
