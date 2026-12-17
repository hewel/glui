//! Development only. History contains models, not actions to replay. Stepping
//! through it must never rerun a subscription, storage write or HTTP request.
use crate::time::Duration;
use std::{collections::VecDeque, fmt::Write as _};

use anyhow::{Context, Result, ensure};
use anyrender::PaintScene;
use glui_vm::Value;
use kurbo::{Affine, Rect};
use peniko::Color;
use serde_json::json;

use super::effects::{DeferredEvent, MAX_EVENT_DATA, WindowMessage};
use super::paint::{BoxShape, list::Target as PaintTarget};
use super::{App, NodeId, Target, access};
use crate::{Modifiers, PaintList};

const HISTORY: usize = 64;
const MAX_HISTORY_BYTES: usize = 16 << 20;

struct Frame {
    model: Value,
    event: String,
    elapsed: Duration,
    dirty: usize,
    cost: usize,
}

struct Live {
    model: Value,
    scene: super::Scene,
    painter: super::paint::Painter,
    hovered: Option<NodeId>,
    focused: Option<NodeId>,
    pressed: Option<NodeId>,
}

/// Keyboard shortcuts for enabled DevTools. Bare Escape always dismisses active tools.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DevBindings {
    /// Use unmodified F6–F12.
    #[default]
    Default,
    /// Leave F6–F12 to the application.
    Disabled,
    /// Require exactly these modifiers with F6–F12.
    Modified(Modifiers),
}

#[derive(Default)]
pub struct Tools {
    enabled: bool,
    bindings: DevBindings,
    panel: bool,
    regions: bool,
    selected: Option<usize>,
    cursor: Option<usize>,
    live: Option<Box<Live>>,
    pub deferred: VecDeque<DeferredEvent>,
    pub pending_preferences: Option<super::SystemPreferences>,
    history: VecDeque<Frame>,
    bytes: usize,
    pub last_frame: Duration,
    diagnostic: bool,
    damage: Vec<NodeId>,
}

impl Tools {
    pub fn enabled(&self) -> bool {
        self.enabled
    }
    pub fn inspecting_hover(&self) -> bool {
        self.panel && self.selected.is_none()
    }
    pub fn paused(&self) -> bool {
        self.cursor.is_some()
    }
    pub fn defer(&mut self, name: &str, data: &str) -> Result<()> {
        // Menu choices and hotkeys during playback are deliberately ignored.
        // One-shot completions describe real OS state and must be delivered.
        if matches!(
            name,
            "shortcut_registered"
                | "shortcut_error"
                | "shortcut_unregistered"
                | "window_error"
                | "window_opened"
                | "displays"
        ) {
            ensure!(data.len() <= MAX_EVENT_DATA, "platform payload too large");
            self.enqueue(|| DeferredEvent::Platform(name.to_owned(), data.to_owned()))?;
        }
        Ok(())
    }
    pub(super) fn defer_window_message(&mut self, message: WindowMessage) -> Result<()> {
        message.validate()?;
        self.enqueue(|| DeferredEvent::WindowMessage(message))
    }
    fn enqueue(&mut self, event: impl FnOnce() -> DeferredEvent) -> Result<()> {
        ensure!(
            self.deferred.len() < 64,
            "too many pending desktop notifications"
        );
        self.deferred.push_back(event());
        Ok(())
    }
    pub fn inherit(&mut self, old: &Self) {
        self.enabled = old.enabled;
        self.bindings = old.bindings;
        self.panel = old.panel;
        self.regions = old.regions;
    }
}

fn named(value: &Value, names: &[String]) -> String {
    match value {
        Value::Variant(v) => names
            .get(usize::from(v.tag))
            .cloned()
            .unwrap_or_else(|| format!("#{}", v.tag)),
        _ => summary(value),
    }
}

