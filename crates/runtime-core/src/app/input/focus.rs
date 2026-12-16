use std::collections::HashSet;

use super::super::{Kind, Node, NodeId, Scene, paint::Painter};

pub fn can_activate(node: &Node) -> bool {
    node.click.is_some() && node.kind != Kind::Input
        || node.control_role()
        || node
            .attrs
            .handlers
            .iter()
            .any(|handler| handler.name == "click")
}

fn focusable(node: &Node) -> bool {
    node.attrs.surface().is_some_and(|d| d.focusable.get())
        || node.supports_selection()
        || can_activate(node)
        || node.attrs.tab_index != i32::MIN
        || node.attrs.focus
        || matches!(
            node.attrs.role.as_str(),
            "textbox" | "slider" | "combobox" | "listbox" | "spinbutton" | "treeitem"
        )
}

pub fn ancestors(scene: &Scene, id: NodeId) -> impl Iterator<Item = &Node> {
    std::iter::successors(scene.node(id), |node| {
        node.parent.map(|parent| &scene.nodes[parent])
    })
}

pub fn can_focus(scene: &Scene, painter: &Painter, id: NodeId) -> bool {
    scene.node(id).is_some_and(focusable) && eligible(scene, painter, id, None)
}

pub fn pointer_focus(scene: &Scene, painter: &Painter, id: NodeId) -> Option<NodeId> {
    ancestors(scene, id)
        .find(|node| focusable(node))
        .filter(|node| {
            (node.attrs.tab_index >= 0 || node.attrs.tab_index == i32::MIN)
                && eligible(scene, painter, node.id, None)
        })
        .map(|node| node.id)
}

fn scope(scene: &Scene, id: NodeId) -> Option<&Node> {
    ancestors(scene, id).find(|node| !node.attrs.scope.is_empty())
}

fn roving_group(scene: &Scene, id: NodeId) -> Option<NodeId> {
    ancestors(scene, id)
        .skip(1)
        .find(|node| node.attrs.roving)
        .map(|node| node.id)
}

type Rank = (bool, i32, usize);

fn rank(node: &Node, index: usize) -> Rank {
    let explicit = node.attrs.tab_index > 0;
    (
        !explicit,
        if explicit { node.attrs.tab_index } else { 0 },
        index,
    )
}

fn tab_stop(node: &Node) -> bool {
    focusable(node) && (node.attrs.tab_index >= 0 || node.attrs.tab_index == i32::MIN)
}

fn eligible(scene: &Scene, painter: &Painter, id: NodeId, scoped: Option<&str>) -> bool {
    !scene.blocked(id)
        && scene.layers.allows_focus(scene.index[&id])
        && !painter.is_overlay_hidden(id)
        && scoped.is_none_or(|name| scope(scene, id).is_some_and(|root| root.attrs.scope == name))
}

fn candidates<'a>(
    scene: &'a Scene,
    painter: &'a Painter,
    scoped: Option<&'a str>,
) -> impl Iterator<Item = (Rank, NodeId)> + 'a {
    scene
        .nodes
        .iter()
        .enumerate()
        .filter_map(move |(index, node)| {
            (tab_stop(node) && eligible(scene, painter, node.id, scoped))
                .then(|| (rank(node, index), node.id))
        })
}

pub(super) struct TabOrigin {
    from: Rank,
    scoped: Option<String>,
    stops: Vec<(Rank, NodeId)>,
}

impl TabOrigin {
    pub(super) fn capture(scene: &Scene, id: NodeId) -> Self {
        let index = scene.index[&id];
        // Keep original ranks even when removing a subtree shifts every later index.
        // Check modal membership after dispatch: the popup itself may be modal.
        let stops = scene
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| tab_stop(node))
            .map(|(i, node)| (rank(node, i), node.id))
            .collect();
        Self {
            from: rank(&scene.nodes[index], index),
            scoped: scope(scene, id).map(|root| root.attrs.scope.clone()),
            stops,
        }
    }

    pub(super) fn next(&self, scene: &Scene, painter: &Painter, reverse: bool) -> Option<NodeId> {
        let surviving = |scoped| {
            let stops = self.stops.iter().copied().filter(|&(_, id)| {
                scene.node(id).is_some_and(tab_stop) && eligible(scene, painter, id, scoped)
            });
            adjacent(stops, Some(self.from), reverse)
        };
        if let Some(name) = self.scoped.as_deref() {
            if let Some(id) = surviving(Some(name)) {
                return Some(id);
            }
            if let Some(id) = adjacent(candidates(scene, painter, Some(name)), None, reverse) {
                return Some(id);
            }
        }
        surviving(None).or_else(|| tab(scene, painter, None, reverse))
    }
}

