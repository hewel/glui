use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::thread;

use ui_bytecode::{Function, Op, Program};

use super::*;

fn function(name: &str, arity: u16, registers: u16, code: Vec<Op>) -> Function {
    Function {
        name: name.into(),
        arity,
        registers,
        code,
        locations: vec![],
    }
}

fn runtime() -> (Vm, Value) {
    let mut vm = Vm::new(Program {
        functions: vec![
            function("init", 0, 1, vec![Op::Closure(0, 2, vec![]), Op::Return(0)]),
            function("update", 2, 2, vec![Op::Return(0)]),
            function("identity", 1, 1, vec![Op::Return(0)]),
        ],
        init: 0,
        update: 1,
        slots: vec![],
        effects: false,
        subscriptions: None,
        model_schema: String::new(),
    })
    .unwrap();
    let callback = vm.call(0, &[]).unwrap();
    (vm, callback)
}

fn value(tag: u16, fields: Vec<Value>) -> Value {
    Value::variant(tag, fields).unwrap()
}

fn group(tag: u16, children: Vec<Value>) -> Value {
    value(tag, vec![Value::sequence(children).unwrap()])
}

fn send(message: &str) -> Value {
    value(5, vec![Value::string(message)])
}

fn after(ms: i64, message: &str) -> Value {
    value(6, vec![Value::Int(ms), Value::string(message)])
}

fn named(key: &str, job: Value) -> Value {
    value(3, vec![Value::string(key), job])
}

fn cancel(key: &str) -> Value {
    value(4, vec![Value::string(key)])
}

fn message(effects: &mut Effects, now: Instant, vm: &mut Vm) -> Option<Value> {
    vm.begin();
    effects
        .poll_job(now)
        .map(|message| message.deliver(vm).unwrap())
}

#[test]
fn sequence_waits_for_all_batch_branches_before_continuing() {
    let (mut vm, _) = runtime();
    let mut effects = Effects::new("effects-test").unwrap();
    let start = Instant::now();
    let effect = group(
        2,
        vec![
            group(1, vec![after(10, "slow"), send("fast")]),
            send("last"),
        ],
    );
    effects.enqueue(Job::decode(&effect).unwrap(), start);

    assert_eq!(
        message(&mut effects, start, &mut vm)
            .unwrap()
            .text()
            .unwrap(),
        "fast"
    );
    assert!(message(&mut effects, start, &mut vm).is_none());
    let later = start + Duration::from_millis(10);
    assert_eq!(
        message(&mut effects, later, &mut vm)
            .unwrap()
            .text()
            .unwrap(),
        "slow"
    );
    assert_eq!(
        message(&mut effects, later, &mut vm)
            .unwrap()
            .text()
            .unwrap(),
        "last"
    );
    assert!(effects.is_idle());
}

#[test]
fn replacement_and_explicit_cancellation_skip_remaining_sequence_work() {
    let (mut vm, _) = runtime();
    let mut effects = Effects::new("effects-test").unwrap();
    let start = Instant::now();
    let superseded = named(
        "preview",
        group(2, vec![after(10, "superseded"), send("obsolete tail")]),
    );
    effects.enqueue(Job::decode(&superseded).unwrap(), start);
    let replacement = named(
        "preview",
        group(2, vec![send("current"), send("cancelled tail")]),
    );
    effects.enqueue(Job::decode(&replacement).unwrap(), start);

    assert_eq!(
        message(&mut effects, start, &mut vm)
            .unwrap()
            .text()
            .unwrap(),
        "current"
    );
    effects.submit(&cancel("preview")).unwrap();
    assert!(message(&mut effects, start + Duration::from_secs(1), &mut vm).is_none());
    assert!(effects.is_idle());
}

fn next(effects: &mut Effects, vm: &mut Vm) -> Value {
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        vm.begin();
        if let Some(message) = effects.poll(vm).unwrap() {
            return message;
        }
        assert!(
            Instant::now() < until,
            "timed out waiting for an effect callback"
        );
        thread::park_timeout(Duration::from_millis(1));
    }
}

fn ok(value: &Value) -> &Value {
    let (tag, fields) = variant(value).unwrap();
    assert_eq!(tag, 0, "expected Ok, got {value:?}");
    &fields[0]
}

