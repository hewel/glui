use super::Result;
use crate::{
    ast::{CallArg, ImplicitCallArgOrigin, TypedExpr as Expr},
    strings::convert_string_escape_chars,
};
use num_traits::ToPrimitive;
use ui_bytecode::{Content, Kind, Site, Style, Template, Utility};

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
                    ("lusx", "inline") if styles(&arg.value, &mut style, false)? => (),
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
                    let style = template
                        .styles
                        .iter()
                        .position(|s| *s == style)
                        .unwrap_or_else(|| {
                            template.styles.push(style);
                            template.styles.len() - 1
                        });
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
        (template, slots)
    }
}

fn styles(expr: &Expr, style: &mut Style, hover: bool) -> Result<bool> {
    let Some(items) = list(expr) else {
        return Ok(false);
    };
    for item in items {
        let Some(("lusx/style", name, args)) = call(item) else {
            return Ok(false);
        };
        let (utility, value) = match (name, args) {
            ("start", []) => (Utility::Start, 0),
            ("hover", [arg]) if !hover => {
                if !styles(&arg.value, style, true)? {
                    return Ok(false);
                }
                continue;
            }
            (_, [arg]) => {
                let Expr::Int { int_value, .. } = &arg.value else {
                    return Ok(false);
                };
                let n = int_value
                    .to_u32()
                    .ok_or((arg.location, "Native style value is out of range."))?
                    as i64;
                match name {
                    "p" => (Utility::Padding, n * 4),
                    "gap" => (Utility::Gap, n * 4),
                    "w" => (Utility::Width, n * 4),
                    "h" => (Utility::Height, n * 4),
                    "bg" => (Utility::Background, n),
                    "text_color" => (Utility::TextColor, n),
                    "text_px" => (Utility::TextSize, n),
                    "rounded_px" => (Utility::Radius, n),
                    _ => return Ok(false),
                }
            }
            _ => return Ok(false),
        };
        style
            .apply(utility, value, hover)
            .map_err(|reason| (item.location(), reason))?;
    }
    Ok(true)
}
