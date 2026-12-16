//! Trace scheduler decisions, never application values. Only the window key and
//! descriptors built from static target kinds and site indices cross the sink.

use glui_vm::{Value, Vm};
use serde::Serialize;

use super::{App, Change, REUSE_WORK, Scene, Stage, profile::StageCounters};

#[derive(Default, Serialize)]
pub struct Turn {
    pub whole_model_changed: bool,
    pub whole_model_conservative: bool,
    pub changed_fields: Vec<u16>,
    pub conservative_fields: Vec<u16>,
    pub scheduled_slots: Vec<usize>,
    pub executed_slots: Vec<usize>,
    pub row_slots_executed: usize,
    pub scheduled_derived: Vec<usize>,
    pub selectors_evaluated: Vec<usize>,
    pub branch_switches: usize,
    pub derived_equal_cutoffs: usize,
    pub derived_comparison_unknown: usize,
    changed_targets: Vec<String>,
    fragment_nodes: usize,
    rows_created: u64,
    rows_reused: u64,
    rows_removed: u64,
    slot_eval_us: u64,
    fragment_us: u64,
    pub commit_us: u64,
}

// Specialize the ordinary update path on a zero-sized observer: no per-slot
// dispatch, snapshots, timers or trace storage when tracing is off.
pub trait Observer {
    fn turn(&mut self) -> Option<&mut Turn>;
}

impl Observer for () {
    fn turn(&mut self) -> Option<&mut Turn> {
        None
    }
}

impl Observer for Turn {
    fn turn(&mut self) -> Option<&mut Turn> {
        Some(self)
    }
}

pub(super) fn binding_changed(vm: &mut Vm, old: Option<&Value>, new: Option<&Value>) -> bool {
    match (old, new) {
        (Some(a), Some(b)) => vm.same_for_inspection(a, b, REUSE_WORK) != Some(true),
        (None, None) => false,
        _ => true,
    }
}

impl Turn {
    pub(super) fn measure(&mut self, before: &StageCounters, after: &StageCounters) {
        self.rows_created = after.rows_created - before.rows_created;
        self.rows_reused = after.rows_reused - before.rows_reused;
        self.rows_removed = after.rows_removed - before.rows_removed;
        let elapsed = |stage| after.elapsed_since(before, stage);
        self.slot_eval_us = elapsed(Stage::SlotEval).as_micros() as u64;
        // Trace reports inclusive fragment time even when frame profiling splits it.
        self.fragment_us =
            (elapsed(Stage::Fragment) + elapsed(Stage::RowEval) + elapsed(Stage::StyleDecode))
                .as_micros() as u64;
    }

    pub(super) fn observe_change(&mut self, change: &Change, scene: &Scene, vm: &mut Vm) {
        let node = |site| &scene.nodes[scene.start(site)];
        let (kind, site, changed) = match change {
            Change::Label(i, value) => ("Label", i, value.text().unwrap() != node(*i).text),
            Change::Click(i, value) => (
                "Click",
                i,
                binding_changed(vm, node(*i).click.as_ref(), Some(value)),
            ),
            Change::Input(i, value) => (
                "Input",
                i,
                binding_changed(vm, node(*i).input.as_ref(), Some(value)),
            ),
            Change::Element(i, next) => {
                let old = node(*i);
                let changed = old.text != next.text
                    || old.style != next.style
                    || old.attrs != next.attrs
                    || binding_changed(
                        vm,
                        old.attrs.lifecycle().and_then(|l| l.on_complete.as_ref()),
                        next.attrs.lifecycle().and_then(|l| l.on_complete.as_ref()),
                    )
                    || binding_changed(vm, old.click.as_ref(), next.click.as_ref())
                    || binding_changed(vm, old.input.as_ref(), next.input.as_ref())
                    || old
                        .attrs
                        .handlers
                        .iter()
                        .zip(&next.attrs.handlers)
                        .any(|(a, b)| binding_changed(vm, Some(&a.callback), Some(&b.callback)));
                ("Element", i, changed)
            }
            Change::Branch(i, ..) => ("Branch", i, true),
            Change::Fragment(i, tree) => {
                self.fragment_nodes += tree.placed.len();
                ("Fragment", i, tree.changed(*i, scene, vm))
            }
        };
        if changed {
            self.changed_targets.push(if site.sub == 0 {
                format!("{kind}@{}", site.site)
            } else {
                format!("{kind}@{}:{}", site.sub, site.site)
            });
        }
    }
}

pub trait TraceSink {
    fn window(&self, key: &str) -> Box<dyn TraceSink>;
    fn commit_startup(&mut self);
    fn record(&mut self, data: Turn, startup: bool);
}
impl<B: crate::app::AppBackend> App<B> {
    pub(super) fn traced_update(&mut self, msg: Value) -> anyhow::Result<()> {
        let mut data = Turn::default();
        self.update_inner(msg, &mut data)?;
        self.slot_trace
            .as_mut()
            .unwrap()
            .record(data, self.startup.is_some());
        Ok(())
    }
}