pub fn tab(
    scene: &Scene,
    painter: &Painter,
    current: Option<NodeId>,
    reverse: bool,
) -> Option<NodeId> {
    let from = current.and_then(|id| scene.index.get(&id).map(|&i| rank(&scene.nodes[i], i)));
    let scoped = current
        .and_then(|id| scope(scene, id))
        .map(|root| root.attrs.scope.as_str());
    adjacent(candidates(scene, painter, scoped), from, reverse)
        .or_else(|| adjacent(candidates(scene, painter, None), from, reverse))
}

fn adjacent(
    candidates: impl Iterator<Item = (Rank, NodeId)>,
    from: Option<Rank>,
    reverse: bool,
) -> Option<NodeId> {
    let (mut next, mut first) = (None, None);
    let is_better = |candidate: Rank, best: Option<(Rank, NodeId)>| {
        best.is_none_or(|(best, _)| {
            if reverse {
                candidate > best
            } else {
                candidate < best
            }
        })
    };
    for candidate in candidates {
        let (rank, _) = candidate;
        if is_better(rank, first) {
            first = Some(candidate);
        }
        if from.is_none_or(|from| if reverse { rank < from } else { rank > from })
            && is_better(rank, next)
        {
            next = Some(candidate);
        }
    }
    next.or(first).map(|(_, id)| id)
}

type Location = (Rank, Option<NodeId>);

struct Modal {
    root: NodeId,
    opener: Option<(NodeId, Location)>,
}

struct MountedLayer {
    restore: bool,
    opener: Option<(NodeId, Location)>,
    trigger: Option<NodeId>,
    inside: bool,
    order: usize,
}

#[derive(Default)]
pub struct Focus {
    pub current: Option<NodeId>,
    location: Option<Location>,
    roving: Option<NodeId>,
    modals: Vec<Modal>,
    layers: crate::app::FastMap<NodeId, MountedLayer>,
    autofocus: HashSet<NodeId>,
}

impl Focus {
    pub fn set(&mut self, scene: &Scene, painter: &Painter, id: Option<NodeId>) {
        self.current = id.filter(|&id| can_focus(scene, painter, id));
        // Remember the old tab stop, not just membership: explicit focus on
        // an already negative item must survive subsequent reconciliation.
        self.roving = self.current.and_then(|id| {
            (scene.node(id)?.attrs.tab_index >= 0)
                .then(|| roving_group(scene, id))
                .flatten()
        });
        self.location = self.current.map(|id| {
            let index = scene.index[&id];
            (
                rank(&scene.nodes[index], index),
                scope(scene, id).map(|node| node.id),
            )
        });
    }

    fn roving_target(&self, scene: &Scene, painter: &Painter) -> Option<NodeId> {
        let group = self.roving?;
        let current = self.current?;
        let index = scene.node(current)?.attrs.tab_index;
        if index >= 0 || index == i32::MIN || roving_group(scene, current) != Some(group) {
            return None;
        }
        let mut stops = scene.nodes.iter().filter(|node| {
            node.attrs.tab_index == 0
                && roving_group(scene, node.id) == Some(group)
                && eligible(scene, painter, node.id, None)
        });
        let target = stops.next()?.id;
        stops.next().is_none().then_some(target)
    }

