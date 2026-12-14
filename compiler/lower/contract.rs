use super::{Result, Worklist, find_function};
use crate::{
    ast::{TypedCustomType, TypedFunction},
    build::Module,
    type_::{Type, TypeVar, collapse_links, unbound_var, unify},
};
use src_span::SrcSpan;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
    sync::Arc,
};

pub(super) struct Contract<'a> {
    pub init: &'a TypedFunction,
    pub update: &'a TypedFunction,
    pub subscriptions: Option<&'a TypedFunction>,
    pub effects: bool,
    pub model_schema: String,
    pub project_model: bool,
}

impl<'a> Contract<'a> {
    pub(super) fn check(
        work: &Worklist<'a>,
        entry: &'a Module,
        view: &'a TypedFunction,
    ) -> Result<Self> {
        let [view_model] = view.arguments.as_slice() else {
            return Err((view.location, "Expected one model argument on view."));
        };
        if !view.publicity.is_public() {
            return Err((view.location, "Export a public view(model) function."));
        }
        let (init, _) = Worklist::entry::<0>(
            entry,
            "init",
            view.location,
            "Export a public init() function.",
        )?;
        let (update, [update_model, update_message]) = Worklist::entry::<2>(
            entry,
            "update",
            view.location,
            "Export a public update(model, message) function.",
        )?;

        // Instantiate independently inferred function types, retaining constraints
        // between argument and return types without mutating the typed module.
        let mut types = Instances::default();
        let init_result = types.instantiate(&init.return_type);
        types.vars.clear();
        let update_result = types.instantiate(&update.return_type);
        let model = types.instantiate(&update_model.type_);
        let message = types.instantiate(&update_message.type_);
        types.vars.clear();
        let view_model_type = types.instantiate(&view_model.type_);
        let view_result = types.instantiate(&view.return_type);
        let view_message = parameter(&view_result, "glui", "Node").ok_or((
            view.location,
            "Expected view(model) to return glui.Node(message).",
        ))?;

        let (init_model, init_message) = result_shape(&init_result);
        let (updated_model, updated_message) = result_shape(&update_result);
        let effects = init_message.is_some() || updated_message.is_some();
        if init_message.is_some() != updated_message.is_some() {
            return Err((
                update.location,
                "Both init and update must return the model, or both return #(model, effect.Effect(message)).",
            ));
        }
        if effects {
            for (name, abi) in EFFECT_TYPES {
                verify_abi(work, "glui/effect", name, abi, init.location)?;
            }
        }
        for (other, location) in [
            (init_model, init.location),
            (updated_model, update.location),
            (&view_model_type, view_model.location),
        ] {
            require(
                &model,
                other,
                location,
                "init, update, and view must use the same model type.",
            )?;
        }
        for (other, location) in [
            (Some(view_message), update_message.location),
            (init_message, init.location),
            (updated_message, update.location),
        ] {
            if let Some(other) = other {
                require(
                    &message,
                    other,
                    location,
                    "update, view, and effects must use the same message type.",
                )?;
            }
        }

        let subscriptions = if find_function(entry, "subscriptions").is_some() {
            let (function, [arg]) = Worklist::entry::<1>(
                entry,
                "subscriptions",
                view.location,
                "Export subscriptions(model) as a public one-argument function.",
            )?;
            types.vars.clear();
            let input = types.instantiate(&arg.type_);
            let output = types.instantiate(&function.return_type);
            let subscription_message = parameter(&output, "glui/subscription", "Subscription")
                .ok_or((
                    function.location,
                    "Expected subscriptions(model) to return subscription.Subscription(message).",
                ))?;
            verify_abi(
                work,
                "glui/subscription",
                "Subscription",
                SUBSCRIPTION_ABI,
                function.location,
            )?;
            require(
                &model,
                &input,
                arg.location,
                "subscriptions must accept the application's model type.",
            )?;
            require(
                &message,
                subscription_message,
                function.location,
                "subscriptions must use the application's message type.",
            )?;
            Some(function)
        } else {
            None
        };

        let model = collapse_links(model);
        // A slot may project a model field inside a closure only if it is safe
        // to read that field before the closure's matching branch is evaluated.
        let project_model = match model.as_ref() {
            Type::Tuple { .. } => true,
            Type::Named { module, name, .. } => {
                definition(work, module, name).is_some_and(|type_| type_.constructors.len() == 1)
            }
            _ => false,
        };
        Ok(Self {
            init,
            update,
            subscriptions,
            effects,
            model_schema: Schema::for_model(work, entry, &model).unwrap_or_default(),
            project_model,
        })
    }
}

