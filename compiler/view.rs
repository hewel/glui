use std::{collections::HashMap, rc::Rc};

use super::Result;
use crate::{
    ast::{
        BinOp, CallArg, Constant, ImplicitCallArgOrigin, TypedConstant, TypedExpr as Expr,
        TypedFunction, TypedStatement,
    },
    build::Module,
    strings::convert_string_escape_chars,
    type_::{ModuleValueConstructor, ValueConstructorVariant},
};
use ecow::EcoString;
use glui_bytecode::{
    Content, Kind, Site, Style, StyleRule, Template, Utility, abi::UI_DEPTH_LIMIT,
};
use num_traits::ToPrimitive;

/// Partial evaluation is an optimization, not a grammar for application code.
/// Keep expressions with lexical scope (including a view with lets) intact.
#[derive(Default)]
pub(super) struct View<'a> {
    sites: Vec<(Option<usize>, Part<'a>)>,
}

enum Part<'a> {
    Element {
        kind: Kind,
        style: Style,
        text: String,
        label: Option<&'a Expr>,
        placeholder: String,
        click: Option<&'a Expr>,
        input: Option<&'a Expr>,
    },
    Fragment(&'a Expr),
}

fn call(expr: &Expr) -> Option<(&str, &str, &[CallArg<Expr>])> {
    let Expr::Call { fun, arguments, .. } = expr else {
        return None;
    };
    if let Some((module, name)) = fun.module_function_name() {
        return Some((module.as_str(), name.as_str(), arguments));
    }
    match fun.as_ref() {
        Expr::ModuleSelect {
            module_name,
            label,
            constructor: ModuleValueConstructor::Record { .. },
            ..
        } => Some((module_name.as_str(), label.as_str(), arguments)),
        Expr::Var { constructor, .. } => match &constructor.variant {
            ValueConstructorVariant::Record { module, name, .. } => {
                Some((module.as_str(), name.as_str(), arguments))
            }
            _ => None,
        },
        _ => None,
    }
}

fn list(expr: &Expr) -> Option<&[Expr]> {
    match expr {
        Expr::List {
            elements,
            tail: None,
            ..
        } => Some(elements),
        _ => None,
    }
}

struct Layers<'a> {
    styles: Vec<&'a Expr>,
    click: Option<&'a Expr>,
}

fn modifier(module: &str, name: &str) -> bool {
    matches!(
        (module, name),
        ("glui", "style" | "Styled" | "on_click" | "OnClick")
    )
}

impl<'a> Layers<'a> {
    fn push(&mut self, module: &str, name: &str, arg: &'a Expr) -> Option<()> {
        match (module, name) {
            ("glui", "style" | "Styled") => self.styles.push(arg),
            ("glui", "on_click" | "OnClick") if self.click.is_none() => self.click = Some(arg),
            _ => return None,
        }
        Some(())
    }

    fn peel(&mut self, expr: &'a Expr, depth: usize) -> Option<&'a Expr> {
        if depth == 64 {
            return None;
        }
        if let Expr::Pipeline {
            first_value,
            assignments,
            finally,
            ..
        } = expr
        {
            let base = self.peel(&first_value.value, depth + 1)?;
            for step in assignments
                .iter()
                .map(|(a, _)| a.value.as_ref())
                .chain([finally.as_ref()])
            {
                let (module, name, [input, arg]) = call(step)? else {
                    return None;
                };
                if input.implicit != Some(ImplicitCallArgOrigin::Pipe) {
                    return None;
                }
                self.push(module, name, &arg.value)?;
            }
            return Some(base);
        }
        if let Some((module, name, [base, arg])) = call(expr)
            && modifier(module, name)
        {
            let base = self.peel(&base.value, depth + 1)?;
            self.push(module, name, &arg.value)?;
            return Some(base);
        }
        Some(expr)
    }
}

impl<'a> View<'a> {
    pub(super) fn analyze(root: &'a Expr, scoped: bool, modules: &[&'a Module]) -> Result<Self> {
        let mut view = Self::default();
        if scoped {
            view.fragment(root, None);
        } else {
            view.visit(root, None, &Evaluator::new(modules), 0)?;
        }
        Ok(view)
    }

    fn fragment(&mut self, expr: &'a Expr, parent: Option<usize>) {
        self.sites.push((parent, Part::Fragment(expr)));
    }

