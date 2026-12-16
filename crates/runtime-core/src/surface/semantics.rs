use super::{InputDisposition, Rect};
use std::collections::{HashMap, HashSet};

pub trait SurfaceSemantics {
    fn snapshot(&self) -> SemanticsTree;
    fn perform(&mut self, action: SemanticsAction) -> InputDisposition;
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SemanticsRole {
    Group,
    Grid,
    Row,
    Cell,
    Button,
    Label,
    TextInput,
    Slider,
    List,
    ListItem,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SemanticsActionKind {
    Focus,
    Click,
    Increment,
    Decrement,
    SetValue,
}
pub struct SemanticsAction {
    pub id: u64,
    pub kind: SemanticsActionKind,
    pub value: Option<String>,
}
pub struct SemanticsNode {
    pub id: u64,
    pub role: SemanticsRole,
    pub label: Option<String>,
    pub value: Option<String>,
    pub bounds: Rect,
    pub children: Vec<u64>,
    pub actions: Vec<SemanticsActionKind>,
}
pub struct SemanticsTree {
    pub root: u64,
    pub nodes: Vec<SemanticsNode>,
    pub focused: Option<u64>,
}
impl SemanticsTree {
    pub fn valid(&self) -> bool {
        if self.nodes.is_empty() || self.nodes.len() > 4096 {
            return false;
        }
        let mut index = HashMap::with_capacity(self.nodes.len());
        let mut edges = 0;
        let mut bytes = 0;
        for n in &self.nodes {
            edges += n.children.len();
            bytes +=
                n.label.as_ref().map_or(0, String::len) + n.value.as_ref().map_or(0, String::len);
            if edges >= self.nodes.len()
                || bytes > 1 << 20
                || !n.bounds.is_finite()
                || n.bounds.width() < 0.
                || n.bounds.height() < 0.
                || n.actions.len() > 5
                || n.actions
                    .iter()
                    .enumerate()
                    .any(|(i, a)| n.actions[..i].contains(a))
                || index.insert(n.id, n).is_some()
            {
                return false;
            }
        }
        let mut seen = HashSet::with_capacity(index.len());
        let mut stack = vec![self.root];
        while let Some(id) = stack.pop() {
            let Some(node) = index.get(&id) else {
                return false;
            };
            if !seen.insert(id) {
                return false;
            }
            stack.extend_from_slice(&node.children);
        }
        seen.len() == index.len() && self.focused.is_none_or(|id| seen.contains(&id))
    }
}