fn error(value: &Value) -> u16 {
    let (tag, fields) = variant(value).unwrap();
    assert_eq!(tag, 1, "expected Error, got {value:?}");
    variant(&fields[0]).unwrap().0
}

#[test]
fn accepted_writes_flush_in_submission_order_and_survive_restart() {
    let (mut vm, callback) = runtime();
    let root = tempfile::tempdir().unwrap();
    let mut effects = Effects::at("first", root.path()).unwrap();
    let key = Value::string("notes");
    for contents in ["the old contents are longer", "latest"] {
        effects
            .submit(&value(
                10,
                vec![key.clone(), Value::string(contents), callback.clone()],
            ))
            .unwrap();
    }
    // Closing before either completion is dispatched must not drop accepted writes.
    drop(effects);
    let read = value(9, vec![key, callback]);
    let mut reopened = Effects::at("first", root.path()).unwrap();
    reopened.submit(&read).unwrap();
    assert_eq!(ok(&next(&mut reopened, &mut vm)).text().unwrap(), "latest");
    let mut other = Effects::at("other", root.path()).unwrap();
    other.submit(&read).unwrap();
    assert_eq!(error(&next(&mut other, &mut vm)), 0); // NotFound
}

#[test]
fn second_instance_cannot_replace_an_open_snapshot_even_during_reload() {
    let (mut vm, callback) = runtime();
    let root = tempfile::tempdir().unwrap();
    let mut first = Effects::at("app", root.path()).unwrap();
    let mut other = Effects::at("app", root.path()).unwrap();
    let read = value(9, vec![Value::string("tasks"), callback.clone()]);
    first.submit(&read).unwrap();
    assert_eq!(error(&next(&mut first, &mut vm)), 0);
    let mut reloaded = first.replacement("app").unwrap();
    drop(first);
    other
        .submit(&value(
            10,
            vec![
                Value::string("tasks"),
                Value::string("stale"),
                callback.clone(),
            ],
        ))
        .unwrap();
    assert_eq!(error(&next(&mut other, &mut vm)), 5);
    reloaded
        .submit(&value(
            10,
            vec![Value::string("tasks"), Value::string("saved"), callback],
        ))
        .unwrap();
    ok(&next(&mut reloaded, &mut vm));
    drop(reloaded);
    other.submit(&read).unwrap();
    assert_eq!(ok(&next(&mut other, &mut vm)).text().unwrap(), "saved");
}

#[test]
fn file_effects_reject_traversal_and_return_decoding_errors() {
    let (mut vm, callback) = runtime();
    let root = tempfile::tempdir().unwrap();
    let mut effects = Effects::at("notes", root.path()).unwrap();
    let files = root.path().join("notes/files");
    std::fs::create_dir_all(&files).unwrap();
    std::fs::write(files.join("broken"), [0xFF]).unwrap();
    for (path, expected) in [("../../outside", 1), ("broken", 5), ("missing/item", 0)] {
        effects
            .submit(&value(12, vec![Value::string(path), callback.clone()]))
            .unwrap();
        assert_eq!(error(&next(&mut effects, &mut vm)), expected, "{path}");
    }
    #[cfg(unix)]
    {
        let outside = root.path().join("outside");
        std::fs::write(&outside, "keep me").unwrap();
        std::os::unix::fs::symlink(&outside, files.join("shortcut")).unwrap();
        effects
            .submit(&value(
                13,
                vec![
                    Value::string("shortcut"),
                    Value::string("changed"),
                    callback,
                ],
            ))
            .unwrap();
        assert_eq!(error(&next(&mut effects, &mut vm)), 1);
        assert_eq!(std::fs::read_to_string(outside).unwrap(), "keep me");
    }
}

fn http(url: &str, timeout: i64, callback: &Value) -> Value {
    value(
        8,
        vec![
            value(
                0,
                vec![
                    Value::string("GET"),
                    Value::string(url),
                    Value::sequence(vec![]).unwrap(),
                    Value::string(""),
                    Value::Int(timeout),
                ],
            ),
            callback.clone(),
        ],
    )
}

