#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemPreferences {
    pub reduced_motion: bool,
    pub high_contrast: bool,
    pub accent: Option<u32>,
    pub color_scheme: Option<bool>,
    pub locale: String,
}

impl Default for SystemPreferences {
    fn default() -> Self {
        Self {
            reduced_motion: false,
            high_contrast: false,
            accent: None,
            color_scheme: None,
            locale: "en".into(),
        }
    }
}
pub fn is_rtl(locale: &str) -> bool {
    let mut subtags = locale.split(['-', '_', '.', '@']);
    let language = subtags.next().unwrap_or("");
    if let Some(script) = subtags
        .next()
        .filter(|tag| tag.len() == 4 && tag.bytes().all(|ch| ch.is_ascii_alphabetic()))
    {
        return ["arab", "hebr", "thaa", "nkoo", "adlm", "syrc"]
            .iter()
            .any(|value| script.eq_ignore_ascii_case(value));
    }
    [
        "ar", "fa", "he", "iw", "ur", "ps", "dv", "yi", "ckb", "sd", "ug",
    ]
    .iter()
    .any(|value| language.eq_ignore_ascii_case(value))
}
pub fn is_password(node: &Node) -> bool {
    node.attrs.mode == "password" || node.attrs.role == "password"
}
pub fn ancestry(scene: &Scene, id: NodeId) -> impl Iterator<Item = &Node> {
    std::iter::successors(scene.node(id), move |node| {
        node.parent.map(|parent| &scene.nodes[parent])
    })
}

pub fn is_private(scene: &Scene, id: NodeId) -> bool {
    ancestry(scene, id).any(|node| node.attrs.a11y_private || is_password(node))
}

use super::{Node, NodeId, Scene};
