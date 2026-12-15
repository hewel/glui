use anyhow::{Context, Result, bail, ensure};
use glui_bytecode::{
    AttrSource, HandlerSource, Kind, Modifier, StyleSource, Template,
    abi::{Attribute, ViewTag},
};
use glui_vm::Value;

use super::{
    Attributes, Identity, Node, NodeId, Style, Target,
    budget::Budget,
    paint,
    style::{StyleLayer, apply_styles},
};

/// A candidate has no scene identity until all modifiers and bindings are valid.
pub(super) struct Content {
    pub kind: Kind,
    pub attrs: Attributes,
    style: Style,
    text: String,
    placeholder: String,
    click: Option<Value>,
    input: Option<Value>,
}

impl Content {
    pub fn node(self, id: NodeId, identity: Identity, parent: Option<usize>) -> Node {
        Node {
            id,
            identity,
            parent,
            kind: self.kind,
            style: self.style,
            text: self.text,
            placeholder: self.placeholder,
            click: self.click,
            input: self.input,
            render: None,
            attrs: self.attrs,
        }
    }
}

/// Modifiers are applied inner to outer. Validate every attribute, including
/// overwritten values, but defer checks involving multiple fields until finish.
#[derive(Default)]
pub(super) struct Composer<'a> {
    attrs: Attributes,
    click: Option<Value>,
    base: Option<StyleLayer<'a>>,
    layers: Vec<StyleLayer<'a>>,
}

pub(super) enum Body<'a> {
    Element {
        text: &'a str,
        placeholder: &'a str,
        input: Option<Value>,
        submit: Option<Value>,
    },
    Fragment {
        args: &'a [Value],
        decorations: Vec<(ViewTag, &'a [Value])>,
    },
}

fn validate_root(kind: Kind, has_parent: bool, fragment: bool) -> Result<()> {
    if !has_parent && !matches!(kind, Kind::Column | Kind::Row) {
        if fragment {
            bail!("window root must be a row or column")
        }
        bail!("root must be a row or column")
    }
    Ok(())
}

// Check the element shape before calling the VM. In particular a malformed
// root must fail before any of its event slots can be evaluated.
pub(super) fn element_slots(
    kind: Kind,
    has_parent: bool,
    click: bool,
    input: bool,
    site: usize,
) -> Result<()> {
    validate_root(kind, has_parent, false)?;
    ensure!(
        (kind == Kind::Button || click == (kind == Kind::Input)) && input == (kind == Kind::Input),
        "invalid event binding at site {site}"
    );
    Ok(())
}

