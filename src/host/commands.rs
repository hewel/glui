use blitz_dom::{BaseDocument, NodeId, ScrollBehavior::Instant, ScrollLogicalPosition::Nearest};

use super::nodes::Nodes;
use crate::protocol::Op;

pub(super) fn apply(document: &mut BaseDocument, nodes: &Nodes, commands: &[&Op<'_>]) {
    if commands.is_empty() {
        return;
    }
    // One layout after the entire structural batch. Resolve logical IDs again:
    // a command's target may have been removed later in the same render.
    document.resolve_at_frame_time();
    for command in commands {
        match command {
            Op::Focus(id) => {
                if let Some(node) = nodes.native(*id)
                    && document.get_node(node).is_some_and(|n| n.is_focussable())
                {
                    document.set_focus_to(node);
                }
            }
            Op::ScrollTo(id, x, y) => {
                if let Some(node) = nodes.native(*id) {
                    document.scroll_to(node, (*x).into(), (*y).into(), Instant);
                }
            }
            Op::ScrollIntoView(id) => {
                if let Some(node) = nodes.native(*id) {
                    reveal(document, node);
                }
            }
            _ => unreachable!("not a layout command"),
        }
    }
}

fn nearest(start: f64, end: f64) -> f64 {
    if start.signum() != end.signum() {
        0.0
    } else if start.abs() < end.abs() {
        start
    } else {
        end
    }
}

fn reveal(document: &mut BaseDocument, target: NodeId) {
    // beta.7 scroll_into_view only handles the viewport. Bring the target
    // through each inner scrollport first, from the inside out.
    let mut ancestor = document.get_node(target).and_then(|node| node.parent);
    while let Some(id) = ancestor {
        let Some(node) = document.get_node(id) else {
            break;
        };
        ancestor = node.parent;
        if !node.is_scroll_container() {
            continue;
        }
        let (Some(item), Some(port)) = (
            document.get_client_bounding_rect(target),
            document.get_client_bounding_rect(id),
        ) else {
            continue;
        };
        let border = node.final_layout().border;
        let x = item.x - port.x - f64::from(border.left);
        let y = item.y - port.y - f64::from(border.top);
        let dx = nearest(x, x + item.width - f64::from(node.client_width()));
        let dy = nearest(y, y + item.height - f64::from(node.client_height()));
        if dx != 0.0 || dy != 0.0 {
            document.scroll_by(id, dx, dy, Instant);
        }
    }
    document.scroll_into_view(target, Instant, Nearest, Nearest);
}
