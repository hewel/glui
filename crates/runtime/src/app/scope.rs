use super::*;
use std::ops::Range;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) struct SiteRef {
    pub sub: usize,
    pub site: usize,
}

impl SiteRef {
    pub(super) fn chain(self, layout: &[CompiledScope]) -> impl Iterator<Item = Self> {
        std::iter::successors(Some(self), |site| {
            if site.site == 0 && !layout[site.sub].row_root {
                layout[site.sub].owner
            } else {
                None
            }
        })
    }

    pub(super) fn end(self, layout: &[CompiledScope]) -> usize {
        let scope = &layout[self.sub];
        scope.order[scope.subtree_end[self.site]]
    }

    pub(super) fn order(self, layout: &[CompiledScope]) -> usize {
        layout[self.sub].order[self.site]
    }

    #[cfg(test)]
    pub(super) fn root(site: usize) -> Self {
        Self { sub: 0, site }
    }
}

#[derive(Default)]
pub(super) struct CompiledScope {
    pub(super) owner: Option<SiteRef>,
    // A row starts a new node below its container, unlike a branch arm.
    row_root: bool,
    subtree_end: Vec<usize>,
    // Global preorder, including inactive arms, followed by a sentinel. Unlike
    // node offsets these positions distinguish even adjacent empty sites.
    order: Vec<usize>,
}

impl CompiledScope {
    pub(super) fn compile(template: &Template) -> Vec<Self> {
        // Verification bounds recursion and guarantees a single owner per sub.
        fn visit(template: &Template, scopes: &mut [CompiledScope], sub: usize, next: &mut usize) {
            let sites = &template.subs[sub].sites;
            let mut order = Vec::with_capacity(sites.len() + 1);
            for (site, spec) in sites.iter().enumerate() {
                order.push(*next);
                *next += 1;
                let children = match &spec.content {
                    Content::Branch { arms, .. } => arms.as_slice(),
                    Content::Keyed { row, .. } => std::slice::from_ref(row),
                    _ => continue,
                };
                for &child in children {
                    scopes[child].owner = Some(SiteRef { sub, site });
                    scopes[child].row_root = matches!(spec.content, Content::Keyed { .. });
                    visit(template, scopes, child, next);
                }
            }
            order.push(*next);
            let mut ends: Vec<_> = (1..=sites.len()).collect();
            for (i, spec) in sites.iter().enumerate().rev() {
                if let Some(parent) = spec.parent {
                    ends[parent] = ends[parent].max(ends[i]);
                }
            }
            scopes[sub].order = order;
            scopes[sub].subtree_end = ends;
        }
        let mut scopes: Vec<_> = template.subs.iter().map(|_| Self::default()).collect();
        visit(template, &mut scopes, 0, &mut 0);
        scopes
    }
}

#[derive(Default)]
pub(super) struct ScopeState {
    pub offsets: Vec<usize>,
    pub params: Vec<Value>,
    pub selected: HashMap<usize, usize>,
}

impl Scene {
    pub(super) fn scope(&self, sub: usize) -> &ScopeState {
        self.scopes[sub].as_ref().expect("active scope")
    }

    pub(super) fn start(&self, site: SiteRef) -> usize {
        self.scope(site.sub).offsets[site.site]
    }

    pub(super) fn own_range(&self, site: SiteRef) -> Range<usize> {
        let scope = self.scope(site.sub);
        let start = scope.offsets[site.site];
        // Elements emit exactly one node before their first child. A branch
        // delegates its output to the selected scope and emits nothing itself.
        if scope.selected.contains_key(&site.site) {
            start..start
        } else {
            start..scope.offsets[site.site + 1]
        }
    }

    pub(super) fn structural_span(&self, layout: &[CompiledScope], site: SiteRef) -> Range<usize> {
        let offsets = &self.scope(site.sub).offsets;
        offsets[site.site]..offsets[layout[site.sub].subtree_end[site.site]]
    }

    pub(super) fn active_root(&self, mut site: SiteRef) -> SiteRef {
        while let Some(&sub) = self.scope(site.sub).selected.get(&site.site) {
            site = SiteRef { sub, site: 0 };
        }
        site
    }

    pub(super) fn producer(&self, index: usize) -> SiteRef {
        let mut sub = 0;
        loop {
            let scope = self.scope(sub);
            let site = scope.offsets.partition_point(|&i| i <= index) - 1;
            match scope.selected.get(&site) {
                Some(&child) => sub = child,
                None => return SiteRef { sub, site },
            }
        }
    }

    // A splice changes the suffix at each enclosing level. Later active
    // siblings move wholesale, including their own nested scopes.
    pub(super) fn shift_after(
        &mut self,
        layout: &[CompiledScope],
        mut site: SiteRef,
        old: usize,
        new: usize,
    ) {
        fn shift(
            scopes: &mut [Option<ScopeState>],
            base: usize,
            sub: usize,
            from: usize,
            old: usize,
            new: usize,
        ) {
            // Child IDs are strictly greater than their owner's ID.
            let (prefix, children) = scopes.split_at_mut(sub + 1 - base);
            let scope = prefix.last_mut().unwrap().as_mut().unwrap();
            for offset in &mut scope.offsets[from..] {
                *offset = *offset - old + new;
            }
            for (&at, &child) in &scope.selected {
                if at >= from {
                    shift(children, sub + 1, child, 0, old, new);
                }
            }
        }
        loop {
            shift(
                &mut self.scopes,
                0,
                site.sub,
                layout[site.sub].subtree_end[site.site],
                old,
                new,
            );
            let Some(owner) = layout[site.sub].owner else {
                break;
            };
            site = owner;
        }
    }
}

// A branch and its selected root occupy one position. The first structural
// binding replaces that position; otherwise patch its active element once.
pub(super) fn groups<'a>(
    scene: &'a Scene,
    layout: &'a [CompiledScope],
    targets: &'a [Target],
    values: &'a [(usize, Value)],
) -> impl Iterator<Item = (SiteRef, &'a [(usize, Value)])> {
    let root = |slot: usize| targets[slot].site().chain(layout).last().unwrap();
    values
        .chunk_by(move |a, b| root(a.0) == root(b.0))
        .map(move |group| {
            let site = group
                .iter()
                .find_map(|&(slot, _)| {
                    let target = targets[slot];
                    target.structural().then(|| target.site())
                })
                .unwrap_or_else(|| scene.active_root(targets[group[0].0].site()));
            (site, group)
        })
}

// Normalize before either debiting the old scene or publishing modifier caches.
// Keep all bindings at the frontier site, but none below a structural change.
pub(super) fn normalize(
    evaluated: &mut Vec<(usize, Value)>,
    targets: &[Target],
    layout: &[CompiledScope],
) {
    evaluated.sort_unstable_by_key(|&(slot, _)| (targets[slot].site().order(layout), slot));
    let mut covered = 0..0;
    evaluated.retain(|&(slot, _)| {
        let target = targets[slot];
        let site = target.site();
        let start = site.order(layout);
        if covered.contains(&start) {
            return false;
        }
        if target.structural() {
            covered = start + 1..site.end(layout);
        }
        true
    });
}
