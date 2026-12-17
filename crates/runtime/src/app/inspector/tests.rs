use super::*;
use crate::app::NativeExt;
use crate::app::{Effects, window::tests::editor_package};
use glui_bytecode::{Content, Kind, Site};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::{
        fs::{PermissionsExt, symlink},
        net::UnixStream,
    },
    path::Path,
};
use tempfile::{TempDir, tempdir};

fn config(dir: &Path) -> InspectorConfig {
    InspectorConfig {
        endpoint: dir.join("socket"),
        token_file: dir.join("token"),
    }
}

struct Harness {
    host: InspectorHost,
    wake: mpsc::Receiver<()>,
    dir: TempDir,
    app: App,
    second: App,
    token: String,
}

fn app(dir: &Path, count: usize) -> App {
    let mut pkg = editor_package();
    pkg.program.subscriptions = None;
    let mut style = glui_bytecode::Style::default();
    style
        .property(Default::default(), "height", [500, 0, 0, 0])
        .unwrap();
    pkg.template.styles.push(style);
    for i in 0..count {
        pkg.template.subs[0].sites.push(Site {
            parent: Some(if i == 2 { 2 } else { 0 }),
            content: Content::Element {
                kind: match i {
                    1 => Kind::Column,
                    _ => Kind::Text,
                },
                style: 1,
                text: match i {
                    0 => "public",
                    1..=3 => "SECRET",
                    _ => "",
                }
                .into(),
                placeholder: String::new(),
                binding: None,
                click: None,
                input: None,
            },
            modifiers: vec![],
        });
    }
    let effects = Effects::at(&pkg.namespace, dir).unwrap();
    let mut app = App::new(pkg, None, 1, effects, "test", None).unwrap();
    while app.effects.take_window().is_some() {}
    if count >= 4 {
        let nodes = &mut app.scene.nodes;
        nodes[1].attrs.id = "heading".into();
        nodes[1].attrs.extra_mut().role = "heading".into();
        nodes[2].attrs.extra_mut().a11y_private = true;
        nodes[3].attrs.id = "SECRET-child".into();
        nodes[4].kind = Kind::Input;
        nodes[4].attrs.extra_mut().mode = "password".into();
        nodes[4].attrs.id = "SECRET-password".into();
        nodes[4].attrs.extra_mut().label = "SECRET-label".into();
        app.focused = Some(nodes[4].id);
        app.painter.prepare(&app.scene, (200, 200), 2.);
    }
    app
}

impl Harness {
    fn new() -> Self {
        let dir = tempdir().unwrap();
        let (tx, wake) = mpsc::channel();
        let host = InspectorHost::start(config(dir.path()), move || {
            let _ = tx.send(());
        })
        .unwrap();
        let token = fs::read_to_string(config(dir.path()).token_file).unwrap();
        let app = app(dir.path(), 4);
        let second = self::app(dir.path(), 0);
        Self {
            host,
            wake,
            dir,
            app,
            second,
            token,
        }
    }
    fn connect(&self) -> Client {
        let stream = UnixStream::connect(config(self.dir.path()).endpoint).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        Client(BufReader::new(stream))
    }
    fn login(&mut self) -> Client {
        let mut c = self.connect();
        let r = self.ask(&mut c, "hello", json!({"protocol":1,"token":self.token}));
        assert_eq!(r["result"]["read_only"], true);
        assert_eq!(r["result"]["application"], "isolation");
        c
    }
    fn tick(&mut self) -> Option<Instant> {
        self.host.tick(
            [("main", &self.app), ("other", &self.second)]
                .into_iter()
                .map(|(key, app)| Window {
                    key,
                    app,
                    scale: 2.,
                    size: app.size,
                    focused: key == "main",
                    perf: None,
                }),
        )
    }
    fn pump(&mut self) -> Option<Instant> {
        self.wake.recv_timeout(Duration::from_secs(2)).unwrap();
        self.tick()
    }
    fn ask(&mut self, c: &mut Client, method: &str, params: Value) -> Value {
        c.send(method, params);
        self.pump();
        let response = c.read();
        assert_eq!(response["id"], "q");
        response
    }
}
struct Client(BufReader<UnixStream>);
impl Client {
    fn send(&mut self, method: &str, params: Value) {
        writeln!(
            self.0.get_mut(),
            "{}",
            json!({"id":"q","method":method,"params":params})
        )
        .unwrap();
    }
    fn read(&mut self) -> Value {
        let mut line = String::new();
        self.0.read_line(&mut line).unwrap();
        assert!(line.ends_with('\n') && line.len() <= 512 * 1024);
        serde_json::from_str(&line).unwrap()
    }
}

