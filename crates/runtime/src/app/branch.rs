use super::*;

// Cold scopes and parameter replacements share one overlay. Only cold scopes
// acquire offsets and selections; a parameter patch never copies either.
#[derive(Default)]
pub(super) struct Staged {
    pub scopes: Vec<Option<ScopeState>>,
    pub outgoing: Vec<bool>,
    pub bindings: Vec<Option<Value>>,
    pub modifiers: HashMap<SiteRef, Vec<Value>>,
    pub keyed_lists: HashMap<SiteRef, Value>,
    pub scratch: keyed::RowScratch,
    pub retained_changed: bool,
    touched: Vec<usize>,
}

impl Staged {
    pub fn new(count: usize) -> Self {
        Self {
            scopes: (0..count).map(|_| None).collect(),
            outgoing: vec![false; count],
            ..Default::default()
        }
    }

    pub fn activate(&mut self, sub: usize, params: Vec<Value>) {
        self.touched.push(sub);
        self.scopes[sub] = Some(ScopeState {
            params,
            ..Default::default()
        });
        self.retained_changed = true;
    }

    fn deactivate(&mut self, scene: &Scene, sub: usize) {
        self.touched.push(sub);
        self.outgoing[sub] = true;
        for &child in scene.scope(sub).selected.values() {
            self.deactivate(scene, child);
        }
    }

    pub fn reset(&mut self) {
        for sub in self.touched.drain(..) {
            self.scopes[sub] = None;
            self.outgoing[sub] = false;
        }
        self.bindings.fill(None);
        self.modifiers.clear();
        self.keyed_lists.clear();
        self.scratch.reset();
        self.retained_changed = false;
    }
}

impl Dependencies {
    pub(super) fn install(&mut self, scene: &mut Scene) {
        let staged = &mut self.staged;
        if !staged.retained_changed {
            return;
        }
        if staged.touched.iter().any(|&s| staged.outgoing[s]) {
            scene.modifiers.retain(|site, _| !staged.outgoing[site.sub]);
            scene
                .keyed_lists
                .retain(|site, _| !staged.outgoing[site.sub]);
            for &(slot, sub) in &self.derived_slots {
                if staged.outgoing[sub] {
                    scene.derived[slot] = None;
                }
            }
        }
        for sub in staged.touched.drain(..) {
            if std::mem::take(&mut staged.outgoing[sub]) {
                scene.scopes[sub] = None;
            } else {
                let state = staged.scopes[sub].take().unwrap();
                if let Some(active) = &mut scene.scopes[sub] {
                    active.params = state.params;
                } else {
                    scene.scopes[sub] = Some(state);
                }
            }
        }
        scene.modifiers.extend(staged.modifiers.drain());
        scene.keyed_lists.extend(staged.keyed_lists.drain());
        for &slot in &self.dirty {
            staged.bindings[slot] = None;
            if !self.candidates.is_empty()
                && let Some(value) = self.candidates[slot].take()
            {
                scene.derived[slot] = Some(value);
            }
        }
        staged.retained_changed = false;
    }

    fn has_dirty(&self, sub: usize) -> bool {
        let span = &self.sub_slot_ranges[sub];
        let start = span.start.max(self.pending_slots.start);
        let end = span.end.min(self.pending_slots.end);
        start < end && self.dirty_mask[start..end].contains(&true)
    }
}

pub(super) fn select<'a>(
    template: &Template,
    slot: usize,
    arms: &[usize],
    value: &'a Value,
) -> Result<(usize, &'a [Value])> {
    let Value::Variant(result) = value else {
        anyhow::bail!("selector slot {slot} expected a variant")
    };
    let &arm = arms
        .get(usize::from(result.tag))
        .with_context(|| format!("selector slot {slot} tag {} out of range", result.tag))?;
    let expected = usize::from(template.subs[arm].params);
    ensure!(
        result.fields.len() == expected,
        "selector slot {slot} expected {expected} fields, got {}",
        result.fields.len()
    );
    Ok((arm, &result.fields))
}

