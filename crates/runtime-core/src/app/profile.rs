//! Per-window, UI-thread-only attribution. A nested scope pauses its caller,
//! including when input or scene recording re-enters layout. No clock reads,
//! storage allocation or reference counting for a disabled profile.
use crate::time::{Duration, Instant};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Update,
    SlotEval,
    RowEval,
    StyleDecode,
    Fragment,
    SceneCommit,
    Layout,
    TreeSync,
    TreeTeardown,
    Refresh,
    Style,
    TextBuild,
    Taffy,
    TextMeasure,
    Geometry,
    Visibility,
    TextFit,
    PaintPrep,
    SceneEncode,
    Acquire,
    RenderSubmit,
    PresentReturn,
    CpuPresent,
}
use Stage::*;

#[derive(Default, Clone, Copy)]
pub struct StageCounters {
    times: [Duration; CpuPresent as usize + 1],
    pub animation_tracks_started: u64,
    pub animation_tracks_cancelled: u64,
    pub animation_tracks_sampled: u64,
    pub animation_pending: u64,
    pub animation_completed: u64,
    pub animation_settle_passes: u64,
    pub presentation_paint_updates: u64,
    pub presentation_geometry_updates: u64,
    pub animation_deadline_wakes: u64,
    pub rows_created: u64,
    pub rows_reused: u64,
    pub rows_removed: u64,
    pub nodes_created: u64,
    pub nodes_removed: u64,
    pub styles_decoded: u64,
    pub styles_intern_hits: u64,
    pub nodes_styled: u64,
    pub nodes_style_changed: u64,
    pub text_shaped: u64,
    pub text_cache_hits: u64,
    pub text_measured: u64,
    pub text_fitted: u64,
    pub text_ellipsized: u64,
    pub in_place: u64,
    pub full_replace: u64,
    pub retained_tail: u64,
    pub pure_reorder: u64,
    pub mixed_structural: u64,
    pub reorder_with_placed_shell: u64,
    pub max_old_len: u64,
    pub max_new_len: u64,
    pub max_retained_ranges: u64,
    pub placed_nodes: u64,
    pub retained_nodes: u64,
    pub commit_scratch_bytes: u64,

    // Latest sync for coherent before/after identities. Peaks span the
    // sample; rebuilds, child edges and writes accumulate like other work.
    pub sync_live_before: u64,
    pub sync_removed: u64,
    pub sync_reused: u64,
    pub sync_inserted: u64,
    pub sync_peak_union: u64,
    pub sync_peak_live: u64,
    pub sync_cap_before: u64,
    pub sync_cap_after_remove: u64,
    pub sync_cap_after_insert: u64,
    pub sync_taffy_len: u64,
    pub sync_taffy_rebuilt: u64,
    pub children_detached: u64,
    pub children_attached: u64,
    pub styles_written: u64,
    pub explicit_dirty_marks: u64,

    pub taffy_solves: u64,
    pub unrounded_writes: u64,
    pub changed_layouts: u64,
    pub rounded_nodes: u64,
    pub geometry_visits: u64,
    pub anchor_second_passes: u64,
    pub refresh_visits: u64,
    pub style_cache_hits: u64,
    pub style_cache_misses: u64,
    pub style_cache_bypasses: u64,
    pub style_cache_saturated: u64,
    pub text_detachments: u64,
    pub text_intrinsic_probes: u64,
    pub text_expensive_measures: u64,
    pub text_ellipsis_created: u64,
}

impl StageCounters {
    pub fn elapsed_since(&self, before: &Self, stage: Stage) -> Duration {
        self.times[stage as usize] - before.times[stage as usize]
    }

    pub fn us(&self, stage: Stage) -> u64 {
        // Each family occupies a contiguous range of exclusive clocks.
        // Round only once, after adding the caller's own glue time.
        let last = match stage {
            Update => SceneCommit,
            Layout => PaintPrep,
            _ => stage,
        };
        self.times[stage as usize..=last as usize]
            .iter()
            .sum::<Duration>()
            .as_micros() as u64
    }
}

#[derive(Default)]
struct State {
    running: Option<(Stage, Instant)>,
    counters: StageCounters,
    losses: u64,
    fallbacks: u64,
}

