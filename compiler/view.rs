use std::collections::HashMap;

use super::Result;
use crate::{
    ast::{CallArg, ImplicitCallArgOrigin, TypedExpr as Expr},
    strings::convert_string_escape_chars,
};
use num_traits::ToPrimitive;
use ui_bytecode::{Content, Kind, Site, Style, StyleRule, Template, Utility};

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
        label: Option<&'a Expr>,
        placeholder: String,
        click: Option<&'a Expr>,
        input: Option<&'a Expr>,
    },
    Fragment(&'a Expr),
}

fn call(expr: &Expr) -> Option<(&str, &str, &[CallArg<Expr>])> {
    if let Expr::Call { fun, arguments, .. } = expr
        && let Expr::ModuleSelect {
            module_name, label, ..
        } = fun.as_ref()
    {
        Some((module_name, label, arguments))
    } else {
        None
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

impl<'a> View<'a> {
    pub(super) fn analyze(root: &'a Expr, scoped: bool) -> Result<Self> {
        let mut view = Self::default();
        if scoped {
            view.fragment(root, None);
        } else {
            view.visit(root, None)?;
        }
        Ok(view)
    }

    fn fragment(&mut self, expr: &'a Expr, parent: Option<usize>) {
        self.sites.push((parent, Part::Fragment(expr)));
    }

    fn visit(&mut self, expr: &'a Expr, parent: Option<usize>) -> Result<()> {
        let mut style = Style::default();
        let mut click = None;
        let base = if let Expr::Pipeline {
            first_value,
            assignments,
            finally,
            ..
        } = expr
        {
            for step in assignments
                .iter()
                .map(|(a, _)| a.value.as_ref())
                .chain([finally.as_ref()])
            {
                let Some((module, name, [input, arg])) = call(step) else {
                    return Ok(self.fragment(expr, parent));
                };
                if input.implicit != Some(ImplicitCallArgOrigin::Pipe) {
                    return Ok(self.fragment(expr, parent));
                }
                match (module, name) {
                    ("lusx", "inline") if styles(&arg.value, &mut style, StyleRule::default())? => {
                        ()
                    }
                    ("ui", "on_click") if click.is_none() => click = Some(&arg.value),
                    _ => return Ok(self.fragment(expr, parent)),
                }
            }
            first_value.value.as_ref()
        } else {
            expr
        };
        let mut label = None;
        let mut children = &[][..];
        let mut input = None;
        let mut placeholder = String::new();
        let kind = match call(base) {
            Some(("ui", name @ ("row" | "column"), [arg])) => {
                let Some(items) = list(&arg.value) else {
                    return Ok(self.fragment(expr, parent));
                };
                children = items;
                if name == "row" {
                    Kind::Row
                } else {
                    Kind::Column
                }
            }
            Some(("ui", name @ ("text" | "button"), [arg])) => {
                label = Some(&arg.value);
                if name == "text" {
                    Kind::Text
                } else {
                    Kind::Button
                }
            }
            Some(("ui", "input", [text, hint, change, submit])) if click.is_none() => {
                let Expr::String { value, .. } = &hint.value else {
                    return Ok(self.fragment(expr, parent));
                };
                placeholder = convert_string_escape_chars(value).to_string();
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
                "Each button needs exactly one ui.on_click.",
            ));
        }
        let index = self.sites.len();
        self.sites.push((
            parent,
            Part::Element {
                kind,
                style,
                label,
                placeholder,
                click,
                input,
            },
        ));
        for child in children {
            self.visit(child, Some(index))?;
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
                    label,
                    placeholder,
                    click,
                    input,
                } => {
                    let next = styles.len();
                    let style = *styles.entry(style).or_insert(next);
                    let (text, binding) = match label {
                        Some(Expr::String { value, .. }) => {
                            (convert_string_escape_chars(value).to_string(), None)
                        }
                        Some(expr) => (String::new(), Some(bind(expr))),
                        None => (String::new(), None),
                    };
                    Content::Element {
                        kind,
                        style,
                        text,
                        placeholder,
                        binding,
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

fn literal_int(expr: &Expr) -> Result<Option<i64>> {
    let Expr::Int { int_value, .. } = expr else {
        return Ok(None);
    };
    int_value
        .to_i64()
        .map(Some)
        .ok_or((expr.location(), "Native style value is out of range."))
}

fn literal_string(expr: &Expr) -> Option<String> {
    let Expr::String { value, .. } = expr else {
        return None;
    };
    Some(convert_string_escape_chars(value).to_string())
}

fn styles(expr: &Expr, style: &mut Style, rule: StyleRule) -> Result<bool> {
    let Some(items) = list(expr) else {
        return Ok(false);
    };
    for item in items {
        let Some((module, name, args)) = call(item) else {
            return Ok(false);
        };
        let error = |reason| (item.location(), reason);
        let result = match (module, name, args) {
            ("lusx/style", "start", []) => style.legacy(Utility::Start, 0, rule),
            (
                "lusx/style",
                name @ ("hover" | "focus" | "focus_visible" | "active" | "disabled" | "selected"
                | "checked" | "invalid"),
                [arg],
            ) => {
                if !styles(&arg.value, style, rule.and(name, 0).map_err(error)?)? {
                    return Ok(false);
                }
                continue;
            }
            ("lusx/style", name @ ("at_min_width" | "at_max_width"), [width, arg]) => {
                let Some(width) = literal_int(&width.value)? else {
                    return Ok(false);
                };
                if !styles(
                    &arg.value,
                    style,
                    rule.and(&name[3..], width).map_err(error)?,
                )? {
                    return Ok(false);
                }
                continue;
            }
            ("lusx/theme", name @ ("system" | "light" | "dark"), []) => {
                let mode = match name {
                    "light" => 1,
                    "dark" => 2,
                    _ => 0,
                };
                style.property(rule, "theme", [mode, 0, 0, 0])
            }
            ("lusx/theme", "token", [name, rgb]) => {
                let (Some(name), Some(rgb)) =
                    (literal_string(&name.value), literal_int(&rgb.value)?)
                else {
                    return Ok(false);
                };
                style.token(rule, &name, rgb)
            }
            ("lusx/style", name @ ("bg_token" | "text_token"), [arg]) => {
                let Some(token) = literal_string(&arg.value) else {
                    return Ok(false);
                };
                let role = if name == "bg_token" {
                    "background"
                } else {
                    "text_color"
                };
                style.color_token(rule, role, &token)
            }
            ("lusx/style", name, [arg]) => {
                let (utility, units) = match name {
                    "p" => (Utility::Padding, 4),
                    "gap" => (Utility::Gap, 4),
                    "w" => (Utility::Width, 4),
                    "h" => (Utility::Height, 4),
                    "w_px" => (Utility::Width, 1),
                    "h_px" => (Utility::Height, 1),
                    "bg" => (Utility::Background, 1),
                    "text_color" => (Utility::TextColor, 1),
                    "text_px" => (Utility::TextSize, 1),
                    "rounded_px" => (Utility::Radius, 1),
                    _ => return Ok(false),
                };
                let Some(n) = literal_int(&arg.value)? else {
                    return Ok(false);
                };
                let n = n
                    .checked_mul(units)
                    .ok_or_else(|| error("Native style value is out of range."))?;
                style.legacy(utility, n, rule)
            }
            _ => return Ok(false),
        };
        result.map_err(error)?;
    }
    Ok(true)
}
