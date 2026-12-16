use super::{
    ActiveTrack, AnimationRuntime, Duration, FastMap, FrameProfile, NodeId, PROPERTIES, Resolved,
    Scene, TrackKey, mark, remove_override,
};
use crate::app::Node;
use glui_bytecode::TimingSpec;
use std::{cmp::Reverse, collections::HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ExitTicket {
    pub owner: NodeId,
    pub generation: i64,
    pub mount_epoch: u64,
}

#[derive(Clone, Copy)]
pub(crate) struct LifecycleCompletion {
    pub ticket: ExitTicket,
    completed_at: Duration,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Scope {
    owner: NodeId,
    pub generation: i64,
    pub leaving: bool,
    force_reduced: bool,
}

struct Pending {
    completion: LifecycleCompletion,
    running: bool,
}

#[derive(Default)]
pub(super) struct Lifecycles {
    epoch: u64,
    pub members: FastMap<NodeId, Scope>,
    pending: FastMap<NodeId, Pending>,
    delivered: HashSet<ExitTicket>,
    // Unlike active tracks these survive the deadline, including zero-duration exits.
    pub exits: FastMap<TrackKey, TimingSpec>,
    pub deferred: bool,
}

impl Lifecycles {
    pub(super) fn force_reduced(&self, node: NodeId) -> bool {
        self.members.get(&node).is_some_and(|s| s.force_reduced)
    }

    fn ticket(&self, scope: Scope) -> ExitTicket {
        ExitTicket {
            owner: scope.owner,
            generation: scope.generation,
            mount_epoch: self.epoch,
        }
    }

    pub fn retain_scene(&mut self, scene: &Scene) {
        self.members
            .retain(|node, _| scene.index.contains_key(node));
        self.pending
            .retain(|owner, _| scene.index.contains_key(owner));
        self.delivered
            .retain(|ticket| scene.index.contains_key(&ticket.owner));
        self.exits
            .retain(|key, _| scene.index.contains_key(&key.node));
    }

    pub fn completed(&mut self, ticket: ExitTicket, at: Duration) {
        if let Some(pending) = self.pending.get_mut(&ticket.owner)
            && pending.completion.ticket == ticket
        {
            pending.completion.completed_at = pending.completion.completed_at.max(at);
        }
    }

    pub fn mask_exit_channels(&self, node: NodeId, clip: &mut super::ActiveClip) {
        for property in PROPERTIES {
            if self.exits.contains_key(&TrackKey { node, property }) {
                clip.sample.clear(property);
            }
        }
    }

    pub fn snap(&mut self, now: Duration) {
        for pending in self.pending.values_mut() {
            pending.completion.completed_at = now;
        }
    }

    pub fn deliver(&mut self, ticket: ExitTicket) {
        self.pending.remove(&ticket.owner);
        self.delivered.insert(ticket);
    }
}

impl AnimationRuntime {
    pub(crate) fn remount(&mut self, epoch: u64) {
        self.lifecycle = Lifecycles {
            epoch,
            ..Default::default()
        };
    }

    pub(super) fn force_reduced(&self, node: NodeId) -> bool {
        self.lifecycle.force_reduced(node)
    }

    // Layout visits in preorder. Propagate a changed scope just like inherited
    // style; an independent nested owner naturally stops propagation.
    pub(crate) fn sync_scope(&mut self, node: &Node, parent: Option<NodeId>) -> bool {
        let state = &mut self.lifecycle;
        if state.members.is_empty() && node.attrs.lifecycle().is_none() {
            return false;
        }
        let next = match node.attrs.lifecycle() {
            Some(binding) => Some(Scope {
                owner: node.id,
                generation: binding.generation,
                leaving: binding.leaving,
                force_reduced: binding.force_reduced,
            }),
            None => parent.and_then(|id| state.members.get(&id).copied()),
        };
        if state.members.get(&node.id) == next.as_ref() {
            return false;
        }
        state.pending.remove(&node.id);
        if let Some(scope) = next {
            state.members.insert(node.id, scope);
            if scope.owner == node.id && scope.leaving {
                let ticket = state.ticket(scope);
                if !state.delivered.contains(&ticket) {
                    state.pending.insert(
                        node.id,
                        Pending {
                            completion: LifecycleCompletion {
                                ticket,
                                completed_at: self.now,
                            },
                            running: false,
                        },
                    );
                }
            }
        } else {
            state.members.remove(&node.id);
        }
        true
    }

    pub(crate) fn change_scope(
        &mut self,
        node: NodeId,
        old: Option<&Resolved>,
        style: &Resolved,
        profile: &FrameProfile,
    ) {
        let scope = self.lifecycle.members.get(&node).copied();
        let reduced = self.reduced || self.force_reduced(node);
        let ticket = scope
            .filter(|s| s.leaving)
            .map(|s| self.lifecycle.ticket(s));
        if old.is_none() {
            self.mount(node, style, profile);
            if ticket.is_none() {
                return;
            }
        } else if reduced {
            if let Some(clip) = self.clips.remove(&node) {
                self.channels.remove(&clip.sample);
                clip.invalidate(node, &mut self.dirty);
                profile.count(|c| c.animation_tracks_cancelled += 1);
            }
        } else if let Some(previous) = old {
            if previous != style {
                self.reconcile(node, previous, style, profile);
            }
            if !self.clips.contains_key(&node)
                && style.motion.as_ref().is_some_and(|m| {
                    matches!(
                        m.animation,
                        Some((_, glui_bytecode::PlaybackSpec::DecorativeLoop))
                    )
                })
            {
                self.attach_clip(node, style, profile);
            }
        }
        if style.motion.is_none() && self.presentation.get(&node).is_none() {
            return;
        }
        for property in PROPERTIES {
            let key = TrackKey { node, property };
            let held = self.lifecycle.exits.remove(&key);
            let exit = ticket.and_then(|t| {
                let (target, timing) = style.motion.as_ref()?.exit_to[property.index()]?;
                Some((t, target, timing))
            });
            if exit.is_none() && held.is_none() && !reduced {
                continue;
            }
            let active = self.tracks.remove(&key).is_some();
            if active {
                profile.count(|c| c.animation_tracks_cancelled += 1);
            }
            let (target, timing) = if let Some((ticket, value, timing)) = exit {
                self.lifecycle.exits.insert(key, timing);
                (Some((ticket, value)), timing)
            } else if let Some(previous) = held
                && !reduced
            {
                let motion = style.motion.as_deref();
                let enter = motion
                    .and_then(|m| m.enter_from[property.index()])
                    .map(|(_, timing)| timing);
                (
                    None,
                    enter.or_else(|| style.timing(property)).unwrap_or(previous),
                )
            } else {
                if held.is_some() || active {
                    remove_override(&mut self.presentation, &mut self.channels, key);
                    mark(&mut self.dirty, key);
                }
                continue;
            };
            let track = ActiveTrack::lifecycle(
                property,
                self.presented(node, old.unwrap_or(style)),
                style,
                target,
                timing,
                self.now,
            );
            mark(&mut self.dirty, key);
            if reduced || timing.duration_ms() == 0 {
                if target.is_some() {
                    self.channels.present(
                        &track,
                        track.end_at,
                        property,
                        self.presentation.entry(node).or_default(),
                    );
                } else {
                    remove_override(&mut self.presentation, &mut self.channels, key);
                }
            } else {
                self.channels.present(
                    &track,
                    self.now,
                    property,
                    self.presentation.entry(node).or_default(),
                );
                self.tracks.insert(key, track);
                profile.count(|c| {
                    c.animation_tracks_started += 1;
                    c.animation_tracks_sampled += 1;
                });
            }
        }
        self.mask_clip(node);
    }

    pub(super) fn finish(&mut self, scene: &Scene) -> Vec<LifecycleCompletion> {
        let state = &mut self.lifecycle;
        state.deferred = false;
        if state.pending.is_empty() {
            return Vec::new();
        }
        for pending in state.pending.values_mut() {
            pending.running = false;
        }
        for track in self.tracks.values() {
            if let Some(ticket) = track.exit
                && let Some(pending) = state.pending.get_mut(&ticket.owner)
                && pending.completion.ticket == ticket
            {
                pending.running = true;
            }
        }
        let mut ready = Vec::new();
        for (&owner, pending) in &state.pending {
            if !pending.running
                && let Some(&index) = scene.index.get(&owner)
            {
                let depth = std::iter::successors(Some(index), |&i| scene.nodes[i].parent).count();
                ready.push((pending.completion, Reverse(depth), index));
            }
        }
        ready.sort_unstable_by_key(|(c, depth, index)| (c.completed_at, *depth, *index));
        ready
            .into_iter()
            .map(|(completion, _, _)| completion)
            .collect()
    }
}

#[cfg(test)]
mod tests;
