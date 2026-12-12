use crate::{
    Error,
    ast::{CallArg, ImplicitCallArgOrigin, TypedExpr as Expr, TypedFunction, TypedStatement},
    build::Module,
    diagnostic::{Diagnostic, Label, Level, Location},
    io::FileSystemWriter,
    strings::convert_string_escape_chars,
};
use camino::Utf8Path;
use num_traits::ToPrimitive;
use src_span::SrcSpan;
use template::{Kind, Node, Style, Template};

mod bytecode;
mod lower;
mod template;

type Result<T, E = (SrcSpan, &'static str)> = std::result::Result<T, E>;

#[derive(Default)]
struct Builder<'a> {
    template: Template,
    slots: Vec<&'a Expr>,
}

pub(super) fn lower(
    module: &Module,
    out: &Utf8Path,
    io: &impl FileSystemWriter,
) -> crate::Result<()> {
    let diagnostic = |(span, reason): (SrcSpan, &'static str)| {
        Error::NativeView(Box::new(Diagnostic {
            title: "Cannot lower native view".into(),
            text: reason.into(),
            level: Level::Error,
            location: Some(Location {
                src: module.code.clone(),
                path: module.input_path.clone(),
                label: Label { text: None, span },
                extra_labels: vec![],
            }),
            hint: None,
        }))
    };
    let functions = &module.ast.definitions.functions;
    let (view, Builder { template, slots }) = extract(functions).map_err(diagnostic)?;
    let program = lower::program(functions, view, &slots).map_err(diagnostic)?;
    let package = bytecode::Package { template, program };
    let payload = bitcode::serialize(&package)
        .map_err(|_| diagnostic((view.location, "Cannot encode native package.")))?;
    let mut bytes = Vec::with_capacity(bytecode::HEADER.len() + payload.len());
    bytes.extend_from_slice(bytecode::HEADER);
    bytes.extend_from_slice(&payload);
    io.write_bytes(&out.join(format!("{}.gui", module.name)), &bytes)
}

fn extract(functions: &[TypedFunction]) -> Result<(&TypedFunction, Builder<'_>)> {
    let view = functions
        .iter()
        .find(|f| f.name.as_ref().is_some_and(|(_, n)| n == "view") && f.publicity.is_public())
        .ok_or((SrcSpan::new(0, 0), "Export a view(model) function."))?;
    let [TypedStatement::Expression(root)] = view.body.as_slice() else {
        return Err((
            view.location,
            "The view body must be a single UI expression.",
        ));
    };
    if view.arguments.len() != 1 {
        return Err((view.location, "Expected one model argument."));
    }
    let mut builder = Builder::default();
    builder.node(root, None)?;
    Ok((view, builder))
}

// Match the resolved module, not its source alias. Only literal structure is
// flattened; the model, message constructors and text calculations stay in Gleam.
fn call(expr: &Expr) -> Result<(&str, &str, &[CallArg<Expr>])> {
    if let Expr::Call { fun, arguments, .. } = expr
        && let Expr::ModuleSelect {
            module_name, label, ..
        } = fun.as_ref()
    {
        return Ok((module_name, label, arguments));
    }
    Err((expr.location(), "Expected a qualified UI or style call."))
}

fn list(expr: &Expr) -> Result<&[Expr]> {
    match expr {
        Expr::List {
            elements,
            tail: None,
            ..
        } => Ok(elements),
        _ => Err((
            expr.location(),
            "Children and styles must be literal lists.",
        )),
    }
}

impl<'a> Builder<'a> {
    fn slot(&mut self, value: &'a Expr) -> usize {
        let index = self.slots.len();
        self.slots.push(value);
        index
    }