fn parameter<'a>(ty: &'a Type, module: &str, name: &str) -> Option<&'a Arc<Type>> {
    let Type::Named {
        module: actual_module,
        name: actual_name,
        arguments,
        ..
    } = ty
    else {
        return None;
    };
    match arguments.as_slice() {
        [argument] if actual_module == module && actual_name == name => Some(argument),
        _ => None,
    }
}

fn result_shape(ty: &Arc<Type>) -> (&Arc<Type>, Option<&Arc<Type>>) {
    if let Type::Tuple { elements } = ty.as_ref()
        && let [model, effect] = elements.as_slice()
        && let Some(message) = parameter(effect, "glui/effect", "Effect")
    {
        return (model, Some(message));
    }
    (ty, None)
}

fn require(
    ty: &Arc<Type>,
    other: &Arc<Type>,
    location: SrcSpan,
    error: &'static str,
) -> Result<()> {
    unify(ty.clone(), other.clone()).map_err(|_| (location, error))
}

// Constructor order is the native host's wire tag; an arbitrary module with the
// same nominal type name must not accidentally be decoded as the SDK.
const EFFECT_ABI: &[(&str, usize)] = &[
    ("None", 0),
    ("Batch", 1),
    ("Sequence", 1),
    ("Named", 2),
    ("Cancel", 1),
    ("Send", 1),
    ("After", 2),
    ("Focus", 1),
    ("Http", 2),
    ("Read", 2),
    ("Persist", 3),
    ("Remove", 2),
    ("ReadFile", 2),
    ("WriteFile", 3),
    ("RemoveFile", 2),
    ("ReadClipboard", 1),
    ("WriteClipboard", 2),
    ("Window", 2),
    ("ListFiles", 2),
    ("CreateFile", 3),
    ("MakeDirectory", 2),
    ("RemoveDirectory", 2),
    ("DbExecute", 4),
    ("DbQuery", 4),
    ("DbPage", 5),
    ("Notify", 3),
    ("PickFile", 1),
    ("OpenLink", 2),
    ("Markdown", 2),
    ("Scope", 2),
    ("CancelScope", 1),
    ("Host", 4),
    ("Sidecar", 4),
];

type ConstructorAbi = &'static [(&'static str, usize)];

const EFFECT_TYPES: &[(&str, ConstructorAbi)] = &[
    ("Effect", EFFECT_ABI),
    ("Request", &[("Request", 5)]),
    ("Response", &[("Response", 3)]),
    ("FileEntry", &[("FileEntry", 3)]),
    ("Page", &[("Page", 3)]),
    (
        "SqlValue",
        &[
            ("SqlNull", 0),
            ("SqlInt", 1),
            ("SqlFloat", 1),
            ("SqlText", 1),
            ("SqlBlob", 1),
        ],
    ),
    (
        "Error",
        &[
            ("NotFound", 0),
            ("InvalidPath", 0),
            ("PermissionDenied", 0),
            ("Timeout", 0),
            ("Network", 1),
            ("Io", 1),
            ("Clipboard", 1),
            ("InvalidRequest", 1),
            ("AlreadyExists", 0),
            ("Database", 1),
            ("Platform", 1),
        ],
    ),
];

const SUBSCRIPTION_ABI: &[(&str, usize)] = &[
    ("None", 0),
    ("Batch", 1),
    ("Every", 2),
    ("File", 2),
    ("Resize", 1),
    ("Focus", 1),
    ("Key", 2),
    ("Keys", 1),
    ("Background", 1),
    ("Open", 1),
    ("Close", 1),
    ("Theme", 1),
    ("Platform", 2),
    ("Frame", 1),
    ("Scope", 2),
    ("WindowMessage", 2),
];