    fn visit(
        &mut self,
        expr: &'a Expr,
        parent: Option<usize>,
        evaluator: &Evaluator<'_>,
        depth: usize,
    ) -> Result<()> {
        let mut layers = Layers {
            styles: Vec::new(),
            click: None,
        };
        if depth >= UI_DEPTH_LIMIT {
            return Err((expr.location(), "UI nesting limit exceeded."));
        }
        let Some(base) = layers.peel(expr, 0) else {
            return Ok(self.fragment(expr, parent));
        };
        let mut style = Style::default();
        for layer in layers.styles {
            let Some(value) = evaluator.evaluate(layer) else {
                return Ok(self.fragment(expr, parent));
            };
            if !apply_styles(&mut style, StyleRule::default(), &value, &mut 4096)
                .map_err(|e| (layer.location(), e))?
            {
                return Ok(self.fragment(expr, parent));
            }
        }
        let mut click = layers.click;
        let mut label = None;
        let mut children = &[][..];
        let mut input = None;
        let mut placeholder = String::new();
        let kind = match call(base) {
            Some(("glui", name @ ("row" | "Row" | "column" | "Column"), [arg])) => {
                let Some(items) = list(&arg.value) else {
                    return Ok(self.fragment(expr, parent));
                };
                children = items;
                if matches!(name, "row" | "Row") {
                    Kind::Row
                } else {
                    Kind::Column
                }
            }
            Some(("glui", name @ ("text" | "Text" | "button" | "Button"), [arg])) => {
                label = Some(&arg.value);
                if matches!(name, "text" | "Text") {
                    Kind::Text
                } else {
                    Kind::Button
                }
            }
            Some(("glui", "input" | "Input", [text, hint, change, submit])) if click.is_none() => {
                let Some(Static::Text(value)) = evaluator.evaluate(&hint.value) else {
                    return Ok(self.fragment(expr, parent));
                };
                placeholder = value.to_string();
                label = Some(&text.value);
                input = Some(&change.value);
                click = Some(&submit.value);
                Kind::Input
            }
            _ => return Ok(self.fragment(expr, parent)),
        };
        if parent.is_none() && !matches!(kind, Kind::Column | Kind::Row) {
            return Err((expr.location(), "The window root must be a column or row."));
        }
        if matches!(kind, Kind::Button | Kind::Input) != click.is_some() {
            return Err((
                expr.location(),
                "Each button needs exactly one glui.on_click.",
            ));
        }
        let text = match label.and_then(|expr| evaluator.evaluate(expr)) {
            Some(Static::Text(value)) => {
                label = None;
                value.to_string()
            }
            _ => String::new(),
        };
        let index = self.sites.len();
        self.sites.push((
            parent,
            Part::Element {
                kind,
                style,
                text,
                label,
                placeholder,
                click,
                input,
            },
        ));
        for child in children {
            self.visit(child, Some(index), evaluator, depth + 1)?;
        }
        Ok(())
    }

    pub(super) fn emit(self) -> (Template, Vec<&'a Expr>) {
        let mut template = Template::default();
        let mut styles = HashMap::new();
        let mut slots = Vec::new();
        let mut bind = |expr: &'a Expr| {
            let id = slots.len();
            slots.push(expr);
            id
        };
        for (parent, part) in self.sites {
            let content = match part {
                Part::Fragment(expr) => Content::Fragment(bind(expr)),
                Part::Element {
                    kind,
                    style,
                    text,
                    label,
                    placeholder,
                    click,
                    input,
                } => {
                    let next = styles.len();
                    let style = *styles.entry(style).or_insert(next);
                    Content::Element {
                        kind,
                        style,
                        text,
                        placeholder,
                        binding: label.map(&mut bind),
                        click: click.map(&mut bind),
                        input: input.map(&mut bind),
                    }
                }
            };
            template.sites.push(Site { parent, content });
        }
        template.styles.resize_with(styles.len(), Style::default);
        for (style, id) in styles {
            template.styles[id] = style;
        }
        (template, slots)
    }
}

// Read utility bodies from the linked SDK rather than duplicating the semantics
// of each shorthand. Only literal values and straight-line SDK functions are
// evaluated; unknown expressions fall back to VM rendering, never to default styles.
struct Evaluator<'a> {
    functions: HashMap<(&'a str, &'a str), &'a TypedFunction>,
}