// Never print strings from the model or event payloads: a token may be held
// outside the form (including after the password input has been unmounted).
fn summary(value: &Value) -> String {
    match value {
        Value::Int(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Float(x) => x.to_string(),
        Value::Text(s) => format!("String({} B)", s.len()),
        Value::Variant(v) => format!("#{}({})", v.tag, v.fields.len()),
        Value::BitArray(_) => "BitArray".into(),
        Value::List(_) => format!("List({})", value.list_iter().expect("list").len()),
        Value::Closure(_) => "fn".into(),
        Value::Dict(_) => "Dict".into(),
    }
}

fn cost(v: &Value, left: &mut usize, fuel: &mut usize, depth: u8) -> Option<()> {
    let depth = depth.checked_sub(1)?;
    *fuel = fuel.checked_sub(1)?;
    *left = left.checked_sub(64)?;
    match v {
        Value::Text(s) => *left = left.checked_sub(s.len())?,
        Value::List(_) => {
            for item in v.retained_list_iter().ok()? {
                cost(item, left, fuel, depth)?;
            }
        }
        Value::Variant(v) => {
            for field in &v.fields {
                cost(field, left, fuel, depth)?;
            }
        }
        // Do not pin unmeasured graphs across events.
        Value::Closure(_) | Value::Dict(_) | Value::BitArray(_) => return None,
        _ => (),
    }
    Some(())
}

impl<B: crate::app::AppBackend> App<B> {
    pub fn compiler_error(&mut self, error: anyhow::Error) {
        self.painter.set_diagnostic(Some(format!("{error:#}")));
        self.tools.diagnostic = true;
    }

    pub fn handle_error(&mut self, error: anyhow::Error) {
        self.pressed = None;
        self.vm.begin();
        let error = if self
            .scene
            .nodes
            .iter()
            .any(|n| n.attrs.a11y_private || n.attrs.mode == "password")
        {
            format!("{}: private application error", self.symbols.view)
        } else {
            format!("{error:#}")
        };
        B::report(&self.namespace, &error);
        let message: String = error.chars().take(1200).collect();
        self.painter
            .set_diagnostic(Some(format!("{message}\nEsc · 关闭错误提示")));
        self.tools.diagnostic = true;
    }

    pub fn enable_tools(&mut self) {
        self.tools.enabled = true;
        self.record("init".into(), Duration::ZERO);
    }

    /// Configure shortcuts independently of hot reload and history recording.
    pub fn set_dev_bindings(&mut self, bindings: DevBindings) {
        self.tools.bindings = bindings;
    }

    pub fn dev_bindings(&self) -> DevBindings {
        self.tools.bindings
    }

    pub fn show_damage(&self) -> bool {
        self.tools.regions
    }

    pub fn frame_elapsed(&mut self, elapsed: Duration) {
        self.tools.last_frame = elapsed;
    }

    pub fn describe_event(&self, msg: &Value, command: Option<&Value>) -> String {
        let mut name = named(msg, &self.symbols.messages);
        if let Some(effect) = command
            && !matches!(effect, Value::Variant(v) if v.tag == 0)
        {
            let _ = write!(name, " → {}", named(effect, &self.symbols.effects));
        }
        name
    }

    pub fn record(&mut self, event: String, elapsed: Duration) {
        let mut left = MAX_HISTORY_BYTES;
        let t = &mut self.tools;
        if cost(&self.model, &mut left, &mut 16384, 65).is_none() {
            t.history.clear();
            t.bytes = 0;
            left = 0;
        }
        let cost = MAX_HISTORY_BYTES - left;
        while t.history.len() >= HISTORY || t.bytes + cost > MAX_HISTORY_BYTES {
            t.bytes -= t
                .history
                .pop_front()
                .expect("history accounts for all retained bytes")
                .cost;
        }
        t.bytes += cost;
        t.history.push_back(Frame {
            model: self.model.clone(),
            event,
            elapsed,
            dirty: self.deps.dirty.len(),
            cost,
        });
        t.damage.clear();
        if t.regions {
            for slot in &self.deps.dirty {
                let (Target::Label(site)
                | Target::Fragment(site, _)
                | Target::Select(site)
                | Target::Keyed(site)
                | Target::Modifier { site, .. }) = self.targets[*slot]
                else {
                    continue;
                };
                if self.scene.scopes[site.sub].is_some()
                    && let Some(node) =
                        self.scene.nodes[self.scene.structural_span(&self.layout, site)].first()
                {
                    t.damage.push(node.id);
                }
            }
        }
    }

    pub fn rewind(&mut self, steps: usize) -> Result<()> {
        let latest = self
            .tools
            .history
            .len()
            .checked_sub(1)
            .context("no recorded history")?;
        let cursor = self.tools.cursor.unwrap_or(latest);
        let index = cursor
            .checked_sub(steps)
            .context("earlier frame not recorded")?;
        self.seek(index)
    }

    fn seek(&mut self, index: usize) -> Result<()> {
        let next = self
            .tools
            .history
            .get(index)
            .context("invalid history position")?
            .model
            .clone();
        if index + 1 == self.tools.history.len() {
            self.resume_live()?;
            return Ok(());
        }
        self.vm.begin();
        // Historical scenes have no live bindings. Keep the registry attached
        // to the saved scene; neither seek path publishes subscriptions.
        if self.tools.live.is_none() {
            self.mount(&self.template.clone(), next, super::Mount::Replay)?;
        } else {
            self.transaction(|app| {
                let (plan, _) = app.plan(&next, false, &mut ())?;
                app.publish(next, plan, &mut ());
                Ok(())
            })?;
        }
        self.tools.cursor = Some(index);
        self.sync_clock(crate::Instant::now());
        Ok(())
    }

    // Only called after the replay tree has been fully validated.
    pub fn save_live(&mut self, model: Value) {
        let profile = self.painter.profile().clone();
        self.tools.live = Some(Box::new(Live {
            model,
            scene: std::mem::take(&mut self.scene),
            painter: std::mem::take(&mut self.painter),
            hovered: self.hovered.take(),
            focused: self.focused.take(),
            pressed: self.pressed.take(),
        }));
        self.painter.set_profile(profile);
        self.painter.set_system_dark(self.theme.unwrap_or(false));
        self.painter
            .set_system_high_contrast(self.preferences.high_contrast);
        self.painter.set_system_locale(&self.preferences.locale);
    }

    pub fn resume_live(&mut self) -> Result<()> {
        if let Some(live) = self.tools.live.take() {
            self.tools.cursor = None;
            self.sync_clock(crate::Instant::now());
            self.model = live.model;
            self.scene = live.scene;
            self.scene_revision += 1;
            self.painter = live.painter;
            self.hovered = live.hovered;
            self.focused = live.focused;
            self.pressed = live.pressed;
        }
        if let Some(next) = self.tools.pending_preferences.take() {
            self.apply_preferences(&next)?;
        }
        Ok(())
    }

    /// Process an unmodified key.
    pub fn debug_key(&mut self, key: &str) -> Result<bool> {
        self.debug_chord(key, Modifiers::default())
    }

    pub(super) fn debug_chord(&mut self, key: &str, modifiers: Modifiers) -> Result<bool> {
        if key == "Escape" {
            if modifiers != Modifiers::default() {
                return Ok(false);
            }
            let diagnostic = self.tools.diagnostic;
            if diagnostic {
                self.painter.set_diagnostic(None);
                self.tools.diagnostic = false;
            }
            if self.tools.enabled && (self.tools.panel || self.tools.paused() || self.tools.regions)
            {
                self.resume_live()?;
                self.tools.panel = false;
                self.tools.regions = false;
                return Ok(true);
            }
            return Ok(diagnostic);
        }
        if !self.tools.enabled {
            return Ok(false);
        }
        let required = match self.tools.bindings {
            DevBindings::Default => Modifiers::default(),
            DevBindings::Disabled => return Ok(false),
            DevBindings::Modified(required) => required,
        };
        if modifiers != required {
            return Ok(false);
        }
        match key {
            "F12" => {
                self.tools.panel = !self.tools.panel;
                self.tools.selected = None;
                if !self.tools.panel {
                    self.resume_live()?;
                }
            }
            "F11" => B::export(self)?,
            "F10" => {
                self.tools.panel = true;
                if self
                    .tools
                    .cursor
                    .unwrap_or(self.tools.history.len().saturating_sub(1))
                    > 0
                {
                    self.rewind(1)?;
                }
            }
            "F9" => {
                if let Some(i) = self.tools.cursor {
                    self.seek(i + 1)?;
                }
            }
            "F8" => self.resume_live()?,
            "F7" => self.tools.regions = !self.tools.regions,
            "F6" => {
                let i = self.tools.selected.unwrap_or(0) + 1;
                self.tools.selected = (i < self.scene.nodes.len()).then_some(i);
                self.tools.panel = true;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn model_summary(&self) -> String {
        let Value::Variant(v) = &self.model else {
            return summary(&self.model);
        };
        let mut out = String::new();
        for (i, field) in v.fields.iter().enumerate().take(32) {
            if i > 0 {
                out.push_str("    ");
            }
            if let Some(name) = self.symbols.model_fields.get(i) {
                let _ = write!(out, "{name}: ");
            }
            out.push_str(&summary(field));
        }
        if out.is_empty() {
            summary(&self.model)
        } else {
            out
        }
    }

    fn source(&self, index: usize) -> &str {
        let site = self.scene.producer(index);
        self.targets
            .iter()
            .position(|target| match target {
                Target::Derived => false,
                Target::Click(i)
                | Target::Input(i)
                | Target::Label(i)
                | Target::Modifier { site: i, .. }
                | Target::Select(i)
                | Target::Keyed(i)
                | Target::Fragment(i, _) => *i == site,
            })
            .and_then(|slot| {
                let program = self.vm.program();
                program.functions[program.slots[slot].function as usize]
                    .locations
                    .first()
            })
            .map_or(&self.symbols.view, |(_, loc)| loc)
    }

    pub fn inspect(&self) -> serde_json::Value {
        let nodes: Vec<_> = self.scene.nodes.iter().enumerate().map(|(i, n)| {
            let rect = self.painter.bounds_for(n.id).unwrap_or_default();
            let private = access::is_private(&self.scene, n.id);
            json!({"id": n.id, "parent":n.parent.map(|p| self.scene.nodes[p].id),
                "kind":format!("{:?}",n.kind), "name":if private { "[private]" } else { &n.attrs.id },
                "role":n.attrs.role, "bounds":format!("{:.0}, {:.0}   {:.0} × {:.0}",rect.x0,rect.y0,rect.width(),rect.height()),
                "style": self.painter.describe(n.id), "source":self.source(i), "focused":self.focused == Some(n.id)})
        }).collect();
        let timeline: Vec<_> = self
            .tools
            .history
            .iter()
            .map(|frame| {
                format!(
                    "{}   ·   {} µs   ·   {} slots",
                    frame.event,
                    frame.elapsed.as_micros(),
                    frame.dirty
                )
            })
            .collect();
        json!({"format":1,"application":self.namespace,"nodes":nodes,"model":self.model_summary(),"timeline":timeline,"frame_us":self.tools.last_frame.as_micros(),"pending":!self.effects.is_idle()})
    }

    pub fn overlay(&mut self, target: &mut impl PaintScene, scale: f64) {
        self.draw_overlay(target, scale);
    }

    /// Record a complete GUI frame, including any active DevTools overlays.
    pub fn paint_list(&mut self, list: &mut PaintList, size: (u32, u32), scale: f64, active: bool) {
        self.painter.paint_list(
            &self.scene,
            list,
            size,
            scale,
            self.hovered,
            self.focused.filter(|_| active),
            self.pressed,
        );
        self.draw_overlay(list, scale);
    }

    fn draw_overlay(&mut self, target: &mut impl PaintTarget, scale: f64) {
        let t = &self.tools;
        if !t.panel && !t.regions {
            return;
        }
        let Some(root) = self.painter.bounds_for(self.scene.nodes[0].id) else {
            return;
        };
        let accent = Color::from_rgb8(22, 160, 120);
        let ink = Color::from_rgb8(236, 246, 241);
        let mut outline = |rect, color| {
            target.ring(
                Affine::IDENTITY,
                BoxShape::rect(rect),
                2.0 * scale,
                color,
                -scale,
            );
        };
        if t.regions {
            for &id in &t.damage {
                if let Some(rect) = self.painter.visible_rect(id) {
                    outline(rect, Color::from_rgb8(240, 151, 47));
                }
            }
        }
        if !t.panel {
            return;
        }
        let index = t
            .selected
            .filter(|&i| i < self.scene.nodes.len())
            .or_else(|| {
                self.hovered
                    .and_then(|id| self.scene.index.get(&id).copied())
            })
            .unwrap_or(0);
        let node = &self.scene.nodes[index];
        let rect = self.painter.bounds_for(node.id).unwrap_or_default();
        outline(rect, accent);
        let height = (root.height() * 0.48).min(236.0 * scale);
        let top = if rect.y0 >= root.y1 - height {
            0.0
        } else {
            root.y1 - height
        };
        let panel = Rect::new(0.0, top, root.x1, top + height);
        target.rect(Affine::IDENTITY, panel, Color::from_rgba8(17, 37, 34, 250));
        let cursor = t.cursor.unwrap_or(t.history.len() - 1);
        let frame = &t.history[cursor];
        let name = if access::is_private(&self.scene, node.id) {
            "[private]"
        } else {
            node.attrs.id.as_str()
        };
        let mut text = format!(
            "{}  {}/{}   {}  ·  {} µs   ·  {:.2} ms/frame\n#{:02}  {:?} {}   {:.0}, {:.0}   {:.0} × {:.0}    {}\n",
            if t.paused() { "回放" } else { "实时" },
            cursor + 1,
            t.history.len(),
            frame.event,
            frame.elapsed.as_micros(),
            t.last_frame.as_secs_f64() * 1000.0,
            node.id,
            node.kind,
            name,
            rect.x0,
            rect.y0,
            rect.width(),
            rect.height(),
            self.source(index)
        );
        text.push_str("F10 上一步  F9 下一步  F8 实时  F6 节点  F7 重绘\n");
        text.push_str(&self.painter.describe(node.id));
        text.push_str("\nModel   ");
        text.push_str(&self.model_summary());
        let inset = 12.0 * scale;
        if panel.width() > 2.0 * inset && height > 2.0 * inset {
            self.painter
                .debug_text(target, &text, panel.inset(-inset), scale, ink);
        }
    }
}