fn verify_abi(
    work: &Worklist<'_>,
    module: &str,
    name: &str,
    abi: &[(&str, usize)],
    location: SrcSpan,
) -> Result<()> {
    if definition(work, module, name).is_some_and(|def| {
        def.constructors
            .iter()
            .map(|c| (c.name.as_str(), c.arguments.len()))
            .eq(abi.iter().copied())
    }) {
        Ok(())
    } else {
        Err((
            location,
            "This app requires matching glui effect and subscription types.",
        ))
    }
}

#[derive(Default)]
struct Instances {
    vars: BTreeMap<u64, Arc<Type>>,
    next_id: u64,
}

impl Instances {
    fn instantiate(&mut self, ty: &Arc<Type>) -> Arc<Type> {
        let ty = collapse_links(ty.clone());
        let cloned = match ty.as_ref() {
            Type::Var { type_ } => {
                let id = match &*type_.borrow() {
                    TypeVar::Generic { id } | TypeVar::Unbound { id } => *id,
                    TypeVar::Link { .. } => unreachable!("links already collapsed"),
                };
                return self
                    .vars
                    .entry(id)
                    .or_insert_with(|| {
                        let id = self.next_id;
                        self.next_id += 1;
                        unbound_var(id)
                    })
                    .clone();
            }
            Type::Tuple { elements } => Type::Tuple {
                elements: self.arguments(elements),
            },
            Type::Fn { arguments, return_ } => Type::Fn {
                arguments: self.arguments(arguments),
                return_: self.instantiate(return_),
            },
            Type::Named {
                publicity,
                package,
                module,
                name,
                arguments,
                ..
            } => Type::Named {
                publicity: publicity.clone(),
                package: package.clone(),
                module: module.clone(),
                name: name.clone(),
                arguments: self.arguments(arguments),
                inferred_variant: None,
            },
        };
        Arc::new(cloned)
    }

    fn arguments(&mut self, arguments: &[Arc<Type>]) -> Vec<Arc<Type>> {
        arguments.iter().map(|ty| self.instantiate(ty)).collect()
    }
}

fn definition<'a>(work: &Worklist<'a>, module: &str, name: &str) -> Option<&'a TypedCustomType> {
    work.modules
        .get(module)?
        .ast
        .definitions
        .custom_types
        .iter()
        .find(|ty| ty.name == name)
}

struct Schema<'w, 'a> {
    work: &'w Worklist<'a>,
    pending: BTreeSet<(&'a str, &'a str)>,
    seen: BTreeSet<(&'a str, &'a str)>,
    out: String,
}

impl<'w, 'a> Schema<'w, 'a> {
    fn for_model(work: &'w Worklist<'a>, entry: &Module, ty: &Arc<Type>) -> Option<String> {
        let mut schema = Self {
            work,
            pending: BTreeSet::new(),
            seen: BTreeSet::new(),
            out: format!("{}:{}=", entry.ast.type_info.package, entry.name),
        };
        schema.ty(ty, &[])?;
        while let Some((module, name)) = schema.pending.pop_first() {
            let _ = schema.seen.insert((module, name));
            let def = definition(work, module, name)?;
            let _ = write!(
                schema.out,
                ";{module}.{name}/{}=",
                def.typed_parameters.len()
            );
            for record in &def.constructors {
                let _ = write!(schema.out, "{}(", record.name);
                for field in &record.arguments {
                    if let Some((_, label)) = &field.label {
                        let _ = write!(schema.out, "{label}:");
                    }
                    schema.ty(&field.type_, &def.typed_parameters)?;
                    schema.out.push(',');
                }
                schema.out.push(')');
            }
        }
        Some(schema.out)
    }