#[derive(Clone)]
enum Static {
    Int(i64),
    Text(EcoString),
    List(Rc<[Static]>),
    Style(Utility, Rc<[Static]>),
}

#[derive(Clone, Copy)]
struct Depth(usize);

impl Depth {
    fn descend(self, remaining: &mut usize) -> Option<Self> {
        *remaining = remaining.checked_sub(1)?;
        Some(Self(self.0.checked_sub(1)?))
    }
}

impl<'a> Evaluator<'a> {
    fn new(modules: &[&'a Module]) -> Self {
        let functions = modules
            .iter()
            .filter(|m| matches!(m.name.as_str(), "glui/style" | "glui/theme"))
            .flat_map(|m| {
                m.ast.definitions.functions.iter().filter_map(|f| {
                    let (_, name) = f.name.as_ref()?;
                    Some(((m.name.as_str(), name.as_str()), f))
                })
            })
            .collect();
        Self { functions }
    }

    fn evaluate(&self, expr: &Expr) -> Option<Static> {
        self.expr(expr, &[], Depth(64), &mut 4096)
    }

    fn expr(
        &self,
        expr: &Expr,
        env: &[(&str, Static)],
        depth: Depth,
        remaining: &mut usize,
    ) -> Option<Static> {
        let depth = depth.descend(remaining)?;
        Some(match expr {
            Expr::String { value, .. } => Static::Text(convert_string_escape_chars(value)),
            Expr::Int { int_value, .. } => Static::Int(int_value.to_i64()?),
            Expr::NegateInt { value, .. } => match value.as_ref() {
                Expr::Int { int_value, .. } => {
                    Static::Int(i64::try_from(int_value.to_i128()?.checked_neg()?).ok()?)
                }
                other => Static::Int(
                    self.expr(other, env, depth, remaining)?
                        .int()?
                        .checked_neg()?,
                ),
            },
            Expr::BinOp {
                operator,
                left,
                right,
                ..
            } => binary(
                *operator,
                self.expr(left, env, depth, remaining)?,
                self.expr(right, env, depth, remaining)?,
            )?,
            Expr::List {
                elements,
                tail: None,
                ..
            } => Static::List(
                elements
                    .iter()
                    .map(|e| self.expr(e, env, depth, remaining))
                    .collect::<Option<Rc<[_]>>>()?,
            ),
            Expr::Var {
                name, constructor, ..
            } => match &constructor.variant {
                ValueConstructorVariant::LocalVariable { .. } => env
                    .iter()
                    .find_map(|(key, value)| (*key == name.as_str()).then(|| value.clone()))?,
                ValueConstructorVariant::ModuleConstant { literal, .. } => {
                    constant(literal, depth, remaining)?
                }
                ValueConstructorVariant::Record {
                    module,
                    variant_index,
                    arity: 0,
                    ..
                } if module == "glui/style" => {
                    Static::Style(Utility::get(*variant_index)?, Rc::from([]))
                }
                _ => return None,
            },
            Expr::ModuleSelect {
                module_name,
                constructor,
                ..
            } => match constructor {
                ModuleValueConstructor::Constant { literal, .. } => {
                    constant(literal, depth, remaining)?
                }
                ModuleValueConstructor::Record {
                    variant_index,
                    arity: 0,
                    ..
                } if module_name == "glui/style" => {
                    Static::Style(Utility::get(*variant_index)?, Rc::from([]))
                }
                _ => return None,
            },
            Expr::Call { fun, arguments, .. } => {
                if let Some((module, name)) = fun.module_function_name() {
                    let function = *self.functions.get(&(module.as_str(), name.as_str()))?;
                    let [TypedStatement::Expression(body)] = function.body.as_slice() else {
                        return None;
                    };
                    let args = function
                        .arguments
                        .iter()
                        .zip(arguments)
                        .map(|(arg, expr)| {
                            Some((
                                arg.get_variable_name()?.as_str(),
                                self.expr(&expr.value, env, depth, remaining)?,
                            ))
                        })
                        .collect::<Option<Vec<_>>>()?;
                    return self.expr(body, &args, depth, remaining);
                }
                let (module, name, args) = call(expr)?;
                if module != "glui/style" {
                    return None;
                }
                let constructor = Utility::SCHEMA
                    .constructors
                    .iter()
                    .find(|c| c.name == name && c.arity() == args.len())?;
                Static::Style(
                    Utility::get(constructor.tag)?,
                    args.iter()
                        .map(|e| self.expr(&e.value, env, depth, remaining))
                        .collect::<Option<Rc<[_]>>>()?,
                )
            }
            _ => return None,
        })
    }
}

impl Static {
    fn int(&self) -> Option<i64> {
        match self {
            Self::Int(n) => Some(*n),
            _ => None,
        }
    }
}

fn constant(value: &TypedConstant, depth: Depth, remaining: &mut usize) -> Option<Static> {
    let depth = depth.descend(remaining)?;
    Some(match value {
        Constant::Int { int_value, .. } => Static::Int(int_value.to_i64()?),
        Constant::String { value, .. } => Static::Text(convert_string_escape_chars(value)),
        Constant::BinaryOperator {
            operator,
            left,
            right,
            ..
        } => binary(
            *operator,
            constant(left, depth, remaining)?,
            constant(right, depth, remaining)?,
        )?,
        Constant::Var {
            constructor: Some(c),
            ..
        } => {
            let ValueConstructorVariant::ModuleConstant { literal, .. } = &c.variant else {
                return None;
            };
            return constant(literal, depth, remaining);
        }
        _ => return None,
    })
}

fn binary(operator: BinOp, left: Static, right: Static) -> Option<Static> {
    if operator == BinOp::Concatenate {
        let (Static::Text(mut a), Static::Text(b)) = (left, right) else {
            return None;
        };
        if a.len() + b.len() > 64 * 1024 {
            return None;
        }
        a.push_str(&b);
        return Some(Static::Text(a));
    }
    let (a, b) = (left.int()?, right.int()?);
    Some(Static::Int(match operator {
        BinOp::AddInt => a.checked_add(b)?,
        BinOp::SubInt => a.checked_sub(b)?,
        BinOp::MultInt => a.checked_mul(b)?,
        BinOp::DivInt => {
            if b == 0 {
                0
            } else {
                a.checked_div(b)?
            }
        }
        BinOp::RemainderInt => {
            if b == 0 || b == -1 {
                0
            } else {
                a % b
            }
        }
        _ => return None,
    }))
}

fn apply_styles(
    style: &mut Style,
    rule: StyleRule,
    value: &Static,
    remaining: &mut usize,
) -> Result<bool, &'static str> {
    use Static::{Int, List, Text};
    let List(items) = value else {
        return Ok(false);
    };
    for item in items.iter() {
        let Some(next) = remaining.checked_sub(1) else {
            return Ok(false);
        };
        *remaining = next;
        let Static::Style(utility, args) = item else {
            return Ok(false);
        };
        match (*utility, args.as_ref()) {
            (Utility::Hover, [styles]) => {
                if !apply_styles(style, rule.and("hover", 0)?, styles, remaining)? {
                    return Ok(false);
                }
            }
            (Utility::Rule, [Text(name), Int(n), styles]) => {
                if !apply_styles(style, rule.and(name, *n)?, styles, remaining)? {
                    return Ok(false);
                }
            }
            (Utility::Property, [Text(name), Int(a), Int(b), Int(c), Int(d)]) => {
                style.property(rule, name, [*a, *b, *c, *d])?;
            }
            (Utility::Token, [Text(name), Int(rgb)]) => style.token(rule, name, *rgb)?,
            (Utility::ColorToken, [Text(role), Text(name)]) => {
                style.color_token(rule, role, name)?
            }
            (Utility::TokenRgba, [Text(name), Int(color)]) => {
                style.token_rgba(rule, name, *color)?
            }
            (Utility::Tint, [Text(role), Text(name), Int(alpha), Int(width), Int(offset)]) => {
                style.tint(rule, role, name, *alpha, *width, *offset)?
            }
            (
                kind @ (Utility::Outset | Utility::Contact | Utility::InsetShadow),
                [Int(x), Int(y), Int(blur), Int(spread), Int(color)],
            ) => style.shadow_layer(rule, kind, [*x, *y, *blur, *spread], *color)?,
            (Utility::Start, []) => style.legacy(Utility::Start, 0, rule)?,
            (utility, [Int(n)]) => style.legacy(utility, *n, rule)?,
            _ => return Ok(false),
        }
    }
    Ok(true)
}