#[test]
fn http_delivers_non_success_status_and_timeout_without_external_network() {
    let (mut vm, callback) = runtime();
    let mut effects = Effects::new("effects-test").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/missing", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let responder = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(1);
        let mut connection = loop {
            match listener.accept() {
                Ok((connection, _)) => break connection,
                Err(err)
                    if err.kind() == std::io::ErrorKind::WouldBlock
                        && Instant::now() < deadline =>
                {
                    thread::park_timeout(Duration::from_millis(1))
                }
                Err(err) => panic!("accepting local HTTP request: {err}"),
            }
        };
        connection
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let mut reader = BufReader::new(&mut connection);
        let mut line = String::new();
        loop {
            line.clear();
            let bytes = reader.read_line(&mut line).unwrap();
            if bytes == 0 || line == "\r\n" {
                break;
            }
        }
        connection
            .write_all(
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 7\r\nConnection: close\r\n\r\nmissing",
            )
            .unwrap();
    });
    effects.submit(&http(&url, 1000, &callback)).unwrap();
    let received = next(&mut effects, &mut vm);
    let response = ok(&received);
    assert_eq!(response.field(0).unwrap().int().unwrap(), 404);
    assert_eq!(response.field(2).unwrap().text().unwrap(), "missing");
    responder.join().unwrap();

    // The TCP listener is open, but no HTTP response will ever be produced.
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/slow", silent.local_addr().unwrap());
    effects.submit(&http(&url, 40, &callback)).unwrap();
    assert_eq!(error(&next(&mut effects, &mut vm)), 3); // Timeout
    effects
        .submit(&http("file:///not-http", 1000, &callback))
        .unwrap();
    assert_eq!(error(&next(&mut effects, &mut vm)), 7); // InvalidRequest
}

#[test]
fn timer_replacement_keeps_elapsed_time_and_removal_drops_the_tick() {
    let (mut vm, callback) = runtime();
    let mut effects = Effects::new("effects-test").unwrap();
    let start = Instant::now();
    let clock = value(2, vec![Value::Int(100), callback]);
    for elapsed in [0, 50, 80] {
        effects
            .subscriptions
            .replace(
                &clock,
                &mut effects.actions.workers,
                start + Duration::from_millis(elapsed),
            )
            .unwrap();
    }
    let tick = effects
        .subscriptions
        .poll(
            &mut effects.actions.workers,
            start + Duration::from_millis(100),
        )
        .unwrap();
    assert!(tick.deliver(&mut vm).unwrap().int().unwrap() > 0);
    effects.subscribe(&value(0, vec![])).unwrap();
    assert!(effects.deadline().is_none());
}

#[test]
fn file_watch_reports_creation_and_removal_without_resetting_its_baseline() {
    let (mut vm, callback) = runtime();
    let root = tempfile::tempdir().unwrap();
    let mut effects = Effects::at("watch", root.path()).unwrap();
    let path = Value::string("notes/today");
    let watch = value(3, vec![path.clone(), callback.clone()]);
    effects.subscribe(&watch).unwrap();

    effects
        .submit(&value(
            13,
            vec![path.clone(), Value::string("remember"), callback.clone()],
        ))
        .unwrap();
    ok(&next(&mut effects, &mut vm));
    // Recomputing subscriptions after a model update preserves the baseline.
    effects.subscribe(&watch).unwrap();
    assert_eq!(next(&mut effects, &mut vm).text().unwrap(), "notes/today");

    effects.submit(&value(14, vec![path, callback])).unwrap();
    ok(&next(&mut effects, &mut vm));
    effects.subscribe(&watch).unwrap();
    assert_eq!(next(&mut effects, &mut vm).text().unwrap(), "notes/today");
}

#[test]
fn shortcut_and_background_messages_follow_native_events() {
    let (mut vm, callback) = runtime();
    let mut effects = Effects::new("effects-test").unwrap();
    effects
        .subscribe(&group(
            1,
            vec![
                value(6, vec![Value::string("Ctrl+s"), Value::string("save")]),
                value(8, vec![callback]),
            ],
        ))
        .unwrap();
    assert!(effects.event(&mut vm, "key", "s").unwrap().is_empty());
    let saved = effects.event(&mut vm, "key", "Ctrl+s").unwrap();
    assert_eq!(saved[0].text().unwrap(), "save");
    assert!(matches!(
        &effects.event(&mut vm, "focus", "false").unwrap()[..],
        [Value::Bool(true)]
    ));
    assert!(
        effects
            .event(&mut vm, "background", "true")
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        &effects.event(&mut vm, "focus", "true").unwrap()[..],
        [Value::Bool(false)]
    ));
}
