use super::*;
use std::collections::HashSet;

// One subscription per template, including all possible arms and nested rows.
pub(super) struct RowDependencies {
    site: SiteRef,
    pub model_reads: Option<Vec<u16>>,
    enclosing_inputs: Vec<SlotInput>,
    volatile: bool,
    pub captures_dirty: bool,
}

#[derive(Default)]
pub(super) struct Rows {
    owner: Vec<Option<usize>>,
    pub templates: HashMap<usize, RowDependencies>,
    pub whole: bool,
    pub whole_changed: bool,
    pub changed_fields: Vec<u16>,
    changed_params: HashSet<SlotInput>,
}

impl Rows {
    pub fn new(program: &Program, template: &Template) -> Self {
        let mut rows = Self::default();
        for (sub, scope) in template.subs.iter().enumerate() {
            for (site, spec) in scope.sites.iter().enumerate() {
                match &spec.content {
                    Content::Keyed { row, .. } => {
                        if rows.owner.is_empty() {
                            rows.owner.resize(template.subs.len(), None);
                        }
                        rows.owner[*row] = Some(*row);
                        rows.templates.insert(
                            *row,
                            RowDependencies {
                                site: SiteRef { sub, site },
                                model_reads: Some(Vec::new()),
                                enclosing_inputs: Vec::new(),
                                volatile: false,
                                captures_dirty: false,
                            },
                        );
                    }
                    Content::Branch { arms, .. } if !rows.owner.is_empty() => {
                        for &arm in arms {
                            rows.owner[arm] = rows.owner[sub];
                        }
                    }
                    _ => (),
                }
            }
        }
        if rows.templates.is_empty() {
            return rows;
        }
        let mut inputs = HashSet::new();
        let mut fields = HashSet::new();
        for slot in &program.slots {
            let mut current = rows.owner[slot.owner];
            while let Some(row) = current {
                let summary = rows.templates.get_mut(&row).unwrap();
                current = rows.owner[summary.site.sub];
                if let Some(reads) = &slot.reads {
                    if let Some(union) = &mut summary.model_reads {
                        union.extend(
                            reads
                                .iter()
                                .copied()
                                .filter(|&field| fields.insert((row, field))),
                        );
                    }
                } else {
                    summary.model_reads = None;
                    rows.whole = true;
                }
                for input in &slot.inputs {
                    let owner = match *input {
                        SlotInput::Derived(i) => program.slots[i].owner,
                        SlotInput::Param { owner, .. } => owner,
                    };
                    // Verified inputs dominate this slot, and ancestors precede descendants.
                    if owner < row && inputs.insert((row, input)) {
                        summary.enclosing_inputs.push(input.clone());
                    }
                }
            }
        }
        rows
    }

    pub fn local(&self, sub: usize) -> bool {
        !self.owner.is_empty() && self.owner[sub].is_some()
    }

    pub fn begin(&mut self) {
        self.whole_changed = false;
        self.changed_fields.clear();
        self.changed_params.clear();
    }

    pub fn param_changed(&mut self, owner: usize, index: usize) {
        if !self.templates.is_empty() {
            self.changed_params.insert(SlotInput::Param {
                owner,
                index: index as u16,
            });
        }
    }

    fn observe_random(&mut self, sub: usize) {
        let mut current = self.owner[sub];
        while let Some(row) = current {
            let summary = self.templates.get_mut(&row).unwrap();
            summary.volatile = true;
            current = self.owner[summary.site.sub];
        }
    }
}

