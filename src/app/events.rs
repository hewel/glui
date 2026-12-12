use anyhow::{Context, Result, bail, ensure};
use ui_vm::Value;

use super::{App, NodeId, Scene};

pub(super) struct Handler {
    pub name: String,
    pub capture: bool,
    pub callback: Value,
}

// The runtime always installs new callbacks. Only changes to the hit targets or
// presentation need to invalidate a retained node's paint cache.
impl PartialEq for Handler {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name && self.capture == other.capture
    }
}

#[derive(PartialEq)]
pub(super) struct Attributes {
    pub id: String,
    pub role: String,
    pub label: String,
    pub mode: String,
    pub scope: String,
    pub image: String,
    pub tab_index: i32,
    pub disabled: bool,
    pub selected: bool,
    pub checked: bool,
    pub invalid: bool,
    pub modal: bool,
    pub prevent_close: bool,
    pub focus: bool,
    pub handlers: Vec<Handler>,
}

impl Default for Attributes {
    fn default() -> Self {
        Self {
            id: String::new(),
            role: String::new(),
            label: String::new(),
            mode: String::new(),
            scope: String::new(),
            image: String::new(),
            tab_index: i32::MIN,
            disabled: false,
            selected: false,
            checked: false,
            invalid: false,
            modal: false,
            prevent_close: false,
            focus: false,
            handlers: Vec::new(),
        }
    }
}

impl Attributes {
    pub(super) fn set(&mut self, key: &str, value: &str) -> Result<()> {
        match key {
            "id" => value.clone_into(&mut self.id),
            "role" => value.clone_into(&mut self.role),
            "label" => value.clone_into(&mut self.label),
            "mode" => value.clone_into(&mut self.mode),
            "scope" => value.clone_into(&mut self.scope),
            "image" => value.clone_into(&mut self.image),
            "icon" => self.image = format!("icon:{value}"),
            "tab_index" => self.tab_index = value.parse().context("invalid tab index")?,
            "disabled" => self.disabled = value.parse()?,
            "selected" => self.selected = value.parse()?,
            "checked" => self.checked = value.parse()?,
            "invalid" => self.invalid = value.parse()?,
            "modal" => self.modal = value.parse()?,
            "prevent_close" => self.prevent_close = value.parse()?,
            "focus" => self.focus = value.parse()?,
            _ => bail!("unknown UI attribute {key:?}"),
        }
        Ok(())
    }

    pub(super) fn listen(&mut self, fields: &[Value]) -> Result<()> {
        let Value::Bool(capture) = fields[2] else {
            bail!("expected capture flag")
        };
        ensure!(
            matches!(fields[3], Value::Closure(_)),
            "expected event callback"
        );
        self.handlers.push(Handler {
            name: fields[1].text()?.to_owned(),
            capture,
            callback: fields[3].clone(),
        });
        Ok(())
    }
}

impl Scene {
    pub(super) fn prevent_close(&self) -> bool {
        self.nodes.iter().any(|node| node.attrs.prevent_close)
    }

    fn ancestry(&self, id: NodeId) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.index.get(&id).copied(), |&i| self.nodes[i].parent)
    }

    pub(super) fn blocked(&self, id: NodeId) -> bool {
        let mut inside = self.modal.is_none();
        let mut found = false;
        for index in self.ancestry(id) {
            found = true;
            if self.nodes[index].attrs.disabled {
                return true;
            }
            inside |= self.modal == Some(index);
        }
        !found || !inside
    }
}

impl App {
    pub(super) fn dispatch(&mut self, id: NodeId, name: &str, data: &str) -> Result<bool> {
        let cleanup = matches!(name, "blur" | "pointer_leave" | "pointer_cancel");
        if self.scene.blocked(id) && (!cleanup || self.scene.node(id).is_none()) {
            return Ok(true);
        }
        // Snapshot only matching listeners before any handler can reorder the tree.
        let mut capture = Vec::new();
        let mut bubble = Vec::new();
        for i in self.scene.ancestry(id) {
            let handlers = &self.scene.nodes[i].attrs.handlers;
            for handler in handlers
                .iter()
                .rev()
                .filter(|h| h.capture && h.name == name)
            {
                capture.push(handler.callback.clone());
            }
            for handler in handlers.iter().filter(|h| !h.capture && h.name == name) {
                bubble.push(handler.callback.clone());
            }
            if Some(i) == self.scene.modal {
                break;
            }
        }
        if capture.is_empty() && bubble.is_empty() {
            return Ok(false);
        }
        self.vm.begin();
        let payload = Value::string(data);
        for callback in capture.iter().rev().chain(&bubble) {
            let result = self.vm.apply(callback, &[&payload])?;
            let Value::Bool(stop) = result.field(1)? else {
                bail!("event handler returned an invalid stop flag")
            };
            self.update(result.field(0)?.clone())?;
            if *stop {
                return Ok(true);
            }
        }
        Ok(self.scene.blocked(id))
    }
}
