use std::collections::HashSet;

use super::super::{Kind, Node, NodeId, Scene, paint::Painter};

pub(in crate::app) fn can_activate(node: &Node) -> bool {
    node.click.is_some() && node.kind != Kind::Input
        || node.control_role()
        || node
            .attrs
            .handlers
            .iter()
            .any(|handler| handler.name == "click")
}

fn focusable(node: &Node) -> bool {
    node.supports_selection()
        || can_activate(node)
        || node.attrs.tab_index != i32::MIN
        || node.attrs.focus
        || matches!(
            node.attrs.role.as_str(),
            "textbox" | "slider" | "combobox" | "listbox" | "spinbutton" | "treeitem"
        )
}

pub(super) fn ancestors(scene: &Scene, id: NodeId) -> impl Iterator<Item = &Node> {
    std::iter::successors(scene.node(id), |node| {
        node.parent.map(|parent| &scene.nodes[parent])
    })
}

pub(in crate::app) fn can_focus(scene: &Scene, painter: &Painter, id: NodeId) -> bool {
    scene.node(id).is_some_and(focusable) && !scene.blocked(id) && !painter.is_overlay_hidden(id)
}

pub(super) fn pointer_focus(scene: &Scene, painter: &Painter, id: NodeId) -> Option<NodeId> {
    ancestors(scene, id)
        .find(|node| focusable(node))
        .filter(|node| {
            (node.attrs.tab_index >= 0 || node.attrs.tab_index == i32::MIN)
                && !scene.blocked(node.id)
                && !painter.is_overlay_hidden(node.id)
        })
        .map(|node| node.id)
}

fn scope(scene: &Scene, id: NodeId) -> Option<&Node> {
    ancestors(scene, id).find(|node| !node.attrs.scope.is_empty())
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
            (focusable(node)
                && (node.attrs.tab_index >= 0 || node.attrs.tab_index == i32::MIN)
                && !scene.blocked(node.id)
                && !painter.is_overlay_hidden(node.id)
                && scoped.is_none_or(|name| {
                    scope(scene, node.id).is_some_and(|root| root.attrs.scope == name)
                }))
            .then(|| (rank(node, index), node.id))
        })
}

pub(super) fn tab(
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

#[derive(Default)]
pub(super) struct Focus {
    pub(super) current: Option<NodeId>,
    location: Option<Location>,
    modals: Vec<Modal>,
    autofocus: HashSet<NodeId>,
}

impl Focus {
    pub(super) fn set(&mut self, scene: &Scene, painter: &Painter, id: Option<NodeId>) {
        self.current = id.filter(|&id| can_focus(scene, painter, id));
        self.location = self.current.map(|id| {
            let index = scene.index[&id];
            (
                rank(&scene.nodes[index], index),
                scope(scene, id).map(|node| node.id),
            )
        });
    }

    pub(super) fn reconcile(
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
            .or(restore.map(|(opener, _)| opener).filter(valid))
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
        self.current
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Attributes, Style, fragment::Identity};

    fn node(id: NodeId, parent: Option<usize>, attrs: Attributes) -> Node {
        Node {
            id,
            identity: Identity::Root,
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
        Attributes {
            tab_index: index,
            ..Default::default()
        }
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
        use super::super::pointer::{Pointer, Position, Press};
        use crate::app::budget::Budget;
        use winit::{cursor::CursorIcon, event::MouseButton};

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
        assert_eq!(pointer.cursor(&scene), CursorIcon::Default);
        pointer.hit = Some(2);
        assert_eq!(pointer.cursor(&scene), CursorIcon::Pointer);
        scene.nodes[1].attrs.disabled = true;
        assert_eq!(pointer.cursor(&scene), CursorIcon::Default);
        pointer.hit = Some(3);
        assert_eq!(pointer.cursor(&scene), CursorIcon::Text);

        let mut budget = Budget::new(0, 0).unwrap();
        scene.nodes[3].click = Some(glui_vm::Value::Int(0));
        for (name, icon) in [
            ("default", CursorIcon::Default),
            ("pointer", CursorIcon::Pointer),
            ("text", CursorIcon::Text),
            ("row-resize", CursorIcon::RowResize),
            ("move", CursorIcon::Move),
            ("not-allowed", CursorIcon::NotAllowed),
            ("grabbing", CursorIcon::Grabbing),
            ("grab", CursorIcon::Grab),
            ("col-resize", CursorIcon::ColResize),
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
            let captured = if icon == CursorIcon::Grab {
                CursorIcon::Grabbing
            } else {
                icon
            };
            assert_eq!(pointer.cursor(&scene), captured);
            pointer.release(MouseButton::Left, None);
            assert_eq!(pointer.cursor(&scene), CursorIcon::Text);
        }
        scene.nodes[3]
            .attrs
            .set("cursor", "grab", &mut budget)
            .unwrap();
        pointer.hit = Some(6);
        assert_eq!(pointer.cursor(&scene), CursorIcon::Pointer);
    }

    #[test]
    fn tab_orders_positive_stops_and_wraps_only_inside_current_scope() {
        let painter = Painter::default();
        let scene = scene(vec![
            node(1, None, stop(1)),
            node(
                2,
                None,
                Attributes {
                    scope: "group".into(),
                    ..Default::default()
                },
            ),
            node(3, Some(1), stop(0)),
            node(4, Some(1), stop(2)),
            node(
                5,
                Some(1),
                Attributes {
                    disabled: true,
                    ..stop(1)
                },
            ),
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
        scene.nodes.extend([
            node(
                3,
                None,
                Attributes {
                    modal: true,
                    ..Default::default()
                },
            ),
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
        scene.nodes.push(node(
            5,
            None,
            Attributes {
                modal: true,
                ..stop(0)
            },
        ));
        scene.reindex();
        assert_eq!(focus.reconcile(&scene, &painter, Some(2)), Some(5));
        scene.nodes.pop();
        scene.nodes.remove(1);
        scene.reindex();
        assert_eq!(focus.reconcile(&scene, &painter, None), Some(3));
    }

    #[test]
    fn declarative_focus_requests_do_not_steal_focus_after_manual_navigation() {
        let mut scene = scene(vec![
            node(
                1,
                None,
                Attributes {
                    focus: true,
                    ..stop(0)
                },
            ),
            node(2, None, stop(0)),
        ]);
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