#[test]
fn only_explicit_host_paths_opt_in() {
    assert!(crate::RunOptions::default().inspector.is_none());
    let parse = |args: &[&str]| {
        crate::inspector_args(
            args.iter().map(Into::into),
            crate::RunOptions {
                dev_bindings: crate::DevBindings::Disabled,
                ..Default::default()
            },
        )
    };
    assert!(parse(&[]).unwrap().inspector.is_none());
    for bad in [
        &["--inspector-socket", "s"][..],
        &["--inspector-token-file", "f"],
        &["--inspector-token", "secret"],
        &["--inspector-token-file", "", "--inspector-socket", "s"],
        &["--inspector-socket", "", "--inspector-token-file", "f"],
        &[
            "--inspector-socket",
            "s",
            "--inspector-token-file",
            "f",
            "--bench",
        ],
    ] {
        assert!(parse(bad).is_err());
    }
    let options = parse(&["--inspector-token-file", "f", "--inspector-socket", "s"]).unwrap();
    assert!(options.inspector.is_some());
    assert_eq!(options.dev_bindings, crate::DevBindings::Disabled);
    let dir = tempdir().unwrap();
    let paths = config(dir.path());
    let target = dir.path().join("victim");
    fs::write(&target, "untouched").unwrap();
    for path in [&paths.endpoint, &paths.token_file] {
        symlink(&target, path).unwrap();
        assert!(InspectorHost::start(config(dir.path()), || {}).is_err());
        assert!(path.is_symlink());
        fs::remove_file(path).unwrap();
    }
    assert_eq!(fs::read_to_string(target).unwrap(), "untouched");
    let mut previous = String::new();
    for _ in 0..2 {
        let host = InspectorHost::start(config(dir.path()), || {}).unwrap();
        for path in [&paths.endpoint, &paths.token_file] {
            assert_eq!(
                fs::metadata(path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let token = fs::read_to_string(&paths.token_file).unwrap();
        assert!(
            token.len() == 64
                && token
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );
        assert_ne!(token, previous);
        previous = token;
        drop(host);
        assert!(!paths.endpoint.exists() && !paths.token_file.exists());
    }
}

#[test]
fn authentication_and_read_only_allowlist() {
    let mut h = Harness::new();
    for (method, params, code) in [
        ("windows.list", json!({}), "unauthorized"),
        (
            "hello",
            json!({"protocol":1,"token":"0".repeat(64)}),
            "unauthorized",
        ),
        (
            "hello",
            json!({"protocol":2,"token":h.token}),
            "unsupported_protocol",
        ),
    ] {
        let mut c = h.connect();
        c.send(method, params);
        assert_eq!(c.read()["error"]["code"], code);
        assert!(c.0.fill_buf().unwrap().is_empty());
    }
    let mut c = h.login();
    for method in ["vm.eval", "platform.emit", "node.click", "bogus"] {
        c.send(method, json!({}));
        assert_eq!(c.read()["error"]["code"], "method_not_found");
    }
}

#[test]
fn partial_handshake_expires_before_authenticated_idle() {
    let mut h = Harness::new();
    let mut authenticated = h.login();
    let mut guest = h.connect();
    guest
        .0
        .get_mut()
        .set_read_timeout(Some(Duration::from_secs(7)))
        .unwrap();
    guest.0.get_mut().write_all(b"{").unwrap();
    assert!(guest.0.fill_buf().unwrap().is_empty());
    assert_eq!(
        h.ask(&mut authenticated, "windows.list", json!({}))["ok"],
        true
    );
}

#[test]
fn malformed_frames_and_strict_envelopes() {
    let mut h = Harness::new();
    let mut guest = h.connect();
    guest.0.get_mut().write_all(b"{\n").unwrap();
    assert_eq!(guest.read()["error"]["code"], "parse_error");
    assert!(guest.0.fill_buf().unwrap().is_empty());

    let mut c = h.login();
    c.0.get_mut()
        .write_all(b"{\n{\"id\":7,\"method\":\"windows.list\",\"params\":{}}\n")
        .unwrap();
    assert_eq!(c.read()["error"]["code"], "parse_error");
    h.pump();
    let reply = c.read();
    assert_eq!(reply["id"], 7);
    assert_eq!(reply["ok"], true);

    for frame in [
        json!(null),
        json!({"method":"windows.list","params":{}}),
        json!({"id":false,"method":"windows.list","params":{}}),
        json!({"id":1,"method":"windows.list"}),
        json!({"id":1,"method":"windows.list","params":[]}),
        json!({"id":1,"method":"windows.list","params":{},"extra":0}),
    ] {
        writeln!(c.0.get_mut(), "{frame}").unwrap();
        assert_eq!(c.read()["error"]["code"], "invalid_request");
    }
}

#[test]
fn unknown_parameters_never_broaden_queries() {
    let mut h = Harness::new();
    let mut guest = h.connect();
    guest.send("hello", json!({"protocol":1,"token":h.token,"extra":0}));
    assert_eq!(guest.read()["error"]["code"], "invalid_params");
    let mut c = h.login();
    let node = json!({"window_id":"main","vm_incarnation":1,"node_id":1,"extra":0});
    for (method, params) in [
        ("windows.list", json!({"extra":0})),
        ("node.query", json!({"text_contain":"pub"})),
        ("tree.snapshot", json!({"limits":2})),
        ("tree.snapshot", json!({"cursor":null})),
        ("node.query", json!({"cursor":1})),
        ("node.describe", json!({"ref":node})),
        ("scroll.position", json!({"ref":node})),
        ("focus.current", json!({"extra":0})),
        ("metrics.read", json!({"extra":0})),
        (
            "wait.for",
            json!({"timeout_ms":10,"condition":{"idle":true,"extra":0}}),
        ),
    ] {
        c.send(method, params);
        assert_eq!(c.read()["error"]["code"], "invalid_params", "{method}");
    }
}

#[test]
fn write_half_close_preserves_pending_reply() {
    let mut h = Harness::new();
    let mut c = h.login();
    c.send(
        "wait.for",
        json!({"timeout_ms":10000,"condition":{"scene_revision_gt":h.app.scene_revision}}),
    );
    c.0.get_mut().shutdown(std::net::Shutdown::Write).unwrap();
    assert!(h.pump().is_some());
    h.app.update(glui_vm::Value::Int(42)).unwrap();
    assert!(h.tick().is_none());
    assert_eq!(c.read()["result"]["matched"], true);
    assert!(c.0.fill_buf().unwrap().is_empty());
}

#[test]
fn cursors_require_the_original_scene() {
    for method in ["tree.snapshot", "node.query"] {
        let mut h = Harness::new();
        let mut c = h.login();
        let first = h.ask(&mut c, method, json!({"limit":1}));
        let cursor = &first["result"]["next_cursor"];
        assert!(cursor.is_string());
        for bad in ["garbage", "v1:1:0:x", "v1:1:0:2:3"] {
            assert_eq!(
                h.ask(&mut c, method, json!({"cursor":bad}))["error"]["code"],
                "invalid_params"
            );
        }
        h.app.update(glui_vm::Value::Int(42)).unwrap();
        assert_eq!(
            h.ask(&mut c, method, json!({"cursor":cursor}))["error"]["code"],
            "stale_cursor"
        );
        let wrong_vm = format!("v1:2:{}:1", h.app.scene_revision);
        assert_eq!(
            h.ask(&mut c, method, json!({"cursor":wrong_vm}))["error"]["code"],
            "stale_cursor"
        );
    }
}

#[test]
fn public_tree_and_private_subtrees() {
    let mut h = Harness::new();
    let mut c = h.login();
    let list = h.ask(&mut c, "windows.list", json!({}));
    assert_eq!(list["result"]["windows"][1]["window_id"], "other");
    let first = h.ask(&mut c, "tree.snapshot", json!({"limit":2}));
    assert_eq!(first["result"]["has_more"], true);
    let cursor = &first["result"]["next_cursor"];
    let second = h.ask(&mut c, "tree.snapshot", json!({"cursor":cursor}));
    assert_eq!(second["result"]["has_more"], false);
    let private = second["result"]["nodes"].as_array().unwrap();
    assert_eq!(private.len(), 2);
    assert!(private.iter().all(|n| n["redacted"] == true));
    assert!(!second.to_string().contains("SECRET"));
    let focus = h.ask(&mut c, "focus.current", json!({}));
    assert_eq!(focus["result"]["focused"]["redacted"], true);
    assert!(!focus.to_string().contains("SECRET"));
    for i in 2..=4 {
        let id = h.app.scene.nodes[i].id;
        let desc = h.ask(
            &mut c,
            "node.describe",
            json!({"ref":{"window_id":"main","vm_incarnation":1,"node_id":id}}),
        );
        assert_eq!(desc["result"], json!({"redacted":true}));
    }
    for params in [
        json!({"text_contains":"SECRET"}),
        json!({"id":"SECRET-child"}),
        json!({"focused":true}),
    ] {
        assert_eq!(
            h.ask(&mut c, "node.query", params)["result"]["nodes"],
            json!([])
        );
    }
    h.app.focused = Some(h.app.scene.nodes[1].id);
    let query = h.ask(
        &mut c,
        "node.query",
        json!({"id":"heading","role":"heading","text_contains":"pub","focused":true}),
    );
    let node = &first["result"]["nodes"][1]["ref"];
    assert_eq!(query["result"]["nodes"][0]["ref"], *node);
    let root = &first["result"]["nodes"][0]["ref"];
    assert_eq!(
        h.ask(&mut c, "node.describe", json!({"ref":root}))["result"]["child_count"],
        3
    );
    let scroll = h.ask(&mut c, "scroll.position", json!({"ref":root}));
    let max = scroll["result"]["logical"]["max_y"].as_f64().unwrap();
    assert!(max > 0.);
    assert_eq!(scroll["result"]["physical"]["max_y"], max * 2.);
    assert_eq!(
        h.ask(&mut c, "scroll.position", json!({"ref":node}))["error"]["code"],
        "not_scrollable"
    );
    let metrics = h.ask(&mut c, "metrics.read", json!({}));
    assert_eq!(metrics["result"]["vm_incarnation"], 1);
    assert!(metrics["result"]["perf"].is_null());
    h.app.reload(editor_package()).unwrap();
    assert_eq!(
        h.ask(&mut c, "node.describe", json!({"ref":node}))["error"]["code"],
        "stale_ref"
    );
    let mut missing = node.clone();
    missing["vm_incarnation"] = json!(2);
    assert_eq!(
        h.ask(&mut c, "node.describe", json!({"ref":missing}))["error"]["code"],
        "not_found"
    );
}

#[test]
fn bounded_waits_wake_on_publish_deadline_and_disconnect() {
    let mut h = Harness::new();
    let mut c = h.login();
    h.app.focused = Some(h.app.scene.nodes[1].id);
    for condition in [
        json!({"node_id":"heading"}),
        json!({"role":"heading","text_contains":"public"}),
        json!({"focused_id":"heading"}),
        json!({"idle":true}),
    ] {
        assert_eq!(
            h.ask(
                &mut c,
                "wait.for",
                json!({"condition":condition,"timeout_ms":1000})
            )["result"]["matched"],
            true
        );
    }
    for ms in [0, 10001] {
        assert_eq!(
            h.ask(
                &mut c,
                "wait.for",
                json!({"timeout_ms":ms,"condition":{"idle":true}})
            )["error"]["code"],
            "invalid_params"
        );
    }
    c.send(
        "wait.for",
        json!({"timeout_ms":10000,"condition":{"scene_revision_gt":h.app.scene_revision}}),
    );
    assert!(h.pump().is_some());
    h.app.update(glui_vm::Value::Int(42)).unwrap();
    assert!(h.tick().is_none());
    assert_eq!(c.read()["result"]["matched"], true);
    c.send(
        "wait.for",
        json!({"timeout_ms":30,"condition":{"node_id":"SECRET-child"}}),
    );
    if let Some(deadline) = h.pump() {
        assert!(
            h.wake
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .is_err()
        );
        h.tick();
    }
    assert_eq!(c.read()["result"]["timed_out"], true);
    c.send(
        "wait.for",
        json!({"timeout_ms":10000,"condition":{"focused_id":"missing"}}),
    );
    assert!(h.pump().is_some());
    drop(c);
    assert!(h.pump().is_none());
    assert!(h.host.waiting.is_empty());
}

#[test]
fn bounded_frames_capacity_and_stalled_peer() {
    let mut h = Harness::new();
    let mut oversized = h.connect();
    oversized
        .0
        .get_mut()
        .write_all(&vec![b'x'; 16 * 1024 + 1])
        .unwrap();
    assert_eq!(oversized.read()["error"]["code"], "request_too_large");
    let mut stalled = h.login();
    stalled.0.get_mut().write_all(b"{\"id\":").unwrap();
    let mut c = h.login();
    let _third = h.login();
    let _fourth = h.login();
    assert_eq!(h.connect().read()["error"]["code"], "busy");
    h.app = app(h.dir.path(), 160);
    for node in &mut h.app.scene.nodes {
        node.text = "x".repeat(4096);
    }
    assert_eq!(
        h.ask(&mut c, "tree.snapshot", json!({"limit":200}))["error"]["code"],
        "response_too_large"
    );
    assert_eq!(h.ask(&mut c, "windows.list", json!({}))["ok"], true);
}