/// A clean label is already retained as text; all other bindings are VM values.
pub(super) fn element<'a>(
    template: &Template,
    site: usize,
    old: Option<&Node>,
    budget: &mut Budget,
    mut bind: impl FnMut(usize, Target) -> Result<Option<&'a Value>>,
) -> Result<Content> {
    let spec = &template.sites[site];
    let glui_bytecode::Content::Element {
        kind,
        style,
        text,
        placeholder,
        binding,
        click,
        input,
        modifiers,
    } = &spec.content
    else {
        unreachable!()
    };
    let mut composer = Composer::new(budget)?;
    let label = if let Some(slot) = *binding {
        ensure!(
            !matches!(kind, Kind::Column | Kind::Row),
            "container with text binding"
        );
        bind(slot, Target::Label(site))?
    } else {
        None
    };
    let text = label
        .map(Value::text)
        .transpose()?
        .unwrap_or_else(|| old.map_or(text.as_str(), |node| &node.text));
    let input = input
        .map(|s| bind(s, Target::Input(site)))
        .transpose()?
        .flatten()
        .cloned();
    let mut submit = click
        .map(|s| bind(s, Target::Click(site)))
        .transpose()?
        .flatten()
        .cloned();
    if *kind != Kind::Input
        && let Some(message) = submit.take()
    {
        composer.on_click(message)?;
    }
    let style = template.styles.get(*style).context("invalid style index")?;
    composer.style(StyleLayer::Static(style));
    let mut index = 0;
    let mut dynamic = |slot| {
        let value = bind(slot, Target::Modifier { site, index })?;
        index += 1;
        value.context("missing modifier value")
    };
    for modifier in modifiers {
        match modifier {
            Modifier::Attr(AttrSource::Static { key, value }) => {
                composer.attribute(key, value, budget)?
            }
            Modifier::Attr(AttrSource::Fixed { key, value }) => {
                composer.attribute(key, dynamic(*value)?.text()?, budget)?
            }
            Modifier::Attr(AttrSource::Dynamic(slot)) => {
                composer.decorated(dynamic(*slot)?, budget)?
            }
            Modifier::Handler(HandlerSource::Fixed {
                name,
                capture,
                callback,
            }) => {
                composer.handle(Ok(name), *capture, dynamic(*callback)?, budget)?;
            }
            Modifier::Handler(HandlerSource::Dynamic(slot)) => {
                let Value::Variant(tuple) = dynamic(*slot)? else {
                    bail!("expected handler tuple")
                };
                ensure!(
                    tuple.tag == glui_bytecode::abi::TUPLE && tuple.fields.len() == 3,
                    "invalid handler tuple"
                );
                composer.decoded_handle(&tuple.fields, budget)?;
            }
            Modifier::Style(StyleSource::Static(index)) => {
                let style = template.styles.get(*index).context("invalid style index")?;
                composer.style(StyleLayer::Static(style));
            }
            Modifier::Style(StyleSource::Dynamic(slot)) => {
                composer.style(StyleLayer::Dynamic(dynamic(*slot)?));
            }
        }
    }
    composer.finish(
        *kind,
        spec.parent.is_some(),
        Body::Element {
            text,
            placeholder,
            input,
            submit,
        },
        budget,
    )
}

impl<'a> Composer<'a> {
    pub fn new(budget: &mut Budget) -> Result<Self> {
        budget.charge_nodes(1)?;
        Ok(Self::default())
    }

    pub fn attribute(&mut self, key: &str, value: &str, budget: &mut Budget) -> Result<()> {
        self.attrs.set(key, value, budget)
    }

    fn decorated(&mut self, value: &Value, budget: &mut Budget) -> Result<()> {
        let Value::Variant(attr) = value else {
            bail!("expected glui.Attribute")
        };
        ensure!(
            Attribute::decode(attr.tag, attr.fields.len()) == Some(Attribute::Attribute),
            "invalid glui.Attribute"
        );
        self.attribute(attr.fields[0].text()?, attr.fields[1].text()?, budget)
    }

    pub fn handle(
        &mut self,
        name: Result<&str>,
        capture: bool,
        callback: &Value,
        budget: &mut Budget,
    ) -> Result<()> {
        self.attrs.listen(name, capture, callback, budget)
    }

    fn decoded_handle(&mut self, fields: &[Value], budget: &mut Budget) -> Result<()> {
        let Value::Bool(capture) = fields[1] else {
            bail!("expected capture flag")
        };
        self.handle(fields[0].text(), capture, &fields[2], budget)
    }

    pub fn on_click(&mut self, message: Value) -> Result<()> {
        ensure!(self.click.is_none(), "duplicate on_click");
        self.click = Some(message);
        Ok(())
    }

    pub fn style(&mut self, layer: StyleLayer<'a>) {
        if self.base.is_none() {
            self.base = Some(layer);
        } else {
            self.layers.push(layer);
        }
    }

