//! Native document setup and the mapping from logical IDs to Blitz nodes.
mod commands;
mod controls;
pub(crate) mod nodes;

use anyhow::{Context, Result, ensure};
use blitz_dom::{BaseDocument, DocumentConfig, NodeId, QualName, local_name, ns};
use blitz_traits::shell::Viewport;

use crate::protocol::Op;
use nodes::Nodes;

#[cfg(feature = "parallel-layout")]
fn layout_fonts() -> blitz_dom::FontContext {
    use fontique::{Blob, Script};
    use std::sync::Arc;

    let mut fonts = blitz_dom::FontContext::new();
    // Supplying our own context bypasses Blitz's registration of the marker font.
    fonts
        .collection
        .register_fonts(Blob::new(Arc::new(blitz_dom::BULLET_FONT) as _), None);

    // Resolve common fallbacks once before Blitz clones the cache for its workers.
    for script in [*b"Latn", *b"Zyyy", *b"Hani"] {
        fonts
            .collection
            .fallback_families(Script::from_bytes(script))
            .next();
    }
    fonts
}

// The shell is fixed: only the body receives mutations from the guest.
pub(crate) fn document(size: (u32, u32), css: &str) -> (BaseDocument, NodeId) {
    let mut document = BaseDocument::new(DocumentConfig {
        #[cfg(feature = "parallel-layout")]
        font_ctx: Some(layout_fonts()),
        viewport: Some(Viewport {
            window_size: size,
            ..Viewport::default()
        }),
        ..DocumentConfig::default()
    });
    let root = document.root_node().id;
    let mut dom = document.mutate();
    let tag = |name| QualName::new(None, ns!(html), name);
    let html = dom.create_element(tag(local_name!("html")), Vec::new());
    let head = dom.create_element(tag(local_name!("head")), Vec::new());
    let body = dom.create_element(tag(local_name!("body")), Vec::new());
    dom.append_children(root, &[html]);
    dom.append_children(html, &[head, body]);
    if !css.is_empty() {
        let style = dom.create_element(tag(local_name!("style")), Vec::new());
        let text = dom.create_text_node(css);
        dom.append_children(style, &[text]);
        dom.append_children(head, &[style]);
    }
    drop(dom);
    (document, body)
}

/// Validate the entire guest batch against the current tree before the first mutation.
pub(super) fn publish(
    nodes: &mut Nodes,
    document: &mut BaseDocument,
    ops: &[Op<'_>],
    disposing: bool,
) -> Result<usize> {
    let remaining = if ops.is_empty() {
        nodes.len()
    } else {
        nodes.preflight(document, ops).context("preflight")?
    };
    if disposing {
        ensure!(remaining == 1, "preflight: incomplete disposal");
    }
    nodes.replay(document, ops).context("replay")?;
    Ok(ops.len())
}