    // Record membership while the old scene is still available. Physical
    // ancestors seed the set; reverse order propagates it to logical parents.
    fn remember_layers(&mut self, scene: &Scene) {
        if self.layers.is_empty() {
            return;
        }
        for mounted in self.layers.values_mut() {
            mounted.inside = false;
        }
        if let Some(id) = self.current {
            for node in ancestors(scene, id) {
                if let Some(layer) = self.layers.get_mut(&node.id) {
                    layer.inside = true;
                }
            }
        }
        for layer in scene.layers.ordered.iter().rev() {
            if let Some(p) = layer.parent
                && self
                    .layers
                    .get(&scene.nodes[layer.root].id)
                    .is_some_and(|m| m.inside)
                && let Some(parent) = self
                    .layers
                    .get_mut(&scene.nodes[scene.layers.ordered[p].root].id)
            {
                parent.inside = true;
            }
        }
    }

    fn mount_layers(&mut self, scene: &Scene, opener: Option<(NodeId, Location)>) {
        for (order, layer) in scene.layers.ordered.iter().enumerate() {
            let root = scene.nodes[layer.root].id;
            let mounted = self.layers.entry(root).or_insert(MountedLayer {
                opener,
                trigger: None,
                inside: false,
                restore: layer.restore,
                order,
            });
            mounted.order = order;
            mounted.restore = layer.restore;
            mounted.trigger = layer.trigger.map(|i| scene.nodes[i].id);
        }
    }

    pub(super) fn request(&mut self, scene: &Scene, painter: &Painter, target: Option<NodeId>) {
        self.mount_layers(scene, self.current.zip(self.location));
        self.set(scene, painter, target);
        self.remember_layers(scene);
    }

    pub fn reconcile(
        &mut self,
        scene: &Scene,
        painter: &Painter,
        requested: Option<NodeId>,
    ) -> Option<NodeId> {
        let modal = scene.modal.map(|index| scene.nodes[index].id);
        let mut restore = None;
        let mut entered = false;
        while let Some(top) = self.modals.last() {
            if modal.is_some_and(|id| ancestors(scene, id).any(|ancestor| ancestor.id == top.root))
            {
                break;
            }
            restore = self.modals.pop().and_then(|modal| modal.opener);
        }
        if let Some(modal) = modal
            && self.modals.last().is_none_or(|top| top.root != modal)
        {
            // A sibling modal may replace the active one without exposing its opener first.
            self.modals.push(Modal {
                root: modal,
                opener: restore.or(self.current.zip(self.location)),
            });
            entered = true;
        }

        let mut closing = None;
        self.layers.retain(|id, mounted| {
            let live = scene
                .index
                .get(id)
                .and_then(|&i| scene.layers.nodes.get(i))
                .is_some_and(|s| s.layer.is_some());
            if !live
                && mounted.restore
                && mounted.inside
                && closing.is_none_or(|(order, _, _)| mounted.order < order)
            {
                closing = Some((mounted.order, mounted.trigger, mounted.opener));
            }
            live
        });
        let mut trigger = None;
        if let Some((_, target, opener)) = closing {
            trigger = target;
            restore = opener;
        }
        self.mount_layers(scene, restore.or(self.current.zip(self.location)));
        entered |= scene.layers.trap.is_some()
            && self.current.is_none_or(|id| !can_focus(scene, painter, id));

        self.autofocus
            .retain(|&id| scene.node(id).is_some_and(|node| node.attrs.focus));
        let mut declarative = None;
        for node in scene.nodes.iter().filter(|node| node.attrs.focus) {
            if can_focus(scene, painter, node.id) && self.autofocus.insert(node.id) {
                declarative = Some(node.id);
            }
        }
        let valid = |id: &NodeId| can_focus(scene, painter, *id);
        let explicit = requested
            .filter(|_| requested != self.current)
            .filter(valid);
        let next = explicit
            .or(declarative)
            .or(trigger.filter(valid))
            .or(restore.map(|(opener, _)| opener).filter(valid))
            .or_else(|| {
                if !entered && requested == self.current {
                    self.roving_target(scene, painter)
                } else {
                    None
                }
            })
            .or(self.current.filter(valid))
            .or_else(|| {
                if !entered && restore.is_none() && self.current.is_none() && modal.is_none() {
                    return None;
                }
                let (at, owner) = restore
                    .map(|(_, location)| location)
                    .or(self.location)
                    .unzip();
                let scoped = (!entered)
                    .then(|| {
                        owner
                            .flatten()
                            .and_then(|id| scene.node(id))
                            .map(|node| node.attrs.scope.as_str())
                    })
                    .flatten();
                let recover = |name| {
                    let mut before = None;
                    let mut after = None;
                    for (rank, id) in candidates(scene, painter, name) {
                        if entered || at.is_none_or(|at| rank >= at) {
                            if after.is_none_or(|(best, _)| rank < best) {
                                after = Some((rank, id));
                            }
                        } else if before.is_none_or(|(best, _)| rank > best) {
                            before = Some((rank, id));
                        }
                    }
                    after.or(before).map(|(_, id)| id)
                };
                recover(scoped).or_else(|| scoped.and_then(|_| recover(None)))
            });
        self.set(scene, painter, next);
        self.remember_layers(scene);
        self.current
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Attributes, Identity, Style};

