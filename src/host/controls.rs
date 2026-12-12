use std::collections::HashMap;

use blitz_dom::{BaseDocument, DocumentMutator, Node, NodeId, QualName, local_name, ns};

use crate::protocol::Id;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Control {
    Other,
    Input,
    Textarea,
    Checkable,
    UnsupportedInput,
}

impl Control {
    pub(super) fn for_tag(tag: &str) -> Self {
        match tag {
            "input" => Self::Input,
            "textarea" => Self::Textarea,
            _ => Self::Other,
        }
    }

    pub(super) fn with_type(self, kind: Option<&str>) -> Self {
        match self {
            Self::Textarea | Self::Other => self,
            _ => match kind {
                None
                | Some("text" | "password" | "number" | "search" | "tel" | "email" | "url") => {
                    Self::Input
                }
                Some("checkbox" | "radio") => Self::Checkable,
                _ => Self::UnsupportedInput,
            },
        }
    }

    pub(super) fn for_node(node: &Node) -> Self {
        node.element_data().map_or(Self::Other, |el| {
            Self::for_tag(&el.name.local).with_type(el.attr(local_name!("type")))
        })
    }
}

enum Model {
    Text(String),
    Checked(bool),
}

/// The editor can change without a JS patch (a rejected message, a static
/// model, or another radio being selected). Keep only controlled nodes here.
#[derive(Default)]
pub(super) struct Controls(HashMap<Id, Model>);

impl Controls {
    pub(super) fn forget(&mut self, id: Id) {
        self.0.remove(&id);
    }

    pub(super) fn set(
        &mut self,
        dom: &mut DocumentMutator<'_>,
        id: Id,
        node: NodeId,
        name: &str,
        value: Option<&str>,
    ) {
        if name == "checked" {
            let checked = value == Some("true");
            dom.set_checked(node, checked);
            if value.is_some() {
                self.0.insert(id, Model::Checked(checked));
            } else {
                self.forget(id);
            }
        } else if Control::for_node(dom.doc.get_node(node).unwrap()) == Control::Checkable {
            // On a checkbox/radio `value` is the submitted string, not checkedness.
            let attr = QualName::new(None, ns!(), local_name!("value"));
            match value {
                Some(text) => dom.set_attribute(node, attr, text),
                None => dom.clear_attribute(node, attr),
            }
        } else {
            dom.set_input_value(node, value.unwrap_or_default());
            if let Some(text) = value {
                match self.0.get_mut(&id) {
                    Some(Model::Text(previous)) => text.clone_into(previous),
                    _ => {
                        self.0.insert(id, Model::Text(text.to_owned()));
                    }
                }
            } else {
                self.forget(id);
            }
        }
    }

    pub(super) fn reconcile(&self, doc: &mut BaseDocument, ids: &HashMap<Id, NodeId>, id: Id) {
        let Some(&native) = ids.get(&id) else { return };
        let Some(el) = doc.get_node(native).and_then(Node::element_data) else {
            return;
        };
        if el.attr(local_name!("type")) == Some("radio")
            && let Some(name) = el.attr(local_name!("name"))
        {
            // A native radio activation also clears its siblings without emitting
            // their own input events. Reconcile the whole affected group.
            let changes = self
                .0
                .iter()
                .filter_map(|(other, model)| {
                    let Model::Checked(checked) = model else {
                        return None;
                    };
                    let radio = ids[other];
                    let peer = doc.get_node(radio)?.element_data()?;
                    (peer.attr(local_name!("type")) == Some("radio")
                        && peer.attr(local_name!("name")) == Some(name)
                        && peer.checkbox_input_checked() != Some(*checked))
                    .then_some((radio, *checked))
                })
                .collect::<Vec<_>>();
            if !changes.is_empty() {
                let mut dom = doc.mutate();
                for (node, checked) in changes {
                    dom.set_checked(node, checked);
                }
            }
            return;
        }
        match self.0.get(&id) {
            Some(Model::Text(text))
                if el
                    .text_input_data()
                    .is_some_and(|input| input.editor.text() != text.as_str()) =>
            {
                doc.mutate().set_input_value(native, text);
            }
            Some(Model::Checked(checked)) if el.checkbox_input_checked() != Some(*checked) => {
                doc.mutate().set_checked(native, *checked);
            }
            _ => {}
        }
    }
}
