use super::paint::{BoxShape, fixtures::parity, list::*};
use crate::app::NativeExt;
use kurbo::Rect;
use peniko::Color;
#[test]
#[ignore = "requires compiled examples and GLUI_BENCH_NATIVE pointing to frozen benchmark packages"]
fn typed_paint_workloads() -> anyhow::Result<()> {
    use crate::app::{
        App, Effects, smoke,
        window::input::{Input, activate},
    };
    use std::path::PathBuf;
    println!(
        "bytes list={} item={} batch={} clip={} border={} ring={} shadow={} run={} glyph={} vector={} image={} gradient={}",
        size_of::<PaintList>(),
        size_of::<PaintItem>(),
        size_of::<Batch>(),
        size_of::<ClipShape>(),
        size_of::<Border>(),
        size_of::<Ring>(),
        size_of::<BoxShadow>(),
        size_of::<GlyphRun>(),
        size_of::<anyrender::Glyph>(),
        size_of::<Vector>(),
        size_of::<(Rect, peniko::ImageBrush)>(),
        size_of::<(BoxShape, (Color, Color, i32))>()
    );
    let native = PathBuf::from(std::env::var_os("GLUI_BENCH_NATIVE").unwrap());
    let examples = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../build");
    for name in ["app_1000", "list_10000", "gallery", "notepad", "design"] {
        let root = if name.ends_with('0') {
            &native
        } else {
            &examples
        };
        let bytes = std::fs::read(root.join(format!("{name}.glui")))?;
        let package = glui_bytecode::Package::decode(&bytes).map_err(anyhow::Error::msg)?;
        let dir = tempfile::tempdir()?;
        let effects = Effects::at(&package.namespace, dir.path())?;
        let mut app = App::new(package, None, 1, effects, "main", None)?;
        let mut input = Input::headless();
        let mut check = |app: &mut App, label: &str| -> anyhow::Result<()> {
            smoke::settled(app, &mut input, false)?;
            let list = parity(&mut app.painter, &app.scene, app.size, 1., None, None);
            let c = list.census();
            println!(
                "{label} {:?}: {c:?} items={} diff=0 max=0",
                app.size,
                list.items.len()
            );
            assert!(c.runs > 0 && c.rect_clips > 0 && c.rects + c.rounded > 0);
            for batch in &list.batches {
                for item in &list.items[batch.items.clone()] {
                    if let PaintItem::Vector(i) = item {
                        let node = app.scene.node(batch.node_id.unwrap()).unwrap();
                        match list.vectors[*i].source {
                            VectorSource::Canvas { .. } => assert!(!node.attrs.canvas.is_empty()),
                            VectorSource::Icon(..) => assert!(!node.attrs.image.is_empty()),
                        }
                    }
                }
            }
            Ok(())
        };
        if name == "app_1000" {
            check(&mut app, "Overview")?;
            for (button, label) in [("Messages", "Messages"), ("Export", "Export Menu")] {
                let id = app
                    .scene
                    .nodes
                    .iter()
                    .find(|n| n.text == button)
                    .unwrap()
                    .id;
                activate(&mut app, id, "click", "")?;
                if button == "Messages" {
                    assert!(
                        app.scene
                            .nodes
                            .iter()
                            .filter(|n| n.text == "Messages")
                            .count()
                            >= 2
                    );
                } else {
                    assert!(app.scene.nodes.iter().any(|n| n.text == "Export CSV"));
                }
                check(&mut app, label)?;
            }
        } else {
            check(&mut app, name)?;
        }
    }
    Ok(())
}
