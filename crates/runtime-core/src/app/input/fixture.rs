use glui_bytecode::{Content, Function, Kind, Op, Package, Program, Site, Template};
pub fn editor_package() -> Package {
    let function = |name: &str, arity, code| Function {
        name: name.into(),
        arity,
        registers: 4,
        code,
        locations: vec![],
    };
    // Init queues a title change; update replaces the model with the message.
    Package {
        namespace: "isolation".into(),
        permissions: vec![],
        symbols: Default::default(),
        assets: Default::default(),
        window: glui_bytecode::Window {
            title: "Editor".into(),
            width: 640,
            height: 480,
        },
        template: Template {
            keyframes: vec![],
            subs: vec![glui_bytecode::SubTemplate {
                params: 0,
                sites: vec![Site {
                    parent: None,
                    content: Content::Element {
                        kind: Kind::Column,
                        style: 0,
                        text: String::new(),
                        placeholder: String::new(),
                        binding: None,
                        click: None,
                        input: None,
                    },
                    modifiers: vec![],
                }],
            }],
            styles: vec![Default::default()],
        },
        program: Program {
            functions: vec![
                function(
                    "init",
                    0,
                    vec![
                        Op::Text(0, "unsaved".into()),
                        Op::Text(1, "title".into()),
                        Op::MakeVariant(2, 17, vec![1, 0]),
                        Op::MakeVariant(3, 0, vec![0, 2]),
                        Op::Return(3),
                    ],
                ),
                function(
                    "update",
                    2,
                    vec![
                        Op::MakeVariant(2, 0, vec![]),
                        Op::MakeVariant(3, 0, vec![1, 2]),
                        Op::Return(3),
                    ],
                ),
                function(
                    "subscriptions",
                    1,
                    vec![
                        Op::Text(1, "window_error".into()),
                        Op::Closure(2, 3, vec![]),
                        Op::MakeVariant(3, 12, vec![1, 2]),
                        Op::Return(3),
                    ],
                ),
                function("error", 1, vec![Op::Return(0)]),
            ],
            init: 0,
            update: 1,
            slots: vec![],
            effects: true,
            subscriptions: Some(2),
            model_schema: String::new(),
        },
    }
}
