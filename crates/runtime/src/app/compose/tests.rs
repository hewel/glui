use super::*;
use crate::app::{
    MAX_NODES,
    budget::{MAX_BYTES, MAX_STYLE_WORK, retained_bytes},
    window::tests::editor_package,
};
use glui_bytecode::{Style as Raw, Utility};
use glui_vm::Vm;

fn label(text: &str) -> Body<'_> {
    Body::Element {
        text,
        placeholder: "",
        input: None,
        submit: None,
    }
}

fn callback() -> Result<Value> {
    let mut vm = Vm::new(editor_package().program)?;
    Ok(vm.call(2, &[&Value::Int(0)])?.field(1)?.clone())
}

#[test]
fn ordered_layers_and_recomposition_charge_only_retained_bytes() -> Result<()> {
    let mut base = Raw::default();
    base.legacy(Utility::Gap, 1, Default::default()).unwrap();
    let mut outer = Raw::default();
    outer.legacy(Utility::Gap, 3, Default::default()).unwrap();
    let rules = Value::sequence(vec![
        Value::variant(Utility::Gap as u16, vec![Value::Int(2)])?,
        Value::variant(
            Utility::Token as u16,
            vec![Value::string("accent"), Value::Int(0)],
        )?,
    ])?;
    let build = |rules: &Value, budget: &mut Budget| -> Result<Node> {
        let mut c = Composer::new(budget)?;
        c.style(StyleLayer::Static(&base));
        c.attribute("id", "longer", budget)?;
        c.style(StyleLayer::Dynamic(rules));
        c.attribute("id", "x", budget)?;
        c.style(StyleLayer::Static(&outer));
        Ok(c.finish(Kind::Text, true, label("ab"), budget)?
            .node(1, Identity::Root, Some(0)))
    };
    let mut budget = Budget::new(MAX_NODES - 1, 11)?;
    let node = build(&rules, &mut budget)?;
    assert_eq!(node.style.resolve(None, 0, 300., false).gap_x, 3.);
    assert_eq!(node.attrs.id, "x");
    assert_eq!(budget.bytes(), 11 + 2 + 1 + 6);
    assert!(budget.charge_nodes(1).is_err());
    budget.charge_attribute_work(MAX_BYTES - 7)?;
    assert!(budget.charge_attribute_work(1).is_err());
    let mut next = Budget::new(MAX_NODES - 1, budget.bytes() - retained_bytes(&node))?;
    let empty = build(&Value::sequence(vec![])?, &mut next)?;
    assert!(empty.style == Style::from(&outer));
    assert_eq!(next.bytes(), 11 + 2 + 1);
    assert_eq!(next.bytes() - retained_bytes(&empty), 11);
    Ok(())
}

#[test]
fn transient_layers_match_cached_cascade_and_work_across_inline_boundary() -> Result<()> {
    let mut base = Raw::default();
    base.token(Default::default(), "ink", 1).unwrap();
    let mut suffix = Raw::default();
    suffix.legacy(Utility::Gap, 3, Default::default()).unwrap();
    let dynamic = Value::sequence(vec![
        Value::variant(Utility::Gap as u16, vec![Value::Int(2)])?,
        Value::variant(
            Utility::Token as u16,
            vec![Value::string("ink"), Value::Int(2)],
        )?,
    ])?;
    let build = |local, overflow| -> Result<_> {
        let mut budget = Budget::new(0, 0)?;
        let mut c = Composer::new(&mut budget)?;
        c.local = local;
        c.style(StyleLayer::Static(&base));
        c.style(StyleLayer::Dynamic(&dynamic));
        c.style(StyleLayer::Static(&suffix));
        if overflow {
            c.style(StyleLayer::Dynamic(&dynamic));
        }
        let content = c.finish(Kind::Text, true, label(""), &mut budget)?;
        Ok((content.style, budget.bytes(), budget.remaining_style_work()))
    };
    for overflow in [false, true] {
        let row = build(true, overflow)?;
        assert_eq!(
            row.0.resolve(None, 0, 300., false).gap_x,
            if overflow { 2. } else { 3. }
        );
        assert!(row == build(false, overflow)?);
    }
    Ok(())
}