    pub fn finish(
        mut self,
        kind: Kind,
        has_parent: bool,
        body: Body<'_>,
        budget: &mut Budget,
    ) -> Result<Content> {
        let fragment = matches!(body, Body::Fragment { .. });
        validate_root(kind, has_parent, fragment)?;
        if let Body::Fragment {
            ref decorations, ..
        } = body
        {
            for &(tag, fields) in decorations.iter().rev() {
                if tag == ViewTag::Handle {
                    self.decoded_handle(&fields[1..], budget)?;
                } else {
                    self.decorated(&fields[1], budget)?;
                }
            }
        }
        ensure!(
            self.click.is_none() || kind == Kind::Button,
            "on_click requires a button"
        );
        ensure!(
            kind != Kind::Button
                || self.click.is_some()
                || self.attrs.handlers.iter().any(|h| h.name == "click")
                || self.attrs.disabled,
            "button requires a click handler"
        );
        let style = if fragment {
            apply_styles(
                self.base.into_iter().chain(self.layers.into_iter().rev()),
                budget,
            )?
        } else {
            apply_styles(self.base.into_iter().chain(self.layers), budget)?
        };
        let (text, placeholder, input, submit) = match body {
            Body::Element {
                text,
                placeholder,
                input,
                submit,
            } => (text, Ok(placeholder), input, submit),
            Body::Fragment { args, .. } => match kind {
                Kind::Input => (
                    args[0].text()?,
                    args[1].text(),
                    Some(args[2].clone()),
                    Some(args[3].clone()),
                ),
                Kind::Text | Kind::Button => (args[0].text()?, Ok(""), None, None),
                Kind::Column | Kind::Row => ("", Ok(""), None, None),
            },
        };
        validate_text(kind, text, &self.attrs)?;
        let click = if kind == Kind::Input {
            validate_input(input.as_ref())?;
            ensure!(submit.is_some(), "input requires a submit handler");
            submit
        } else {
            ensure!(
                input.is_none() && submit.is_none(),
                "unexpected input binding"
            );
            self.click
        };
        let placeholder = placeholder?;
        budget.charge_bytes(text.len() + placeholder.len())?;
        Ok(Content {
            kind,
            style,
            text: text.to_owned(),
            placeholder: placeholder.to_owned(),
            attrs: self.attrs,
            click,
            input,
        })
    }
}

pub(super) fn fragment<'a>(
    mut node: &'a Value,
    has_parent: bool,
    budget: &mut Budget,
) -> Result<(Content, ViewTag, &'a [Value])> {
    let mut composer = Composer::new(budget)?;
    let mut decorations = Vec::new();
    let (tag, args) = loop {
        let Value::Variant(v) = node else {
            bail!("expected a glui.Node")
        };
        let tag =
            ViewTag::decode(v.tag, v.fields.len()).context("invalid UI constructor or arity")?;
        match tag {
            ViewTag::Styled => {
                budget.charge_style_work(1)?;
                // Wrappers arrive outside-in. Only stack outer overrides.
                if let Some(outer) = composer.base.replace(StyleLayer::Dynamic(&v.fields[1])) {
                    composer.layers.push(outer);
                }
            }
            ViewTag::Handle | ViewTag::Decorated => decorations.push((tag, v.fields.as_slice())),
            ViewTag::OnClick => composer.on_click(v.fields[1].clone())?,
            _ => break (tag, v.fields.as_slice()),
        }
        node = &v.fields[0];
    };
    let kind = match tag {
        ViewTag::Column | ViewTag::Keyed => Kind::Column,
        ViewTag::Row => Kind::Row,
        ViewTag::Text => Kind::Text,
        ViewTag::Button => Kind::Button,
        ViewTag::Input => Kind::Input,
        _ => unreachable!(),
    };
    let content = composer.finish(
        kind,
        has_parent,
        Body::Fragment { args, decorations },
        budget,
    )?;
    Ok((content, tag, args))
}

#[cfg(test)]
mod tests;

pub(super) fn validate_input(input: Option<&Value>) -> Result<()> {
    ensure!(
        matches!(input, Some(Value::Closure(_))),
        "input requires a change handler"
    );
    Ok(())
}

pub(super) fn validate_text(kind: Kind, text: &str, attrs: &Attributes) -> Result<()> {
    if !attrs.spans.is_empty() {
        ensure!(
            kind == Kind::Text && attrs.image.is_empty(),
            "spans require a text node"
        );
        paint::validate_spans(text, &attrs.spans)?;
    }
    Ok(())
}
