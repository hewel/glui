//! Per-window, UI-thread-only attribution. A nested scope pauses its caller,
//! including when input or scene recording re-enters layout. No clock reads,
//! storage allocation or reference counting for a disabled profile.
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Stage {
    Update,
    SlotEval,
    RowEval,
    Fragment,
    SceneCommit,
    Layout,
    Style,
    Taffy,
    Geometry,
    SceneEncode,
    Acquire,
    RenderSubmit,
    PresentReturn,
    CpuPresent,
}
use Stage::*;

#[derive(Default, Clone, Copy)]
pub(super) struct StageCounters {
    times: [Duration; CpuPresent as usize + 1],
    pub rows_created: u64,
    pub rows_reused: u64,
    pub rows_removed: u64,
    pub nodes_styled: u64,
    pub nodes_style_changed: u64,
    pub text_shaped: u64,
}

impl StageCounters {
    pub fn elapsed_since(&self, before: &Self, stage: Stage) -> Duration {
        self.times[stage as usize] - before.times[stage as usize]
    }

    pub fn us(&self, stage: Stage) -> u64 {
        let time = |s: Stage| self.times[s as usize];
        let nested = match stage {
            Update => time(SlotEval) + time(RowEval) + time(Fragment) + time(SceneCommit),
            Layout => time(Style) + time(Taffy) + time(Geometry),
            _ => Duration::ZERO,
        };
        (time(stage) + nested).as_micros() as u64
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
pub(super) struct FrameProfile(Option<Rc<RefCell<State>>>);

pub(super) struct Scope {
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

    #[cfg(feature = "gpu")]
    pub fn device_lost(&self) {
        if let Some(state) = &self.0 {
            state.borrow_mut().losses += 1;
        }
    }

    #[cfg(feature = "gpu")]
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
