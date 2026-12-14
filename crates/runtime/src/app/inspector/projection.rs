use super::{Condition, Filter, Page, Reply, Window};
use crate::app::{Node, access};
use serde_json::{Value, json};

fn bounded(s: &str) -> &str {
    &s[..s.floor_char_boundary(4096)]
}

impl Window<'_> {
    fn version(self) -> Value {
        json!({"window_id":self.key,"vm_incarnation":self.app.vm_incarnation,"scene_revision":self.app.scene_revision})
    }

    pub(super) fn info(self) -> Value {
        let mut info = self.version();
        info["title"] = json!(bounded(&self.app.title));
        info["width"] = json!(self.size.0);
        info["height"] = json!(self.size.1);
        info["scale"] = json!(self.scale);
        info["focused"] = json!(self.focused);
        info["modal_active"] = json!(self.app.scene.modal.is_some());
        info
    }

    pub(super) fn metrics(self) -> Value {
        let mut info = self.version();
        info["frame_us"] = json!(self.app.tools.last_frame.as_micros());
        info["pending"] = json!(!self.app.effects.is_idle());
        info["perf"] = self
            .perf
            .map_or(Value::Null, |m| m.summary(m.backend.unwrap_or("unknown")));
        info
    }

    fn scroll(self, node: &Node) -> Option<Value> {
        let (pos, min, max) = self.app.painter.scroll_range(node.id)?;
        let units = |scale: f64| {
            json!({"scroll_x":pos.x/scale,"scroll_y":pos.y/scale,
            "min_x":min.x/scale,"min_y":min.y/scale,"max_x":max.x/scale,"max_y":max.y/scale})
        };
        Some(json!({"logical":units(self.scale),"physical":units(1.)}))
    }

    fn role(self, n: &Node) -> String {
        if !n.attrs.role.is_empty() {
            return bounded(&n.attrs.role).to_owned();
        }
        format!(
            "{:?}",
            access::role(n, self.app.painter.access_scroll(n.id).is_some())
        )
        .to_ascii_lowercase()
    }

    fn visible(self, n: &Node) -> bool {
        !self.app.painter.is_overlay_hidden(n.id)
    }

    fn summary(self, n: &Node) -> Value {
        let mut reference = self.version();
        reference["node_id"] = json!(n.id);
        if access::is_private(&self.app.scene, n.id) {
            return json!({"ref":reference,"redacted":true,"id":null,"label":null,"text":null});
        }
        let bounds = self.app.painter.bounds_for(n.id).map(|r| json!({"x":r.x0/self.scale,"y":r.y0/self.scale,"width":r.width()/self.scale,"height":r.height()/self.scale}));
        let blocked = self.app.scene.blocked(n.id);
        json!({"ref":reference,"parent_node_id":n.parent.map(|i| self.app.scene.nodes[i].id),
            "kind":format!("{:?}",n.kind),"role":self.role(n),"id":bounded(&n.attrs.id),
            "label":bounded(&n.attrs.label),"text":bounded(&n.text),"bounds":bounds,
            "visible":self.visible(n),"enabled":!blocked,"blocked":blocked,
            "focused":self.app.focused==Some(n.id),"redacted":false})
    }

    pub(super) fn focus(self) -> Value {
        let mut info = self.version();
        info["focused"] = self
            .app
            .focused
            .and_then(|id| self.app.scene.node(id))
            .map_or(Value::Null, |n| self.summary(n));
        info
    }

    pub(super) fn describe(self, id: u64, scroll_only: bool) -> Reply {
        let scene = &self.app.scene;
        let n = scene.node(id).ok_or("not_found")?;
        if access::is_private(scene, id) {
            return if scroll_only {
                Err("not_found")
            } else {
                Ok(json!({"redacted":true}))
            };
        }
        let scroll = self.scroll(n);
        if scroll_only {
            return scroll.ok_or("not_scrollable");
        }
        let mut info = self.summary(n);
        let (live, atomic) = access::live_properties(n, access::role(n, scroll.is_some()));
        info["live"] = json!(live.map(|v| format!("{v:?}").to_ascii_lowercase()));
        info["atomic"] = json!(atomic);
        info["scrollable"] = json!(scroll.is_some());
        info["scroll"] = scroll.unwrap_or_default();
        let index = scene.index[&id];
        info["child_count"] = json!(
            scene
                .nodes
                .iter()
                .filter(|n| n.parent == Some(index))
                .count()
        );
        Ok(info)
    }

    fn accepts(self, n: &Node, f: &Filter) -> bool {
        f.id.as_ref()
            .is_none_or(|id| !id.is_empty() && n.attrs.id == *id)
            && f.focused
                .is_none_or(|b| b == (self.app.focused == Some(n.id)))
            && (!f.visible_only.unwrap_or(false) || self.visible(n))
            && f.role
                .as_ref()
                .is_none_or(|role| self.role(n).eq_ignore_ascii_case(role))
            && f.text_contains.as_ref().is_none_or(|s| contains(n, s))
    }

    pub(super) fn page(
        self,
        page: &Page,
        root: Option<u64>,
        depth: Option<usize>,
        filter: Option<&Filter>,
    ) -> Reply {
        let scene = &self.app.scene;
        let start = match root {
            Some(id) => {
                let i = *scene.index.get(&id).ok_or("not_found")?;
                if scene.nodes[i]
                    .parent
                    .is_some_and(|p| access::is_private(scene, scene.nodes[p].id))
                {
                    return Err("not_found");
                }
                i
            }
            None => 0,
        };
        let cursor = page.cursor.unwrap_or(0);
        let limit = page.limit.unwrap_or(100).clamp(1, 200);
        let mut nodes = Vec::new();
        let mut skipped = 0;
        let mut more = false;
        let mut ancestors = Vec::new();
        let mut collapsed = None;
        // Scene order is preorder. Skip whole branches before counting matches,
        // so neither cursor offsets nor predicates disclose private descendants.
        for (i, n) in scene.nodes.iter().enumerate().skip(start) {
            if root.is_some() && i != start && n.parent.is_none_or(|p| p < start) {
                break;
            }
            if collapsed.is_some_and(|index| n.parent.is_some_and(|p| p >= index)) {
                continue;
            }
            collapsed = None;
            while !ancestors.is_empty() && ancestors.last().copied() != n.parent {
                ancestors.pop();
            }
            let private = access::is_private(scene, n.id);
            if private || depth == Some(ancestors.len()) {
                collapsed = Some(i);
            }
            ancestors.push(i);
            if filter.is_some_and(|f| private || !self.accepts(n, f)) {
                continue;
            }
            if skipped < cursor {
                skipped += 1;
                continue;
            }
            if nodes.len() == limit {
                more = true;
                break;
            }
            nodes.push(self.summary(n));
        }
        let mut result = self.version();
        result["next_cursor"] = json!(more.then(|| cursor + nodes.len()));
        result["has_more"] = json!(more);
        result["nodes"] = Value::Array(nodes);
        Ok(result)
    }

    pub(super) fn matches(self, condition: &Condition) -> bool {
        let scene = &self.app.scene;
        match condition {
            Condition::Revision { scene_revision_gt } => {
                self.app.scene_revision > *scene_revision_gt
            }
            Condition::Idle { .. } => self.app.effects.is_idle(),
            Condition::Focus { focused_id } => self
                .app
                .focused
                .and_then(|id| scene.node(id))
                .is_some_and(|n| {
                    !access::is_private(scene, n.id)
                        && !focused_id.is_empty()
                        && n.attrs.id == *focused_id
                }),
            Condition::Node { node_id } => {
                !node_id.is_empty()
                    && scene
                        .nodes
                        .iter()
                        .any(|n| !access::is_private(scene, n.id) && n.attrs.id == *node_id)
            }
            Condition::Role {
                role,
                text_contains,
            } => scene.nodes.iter().any(|n| {
                !access::is_private(scene, n.id)
                    && self.role(n).eq_ignore_ascii_case(role)
                    && text_contains.as_ref().is_none_or(|s| contains(n, s))
            }),
        }
    }
}

fn contains(n: &Node, text: &str) -> bool {
    n.text.contains(text) || n.attrs.label.contains(text)
}