impl State {
    fn switch(&mut self, next: Option<Stage>) -> Option<Stage> {
        let now = Instant::now();
        let previous = std::mem::replace(&mut self.running, next.map(|stage| (stage, now)));
        previous.map(|(stage, start)| {
            self.counters.times[stage as usize] += now - start;
            stage
        })
    }
}

#[derive(Default, Clone)]
pub struct FrameProfile(Option<Rc<RefCell<State>>>);

pub struct Scope {
    state: Rc<RefCell<State>>,
    previous: Option<Stage>,
}

impl Drop for Scope {
    fn drop(&mut self) {
        self.state.borrow_mut().switch(self.previous);
    }
}

impl FrameProfile {
    pub fn enabled() -> Self {
        Self(Some(Rc::default()))
    }

    pub fn is_enabled(&self) -> bool {
        self.0.is_some()
    }

    #[inline]
    pub fn enter(&self, stage: Stage) -> Option<Scope> {
        let state = self.0.as_ref()?;
        let mut current = state.borrow_mut();
        if current.running.is_some_and(|(active, _)| active == stage) {
            return None;
        }
        Some(Scope {
            state: state.clone(),
            previous: current.switch(Some(stage)),
        })
    }

    #[inline]
    pub fn count(&self, f: impl FnOnce(&mut StageCounters)) {
        if let Some(state) = &self.0 {
            f(&mut state.borrow_mut().counters);
        }
    }

    // A trace can share live frame counters but must never reset them.
    pub fn snapshot_or_enable(&mut self) -> StageCounters {
        self.0.get_or_insert_with(Rc::default).borrow().counters
    }

    pub fn take(&self) -> StageCounters {
        let mut state = self.0.as_ref().unwrap().borrow_mut();
        debug_assert!(state.running.is_none());
        std::mem::take(&mut state.counters)
    }

    pub fn device_lost(&self) {
        if let Some(state) = &self.0 {
            state.borrow_mut().losses += 1;
        }
    }

    pub fn cpu_fallback(&self) {
        if let Some(state) = &self.0 {
            state.borrow_mut().fallbacks += 1;
        }
    }

    pub fn take_faults(&self) -> (u64, u64) {
        let mut state = self.0.as_ref().unwrap().borrow_mut();
        (
            std::mem::take(&mut state.losses),
            std::mem::take(&mut state.fallbacks),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_scopes_pause_and_resume_their_callers() {
        let profile = FrameProfile::enabled();
        let start = Instant::now();
        let update = profile.enter(Update);
        let fragment = profile.enter(Fragment);
        let decode = profile.enter(StyleDecode);
        drop(decode);
        let state = profile.0.as_ref().unwrap();
        let paused = state.borrow().counters;
        assert!(matches!(state.borrow().running, Some((Fragment, _))));
        drop(fragment);
        assert!(matches!(state.borrow().running, Some((Update, _))));
        let layout = profile.enter(Layout);
        let solver = profile.enter(Taffy);
        let measure = profile.enter(TextMeasure);
        drop(measure);
        assert!(matches!(state.borrow().running, Some((Taffy, _))));
        drop(solver);
        drop(layout);
        drop(update);
        let frame = profile.take();
        assert_eq!(frame.elapsed_since(&paused, StyleDecode), Duration::ZERO);
        assert!(frame.times.iter().sum::<Duration>() <= start.elapsed());
    }

    #[test]
    fn inclusive_totals_sum_exclusive_clocks_before_rounding() {
        let mut frame = StageCounters::default();
        for (i, time) in frame.times.iter_mut().enumerate() {
            *time = Duration::from_nanos((i as u64 + 1) * 1250);
        }
        for family in [
            &[
                Update,
                SlotEval,
                RowEval,
                StyleDecode,
                Fragment,
                SceneCommit,
            ][..],
            &[
                Layout,
                TreeSync,
                TreeTeardown,
                Refresh,
                Style,
                TextBuild,
                Taffy,
                TextMeasure,
                Geometry,
                Visibility,
                TextFit,
                PaintPrep,
            ],
        ] {
            let total: Duration = family.iter().map(|&s| frame.times[s as usize]).sum();
            assert_eq!(frame.us(family[0]), total.as_micros() as u64);
            for &leaf in &family[1..] {
                assert_eq!(
                    frame.us(leaf),
                    frame.times[leaf as usize].as_micros() as u64
                );
            }
        }
    }
}
