use super::list::PaintList;
use super::*;
use crate::app::Identity;
use glui_bytecode::StyleRule;
use glui_vm::Value;
pub fn parity(
    painter: &mut Painter,
    scene: &Scene,
    size: (u32, u32),
    scale: f64,
    focus: Option<NodeId>,
    pressed: Option<NodeId>,
) -> PaintList {
    use anyrender::ImageRenderer;
    use anyrender_vello_cpu::VelloCpuImageRenderer;
    let mut renderer = VelloCpuImageRenderer::new(size.0, size.1);
    let mut direct = Vec::new();
    let mut lowered = Vec::new();
    let mut list = PaintList::default();
    painter.paint_list(scene, &mut list, size, scale, None, focus, pressed);
    renderer.render_to_vec(
        |target| painter.paint(scene, target, size, scale, None, focus, pressed),
        &mut direct,
    );
    renderer.reset();
    renderer.render_to_vec(|target| list.lower_to(target), &mut lowered);
    assert_eq!(direct.len(), size.0 as usize * size.1 as usize * 4);
    assert_eq!(direct.len(), lowered.len());
    if direct != lowered {
        let differences = direct
            .chunks_exact(4)
            .zip(lowered.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        let max = direct
            .iter()
            .zip(&lowered)
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        panic!(
            "{differences} different pixels, maximum channel difference {max}: {:?}",
            list.census()
        );
    }
    list
}
pub fn node(id: NodeId, kind: Kind, parent: Option<usize>, properties: &[(&str, i64)]) -> Node {
    let mut style = glui_bytecode::Style::default();
    for &(field, value) in properties {
        style
            .property(StyleRule::default(), field, [value, 0, 0, 0])
            .unwrap();
    }
    Node {
        id,
        kind,
        parent,
        identity: Identity::Root,
        keyed_container: false,
        style: style.into(),
        text: String::new(),
        placeholder: String::new(),
        click: (kind == Kind::Button).then_some(Value::Int(0)),
        input: None,
        render: None,
        attrs: Default::default(),
    }
}

pub fn resolved(scene: &Scene) -> Vec<crate::app::style::Resolved> {
    let mut styles = Vec::new();
    for node in &scene.nodes {
        styles.push(
            node.style
                .resolve(node.parent.map(|p| &styles[p]), 0, 640., false),
        );
    }
    styles
}
