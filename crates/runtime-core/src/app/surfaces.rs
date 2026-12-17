use super::{
    App, AppBackend, Change, Node, NodeId, Scene, budget::Budget, effects::MAX_EVENT_DATA,
};
use crate::{DeliveryPolicy, HostError, HostStream, Instant, MailboxBudget, Wakeup, surface::*};
use anyhow::{Context, Result, ensure};
use glui_vm::Value;
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
};

mod interaction;
pub struct SurfaceDescriptor {
    kind: Rc<str>,
    key: Rc<str>,
    props: Vec<u8>,
    pub(super) frame: RefCell<Option<Accepted>>,
    pub(super) focusable: Cell<bool>,
}
impl PartialEq for SurfaceDescriptor {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind && self.key == other.key && self.props == other.props
    }
}
impl SurfaceDescriptor {
    pub(super) fn decode(args: &[Value], budget: &mut Budget) -> Result<Rc<Self>> {
        let [kind, key, Value::BitArray(bits)] = args else {
            anyhow::bail!("expected surface kind, key and BitArray")
        };
        let (kind, key) = (kind.text()?, key.text()?);
        ensure!(
            !kind.is_empty() && kind.len() <= MAX_EVENT_DATA - 8 && key.len() <= MAX_EVENT_DATA,
            "invalid surface identity"
        );
        budget.charge_bytes(kind.len() + key.len() + bits.len() / 8)?;
        let props = bits
            .to_bytes_bounded(glui_vm::JSON_BYTE_LIMIT)
            .context("expected bounded whole bytes for surface props")?;
        Ok(Rc::new(Self {
            kind: kind.into(),
            key: key.into(),
            props,
            frame: Default::default(),
            focusable: Cell::default(),
        }))
    }
    pub(super) fn bytes(&self) -> usize {
        self.kind.len() + self.key.len() + self.props.capacity()
    }
}
#[derive(Clone, PartialEq, Eq, Hash)]
struct SurfaceIdentity {
    authority: Rc<str>,
    window: Rc<str>,
    kind: Rc<str>,
    key: Rc<str>,
}
impl SurfaceIdentity {
    fn session(&self, version: u64) -> SessionIdentity {
        SessionIdentity {
            authority: self.authority.clone(),
            window: self.window.clone(),
            kind: self.kind.clone(),
            key: self.key.clone(),
            version,
        }
    }
}
#[derive(Default)]
struct Interaction {
    focused: bool,
    capture: Option<SurfacePointer>,
    hover: Option<SurfacePointer>,
    composing: bool,
}
struct Mount {
    token: MountToken,
    version: Option<u64>,
    interaction: Interaction,
    node: NodeId,
    descriptor: Rc<SurfaceDescriptor>,
    port: SurfacePort,
    instance: Option<RefCell<Box<dyn HostedSurface>>>,
    geometry: Option<SurfaceGeometry>,
    revision: Option<u64>,
    failure: Option<HostError>,
    last_rejection: Option<FrameLimit>,
}
impl Mount {
    fn cancel_pointer(&mut self) {
        if let Some(mut p) = self.interaction.capture.take() {
            p.action = PointerAction::Cancel;
            p.button = None;
            p.buttons = 0;
            self.instance
                .as_mut()
                .unwrap()
                .get_mut()
                .input(SurfaceInput::Pointer(p));
        }
    }
    fn blur(&mut self) {
        if self.interaction.composing {
            self.interaction.composing = false;
            if let Some(c) = self.instance.as_mut().unwrap().get_mut().text_client() {
                c.cancel_composition();
            }
        }
        if std::mem::take(&mut self.interaction.focused) {
            self.instance
                .as_mut()
                .unwrap()
                .get_mut()
                .input(SurfaceInput::Focus(false));
        }
    }
    fn retire(&mut self) {
        self.cancel_pointer();
        self.blur();
        self.descriptor.focusable.set(false);
        self.port.close();
    }
    fn install(&mut self, frame: Accepted) -> bool {
        if frame.generation != self.token.0
            || !self.geometry.is_some_and(|g| g.size_epoch == frame.epoch)
        {
            return false;
        }
        self.revision = Some(frame.revision);
        self.last_rejection = None;
        self.descriptor.frame.replace(Some(frame));
        true
    }
}
impl Drop for Mount {
    fn drop(&mut self) {
        self.retire();
        self.descriptor.frame.take();
        if let Some(instance) = &mut self.instance {
            instance.get_mut().unmount()
        }
    }
}
#[derive(Default)]
pub(super) struct SurfaceRegistry {
    authority: Rc<str>,
    window: Rc<str>,
    catalog: SurfaceCatalog,
    wake: Wakeup,
    budget: MailboxBudget,
    mounts: HashMap<SurfaceIdentity, Mount>,
    font_epoch: u64,
    sessions: HashMap<SessionIdentity, SurfaceSession>,
    occluded: bool,
}
#[derive(Default)]
struct SurfacePlan {
    retain: HashSet<SurfaceIdentity>,
    update: Vec<SurfaceIdentity>,
    create: Vec<SurfaceIdentity>,
    remove: Vec<SurfaceIdentity>,
}
#[derive(Debug)]
pub struct SurfaceStatus {
    pub generation: u64,
    pub revision: Option<u64>,
    pub visible: bool,
    pub size_epoch: u64,
    pub failure: Option<HostError>,
    /// Last budget rejection, cleared on acceptance or fatal failure.
    pub last_rejection: Option<FrameLimit>,
}