    fn node(id: NodeId, parent: Option<usize>, attrs: Attributes) -> Node {
        Node {
            id,
            identity: Identity::Root,
            keyed_container: false,
            parent,
            kind: Kind::Column,
            style: Style::from(glui_bytecode::Style::default()),
            text: String::new(),
            placeholder: String::new(),
            click: None,
            input: None,
            render: None,
            attrs,
        }
    }

    fn stop(index: i32) -> Attributes {
        let mut attrs = Attributes::default();
        attrs.extra_mut().tab_index = index;
        attrs
    }

    fn scene(nodes: Vec<Node>) -> Scene {
        let mut scene = Scene {
            nodes,
            ..Default::default()
        };
        scene.reindex();
        scene
    }

    #[test]
    fn cursor_follows_enabled_controls_and_capture_before_returning_to_hover() {
        use super::super::state::{Pointer, Position, Press};
        use crate::app::budget::Budget;
        use crate::app::input::{Cursor, MouseButton};

        let mut scene = scene(vec![
            node(1, None, Attributes::default()),
            node(2, Some(0), Attributes::default()),
            node(3, Some(0), Attributes::default()),
            node(4, Some(0), Attributes::default()),
            node(5, Some(3), Attributes::default()),
            node(6, Some(3), Attributes::default()),
        ]);
        scene.nodes[1].kind = Kind::Button;
        scene.nodes[2].kind = Kind::Input;
        scene.nodes[5].kind = Kind::Button;
        let mut pointer = Pointer::default();
        pointer.hit = Some(1);
        assert_eq!(pointer.cursor(&scene), Cursor::Default);
        pointer.hit = Some(2);
        assert_eq!(pointer.cursor(&scene), Cursor::Pointer);
        scene.nodes[1].attrs.disabled = true;
        assert_eq!(pointer.cursor(&scene), Cursor::Default);
        pointer.hit = Some(3);
        assert_eq!(pointer.cursor(&scene), Cursor::Text);

        let mut budget = Budget::new(0, 0).unwrap();
        scene.nodes[3].click = Some(glui_vm::Value::Int(0));
        for (name, icon) in [
            ("default", Cursor::Default),
            ("pointer", Cursor::Pointer),
            ("text", Cursor::Text),
            ("row-resize", Cursor::RowResize),
            ("move", Cursor::Move),
            ("not-allowed", Cursor::NotAllowed),
            ("grabbing", Cursor::Grabbing),
            ("grab", Cursor::Grab),
            ("col-resize", Cursor::ColResize),
        ] {
            scene.nodes[3]
                .attrs
                .set("cursor", name, &mut budget)
                .unwrap();
            pointer.hit = Some(5);
            assert_eq!(pointer.cursor(&scene), icon);
            pointer.press(Press::new(
                MouseButton::Left,
                None,
                4,
                4,
                Position::default(),
                (0., 0.),
            ));
            pointer.hit = Some(3);
            let captured = if icon == Cursor::Grab {
                Cursor::Grabbing
            } else {
                icon
            };
            assert_eq!(pointer.cursor(&scene), captured);
            pointer.release(MouseButton::Left, None);
            assert_eq!(pointer.cursor(&scene), Cursor::Text);
        }
        scene.nodes[3]
            .attrs
            .set("cursor", "grab", &mut budget)
            .unwrap();
        pointer.hit = Some(6);
        assert_eq!(pointer.cursor(&scene), Cursor::Pointer);
    }