#[test]
fn fragment_charges_wrappers_utilities_and_overwritten_tokens() -> Result<()> {
    let mut view = Value::variant(ViewTag::Text as u16, vec![Value::string("a")])?;
    for color in [1, 2] {
        let token = Value::variant(
            Utility::Token as u16,
            vec![Value::string("ink"), Value::Int(color)],
        )?;
        view = Value::variant(
            ViewTag::Styled as u16,
            vec![view, Value::sequence(vec![token])?],
        )?;
    }
    let mut budget = Budget::new(0, 5)?;
    budget.charge_style_work(MAX_STYLE_WORK - 7)?;
    let (content, ..) = fragment(&view, true, &mut budget, None)?;
    let mut expected = Raw::default();
    expected.token(Default::default(), "ink", 2).unwrap();
    assert!(content.style == Style::from(expected));
    assert_eq!(budget.bytes(), 5 + 3 + 1);
    assert!(budget.charge_style_work(1).is_err());
    Ok(())
}

#[test]
fn invalid_inner_attribute_cannot_be_masked() -> Result<()> {
    let mut budget = Budget::new(0, 0)?;
    let mut c = Composer::new(&mut budget)?;
    let err = ["sideways", "rtl"]
        .into_iter()
        .try_for_each(|v| c.attribute("direction", v, &mut budget))
        .unwrap_err();
    assert_eq!(err.to_string(), "unknown UI attribute \"direction\"");
    Ok(())
}

#[test]
fn spans_use_final_text_kind_and_image() -> Result<()> {
    let check = |kind, text: &str, image: &str| {
        let mut budget = Budget::new(0, 0)?;
        let mut c = Composer::new(&mut budget)?;
        c.attribute("spans", "v1;3", &mut budget)?;
        c.attribute("image", image, &mut budget)?;
        c.finish(kind, true, label(text), &mut budget)
    };
    let content = check(Kind::Text, "界", "")?;
    assert!(validate_text(Kind::Text, "é", &content.attrs).is_err());
    assert!(check(Kind::Text, "xy", "").is_err());
    for err in [check(Kind::Text, "界", "icon"), check(Kind::Row, "界", "")] {
        assert_eq!(err.err().unwrap().to_string(), "spans require a text node");
    }
    Ok(())
}

#[test]
fn roots_buttons_and_handlers() -> Result<()> {
    let mut b = Budget::new(0, 0)?;
    for kind in [Kind::Column, Kind::Row] {
        Composer::new(&mut b)?.finish(kind, false, label(""), &mut b)?;
    }
    for (kind, parent, reason) in [
        (Kind::Text, false, "root must be a row or column"),
        (Kind::Button, true, "button requires a click handler"),
    ] {
        assert_eq!(
            Composer::new(&mut b)?
                .finish(kind, parent, label(""), &mut b)
                .err()
                .unwrap()
                .to_string(),
            reason
        );
    }
    let mut c = Composer::new(&mut b)?;
    c.on_click(Value::Int(1))?;
    assert_eq!(
        c.on_click(Value::Int(2)).unwrap_err().to_string(),
        "duplicate on_click"
    );
    assert_eq!(
        c.finish(Kind::Text, true, label(""), &mut b)
            .err()
            .unwrap()
            .to_string(),
        "on_click requires a button"
    );
    let mut c = Composer::new(&mut b)?;
    c.attribute("disabled", "true", &mut b)?;
    c.finish(Kind::Button, true, label(""), &mut b)?;
    let mut c = Composer::new(&mut b)?;
    assert!(
        c.handle(Ok("click"), false, &Value::Int(1), &mut b)
            .is_err()
    );
    c.handle(Ok("click"), true, &callback()?, &mut b)?;
    let node = c
        .finish(Kind::Button, true, label(""), &mut b)?
        .node(1, Identity::Root, Some(0));
    assert!(node.attrs.handlers[0].capture);
    assert_eq!(b.bytes(), retained_bytes(&node));
    Ok(())
}

#[test]
fn input_requires_both_bindings_and_uses_submit_as_click() -> Result<()> {
    let mut b = Budget::new(0, 0)?;
    let mut build = |kind, input, submit| {
        Composer::new(&mut b)?.finish(
            kind,
            true,
            Body::Element {
                text: "abc",
                placeholder: "hint",
                input,
                submit,
            },
            &mut b,
        )
    };
    assert!(build(Kind::Input, None, Some(Value::Int(1))).is_err());
    assert!(build(Kind::Input, Some(Value::Int(0)), Some(Value::Int(1))).is_err());
    assert!(build(Kind::Input, Some(callback()?), None).is_err());
    assert!(build(Kind::Text, Some(callback()?), None).is_err());
    assert!(build(Kind::Text, None, Some(Value::Int(1))).is_err());
    let content = build(Kind::Input, Some(callback()?), Some(Value::Int(42)))?;
    assert!(matches!(content.click, Some(Value::Int(42))));
    assert_eq!(b.bytes(), 7);
    Ok(())
}
