// Included by both the Gleam lowering pass and the native window host.
use serde::{Deserialize, Serialize};

#[derive(Default, Serialize, Deserialize)]
pub struct Template {
    pub nodes: Vec<Node>,
    pub styles: Vec<Style>,
    pub bindings: Vec<(usize, usize)>, // (text node, slot)
}

#[derive(Serialize, Deserialize)]
pub struct Node {
    pub parent: Option<usize>,
    pub kind: Kind,
    pub style: usize,
    pub text: String,
    pub click: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Column,
    Row,
    Button,
    Text,
}

#[derive(Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Style {
    pub bg: Option<u32>,
    pub hover_bg: Option<u32>,
    pub color: Option<u32>,
    pub size: Option<u16>,
    pub padding: u16,
    pub gap: u16,
    pub radius: u16,
    pub width: Option<u16>,
    pub height: Option<u16>,
}