impl SurfaceRegistry {
    pub(super) fn configure(
        &mut self,
        authority: &str,
        window: &str,
        catalog: SurfaceCatalog,
        wake: Wakeup,
    ) {
        self.authority = authority.into();
        self.window = window.into();
        self.catalog = catalog;
        self.wake = wake;
    }
    pub(super) fn retain_allowed(&mut self, allows: impl Fn(&str) -> bool) {
        self.mounts.retain(|id, _| allows(&id.kind))
    }
    fn identity(&self, d: &SurfaceDescriptor) -> SurfaceIdentity {
        SurfaceIdentity {
            authority: self.authority.clone(),
            window: self.window.clone(),
            kind: d.kind.clone(),
            key: d.key.clone(),
        }
    }
    fn find(&self, kind: &str, key: &str) -> Option<&Mount> {
        self.mounts
            .iter()
            .find_map(|(id, m)| (&*id.kind == kind && &*id.key == key).then_some(m))
    }
    pub(super) fn route(
        &self,
        kind: &str,
        key: &str,
        previous: Option<u64>,
    ) -> Option<(u64, Option<HostStream>)> {
        let mount = self.find(kind, key)?;
        let mut p = mount.port.pending.lock().unwrap();
        if mount.failure.is_some() || p.closed {
            return None;
        }
        let generation = mount.token.0;
        if Some(generation) == previous {
            return Some((generation, None));
        }
        let (tx, rx) = HostStream::channel(
            Default::default(),
            DeliveryPolicy::Ordered,
            self.budget.clone(),
            self.wake.clone(),
            None,
        )
        .expect("valid default mailbox");
        p.senders.retain(|s| !s.closed());
        p.senders.push(tx);
        Some((generation, Some(rx)))
    }
    pub(super) fn deadline(&self) -> Option<Instant> {
        self.mounts
            .values()
            .filter_map(|m| {
                let p = m.port.pending.lock().unwrap();
                if !p.visible || p.closed || p.dirty {
                    None
                } else {
                    p.deadline
                }
            })
            .min()
    }
}
#[test]
fn stale_frames_cannot_replace_current_pixels() -> Result<()> {
    use super::input::surface_fixture::{Probe, surface_package};
    let probe = Probe::default();
    let mut session = crate::Session::stage_with_surfaces(
        surface_package(),
        crate::Viewport {
            size: (128, 128),
            scale: 1.,
        },
        probe.catalog(),
    )?;
    session.activate()?;
    session.prepare_frame()?;
    let mut registry = SurfaceRegistry::default();
    let descriptor = SurfaceDescriptor::decode(
        &[
            Value::string("panel"),
            Value::string("k"),
            Value::bit_array(vec![]),
        ],
        &mut Budget::new(0, 0)?,
    )?;
    let token = MountToken(2);
    let mut mount = Mount {
        node: 1,
        descriptor,
        token,
        interaction: Interaction::default(),
        version: None,
        port: SurfacePort {
            pending: Default::default(),
            wake: Default::default(),
        },
        instance: None,
        geometry: probe.0.lock().unwrap().geometry.last().copied(),
        revision: None,
        failure: None,
        last_rejection: None,
    };
    let frame = |generation, epoch| {
        SurfaceFrame::Draw(SurfaceDraw::builder(1).finish().unwrap())
            .accept(generation, epoch, (48, 48), None, 1024)
            .unwrap()
    };
    assert!(!mount.install(frame(1, 1)));
    assert!(!mount.install(frame(2, 0)));
    assert!(mount.install(frame(2, 1)));
    let mut attrs = super::events::Attributes::default();
    attrs.set_surface(mount.descriptor.clone());
    let mut changed = super::events::Attributes::default();
    changed.set_surface(SurfaceDescriptor::decode(
        &[
            Value::string("panel"),
            Value::string("k"),
            Value::bit_array(vec![1]),
        ],
        &mut Budget::new(0, 0)?,
    )?);
    assert!(attrs != changed && attrs.content_changed(&changed));
    let id = registry.identity(&mount.descriptor);
    let port = mount.port.clone();
    assert!(matches!(
        port.emit(vec![0; crate::MailboxLimits::default().max_event_bytes + 1]),
        Err(HostError::InvalidRequest(_))
    ));
    registry.mounts.insert(id.clone(), mount);
    let _stream = registry.route("panel", "k", None).unwrap();
    registry.mounts.get_mut(&id).unwrap().failure = Some(HostError::NotFound);
    assert!(registry.route("panel", "k", Some(2)).is_none());
    registry.mounts.get_mut(&id).unwrap().failure = None;
    port.close();
    assert!(registry.route("panel", "k", None).is_none());
    assert!(matches!(port.emit(vec![]), Err(HostError::NotFound)));
    Ok(())
}
impl<B: AppBackend> App<B> {
    // Incoming ranges are disjoint and in source order. Exclude each outgoing
    // range before considering either newly placed or retained keyed children.
    pub(super) fn preflight_surfaces<'a>(
        &self,
        scene: &'a Scene,
        changes: &'a [Change],
    ) -> Result<()> {
        let registry = &self.effects.surfaces;
        let mut seen = HashSet::new();
        let mut admit = |node: &'a Node| -> Result<()> {
            let Some(d) = node.attrs.surface() else {
                return Ok(());
            };
            ensure!(
                seen.insert((&d.kind, &d.key)),
                "duplicate surface {}:{}",
                d.kind,
                d.key
            );
            ensure!(
                self.effects.allows_surface(&d.kind),
                "surface permission denied: {}",
                d.kind
            );
            let factory = registry
                .catalog
                .get(&d.kind)
                .with_context(|| format!("unknown surface kind: {}", d.kind))?;
            if !registry
                .mounts
                .get(&registry.identity(d))
                .is_some_and(|m| m.descriptor.props == d.props)
            {
                factory
                    .validate(&d.props)
                    .map_err(|e| anyhow::anyhow!("invalid surface {} props: {e:?}", d.kind))?;
            }
            Ok(())
        };
        let mut old = scene.surface_indices.iter().copied().peekable();
        for change in changes {
            let (site, tree) = match change {
                Change::Fragment(site, tree) | Change::Branch(site, _, tree) => (*site, tree),
                _ => continue,
            };
            let range = scene.structural_span(&self.layout, site);
            while let Some(i) = old.next_if(|&i| i < range.end) {
                if i < range.start {
                    admit(&scene.nodes[i])?
                }
            }
            for n in &tree.placed {
                admit(n)?
            }
            if !scene.surface_indices.is_empty() {
                for n in tree.retained_nodes(scene) {
                    admit(n)?
                }
            }
        }
        for i in old {
            admit(&scene.nodes[i])?
        }
        Ok(())
    }
    pub(super) fn activate_surfaces(&mut self) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let registry = &mut self.effects.surfaces;
        if registry.mounts.is_empty() && self.scene.surface_indices.is_empty() {
            return;
        }
        let mut plan = SurfacePlan::default();
        // Bind only after publication: an ancestor id change can renumber even
        // retained descendants, without changing any surface identity.
        for &i in &self.scene.surface_indices {
            let node = &self.scene.nodes[i];
            let d = node.attrs.surface().unwrap();
            let id = registry.identity(d);
            if let Some(m) = registry.mounts.get_mut(&id) {
                m.node = node.id;
                if !Rc::ptr_eq(&m.descriptor, d) {
                    if m.failure.is_none() && m.descriptor.props != d.props {
                        plan.update.push(id.clone())
                    }
                    d.frame.replace(m.descriptor.frame.take());
                    d.focusable.set(m.descriptor.focusable.get());
                    m.descriptor = d.clone();
                }
            } else {
                let generation = NEXT
                    .try_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
                    .expect("surface generation exhausted");
                let mount = Mount {
                    token: MountToken(generation),
                    version: registry.catalog.get(&id.kind).unwrap().session_version(),
                    interaction: Interaction::default(),
                    node: node.id,
                    descriptor: d.clone(),
                    port: SurfacePort {
                        pending: Default::default(),
                        wake: registry.wake.clone(),
                    },
                    instance: None,
                    geometry: None,
                    revision: None,
                    failure: None,
                    last_rejection: None,
                };
                registry.mounts.insert(id.clone(), mount);
                plan.create.push(id.clone());
            }
            plan.retain.insert(id);
        }
        plan.remove.extend(
            registry
                .mounts
                .keys()
                .filter(|id| !plan.retain.contains(id))
                .cloned(),
        );
        for id in plan.remove {
            registry.mounts.remove(&id);
        }
        self.effects.subscriptions.bind_surfaces(registry);
        for id in plan.update {
            let m = registry.mounts.get_mut(&id).unwrap();
            let instance = m.instance.as_mut().unwrap().get_mut();
            instance.set_props(&m.descriptor.props);
            m.descriptor.focusable.set(instance.focusable());
            m.port.invalidate();
        }
        for id in plan.create {
            let m = registry.mounts.get_mut(&id).unwrap();
            let instance = registry.catalog.get(&id.kind).unwrap().mount(MountContext {
                session: m
                    .version
                    .and_then(|v| registry.sessions.remove(&id.session(v))),
                authority: &id.authority,
                window: &id.window,
                kind: &id.kind,
                key: &id.key,
                props: &m.descriptor.props,
                port: m.port.clone(),
                generation: m.token.0,
            });
            m.descriptor.focusable.set(instance.focusable());
            m.instance = Some(RefCell::new(instance));
        }
        registry.sessions.clear();
    }
    /// The candidate owns no live visuals until every admission check succeeds.
    pub(crate) fn preflight_replacement(&mut self, old: &mut Self, compatible: bool) -> Result<()> {
        let registry = &self.effects.surfaces;
        let mut attachments = Vec::new();
        if compatible {
            for &index in &self.scene.surface_indices {
                let d = self.scene.nodes[index].attrs.surface().unwrap();
                let id = registry.identity(d);
                if let Some(m) = old.effects.surfaces.mounts.get(&id)
                    && m.failure.is_none()
                    && let Some(v) = m.version
                    && registry
                        .catalog
                        .get(&id.kind)
                        .and_then(|f| f.session_version())
                        == Some(v)
                {
                    attachments.push((id, v));
                }
            }
        }
        self.preflight_startup()?;
        let registry = &mut self.effects.surfaces;
        let outgoing = &mut old.effects.surfaces.mounts;
        for m in outgoing.values_mut() {
            m.retire();
        }
        for (id, version) in attachments {
            let m = outgoing.get_mut(&id).unwrap();
            if let Some(data) = m.instance.as_mut().unwrap().get_mut().detach_session() {
                registry.sessions.insert(id.session(version), data);
            }
        }
        outgoing.clear();
        Ok(())
    }
    pub fn surface_status(&self, kind: &str, key: &str) -> Option<SurfaceStatus> {
        let m = self.effects.surfaces.find(kind, key)?;
        Some(SurfaceStatus {
            generation: m.token.0,
            revision: m.descriptor.frame.borrow().as_ref().map(|f| f.revision),
            visible: m.geometry.is_some_and(|g| g.visible),
            size_epoch: m.geometry.map_or(0, |g| g.size_epoch),
            failure: m.failure.clone(),
            last_rejection: m.last_rejection,
        })
    }
    pub fn surface_due(&self, now: Instant) -> bool {
        !self.tools.paused()
            && self.effects.surfaces.mounts.values().any(|m| {
                let p = m.port.pending.lock().unwrap();
                p.visible && !p.closed && (p.dirty || p.deadline.is_some_and(|at| at <= now))
            })
    }
    pub fn drain_surface_wakes(&self, now: Instant) -> bool {
        if self.tools.paused() {
            return false;
        }
        let mut dirty = false;
        for m in self.effects.surfaces.mounts.values() {
            let mut p = m.port.pending.lock().unwrap();
            if p.visible && !p.closed {
                if p.deadline.take_if(|at| *at <= now).is_some() {
                    p.dirty = true
                }
                dirty |= p.dirty;
            }
        }
        dirty
    }
    pub fn set_occluded(&mut self, hidden: bool) {
        self.effects.surfaces.occluded = hidden;
        if hidden {
            self.reconcile_surfaces(false);
            self.prepare_surfaces(Instant::now())
        }
    }
    pub fn prepare_surfaces(&mut self, now: Instant) {
        if self.tools.paused() {
            return;
        }
        let registry = &mut self.effects.surfaces;
        if registry.mounts.is_empty() {
            return;
        }
        let epoch = self.painter.font_epoch();
        let fonts_changed = registry.font_epoch != epoch;
        registry.font_epoch = epoch;
        let mut used: usize = registry
            .mounts
            .values()
            .map(|m| m.descriptor.frame.borrow().as_ref().map_or(0, |f| f.bytes))
            .sum();
        for m in registry.mounts.values_mut() {
            if m.failure.is_some() {
                continue;
            }
            let Some(mut g) = self.painter.surface_geometry(m.node, registry.occluded) else {
                continue;
            };
            let old = m.geometry;
            let resize = old.is_none_or(|o| {
                o.content_size_px != g.content_size_px || o.scale_factor != g.scale_factor
            });
            g.size_epoch = old.map_or(0, |o| o.size_epoch) + u64::from(resize);
            if resize && let Some(f) = m.descriptor.frame.take() {
                used -= f.bytes
            }
            let instance = m.instance.as_mut().unwrap().get_mut();
            if old != Some(g) {
                m.geometry = Some(g);
                instance.geometry_changed(&g);
            }
            {
                let mut p = m.port.pending.lock().unwrap();
                let resume = !p.visible && g.visible;
                p.visible = g.visible;
                if !g.visible {
                    continue;
                }
                let timed = p.deadline.take_if(|d| *d <= now).is_some();
                if !resize && !resume && !timed && !p.dirty && !fonts_changed {
                    continue;
                }
                p.dirty = false;
            }
            let generation = m.token.0;
            let previous = m.descriptor.frame.borrow().as_ref().map_or(0, |f| f.bytes);
            let available_bytes = AGGREGATE_BYTES.saturating_sub(used.saturating_sub(previous));
            let mut ctx = PrepareContext {
                limits: FrameLimits {
                    max_commands: MAX_COMMANDS,
                    max_glyphs: MAX_GLYPHS,
                    max_clip_depth: MAX_CLIP_DEPTH,
                    max_frame_bytes: MAX_BYTES,
                    available_bytes,
                },
                geometry: &g,
                generation,
                now,
                text: self.painter.surface_text(g.scale_factor as f32),
            };
            let result = instance.prepare(&mut ctx).and_then(|f| {
                f.map(|f| {
                    f.accept(
                        generation,
                        g.size_epoch,
                        g.content_size_px,
                        m.revision,
                        available_bytes,
                    )
                })
                .transpose()
            });
            match result {
                Ok(Some(f)) => {
                    let bytes = f.bytes;
                    if m.install(f) {
                        used = used - previous + bytes
                    }
                }
                Ok(None) => (),
                Err(PrepareError::Limit(limit)) => {
                    m.last_rejection = Some(limit);
                    instance.frame_rejected(limit);
                }
                Err(PrepareError::Fatal(e)) => {
                    m.last_rejection = None;
                    m.failure = Some(e);
                    m.retire();
                }
            }
        }
    }
}
