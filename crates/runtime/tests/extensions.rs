#[path = "support/extensions.rs"]
mod extensions;
use glui::{EndpointLimits, ExecutionPolicy, HostError, HostRegistry};
use glui_bytecode::{Op, abi};
use std::{path::PathBuf, sync::atomic::Ordering::SeqCst};

#[test]
fn malformed_virtual_trees_are_rejected() {
    use glui::{Rect, SemanticsNode, SemanticsRole, SemanticsTree};
    let node = |id, children| SemanticsNode {
        id,
        role: SemanticsRole::Group,
        label: None,
        value: None,
        bounds: Rect::new(0., 0., 1., 1.),
        children,
        actions: vec![],
    };
    let mut tree = SemanticsTree {
        root: 0,
        focused: Some(1),
        nodes: vec![node(0, vec![1]), node(1, vec![])],
    };
    assert!(tree.valid());
    for bad in [vec![0], vec![1, 1], vec![2], vec![]] {
        tree.nodes[0].children = bad;
        assert!(!tree.valid());
    }
    tree.nodes[0].children = vec![1];
    tree.nodes[1].bounds.x0 = f64::NAN;
    assert!(!tree.valid());
    tree.nodes = (0..4097)
        .map(|i| node(i, if i == 4096 { vec![] } else { vec![i + 1] }))
        .collect();
    assert!(!tree.valid());
}

#[test]
fn ordinary_streams_cannot_shadow_surfaces() {
    let mut hosts = HostRegistry::default();
    assert!(
        hosts
            .register_stream(
                "surface:grid",
                Default::default(),
                glui::DeliveryPolicy::Ordered,
                |_, _| Ok(Box::new(()))
            )
            .is_err()
    );
}

#[test]
fn invalid_limits_do_not_replace_a_registered_service() -> anyhow::Result<()> {
    let mut hosts = HostRegistry::default();
    let (tx, rx) = std::sync::mpsc::channel();
    hosts
        .register_bytes(
            "bytes",
            "echo",
            Default::default(),
            ExecutionPolicy::BoundedWorker,
            move |data, _| {
                tx.send(data.to_vec()).unwrap();
                Ok(data.to_vec())
            },
        )
        .unwrap();
    assert!(matches!(
        hosts.register_bytes(
            "bytes",
            "echo",
            EndpointLimits {
                max_in_flight: 0,
                ..Default::default()
            },
            ExecutionPolicy::Service,
            |_, _| Ok(vec![1])
        ),
        Err(HostError::InvalidRequest(_))
    ));
    let mut p = glui_runtime_core::app::input::editor_package();
    p.permissions = vec!["host".into(), "host:bytes".into()];
    p.program.functions[0].registers = 5;
    p.program.functions[0].code = vec![
        Op::Text(0, "bytes".into()),
        Op::Text(1, "echo".into()),
        Op::BitArray(2, vec![]),
        Op::Closure(3, 3, vec![]),
        Op::MakeVariant(4, abi::Effect::HostBytes as u16, vec![0, 1, 2, 3]),
        Op::MakeVariant(0, 0, vec![0, 4]),
        Op::Return(0),
    ];
    let root = tempfile::tempdir()?;
    let file = root.path().join("extension.glui");
    let scenario = root.path().join("extension.smoke");
    std::fs::write(&file, p.encode().unwrap())?;
    std::fs::write(&scenario, "await_idle\n")?;
    glui::smoke(&file, &scenario, hosts)?;
    assert!(rx.try_recv()?.is_empty());
    Ok(())
}

#[test]
#[ignore = "compiled by scripts/check-compiler.sh"]
fn compiled_extensions() -> anyhow::Result<()> {
    let root = PathBuf::from(std::env::var_os("GLUI_DIFFERENTIAL").unwrap());
    let scenario = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../scripts/differential/extensions.smoke");
    for mode in ["template", "fragment"] {
        let (hosts, closed) = extensions::services();
        glui::smoke(
            &root.join(format!("extensions-{mode}/application.glui")),
            &scenario,
            hosts,
        )?;
        assert_eq!(closed.load(SeqCst), 3);
    }
    Ok(())
}
