use anyhow::{Context, Result, bail, ensure};
use blitz_dom::{BaseDocument, NodeId};
use ibex_blitz::Mount;

pub fn smoke(mut mount: Mount) -> Result<()> {
    let (button, text) = smoke_click(&mut mount)?;
    mount.dispose()?;
    let dom = mount.document();
    let body = dom.find_body_node().context("missing Blitz body")?;
    ensure!(
        body.children.is_empty() && dom.get_node(button).is_none() && dom.get_node(text).is_none(),
        "disposing the Effect scope did not remove the mounted Blitz subtree"
    );
    println!(
        "Smoke passed: Blitz pointer click updated Count: 0 → Count: 1 in place; dispose removed the subtree."
    );
    Ok(())
}

fn counter(document: &BaseDocument, expected: &str) -> Result<(NodeId, NodeId)> {
    let button = document
        .get_element_by_id("increment")
        .context("missing increment button")?;
    let node = document
        .get_node(button)
        .context("missing increment node")?;
    ensure!(
        node.element_data()
            .is_some_and(|element| &*element.name.local == "button"),
        "increment is not a button"
    );
    let &[text] = node.children.as_slice() else {
        bail!("expected one button text child");
    };
    let label = document
        .get_node(text)
        .and_then(|node| node.text_data())
        .context("missing button text")?;
    ensure!(
        label.content == expected,
        "expected {expected:?}, got {:?}",
        label.content
    );
    Ok((button, text))
}

fn smoke_click(document: &mut Mount) -> Result<(NodeId, NodeId)> {
    let identity = counter(document.document(), "Count: 0")?;
    crate::pointer::click(document, identity.0)?;
    if let Some(error) = document.take_error() {
        return Err(error);
    }
    ensure!(
        counter(document.document(), "Count: 1")? == identity,
        "click replaced the native button or text node"
    );
    Ok(identity)
}
