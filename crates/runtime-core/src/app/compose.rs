use anyhow::{Context, Result, bail, ensure};
use glui_bytecode::{
    AttrSource, HandlerSource, Kind, Modifier, StyleSource, Template,
    abi::{Attribute, LifecycleTag, MotionPreferenceTag, ViewTag},
};
use glui_vm::Value;

use super::{
    Attributes, CompiledScope, Dependencies, ExecutionPlan, Identity, Node, NodeId, Scene, SiteRef,
    Style, Target,
    budget::Budget,
    paint,
    style::{StyleLayer, apply_row_styles, apply_styles},
};

/// A candidate has no scene identity until all modifiers and bindings are valid.
pub(super) struct Content {
    keyed_container: bool,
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
            keyed_container: self.keyed_container,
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
    keyed_container: bool,
    attrs: Attributes,
    click: Option<Value>,
    base: Option<StyleLayer<'a>>,
    // The common mixed literal is a base, a dynamic run and a static suffix.
    inline: [Option<StyleLayer<'a>>; 2],
    layers: Vec<StyleLayer<'a>>,
    local: bool,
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

pub(super) fn dynamic_slot(modifier: &Modifier) -> Option<usize> {
    match *modifier {
        Modifier::Attr(AttrSource::Static { .. }) | Modifier::Style(StyleSource::Static(_)) => None,
        Modifier::Attr(AttrSource::Fixed { value, .. } | AttrSource::Dynamic(value))
        | Modifier::Handler(
            HandlerSource::Fixed {
                callback: value, ..
            }
            | HandlerSource::Dynamic(value),
        )
        | Modifier::Lifecycle(value)
        | Modifier::Style(StyleSource::Dynamic(value)) => Some(value),
    }
}

pub(super) struct Bindings<'a> {
    pub template: &'a Template,
    pub layout: &'a [CompiledScope],
    pub targets: &'a [Target],
    pub scene: &'a Scene,
    pub deps: &'a mut Dependencies,
    pub plan: &'a ExecutionPlan,
    pub model: &'a Value,
    pub updates: &'a [(usize, Value)],
}

impl<'b> Bindings<'b> {
    fn update(&self, slot: usize) -> Option<&'b Value> {
        let key = |slot: usize| (self.targets[slot].site().order(self.layout), slot);
        let i = self
            .updates
            .binary_search_by_key(&key(slot), |v| key(v.0))
            .ok()?;
        Some(&self.updates[i].1)
    }

    fn bind(&self, slot: usize) -> Option<&Value> {
        self.deps.staged.bindings[slot]
            .as_ref()
            .or_else(|| self.update(slot))
    }

    fn modifiers<'a>(
        &'a self,
        site: SiteRef,
        composer: &mut Composer<'a>,
        budget: &mut Budget,
    ) -> Result<()> {
        let template = self.template;
        for site in site.chain(self.layout) {
            for modifier in &template.subs[site.sub].sites[site.site].modifiers {
                composer.apply(template, modifier, budget, |slot| {
                    let Target::Modifier { index, .. } = self.targets[slot] else {
                        unreachable!()
                    };
                    Ok(self
                        .bind(slot)
                        .unwrap_or_else(|| &self.scene.modifiers[&site][index]))
                })?;
            }
        }
        Ok(())
    }

    /// A clean label is already retained as text; all other bindings are VM values.
    pub fn element(
        &self,
        site: SiteRef,
        has_parent: bool,
        old: Option<&Node>,
        budget: &mut Budget,
    ) -> Result<Content> {
        let template = self.template;
        let spec = &template.subs[site.sub].sites[site.site];
        let mut composer = Composer::new(budget)?;
        if matches!(spec.content, glui_bytecode::Content::Keyed { .. }) {
            composer.keyed_container = true;
            self.modifiers(site, &mut composer, budget)?;
            return composer.finish(
                Kind::Column,
                has_parent,
                Body::Element {
                    text: "",
                    placeholder: "",
                    input: None,
                    submit: None,
                },
                budget,
            );
        }
        let glui_bytecode::Content::Element {
            kind,
            style,
            text,
            placeholder,
            binding,
            click,
            input,
        } = &spec.content
        else {
            unreachable!()
        };
        let bind = |slot| self.bind(slot);
        let label = if let Some(slot) = *binding {
            ensure!(
                !matches!(kind, Kind::Column | Kind::Row),
                "container with text binding"
            );
            bind(slot)
        } else {
            None
        };
        let text = label
            .map(Value::text)
            .transpose()?
            .unwrap_or_else(|| old.map_or(text.as_str(), |node| &node.text));
        let input = input
            .and_then(|slot| bind(slot).or_else(|| old?.input.as_ref()))
            .cloned();
        let mut submit = click
            .and_then(|slot| bind(slot).or_else(|| old?.click.as_ref()))
            .cloned();
        if *kind != Kind::Input
            && let Some(message) = submit.take()
        {
            composer.on_click(message)?;
        }
        let style = template.styles.get(*style).context("invalid style index")?;
        composer.local = self.deps.rows.local(site.sub);
        composer.style(StyleLayer::Static(style));
        self.modifiers(site, &mut composer, budget)?;
        composer.finish(
            *kind,
            has_parent,
            Body::Element {
                text,
                placeholder,
                input,
                submit,
            },
            budget,
        )
    }
}