    #[test]
    fn tab_orders_positive_stops_and_wraps_only_inside_current_scope() {
        let painter = Painter::default();
        let mut group = Attributes::default();
        group.extra_mut().scope = "group".into();
        let mut disabled = stop(1);
        disabled.disabled = true;
        let scene = scene(vec![
            node(1, None, stop(1)),
            node(2, None, group),
            node(3, Some(1), stop(0)),
            node(4, Some(1), stop(2)),
            node(5, Some(1), disabled),
            node(6, Some(1), stop(-1)),
        ]);
        assert_eq!(tab(&scene, &painter, None, false), Some(1));
        assert_eq!(tab(&scene, &painter, Some(4), false), Some(3));
        assert_eq!(tab(&scene, &painter, Some(3), false), Some(4));
        assert_eq!(tab(&scene, &painter, Some(4), true), Some(3));
        assert_eq!(pointer_focus(&scene, &painter, 6), None);
    }

    #[test]
    fn modal_traps_focus_and_restores_the_opener_after_closing() {
        let mut scene = scene(vec![node(1, None, stop(0)), node(2, None, stop(0))]);
        let painter = Painter::default();
        let mut focus = Focus::default();
        assert_eq!(focus.reconcile(&scene, &painter, Some(2)), Some(2));
        let mut modal = Attributes::default();
        modal.modal = true;
        scene.nodes.extend([
            node(3, None, modal),
            node(4, Some(2), stop(0)),
            node(5, Some(2), stop(0)),
        ]);
        scene.reindex();
        assert_eq!(focus.reconcile(&scene, &painter, Some(2)), Some(4));
        assert_eq!(tab(&scene, &painter, Some(5), false), Some(4));
        assert_eq!(focus.reconcile(&scene, &painter, Some(5)), Some(5));
        scene.nodes.truncate(2);
        scene.reindex();
        assert_eq!(focus.reconcile(&scene, &painter, None), Some(2));
    }

    #[test]
    fn closing_a_modal_recovers_near_its_removed_opener() {
        let mut scene = scene(vec![
            node(1, None, stop(0)),
            node(2, None, stop(0)),
            node(3, None, stop(0)),
            node(4, None, stop(0)),
        ]);
        let painter = Painter::default();
        let mut focus = Focus::default();
        focus.reconcile(&scene, &painter, Some(2));
        let mut modal = stop(0);
        modal.modal = true;
        scene.nodes.push(node(5, None, modal));
        scene.reindex();
        assert_eq!(focus.reconcile(&scene, &painter, Some(2)), Some(5));
        scene.nodes.pop();
        scene.nodes.remove(1);
        scene.reindex();
        assert_eq!(focus.reconcile(&scene, &painter, None), Some(3));
    }

    #[test]
    fn declarative_focus_requests_do_not_steal_focus_after_manual_navigation() {
        let mut requested = stop(0);
        requested.focus = true;
        let mut scene = scene(vec![node(1, None, requested), node(2, None, stop(0))]);
        let painter = Painter::default();
        let mut focus = Focus::default();
        assert_eq!(focus.reconcile(&scene, &painter, None), Some(1));
        focus.set(
            &scene,
            &painter,
            tab(&scene, &painter, focus.current, false),
        );
        assert_eq!(focus.reconcile(&scene, &painter, Some(2)), Some(2));
        scene.nodes[0].attrs.focus = false;
        assert_eq!(focus.reconcile(&scene, &painter, Some(2)), Some(2));
        scene.nodes[0].attrs.focus = true;
        assert_eq!(focus.reconcile(&scene, &painter, Some(2)), Some(1));
    }

    #[test]
    fn recovery_uses_the_focused_controls_former_place() {
        let mut scene = scene(vec![
            node(1, None, stop(0)),
            node(2, None, stop(0)),
            node(3, None, stop(0)),
        ]);
        let painter = Painter::default();
        let mut focus = Focus::default();
        focus.reconcile(&scene, &painter, Some(2));
        scene.nodes.remove(1);
        scene.reindex();
        assert_eq!(focus.reconcile(&scene, &painter, None), Some(3));
        scene.nodes[1].attrs.disabled = true;
        assert_eq!(focus.reconcile(&scene, &painter, Some(3)), Some(1));
    }
}