impl App {
    // The verifier places every arm immediately after its selector. Descending
    // only after selection suppresses even already-dirty outgoing descendants.
    pub(super) fn evaluate_block(
        &mut self,
        sub: usize,
        cold: bool,
        model: &Value,
        profile: &FrameProfile,
        observer: &mut impl Observer,
    ) -> Result<()> {
        let sparse = !cold && self.deps.dirty_mask.is_empty();
        let flat = self.plan.blocks.len() == 1;
        let start = if !cold && flat {
            self.deps.pending_slots.start
        } else {
            0
        };
        for i in start..self.plan.blocks[sub].len() {
            if !cold && flat && i >= self.deps.pending_slots.end {
                break;
            }
            let step = &self.plan.blocks[sub][if sparse { self.deps.dirty[i] } else { i }];
            let slot = match step {
                Step::Evaluate(slot) => *slot,
                Step::Select { selector, .. } => *selector,
                Step::DeferRows { list, .. } => *list,
            };
            if !cold && !sparse && !self.deps.dirty_mask[slot] {
                if let Step::Select { site, .. } = step {
                    let arm = self.scene.scope(sub).selected[site];
                    if self.deps.has_dirty(arm) {
                        self.evaluate_block(arm, false, model, profile, observer)?;
                    }
                }
                continue;
            }
            let deps = &mut self.deps;
            if !sparse {
                deps.dirty.push(slot);
            }
            if let Some(turn) = observer.turn() {
                turn.scheduled_slots.push(slot);
                turn.executed_slots.push(slot);
                match self.targets[slot] {
                    Target::Derived => turn.scheduled_derived.push(slot),
                    Target::Select(_) => turn.selectors_evaluated.push(slot),
                    _ => (),
                }
            }
            let value = {
                let _eval = profile.enter(Stage::SlotEval);
                self.vm
                    .call_slot(slot, model, |input| deps.input(&self.scene, input))
                    .with_context(|| {
                        format!(
                            "{} slot {slot}",
                            if cold { "mounting" } else { "refreshing" }
                        )
                    })?
            };
            if self.vm.slot_used_random() {
                deps.observe_random(slot);
            }
            if let Step::Select { site, arms, .. } = step {
                let (arm, fields) = select(&self.template, slot, arms, &value)?;
                let old = (!cold).then(|| self.scene.scope(sub).selected[site]);
                if old == Some(arm) {
                    let mut changed = false;
                    for (i, (a, b)) in self.scene.scope(arm).params.iter().zip(fields).enumerate() {
                        if self.vm.same_bounded(a, b, REUSE_WORK) != Some(true) {
                            changed = true;
                            deps.rows.param_changed(arm, i);
                            Dependencies::enqueue(
                                &mut deps.dirty_mask,
                                &mut deps.pending_slots,
                                &deps.param_consumers[arm][i],
                                &deps.exposed,
                                &self.scene,
                                &self.template,
                            );
                        }
                    }
                    if changed {
                        deps.staged.activate(arm, fields.to_vec());
                    }
                    if deps.has_dirty(arm) {
                        self.evaluate_block(arm, false, model, profile, observer)?;
                    }
                } else {
                    deps.staged.activate(arm, fields.to_vec());
                    if let Some(old) = old {
                        deps.staged.deactivate(&self.scene, old);
                        self.evaluated.push((slot, value));
                        if let Some(turn) = observer.turn() {
                            turn.branch_switches += 1;
                        }
                    } else {
                        deps.staged.scopes[sub]
                            .as_mut()
                            .unwrap()
                            .selected
                            .insert(*site, arm);
                    }
                    self.evaluate_block(arm, true, model, profile, observer)?;
                }
            } else if matches!(self.targets[slot], Target::Derived) {
                if !cold {
                    let old = self.scene.derived[slot].as_ref().unwrap();
                    match self.vm.same_bounded(old, &value, REUSE_WORK) {
                        Some(true) => {
                            if let Some(turn) = observer.turn() {
                                turn.derived_equal_cutoffs += 1;
                            }
                            continue;
                        }
                        None => {
                            if let Some(turn) = observer.turn() {
                                turn.derived_comparison_unknown += 1;
                            }
                        }
                        Some(false) => (),
                    }
                    Dependencies::enqueue(
                        &mut deps.dirty_mask,
                        &mut deps.pending_slots,
                        &deps.consumers[slot],
                        &deps.exposed,
                        &self.scene,
                        &self.template,
                    );
                }
                deps.candidates[slot] = Some(value);
                deps.staged.retained_changed = true;
            } else if cold {
                deps.staged.bindings[slot] = Some(value);
            } else {
                if let Target::Keyed(site) = self.targets[slot] {
                    deps.staged.keyed_lists.insert(site, value.clone());
                    deps.staged.retained_changed = true;
                }
                self.evaluated.push((slot, value));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
pub(super) mod tests;