impl<'a> Composer<'a> {
    fn apply(
        &mut self,
        template: &'a Template,
        modifier: &Modifier,
        budget: &mut Budget,
        mut dynamic: impl FnMut(usize) -> Result<&'a Value>,
    ) -> Result<()> {
        match modifier {
            Modifier::Attr(AttrSource::Static { key, value }) => {
                self.attribute(key, value, budget)?
            }
            Modifier::Attr(AttrSource::Fixed { key, value }) => {
                self.attribute(key, dynamic(*value)?.text()?, budget)?
            }
            Modifier::Attr(AttrSource::Dynamic(slot)) => self.decorated(dynamic(*slot)?, budget)?,
            Modifier::Lifecycle(slot) => self.lifecycle(dynamic(*slot)?)?,
            Modifier::Handler(HandlerSource::Fixed {
                name,
                capture,
                callback,
            }) => {
                self.handle(Ok(name), *capture, dynamic(*callback)?, budget)?;
            }
            Modifier::Handler(HandlerSource::Dynamic(slot)) => {
                let Value::Variant(tuple) = dynamic(*slot)? else {
                    bail!("expected handler tuple")
                };
                ensure!(
                    tuple.tag == glui_bytecode::abi::TUPLE && tuple.fields.len() == 3,
                    "invalid handler tuple"
                );
                self.decoded_handle(&tuple.fields, budget)?;
            }
            Modifier::Style(StyleSource::Static(index)) => {
                let style = template.styles.get(*index).context("invalid style index")?;
                self.style(StyleLayer::Static(style));
            }
            Modifier::Style(StyleSource::Dynamic(slot)) => {
                self.style(StyleLayer::Dynamic(dynamic(*slot)?));
            }
        }
        Ok(())
    }

    pub fn new(budget: &mut Budget) -> Result<Self> {
        budget.charge_nodes(1)?;
        Ok(Self::default())
    }

    pub fn attribute(&mut self, key: &str, value: &str, budget: &mut Budget) -> Result<()> {
        self.attrs.set(key, value, budget)
    }

    fn lifecycle(&mut self, value: &Value) -> Result<()> {
        let Value::Variant(binding) = value else {
            bail!("expected glui.Lifecycle")
        };
        let tag = LifecycleTag::decode(binding.tag, binding.fields.len())
            .context("invalid glui.Lifecycle")?;
        let Value::Variant(pref) = &binding.fields[1] else {
            bail!("expected glui.MotionPreference")
        };
        let preference = MotionPreferenceTag::decode(pref.tag, pref.fields.len())
            .context("invalid glui.MotionPreference")?;
        let callback = binding.fields.get(2);
        ensure!(
            matches!(callback, None | Some(Value::Closure(_))),
            "expected lifecycle completion callback"
        );
        self.attrs.set_lifecycle(super::events::NodeLifecycle {
            leaving: tag == LifecycleTag::Leaving,
            generation: binding.fields[0].int()?,
            force_reduced: preference == MotionPreferenceTag::ForceReduced,
            on_complete: callback.cloned(),
        });
        Ok(())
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
        } else if self.layers.is_empty()
            && let Some(next) = self.inline.iter_mut().find(|s| s.is_none())
        {
            *next = Some(layer);
        } else {
            self.layers.push(layer);
        }
    }

    pub fn finish(
        self,
        kind: Kind,
        has_parent: bool,
        body: Body<'_>,
        budget: &mut Budget,
    ) -> Result<Content> {
        let fragment = matches!(body, Body::Fragment { .. });
        validate_root(kind, has_parent, fragment)?;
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
        let transient = self.local && self.inline[0].is_some();
        let outer = self.inline.into_iter().flatten().chain(self.layers);
        let style = match self.base {
            Some(StyleLayer::Static(base)) if transient => apply_row_styles(base, outer, budget)?,
            base => apply_styles(base.into_iter().chain(outer), budget)?,
        };
        let mut attrs = self.attrs;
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
                Kind::Surface => {
                    attrs.set_surface(super::surfaces::SurfaceDescriptor::decode(args, budget)?);
                    ("", Ok(""), None, None)
                }
            },
        };
        validate_text(kind, text, &attrs)?;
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
            keyed_container: self.keyed_container,
            kind,
            style,
            text: text.to_owned(),
            placeholder: placeholder.to_owned(),
            attrs,
            click,
            input,
        })
    }
}

pub(super) fn fragment<'a>(
    mut node: &'a Value,
    has_parent: bool,
    budget: &mut Budget,
    outer: Option<(&Bindings<'_>, SiteRef)>,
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
            ViewTag::Handle | ViewTag::Decorated | ViewTag::WithLifecycle => {
                decorations.push((tag, v.fields.as_slice()))
            }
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
        ViewTag::Surface => Kind::Surface,
        _ => unreachable!(),
    };
    composer.layers.reverse();
    for (tag, fields) in decorations.into_iter().rev() {
        if tag == ViewTag::Handle {
            composer.decoded_handle(&fields[1..], budget)?;
        } else if tag == ViewTag::WithLifecycle {
            composer.lifecycle(&fields[1])?;
        } else {
            composer.decorated(&fields[1], budget)?;
        }
    }
    if let Some((bindings, site)) = outer {
        bindings.modifiers(site, &mut composer, budget)?;
    }
    composer.keyed_container = tag == ViewTag::Keyed;
    let content = composer.finish(kind, has_parent, Body::Fragment { args }, budget)?;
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
