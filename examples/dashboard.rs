#[path = "../profile/scene.rs"]
mod scene;

use anyhow::Result;
use ibex_blitz::{App, Program};
use scene::{cli, dashboard};

fn main() -> Result<()> {
    let scenario = cli::from_env("dashboard");
    let payload = scene::data(scenario);
    let program = match std::env::var("BLITZ_FRONTEND") {
        #[cfg(feature = "frontends")]
        Ok(name) => Program::frontend(&name, &payload)?,
        #[cfg(not(feature = "frontends"))]
        Ok(_) => anyhow::bail!("use ./profile.sh frontends <name> app|list --rows N"),
        Err(_) => {
            let codec = std::env::var("BLITZ_CODEC").unwrap_or_else(|_| "direct".into());
            Program::dashboard(&codec, &payload)?
        }
    };
    let mut app = scene::app(&program);
    app.title = scenario.title();
    app.run()
}

#[cfg(test)]
mod tests {
    use super::*;
    use blitz_dom::Document;
    use blitz_traits::events::{BlitzImeEvent, UiEvent, UiEventData};

    #[test]
    fn committed_ime_text_filters_the_dashboard_without_replacing_the_editor() -> Result<()> {
        for program in programs(cli::Scenario::App { count: 30 })? {
            check_ime(program)?;
        }
        Ok(())
    }

    fn programs(scenario: cli::Scenario) -> Result<Vec<Program>> {
        let data = scene::data(scenario);
        #[cfg(feature = "frontends")]
        return ["effect", "lui", "solid", "react"]
            .map(|name| Program::frontend(name, &data))
            .into_iter()
            .collect();
        #[cfg(not(feature = "frontends"))]
        Ok(vec![Program::dashboard("direct", &data)?])
    }

    fn check_ime(program: Program) -> Result<()> {
        let mut mount = scene::app(&program).mount()?;
        mount.inner_mut().resolve_at_time_origin();
        let input = mount.document().query_selector(".search").unwrap().unwrap();
        assert!(mount.document().query_selector(".order").unwrap().is_some());
        mount.inner_mut().set_focus_to(input);
        mount.handle_ui_event(UiEvent::untimed(UiEventData::Ime(BlitzImeEvent::Commit(
            "订单".into(),
        ))));
        mount.poll(None);
        if let Some(error) = mount.take_error() {
            return Err(error);
        }
        assert_eq!(mount.document().get_focussed_node_id(), Some(input));
        assert_eq!(
            mount.document().query_selector(".search").unwrap(),
            Some(input)
        );
        assert!(mount.document().query_selector(".order").unwrap().is_none());
        mount.dispose()
    }

    #[test]
    fn pending_scroll_replaces_only_the_virtual_window() -> Result<()> {
        for program in programs(cli::Scenario::List { count: 10_000 })? {
            check_scroll(program)?;
        }
        Ok(())
    }

    fn check_scroll(program: Program) -> Result<()> {
        let mut mount = scene::app(&program).mount()?;
        mount.inner_mut().resolve_at_time_origin();
        let page = mount
            .document()
            .query_selector(".list__rows")
            .unwrap()
            .unwrap();
        let first = mount
            .document()
            .query_selector(".list__row")
            .unwrap()
            .unwrap();
        mount.inner_mut().scroll_node_by(page, 0., -5200.);
        assert!(mount.poll(None));
        if let Some(error) = mount.take_error() {
            return Err(error);
        }
        assert!(mount.target(first).is_none());
        assert_eq!(
            mount.document().query_selector(".list__rows").unwrap(),
            Some(page)
        );
        let rows = mount.document().query_selector_all(".list__row").unwrap();
        assert!((25..40).contains(&rows.len()));
        mount.dispose()
    }
}