    fn node(&mut self, expr: &'a Expr, parent: Option<usize>) -> Result<()> {
        let mut style = Style::default();
        let mut msg = None;
        let base = if let Expr::Pipeline {
            first_value,
            assignments,
            finally,
            ..
        } = expr
        {
            let steps = assignments.iter().map(|(a, _)| a.value.as_ref());
            for step in steps.chain(std::iter::once(finally.as_ref())) {
                let (module, name, [input, arg]) = call(step)? else {
                    return Err((step.location(), "Expected a style or click modifier."));
                };
                if input.implicit != Some(ImplicitCallArgOrigin::Pipe) {
                    return Err((step.location(), "Pipe the node into the first argument."));
                }
                match (module, name) {
                    ("lusx", "inline") => styles(&arg.value, &mut style, false)?,
                    ("ui", "on_click") if msg.is_none() => msg = Some(&arg.value),
                    _ => return Err((step.location(), "Use lusx.inline or one ui.on_click.")),
                }
            }
            first_value.value.as_ref()
        } else {
            expr
        };
        let ("ui", name, [arg]) = call(base)? else {
            return Err((base.location(), "Expected a ui node."));
        };
        let kind = match name {
            "column" => Kind::Column,
            "row" => Kind::Row,
            "button" => Kind::Button,
            "text" => Kind::Text,
            _ => {
                return Err((
                    base.location(),
                    "Supported nodes: column, row, button, text.",
                ));
            }
        };
        if parent.is_none() && !matches!(kind, Kind::Column | Kind::Row) {
            return Err((expr.location(), "The window root must be a column or row."));
        }
        if (kind == Kind::Button) != msg.is_some() {
            return Err((
                expr.location(),
                "Exactly one on_click is required on buttons only.",
            ));
        }
        let index = self.template.nodes.len();
        let mut text = String::new();
        let children = match kind {
            Kind::Row | Kind::Column => list(&arg.value)?,
            _ => {
                if let Expr::String { value, .. } = &arg.value {
                    text = convert_string_escape_chars(value).to_string();
                } else {
                    let slot = self.slot(&arg.value);
                    self.template.bindings.push((index, slot));
                }
                &[]
            }
        };
        let click = msg.map(|expr| self.slot(expr));
        let styles = &mut self.template.styles;
        let style = styles.iter().position(|s| s == &style).unwrap_or_else(|| {
            styles.push(style);
            styles.len() - 1
        });
        self.template.nodes.push(Node {
            parent,
            kind,
            style,
            text,
            click,
        });
        for child in children {
            self.node(child, Some(index))?;
        }
        Ok(())
    }
}

fn styles(expr: &Expr, style: &mut Style, hover: bool) -> Result<()> {
    for item in list(expr)? {
        let ("lusx/style", name, [arg]) = call(item)? else {
            return Err((item.location(), "Expected a lusx/style utility."));
        };
        if name == "hover" && !hover {
            styles(&arg.value, style, true)?;
            continue;
        }
        let Expr::Int { int_value, .. } = &arg.value else {
            return Err((
                arg.location,
                "Native style arguments must be integer literals.",
            ));
        };
        let value = |max| {
            int_value
                .to_u32()
                .filter(|n| *n <= max)
                .ok_or((arg.location, "Native style value is out of range."))
        };
        let units = || value(1024).map(|n| (n * 4) as u16);
        match (hover, name) {
            (true, "bg") => style.hover_bg = Some(value(0xffffff)?),
            (false, "bg") => style.bg = Some(value(0xffffff)?),
            (false, "text_color") => style.color = Some(value(0xffffff)?),
            (false, "p") => style.padding = units()?,
            (false, "gap") => style.gap = units()?,
            (false, "w") => style.width = Some(units()?),
            (false, "h") => style.height = Some(units()?),
            (false, "text_px") => style.size = Some(value(512)? as u16),
            (false, "rounded_px") => style.radius = value(4096)? as u16,
            _ => {
                return Err((
                    item.location(),
                    "Unknown utility. Only bg is supported in hover.",
                ));
            }
        }
    }
    Ok(())
}