impl Dependencies {
    // Run after the eager pass so equal derived results and unchanged parameters
    // never reach the row frontier. Nested lists have no persistent site state.
    pub(super) fn schedule_captures(
        &mut self,
        scene: &Scene,
        template: &Template,
        program: &Program,
        evaluated: &mut Vec<(usize, Value)>,
    ) {
        let rows = &mut self.rows;
        for summary in rows.templates.values_mut() {
            let site = summary.site;
            summary.captures_dirty = summary.volatile
                || summary
                    .model_reads
                    .as_ref()
                    .map_or(rows.whole_changed, |reads| {
                        reads
                            .iter()
                            .any(|field| rows.changed_fields.binary_search(field).is_ok())
                    })
                || summary.enclosing_inputs.iter().any(|input| match *input {
                    // An enclosing row is being rebuilt. Its old locals were
                    // deliberately discarded, so equality cannot be proven.
                    SlotInput::Derived(slot) => {
                        self.candidates[slot].is_some()
                            || rows.owner[program.slots[slot].owner].is_some()
                    }
                    SlotInput::Param { owner, .. } => {
                        rows.owner[owner].is_some() || rows.changed_params.contains(input)
                    }
                });
            if summary.captures_dirty
                && !self.staged.outgoing[site.sub]
                && !self.staged.keyed_lists.contains_key(&site)
                && let Some(list) = scene.keyed_lists.get(&site)
            {
                let Content::Keyed { list: slot, .. } =
                    template.subs[site.sub].sites[site.site].content
                else {
                    unreachable!()
                };
                evaluated.push((slot, list.clone()));
            }
        }
    }
}

// The verified slot indices are disjoint across nested frames. Reuse the
// staging binding table for all local results, popping only visited entries.
#[derive(Default)]
pub(super) struct RowScratch {
    items: Vec<Option<Value>>,
    pub stacks: Vec<Vec<(usize, fragment::Children)>>,
    touched: Vec<usize>,
}

impl RowScratch {
    pub fn reset(&mut self) {
        self.items.fill(None);
        self.touched.clear();
    }
}

impl compose::Bindings<'_> {
    fn row_input(&self, input: &SlotInput) -> &Value {
        match *input {
            SlotInput::Derived(slot) => self.deps.staged.bindings[slot]
                .as_ref()
                .unwrap_or_else(|| self.deps.input(self.scene, input)),
            SlotInput::Param { owner, index } if self.deps.rows.local(owner) => {
                let site = self.layout[owner].owner.unwrap();
                match self.template.subs[site.sub].sites[site.site].content {
                    Content::Keyed { .. } => {
                        self.deps.staged.scratch.items[owner].as_ref().unwrap()
                    }
                    Content::Branch { selector, .. } => self.deps.staged.bindings[selector]
                        .as_ref()
                        .unwrap()
                        .field(index)
                        .unwrap(),
                    _ => unreachable!(),
                }
            }
            _ => self.deps.input(self.scene, input),
        }
    }

    pub fn evaluate_row(
        &mut self,
        vm: &mut Vm,
        row: usize,
        item: &Value,
        observer: &mut impl Observer,
    ) -> Result<usize> {
        let scratch = &mut self.deps.staged.scratch;
        if scratch.items.is_empty() {
            scratch.items.resize(self.layout.len(), None);
        }
        let base = scratch.touched.len();
        scratch.items[row] = Some(item.clone());
        self.row_block(vm, row, observer)?;
        Ok(base)
    }

    fn row_block(&mut self, vm: &mut Vm, sub: usize, observer: &mut impl Observer) -> Result<()> {
        for step in &self.plan.blocks[sub] {
            let slot = match step {
                Step::Evaluate(slot) => *slot,
                Step::Select { selector, .. } => *selector,
                Step::DeferRows { list, .. } => *list,
            };
            if let Some(turn) = observer.turn() {
                turn.row_slots_executed += 1;
            }
            let result = vm.call_slot(slot, self.model, |input| self.row_input(input));
            if vm.slot_used_random() {
                self.deps.rows.observe_random(sub);
            }
            let value = result.with_context(|| format!("rendering row slot {slot}"))?;
            let arm = if let Step::Select { arms, .. } = step {
                Some(branch::select(self.template, slot, arms, &value)?.0)
            } else {
                None
            };
            self.deps.staged.scratch.touched.push(slot);
            self.deps.staged.bindings[slot] = Some(value);
            if let Some(arm) = arm {
                self.row_block(vm, arm, observer)?;
            }
        }
        Ok(())
    }

    pub fn pop_row(&mut self, row: usize, base: usize) {
        let staged = &mut self.deps.staged;
        staged.scratch.items[row] = None;
        for slot in staged.scratch.touched.drain(base..) {
            staged.bindings[slot] = None;
        }
    }
}