    fn ty(&mut self, ty: &Arc<Type>, parameters: &[Arc<Type>]) -> Option<()> {
        let ty = collapse_links(ty.clone());
        match ty.as_ref() {
            Type::Fn { .. } => return None,
            Type::Var { .. } => {
                let index = parameters
                    .iter()
                    .position(|param| collapse_links(param.clone()) == ty)?;
                let _ = write!(self.out, "${index}");
            }
            Type::Tuple { elements } => {
                self.out.push('#');
                self.arguments(elements, parameters)?;
            }
            Type::Named {
                package,
                module,
                name,
                arguments,
                ..
            } => {
                let _ = write!(self.out, "{package}:{module}.{name}");
                self.arguments(arguments, parameters)?;
                if !matches!(
                    (module.as_str(), name.as_str()),
                    (
                        "gleam",
                        "Int"
                            | "Float"
                            | "Bool"
                            | "String"
                            | "Nil"
                            | "List"
                            | "Result"
                            | "BitArray"
                            | "UtfCodepoint"
                    ) | ("gleam/dict", "Dict")
                        | ("gleam/string_tree", "StringTree")
                ) {
                    let def = definition(self.work, module, name)?;
                    if def.constructors.is_empty() {
                        return None;
                    }
                    let key = (
                        self.work.modules.get(module.as_str())?.name.as_str(),
                        def.name.as_str(),
                    );
                    if !self.seen.contains(&key) {
                        let _ = self.pending.insert(key);
                    }
                }
            }
        }
        Some(())
    }

    fn arguments(&mut self, arguments: &[Arc<Type>], parameters: &[Arc<Type>]) -> Option<()> {
        self.out.push('(');
        for argument in arguments {
            self.ty(argument, parameters)?;
            self.out.push(',');
        }
        self.out.push(')');
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build::Origin, type_::tests::compile_module};
    use std::time::SystemTime;

    const UI: &str = "pub type Node(message) {\n  Text(String)\n  Button(message)\n}";

    fn check(source: &str) -> Result<String> {
        let ast = compile_module("example", source, None, vec![("glui", "glui", UI)])
            .expect("the test app itself must type check");
        let entry = Module {
            name: ast.name.clone(),
            code: source.into(),
            mtime: SystemTime::UNIX_EPOCH,
            input_path: "src/example.gleam".into(),
            origin: Origin::Src,
            ast,
            extra: Default::default(),
            dependencies: Vec::new(),
        };
        let work = Worklist::new(&[&entry]);
        let view = find_function(&entry, "view").expect("test app must export view");
        Contract::check(&work, &entry, view).map(|contract| contract.model_schema)
    }

    #[test]
    fn refuses_an_update_whose_model_constraints_conflict_with_init() {
        let app = r#"
            import glui
            pub fn init() { #(1, "separate types") }
            pub fn update(model: #(item, item), _message) { model }
            pub fn view(_model) { glui.Text("ready") }
        "#;
        assert_eq!(
            check(app)
                .expect_err("update requires both fields to have the same type")
                .1,
            "init, update, and view must use the same model type.",
        );
    }

    #[test]
    fn refuses_incompatible_view_and_update_messages() {
        let app = r#"
            import glui
            pub fn init() { 0 }
            pub fn update(model, message: String) {
                case message {
                    "increment" -> model + 1
                    _ -> model
                }
            }
            pub fn view(_model) { glui.Button(1) }
        "#;
        assert_eq!(
            check(app).expect_err("button produces Int, not String").1,
            "update, view, and effects must use the same message type.",
        );
    }

    #[test]
    fn preserves_shape_across_code_edits_but_not_nested_variant_reordering() {
        const APP: &str = r#"
            import glui
            pub type Model { Model(forest: Forest(Int)) }
            pub type Forest(item) {
                Empty
                Tree(item, List(Forest(item)))
            }
            pub fn init() { Model(Tree(1, [Empty])) }
            pub fn update(model, _message) { model }
            pub fn view(_model) { glui.Text("ready") }
        "#;
        let original = check(APP).expect("a recursive generic model type");
        assert!(!original.is_empty());
        let edited = APP.replace("ready", "updated").replace("item", "element");
        assert_eq!(original, check(&edited).expect("same data shape"));
        let reordered = APP.replace(
            "Empty\n                Tree(item, List(Forest(item)))",
            "Tree(item, List(Forest(item)))\n                Empty",
        );
        assert_ne!(
            original,
            check(&reordered).expect("variant tags have changed")
        );
    }

    #[test]
    fn does_not_preserve_a_closure_hidden_in_a_model_record() {
        let app = r#"
            import glui
            pub type Model { Model(fn() -> Int) }
            pub fn init() { Model(fn() { 1 }) }
            pub fn update(model, _message) { model }
            pub fn view(_model) { glui.Text("ready") }
        "#;
        assert_eq!(check(app).expect("closures are allowed as model data"), "");
    }
}
