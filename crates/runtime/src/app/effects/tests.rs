use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::thread;

use glui_bytecode::{Function, Op, Program, abi};

use super::NativeEffects as Effects;
use super::backend::{EffectBackend, HostPoll, HostReply, HostRequest, Outcome, RequestId};
use super::*;

trait TestEffects {
    fn subscribe(&mut self, value: &Value) -> Result<()>;
    fn stage_subscriptions(&mut self, value: &Value) -> Result<()>;
    fn poll(&mut self, vm: &mut Vm) -> Result<Option<Value>>;
    fn submit(&mut self, effect: &Value) -> Result<()>;
}
impl<B: EffectBackend> TestEffects for super::Effects<B> {
    fn subscribe(&mut self, value: &Value) -> Result<()> {
        self.commit_subscriptions(self.prepare_subscriptions(value)?, false);
        Ok(())
    }

    fn stage_subscriptions(&mut self, value: &Value) -> Result<()> {
        self.commit_subscriptions(self.prepare_subscriptions(value)?, true);
        Ok(())
    }

    fn poll(&mut self, vm: &mut Vm) -> Result<Option<Value>> {
        self.poll_with_budget(vm, &mut StreamBudget::default(), Instant::now())
    }

    fn submit(&mut self, effect: &Value) -> Result<()> {
        let prepared = self.prepare(effect)?;
        self.submit_prepared(prepared);
        Ok(())
    }
}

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
            function(
                "new_callback",
                0,
                1,
                vec![Op::Closure(0, 4, vec![]), Op::Return(0)],
            ),
            function(
                "updated",
                1,
                1,
                vec![Op::Text(0, "updated".into()), Op::Return(0)],
            ),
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

fn message(
    effects: &mut super::Effects<impl EffectBackend>,
    now: Instant,
    vm: &mut Vm,
) -> Option<Value> {
    vm.begin();
    effects
        .poll_job(now, &mut StreamBudget::default())
        .map(|message| message.deliver(vm).unwrap())
}

#[test]
fn core_schedules_without_native_services() -> Result<()> {
    use backend::{FileChange, MonitorLease, Request, Resume, Stamp, StreamRx, Transfer, Wakeup};
    use std::sync::{Mutex, mpsc::Receiver};

    #[derive(Default)]
    struct Memory {
        wakeup: Wakeup,
        reads: usize,
    }

    struct Ready(Option<HostReply>);

    impl HostPoll for Ready {
        fn poll(&mut self) -> Option<Outcome<HostReply>> {
            self.0.take().map(Ok)
        }
    }

    impl EffectBackend for Memory {
        fn wakeup(&self) -> &Wakeup {
            &self.wakeup
        }
        fn pending_io(&self) -> bool {
            false
        }
        fn post(
            &mut self,
            request: HostRequest,
            _: Option<&Arc<Cancellation>>,
        ) -> Outcome<RequestId> {
            assert!(matches!(request, HostRequest::ReadClipboard));
            self.reads += 1;
            Ok(Box::new(Ready(Some(HostReply::Text("memory".into())))))
        }
        fn network_available(&self) -> bool {
            true
        }
        fn http(
            &self,
            _: Request,
            _: Instant,
            _: Option<&Arc<Cancellation>>,
        ) -> Outcome<RequestId> {
            Err(HostError::PermissionDenied)
        }
        fn receive(
            &self,
            _: Request,
            _: abi::StreamFormat,
            _: Option<Resume>,
            _: Option<&Arc<Cancellation>>,
        ) -> Outcome<StreamRx> {
            Err(HostError::PermissionDenied)
        }
        fn transfer(&self, _: Transfer, _: Option<&Arc<Cancellation>>) -> Outcome<StreamRx> {
            Err(HostError::PermissionDenied)
        }
        fn monitor(&self, _: Arc<Mutex<FileChange>>) -> Outcome<Receiver<Outcome<MonitorLease>>> {
            Err(HostError::PermissionDenied)
        }
        fn watch(&mut self, _: Arc<str>) -> Outcome<Receiver<Outcome<Option<Stamp>>>> {
            Err(HostError::PermissionDenied)
        }
    }

    let (mut vm, callback) = runtime();
    let mut effects = super::Effects::with_backend(Memory::default());
    let read = value(abi::Effect::ReadClipboard as u16, vec![callback.clone()]);
    effects.set_permissions(&[]);
    effects.submit(&read)?;
    assert_eq!(
        error(&effects.poll(&mut vm)?.unwrap()),
        abi::Error::PermissionDenied as u16
    );
    assert_eq!(effects.actions.backend.reads, 0);

    effects.set_permissions(&["clipboard".into()]);
    let now = Instant::now();
    let batch = group(
        1,
        vec![
            named("removed", after(5, "stale")),
            cancel("removed"),
            group(2, vec![after(10, "first"), read]),
            send("immediate"),
        ],
    );
    effects.enqueue(effects.prepare(&batch)?, now);
    let at = |ms| now + Duration::from_millis(ms);
    assert_eq!(
        message(&mut effects, now, &mut vm).unwrap().text()?,
        "immediate"
    );
    assert!(message(&mut effects, at(9), &mut vm).is_none());
    assert_eq!(effects.actions.backend.reads, 0);
    assert_eq!(
        message(&mut effects, at(10), &mut vm).unwrap().text()?,
        "first"
    );
    assert_eq!(
        ok(&message(&mut effects, at(10), &mut vm).unwrap()).text()?,
        "memory"
    );
    assert_eq!(effects.actions.backend.reads, 1);

    let every = value(2, vec![Value::Int(100), callback]);
    effects.commit_subscriptions(
        Subscriptions::prepare_subscriptions(&every, now, Permissions::LEGACY)?,
        false,
    );
    for (ms, due) in [(99, false), (100, true), (199, false), (200, true)] {
        let tick = effects.subscriptions.poll(
            &mut effects.actions.backend,
            at(ms),
            &mut StreamBudget::default(),
        );
        assert_eq!(tick.is_some(), due);
    }
    Ok(())
}

#[test]
fn admission_does_not_prune_canceled_jobs_until_publish() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut effects = Effects::at("admission", dir.path())?;
    effects.submit(&named("old", after(1000, "old")))?;
    effects.submit(&cancel("old"))?;
    let bytes = effects.pending_bytes;
    assert!(bytes > 0);
    assert!(effects.prepare(&value(999, vec![])).is_err());
    let prepared = effects.prepare(&value(0, vec![]))?;
    assert_eq!(effects.jobs.len(), 1);
    assert_eq!(effects.pending_bytes, bytes);
    effects.submit_prepared(prepared);
    assert!(effects.jobs.is_empty());
    assert_eq!(effects.pending_bytes, 0);
    Ok(())
}

#[test]
fn batch_rotates_between_streams_even_when_a_sibling_finishes() {
    use backend::StreamEvent::*;

    let mut effects = Effects::new("stream-batch").unwrap();
    let (mut vm, _) = runtime();
    let now = Instant::now();
    let branch = |name: &'static str| {
        let (tx, rx) = effects.actions.backend.stream(None);
        for _ in 0..3 {
            tx.send(Event {
                id: String::new(),
                event: String::new(),
                data: name.into(),
            })
            .unwrap();
        }
        tx.send(Terminal(Ok(()))).unwrap();
        Job::Stream(
            Box::new(rx),
            Box::new(move |item| {
                Delivery::Message(Value::string(match item {
                    Event { data, .. } => data,
                    Terminal(Ok(())) => format!("{name}-done"),
                    _ => panic!("unexpected stream item"),
                }))
            }),
        )
    };
    let batch = Job::Batch {
        children: vec![branch("a"), Job::Send(Value::string("once")), branch("b")],
        next: 0,
    };
    effects.enqueue(Prepared(batch, 0), now);
    for expected in ["a", "once", "b", "a", "b", "a", "b", "a-done", "b-done"] {
        assert_eq!(
            message(&mut effects, now, &mut vm).unwrap().text().unwrap(),
            expected
        );
    }
    assert!(effects.is_idle());
}

#[test]
fn sequence_starts_following_timer_only_after_stream_terminal() {
    use backend::StreamEvent::*;

    let (mut vm, _) = runtime();
    for result in [Ok(()), Err(backend::Error::Timeout)] {
        let mut effects = Effects::new("stream-sequence").unwrap();
        let (tx, rx) = effects.actions.backend.stream(None);
        let first = Job::Stream(
            Box::new(rx),
            Box::new(|item| {
                Delivery::Message(Value::string(match item {
                    Text(_) => "data",
                    Terminal(Ok(())) => "done",
                    Terminal(Err(_)) => "failed",
                    _ => unreachable!(),
                }))
            }),
        );
        let delay = Duration::from_secs(1);
        let job = Job::Sequence([first, Job::After(delay, Value::string("next"))].into());
        let now = Instant::now();
        effects.enqueue(Prepared(job, 0), now);
        tx.send(Text("chunk".into())).unwrap();
        assert_eq!(
            message(&mut effects, now, &mut vm).unwrap().text().unwrap(),
            "data"
        );
        let later = now + delay * 2;
        assert!(message(&mut effects, later, &mut vm).is_none());
        let expected = if result.is_ok() { "done" } else { "failed" };
        tx.send(Terminal(result)).unwrap();
        assert_eq!(
            message(&mut effects, later, &mut vm)
                .unwrap()
                .text()
                .unwrap(),
            expected
        );
        assert!(message(&mut effects, later, &mut vm).is_none());
        assert_eq!(
            message(&mut effects, later + delay, &mut vm)
                .unwrap()
                .text()
                .unwrap(),
            "next"
        );
    }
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
    let prepared = effects.prepare(&effect).unwrap();
    effects.enqueue(prepared, start);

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
    let prepared = effects.prepare(&superseded).unwrap();
    effects.enqueue(prepared, start);
    let replacement = named(
        "preview",
        group(2, vec![send("current"), send("cancelled tail")]),
    );
    let prepared = effects.prepare(&replacement).unwrap();
    effects.enqueue(prepared, start);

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

#[test]
fn scoped_searches_are_independent_and_cancel_discards_completed_workers() -> Result<()> {
    let (mut vm, callback) = runtime();
    let root = tempfile::tempdir()?;
    let mut effects = Effects::at("owners", root.path())?;
    let (tx, rx) = std::sync::mpsc::channel();
    effects.set_wakeup(move || {
        let _ = tx.send(());
    });
    let scope = |owner: &str, child| value(29, vec![Value::string(owner), child]);
    let search = |owner: &str, child| scope(owner, named("search", child));
    for owner in ["a", "b"] {
        effects.submit(&search(owner, send(owner)))?;
    }
    for owner in ["a", "b"] {
        assert_eq!(effects.poll(&mut vm)?.unwrap().text()?, owner);
    }

    for owner in ["a", "b"] {
        effects.storage().write(false, owner, owner).unwrap();
        effects.submit(&search(
            owner,
            value(12, vec![Value::string(owner), callback.clone()]),
        ))?;
        rx.recv_timeout(Duration::from_secs(2))?;
    }
    effects.submit(&scope("a", scope("nested", send("obsolete"))))?;
    effects.submit(&value(30, vec![Value::string("a")]))?;
    effects.submit(&search("a", send("fresh")))?;
    assert_eq!(ok(&effects.poll(&mut vm)?.unwrap()).text()?, "b");
    assert_eq!(effects.poll(&mut vm)?.unwrap().text()?, "fresh");
    assert!(effects.poll(&mut vm)?.is_none());

    effects.submit(&search("a", send("old")))?;
    effects.submit(&search("b", send("other")))?;
    effects.submit(&search("a", send("new")))?;
    assert_eq!(effects.poll(&mut vm)?.unwrap().text()?, "other");
    assert_eq!(effects.poll(&mut vm)?.unwrap().text()?, "new");
    assert!(effects.poll(&mut vm)?.is_none());
    Ok(())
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
    let mut secondary = effects.replacement("first").unwrap();
    for (runtime, contents) in [
        (&mut effects, "the old contents are longer"),
        (&mut secondary, "latest"),
    ] {
        runtime
            .submit(&value(
                10,
                vec![key.clone(), Value::string(contents), callback.clone()],
            ))
            .unwrap();
    }
    // Closing both windows before either completion is dispatched must not
    // drop accepted writes or let the secondary window overtake the first.
    drop(secondary);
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
    let _guard = workers::HTTP_TEST.lock().unwrap();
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
        // Both requests must use this socket; following the redirect would
        // consume the second response before the first callback.
        let mut reader = BufReader::new(&mut connection);
        for response in [
            "HTTP/1.1 302 Found\r\nLocation: /other\r\nContent-Length: 0\r\n\r\n",
            "HTTP/1.1 404 Not Found\r\nContent-Length: 7\r\nConnection: close\r\n\r\nmissing",
        ] {
            let mut line = String::new();
            loop {
                line.clear();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
            }
            reader.get_mut().write_all(response.as_bytes()).unwrap();
        }
    });
    effects.submit(&http(&url, 1500, &callback)).unwrap();
    assert_eq!(
        ok(&next(&mut effects, &mut vm))
            .field(0)
            .unwrap()
            .int()
            .unwrap(),
        302
    );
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

fn redirect_effect(url: &str, policy: abi::RedirectPolicy, hops: i64, callback: &Value) -> Value {
    let headers = [
        ("Authorization", "Bearer test"),
        ("Proxy-Authorization", "Basic test"),
        ("COokie", "session=test"),
        ("X-API-Key", "test"),
        ("X-Public", "keep"),
        ("Content-Type", "text/plain"),
        ("Content-Length", "7"),
    ]
    .into_iter()
    .map(|(key, val)| value(abi::TUPLE, vec![Value::string(key), Value::string(val)]))
    .collect();
    let request = value(
        abi::Request::Request as u16,
        vec![
            Value::string("POST"),
            Value::string(url),
            Value::sequence(headers).unwrap(),
            Value::string("payload"),
            Value::Int(1500),
        ],
    );
    let args = if policy == abi::RedirectPolicy::Manual {
        vec![]
    } else {
        vec![Value::Int(hops)]
    };
    value(
        abi::Effect::HttpWithRedirects as u16,
        vec![request, value(policy as u16, args), callback.clone()],
    )
}

fn loopback() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    (listener, url)
}

fn receive_request(listener: &TcpListener) -> (std::net::TcpStream, String, Vec<u8>) {
    let until = Instant::now() + Duration::from_secs(2);
    let socket = loop {
        match listener.accept() {
            Ok((socket, _)) => break socket,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < until => {
                thread::park_timeout(Duration::from_millis(1))
            }
            Err(e) => panic!("accepting HTTP request: {e}"),
        }
    };
    socket.set_nonblocking(false).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mut reader = BufReader::new(socket);
    let mut headers = String::new();
    while !headers.ends_with("\r\n\r\n") {
        assert_ne!(reader.read_line(&mut headers).unwrap(), 0);
    }
    headers.make_ascii_lowercase();
    let length = headers
        .lines()
        .find_map(|line| line.strip_prefix("content-length: "))
        .map_or(0, |s| s.parse().unwrap());
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    (reader.into_inner(), headers, body)
}

fn finite(url: &str, format: abi::StreamFormat, callback: &Value) -> Value {
    let request = value(
        0,
        vec![
            Value::string("POST"),
            Value::string(url),
            Value::sequence(vec![]).unwrap(),
            Value::string("query"),
            Value::Int(2000),
        ],
    );
    value(
        abi::Effect::HttpStream as u16,
        vec![
            request,
            value(0, vec![]),
            value(format as u16, vec![]),
            callback.clone(),
        ],
    )
}

fn source(url: &str, callback: &Value) -> Value {
    let config = value(
        0,
        vec![
            Value::string(url),
            Value::sequence(vec![]).unwrap(),
            value(0, vec![]),
            Value::string("seed"),
            Value::Int(5000),
        ],
    );
    value(
        abi::Subscription::Sse as u16,
        vec![Value::string("feed"), config, callback.clone()],
    )
}

const SSE_HEAD: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nConnection: close\r\n\r\n";

fn event_fields(event: &Value, expected: u16) -> &[Value] {
    let (tag, fields) = variant(event).unwrap();
    assert_eq!(tag, expected, "{event:?}");
    fields
}

fn disconnected(socket: &mut std::net::TcpStream) {
    match socket.read(&mut [0]) {
        Ok(0) => (),
        Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => (),
        other => panic!("expected socket close, got {other:?}"),
    }
}

fn all_slots_available() {
    let _slots: Vec<_> = (0..8).map(|_| stream::claim_slot().unwrap()).collect();
}

fn file_transfer(url: &str, path: &str, replace: Option<bool>, callback: &Value) -> Value {
    let request = value(
        abi::Request::Request as u16,
        vec![
            Value::string(if replace.is_some() { "GET" } else { "PUT" }),
            Value::string(url),
            Value::sequence(vec![]).unwrap(),
            Value::string(""),
            Value::Int(5000),
        ],
    );
    let mut fields = vec![
        request,
        value(abi::RedirectPolicy::Manual as u16, vec![]),
        Value::string(path),
    ];
    let tag = if let Some(replace) = replace {
        fields.push(Value::Bool(replace));
        abi::Effect::Download
    } else {
        abi::Effect::Upload
    };
    fields.push(callback.clone());
    value(tag as u16, fields)
}

fn transfer_end(effects: &mut Effects, vm: &mut Vm, total: i64) -> Value {
    let mut previous = 0;
    loop {
        let event = next(effects, vm);
        let (tag, fields) = variant(&event).unwrap();
        if tag != abi::TransferEvent::TransferProgress as u16 {
            return event;
        }
        let bytes = fields[0].int().unwrap();
        assert!(bytes > previous && (total < 0 || bytes <= total));
        assert_eq!(fields[1].int().unwrap(), total);
        previous = bytes;
    }
}

fn transfer_failed(event: &Value, expected: abi::Error) {
    let fields = event_fields(event, abi::TransferEvent::TransferFailed as u16);
    event_fields(&fields[0], expected as u16);
}

#[test]
fn chunked_download_is_private_until_complete() -> Result<()> {
    use abi::TransferEvent::*;
    let _guard = workers::HTTP_TEST.lock().unwrap();
    let root = tempfile::tempdir()?;
    let (mut vm, callback) = runtime();
    let mut effects = Effects::at("app", root.path())?;
    let (listener, url) = loopback();
    effects.submit(&group(
        abi::Effect::Sequence as u16,
        vec![
            file_transfer(&url, "blob", Some(false), &callback),
            send("after"),
        ],
    ))?;
    let (mut socket, _, _) = receive_request(&listener);
    write!(
        socket,
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n"
    )?;
    let first = next(&mut effects, &mut vm);
    let fields = event_fields(&first, TransferProgress as u16);
    assert_eq!((fields[0].int()?, fields[1].int()?), (3, -1));
    let staging = root.path().join("app/.transfers");
    assert_eq!(std::fs::read_dir(&staging)?.count(), 1);
    effects.submit(&value(
        abi::Effect::ListFiles as u16,
        vec![Value::string(""), callback],
    ))?;
    assert_eq!(ok(&next(&mut effects, &mut vm)).list_iter()?.len(), 0);
    let mut bytes = b"abc".to_vec();
    for i in 0..=64 {
        let chunk = [i; 16384];
        socket.write_all(b"4000\r\n")?;
        socket.write_all(&chunk)?;
        socket.write_all(b"\r\n")?;
        bytes.extend_from_slice(&chunk);
    }
    socket.write_all(b"0\r\n\r\n")?;
    let event = transfer_end(&mut effects, &mut vm, -1);
    let fields = event_fields(&event, TransferCompleted as u16);
    assert_eq!(
        (fields[0].int()?, fields[2].int()?),
        (200, bytes.len() as i64)
    );
    assert_eq!(std::fs::read(root.path().join("app/files/blob"))?, bytes);
    assert_eq!(std::fs::read_dir(staging)?.count(), 0);
    assert_eq!(next(&mut effects, &mut vm).text()?, "after");
    Ok(())
}

#[test]
fn download_publish_protects_targets() -> Result<()> {
    use std::fs;
    let _guard = workers::HTTP_TEST.lock().unwrap();
    let root = tempfile::tempdir()?;
    let (mut vm, callback) = runtime();
    let mut effects = Effects::at("app", root.path())?;
    let (listener, url) = loopback();
    let dir = root.path().join("app/files");
    fs::create_dir_all(&dir)?;
    let target = dir.join("file");
    fs::write(&target, "old")?;
    for (path, status, replace, expected) in [
        ("file", 200, false, Some(abi::Error::AlreadyExists)),
        ("file", 404, true, Some(abi::Error::Network)),
        ("missing", 500, true, Some(abi::Error::Network)),
        ("file", 200, true, Some(abi::Error::PermissionDenied)),
        ("file", 200, true, None),
    ] {
        let original = fs::metadata(&target)?.permissions();
        if expected == Some(abi::Error::PermissionDenied) {
            let mut readonly = original.clone();
            readonly.set_readonly(true);
            fs::set_permissions(&target, readonly)?;
        }
        effects.submit(&file_transfer(&url, path, Some(replace), &callback))?;
        let (mut socket, _, _) = receive_request(&listener);
        write!(
            socket,
            "HTTP/1.1 {status} Response\r\nContent-Length: 3\r\n\r\nnew"
        )?;
        let event = transfer_end(&mut effects, &mut vm, 3);
        fs::set_permissions(&target, original)?;
        if let Some(error) = expected {
            transfer_failed(&event, error);
            assert_eq!(fs::read(&target)?, b"old");
            assert!(!dir.join("missing").exists());
        } else {
            event_fields(&event, abi::TransferEvent::TransferCompleted as u16);
            assert_eq!(fs::read(&target)?, b"new");
        }
        assert_eq!(fs::read_dir(root.path().join("app/.transfers"))?.count(), 0);
    }
    Ok(())
}

#[test]
fn cancelled_download_removes_staging_and_releases_slot() -> Result<()> {
    let _guard = workers::HTTP_TEST.lock().unwrap();
    let root = tempfile::tempdir()?;
    let (mut vm, callback) = runtime();
    let mut effects = Effects::at("app", root.path())?;
    let (listener, url) = loopback();
    effects.storage().write(false, "file", "old").unwrap();
    for scoped in [false, true] {
        let job = named("get", file_transfer(&url, "file", Some(true), &callback));
        let owner = Value::string("view");
        if scoped {
            effects.submit(&value(abi::Effect::Scope as u16, vec![owner.clone(), job]))?;
        } else {
            effects.submit(&job)?;
        }
        let (mut socket, _, _) = receive_request(&listener);
        socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\npartial")?;
        event_fields(
            &next(&mut effects, &mut vm),
            abi::TransferEvent::TransferProgress as u16,
        );
        if scoped {
            effects.submit(&value(abi::Effect::CancelScope as u16, vec![owner]))?;
        } else {
            effects.submit(&cancel("get"))?;
        }
        disconnected(&mut socket);
        all_slots_available();
        let until = Instant::now() + Duration::from_secs(2);
        while std::fs::read_dir(root.path().join("app/.transfers"))?
            .next()
            .is_some()
        {
            assert!(Instant::now() < until, "staged file leaked");
            thread::yield_now();
        }
        assert_eq!(effects.storage().read(false, "file").unwrap(), "old");
        assert!(effects.poll(&mut vm)?.is_none());
    }
    Ok(())
}

#[test]
fn transfer_permissions_and_paths_precede_network_io() -> Result<()> {
    let _guard = workers::HTTP_TEST.lock().unwrap();
    let root = tempfile::tempdir()?;
    let (mut vm, callback) = runtime();
    let mut effects = Effects::at("app", root.path())?;
    let (listener, url) = loopback();
    for permission in ["network", "filesystem"] {
        effects.set_permissions(&[permission.into()]);
        for replace in [None, Some(true)] {
            effects.submit(&file_transfer(&url, "file", replace, &callback))?;
            transfer_failed(&next(&mut effects, &mut vm), abi::Error::PermissionDenied);
        }
    }
    assert!(!root.path().join("app").exists());
    effects.set_permissions(&["filesystem".into(), "network".into()]);
    for replace in [None, Some(false)] {
        effects.submit(&file_transfer(&url, "../outside", replace, &callback))?;
        transfer_failed(&next(&mut effects, &mut vm), abi::Error::InvalidPath);
    }
    let dir = root.path().join("app/files");
    std::fs::create_dir_all(dir.join("folder"))?;
    std::fs::File::create(dir.join("large"))?.set_len(256 * 1024 * 1024 + 1)?;
    #[cfg(unix)]
    std::os::unix::fs::symlink("large", dir.join("link"))?;
    for (path, error) in [
        ("folder", abi::Error::InvalidPath),
        #[cfg(unix)]
        ("link", abi::Error::InvalidPath),
        ("large", abi::Error::Io),
    ] {
        effects.submit(&file_transfer(&url, path, None, &callback))?;
        transfer_failed(&next(&mut effects, &mut vm), error);
    }
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    Ok(())
}

#[test]
fn upload_sends_exact_file_and_reports_response_without_replay() -> Result<()> {
    use abi::TransferEvent::*;
    let _guard = workers::HTTP_TEST.lock().unwrap();
    let root = tempfile::tempdir()?;
    let (mut vm, callback) = runtime();
    let mut effects = Effects::at("app", root.path())?;
    let (listener, url) = loopback();
    let dir = root.path().join("app/files");
    std::fs::create_dir_all(&dir)?;
    let bytes: Vec<_> = (0..=255u8).cycle().take(300_001).collect();
    std::fs::write(dir.join("file"), &bytes)?;
    let job = file_transfer(&url, "file", None, &callback);
    let (_, fields) = variant(&job)?;
    let mut follow = fields.to_vec();
    follow[1] = value(abi::RedirectPolicy::Follow as u16, vec![Value::Int(1)]);
    effects.submit(&value(abi::Effect::Upload as u16, follow))?;
    transfer_failed(&next(&mut effects, &mut vm), abi::Error::InvalidRequest);
    for status in [201, 307, 308] {
        effects.submit(&job)?;
        let (mut socket, headers, body) = receive_request(&listener);
        assert!(headers.starts_with("put "));
        assert_eq!(body, bytes);
        let first = next(&mut effects, &mut vm);
        let fields = event_fields(&first, TransferProgress as u16);
        assert!(fields[0].int()? > 0);
        assert_eq!(fields[1].int()?, bytes.len() as i64);
        write!(
            socket,
            "HTTP/1.1 {status} Response\r\nLocation: /other\r\nContent-Length: 2\r\n\r\nok"
        )?;
        let event = transfer_end(&mut effects, &mut vm, bytes.len() as i64);
        let fields = event_fields(&event, TransferCompleted as u16);
        assert_eq!(
            (fields[0].int()?, fields[2].int()?),
            (status, bytes.len() as i64)
        );
        assert!(
            fields[1]
                .list_iter()?
                .any(|pair| pair.field(1).unwrap().text().unwrap() == "/other")
        );
    }
    Ok(())
}

#[test]
fn finite_post_stream_sequence_and_utf8_text() -> Result<()> {
    use abi::StreamEvent::*;
    let _guard = workers::HTTP_TEST.lock().unwrap();
    let (mut vm, callback) = runtime();
    let mut effects = Effects::new("finite")?;
    let (listener, url) = loopback();
    effects.submit(&group(
        2,
        vec![
            finite(&url, abi::StreamFormat::Sse, &callback),
            send("after"),
        ],
    ))?;
    let (mut socket, headers, body) = receive_request(&listener);
    assert!(headers.starts_with("post / "));
    assert_eq!(body, b"query");
    write!(
        socket,
        "{SSE_HEAD}id: 3\ndata: one\n\nevent: note\ndata: two\n\n"
    )?;
    let connected = next(&mut effects, &mut vm);
    let fields = event_fields(&connected, StreamConnected as u16);
    assert_eq!(fields[0].int()?, 200);
    assert!(
        fields[1]
            .list_iter()?
            .any(|h| variant(h).unwrap().1[0].text().unwrap() == "content-type")
    );
    for (kind, text) in [("message", "one"), ("note", "two")] {
        let event = next(&mut effects, &mut vm);
        let fields = event_fields(&event, ServerEvent as u16);
        assert_eq!(
            (fields[0].text()?, fields[1].text()?, fields[2].text()?),
            ("3", kind, text)
        );
    }
    assert!(effects.poll(&mut vm)?.is_none());
    drop(socket);
    event_fields(&next(&mut effects, &mut vm), StreamCompleted as u16);
    assert_eq!(next(&mut effects, &mut vm).text()?, "after");

    effects.submit(&finite(&url, abi::StreamFormat::Text, &callback))?;
    let (mut socket, _, _) = receive_request(&listener);
    socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\na\xe9")?;
    event_fields(&next(&mut effects, &mut vm), StreamConnected as u16);
    assert_eq!(
        event_fields(&next(&mut effects, &mut vm), StreamText as u16)[0].text()?,
        "a"
    );
    socket.write_all(b"\x9b\xaab")?;
    assert_eq!(
        event_fields(&next(&mut effects, &mut vm), StreamText as u16)[0].text()?,
        "雪b"
    );
    event_fields(&next(&mut effects, &mut vm), StreamCompleted as u16);
    assert!(effects.is_idle());
    Ok(())
}

#[test]
fn cancelling_live_and_backpressured_streams_releases_socket_and_slot() -> Result<()> {
    let _guard = workers::HTTP_TEST.lock().unwrap();
    let (mut vm, callback) = runtime();
    let mut effects = Effects::new("abort")?;
    let (listener, url) = loopback();
    for scoped in [false, true] {
        let job = named("live", finite(&url, abi::StreamFormat::Sse, &callback));
        if scoped {
            effects.submit(&value(
                abi::Effect::Scope as u16,
                vec![Value::string("page"), job],
            ))?;
        } else {
            effects.submit(&job)?;
        }
        let (mut socket, _, _) = receive_request(&listener);
        write!(socket, "{SSE_HEAD}")?;
        event_fields(
            &next(&mut effects, &mut vm),
            abi::StreamEvent::StreamConnected as u16,
        );
        if scoped {
            let mut job = &effects.jobs.front().unwrap().0;
            while let Job::Scoped(_, inner) = job {
                job = inner;
            }
            let Job::Stream(rx, _) = job else { panic!() };
            let (tx, blocked) = std::sync::mpsc::channel();
            (rx.as_ref() as &dyn std::any::Any)
                .downcast_ref::<stream::StreamRx>()
                .unwrap()
                .on_block(tx);
            socket.write_all("data: stale\n\n".repeat(64).as_bytes())?;
            blocked.recv_timeout(Duration::from_secs(2))?;
            effects.submit(&value(
                abi::Effect::CancelScope as u16,
                vec![Value::string("page")],
            ))?;
        } else {
            effects.submit(&cancel("live"))?;
        }
        all_slots_available();
        disconnected(&mut socket);
        assert!(effects.poll(&mut vm)?.is_none());
        assert!(effects.is_idle());
    }
    Ok(())
}

#[test]
fn stream_permission_failures_and_invalid_sources_are_terminal() -> Result<()> {
    let _guard = workers::HTTP_TEST.lock().unwrap();
    let (mut vm, callback) = runtime();
    let mut effects = Effects::new("denied")?;
    let (listener, url) = loopback();
    effects.set_permissions(&[]);
    effects.submit(&group(
        2,
        vec![
            finite(&url, abi::StreamFormat::Text, &callback),
            send("after"),
        ],
    ))?;
    let failed = next(&mut effects, &mut vm);
    let fields = event_fields(&failed, abi::StreamEvent::StreamFailed as u16);
    event_fields(&fields[0], abi::Error::PermissionDenied as u16);
    assert_eq!(next(&mut effects, &mut vm).text()?, "after");
    for (url, expected) in [
        (url.as_str(), abi::Error::PermissionDenied),
        ("file:///bad", abi::Error::InvalidRequest),
    ] {
        effects.subscribe(&source(url, &callback))?;
        let stopped = next(&mut effects, &mut vm);
        let fields = event_fields(&stopped, abi::SseEvent::SseStopped as u16);
        event_fields(&fields[0], expected as u16);
        effects.subscribe(&source(url, &callback))?;
        assert!(effects.deadline().is_none());
        effects.set_permissions(&["network".into()]);
    }
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    Ok(())
}

#[test]
fn staged_event_source_keeps_latest_callback_resumes_and_stops_on_204() -> Result<()> {
    use abi::SseEvent::*;
    let _guard = workers::HTTP_TEST.lock().unwrap();
    let (mut vm, callback) = runtime();
    let mut effects = Effects::new("persistent")?;
    let (listener, url) = loopback();
    let sub = source(&url, &callback);
    let scoped = value(
        abi::Subscription::Scope as u16,
        vec![Value::string("other"), sub.clone()],
    );
    effects.stage_subscriptions(&group(1, vec![sub.clone(), scoped]))?;
    effects.stage_subscriptions(&sub)?;
    assert!(effects.deadline().is_none());
    all_slots_available();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    effects.submit_startup(vec![])?;
    let (mut socket, headers, _) = receive_request(&listener);
    assert!(headers.contains("last-event-id: seed"));
    write!(socket, "{SSE_HEAD}")?;
    event_fields(&next(&mut effects, &mut vm), SseConnected as u16);
    assert!(effects.is_idle());
    assert!(
        effects
            .subscribe(&group(1, vec![sub.clone(), sub.clone()]))
            .is_err()
    );
    effects.subscribe(&source(&url, &vm.call(3, &[])?))?;
    write!(socket, "retry: 300\nid: 42\ndata: old\n\n")?;
    assert_eq!(next(&mut effects, &mut vm).text()?, "updated");
    effects.subscribe(&sub)?;
    write!(socket, "data: current\n\nid: incomplete\n")?;
    let msg = next(&mut effects, &mut vm);
    let fields = event_fields(&msg, SseMessage as u16);
    assert_eq!((fields[0].text()?, fields[2].text()?), ("42", "current"));
    drop(socket);
    let reconnect = next(&mut effects, &mut vm);
    assert_eq!(
        event_fields(&reconnect, SseReconnecting as u16)[0].int()?,
        300
    );
    effects.subscribe(&sub)?;
    let at = effects.deadline().unwrap();
    let mut budget = StreamBudget::default();
    assert!(
        effects
            .subscriptions
            .poll(&mut effects.actions.backend, at, &mut budget)
            .is_none()
    );
    let (mut second, headers, _) = receive_request(&listener);
    assert!(headers.contains("last-event-id: 42"));
    respond(&mut second, 204, "");
    event_fields(&next(&mut effects, &mut vm), SseStopped as u16);
    effects.subscribe(&sub)?;
    assert!(effects.deadline().is_none());
    all_slots_available();
    Ok(())
}

#[test]
fn changing_and_removing_sources_discards_backlog_and_leaves_short_http_independent() -> Result<()>
{
    use abi::SseEvent::*;
    let _guard = workers::HTTP_TEST.lock().unwrap();
    let (mut vm, callback) = runtime();
    let mut effects = Effects::new("isolation")?;
    let (listener, url) = loopback();
    effects.subscribe(&source(&url, &callback))?;
    let (mut first, _, _) = receive_request(&listener);
    write!(first, "{SSE_HEAD}data: stale\n\n")?;
    event_fields(&next(&mut effects, &mut vm), SseConnected as u16);
    effects.subscribe(&source(&format!("{url}/changed"), &callback))?;
    disconnected(&mut first);
    let (mut live, headers, _) = receive_request(&listener);
    assert!(headers.starts_with("get /changed "));
    write!(live, "{SSE_HEAD}")?;
    event_fields(&next(&mut effects, &mut vm), SseConnected as u16);
    effects.submit(&http(&url, 2000, &callback))?;
    let (mut short, _, _) = receive_request(&listener);
    respond(&mut short, 200, "");
    assert_eq!(variant(ok(&next(&mut effects, &mut vm)))?.1[0].int()?, 200);
    write!(live, "data: pending\n\ndata: unread\n\n")?;
    event_fields(&next(&mut effects, &mut vm), SseMessage as u16);
    effects.subscribe(&value(0, vec![]))?;
    all_slots_available();
    disconnected(&mut live);
    assert!(effects.poll(&mut vm)?.is_none());
    assert!(effects.deadline().is_none());
    Ok(())
}

#[test]
fn host_stream_opens_while_all_eight_sse_connections_are_live() -> Result<()> {
    let _guard = workers::HTTP_TEST.lock().unwrap();
    let (mut vm, callback) = runtime();
    let mut hosts = HostRegistry::default();
    hosts
        .register_stream(
            "local",
            Default::default(),
            DeliveryPolicy::Ordered,
            |_, tx| {
                tx.try_send(vec![42]).unwrap();
                tx.end();
                Ok(Box::new(()))
            },
        )
        .unwrap();
    let mut effects = Effects::new("stream-isolation")?.with_hosts(hosts);
    effects.set_permissions(&["network".into(), "host".into()]);
    let (listener, url) = loopback();
    let mut subscriptions = (0..8)
        .map(|n| {
            value(
                14,
                vec![Value::string(n.to_string()), source(&url, &callback)],
            )
        })
        .collect::<Vec<_>>();
    effects.subscribe(&group(1, subscriptions.clone()))?;
    let mut sockets = Vec::new();
    for _ in 0..8 {
        let (mut socket, _, _) = receive_request(&listener);
        write!(socket, "{SSE_HEAD}")?;
        event_fields(
            &next(&mut effects, &mut vm),
            abi::SseEvent::SseConnected as u16,
        );
        sockets.push(socket);
    }
    assert!(stream::claim_slot().is_err());
    subscriptions.push(value(
        17,
        vec![
            Value::string("key"),
            Value::string("local"),
            Value::bit_array(vec![]),
            callback,
        ],
    ));
    effects.subscribe(&group(1, subscriptions))?;
    event_fields(&next(&mut effects, &mut vm), abi::HostEvent::Ready as u16);
    let data = next(&mut effects, &mut vm);
    let Value::BitArray(bits) = &event_fields(&data, abi::HostEvent::Data as u16)[0] else {
        panic!()
    };
    assert_eq!(bits.bytes(), Some(&[42][..]));
    drop(effects);
    Ok(())
}

#[test]
fn source_restarts_on_header_redirect_and_retry_changes() -> Result<()> {
    let _guard = workers::HTTP_TEST.lock().unwrap();
    let (mut vm, callback) = runtime();
    let mut effects = Effects::new("config")?;
    let (listener, url) = loopback();
    let mut previous = None;
    for (header, follow, retry) in [
        ("a", false, 500),
        ("b", false, 500),
        ("b", true, 500),
        ("b", true, 501),
    ] {
        let headers = Value::sequence(vec![value(
            abi::TUPLE,
            vec![Value::string("x-test"), Value::string(header)],
        )])?;
        let policy = if follow {
            value(abi::RedirectPolicy::SameOrigin as u16, vec![Value::Int(1)])
        } else {
            value(0, vec![])
        };
        let config = value(
            0,
            vec![
                Value::string(&url),
                headers,
                policy,
                Value::string(""),
                Value::Int(retry),
            ],
        );
        effects.subscribe(&value(
            abi::Subscription::Sse as u16,
            vec![Value::string("k"), config, callback.clone()],
        ))?;
        if let Some(mut socket) = previous {
            disconnected(&mut socket);
        }
        let (mut socket, headers, _) = receive_request(&listener);
        assert!(headers.contains(&format!("x-test: {header}")));
        assert!(!headers.contains("last-event-id:"));
        write!(socket, "{SSE_HEAD}")?;
        event_fields(
            &next(&mut effects, &mut vm),
            abi::SseEvent::SseConnected as u16,
        );
        previous = Some(socket);
    }
    Ok(())
}

#[test]
fn finite_idle_read_times_out_after_headers() -> Result<()> {
    let _guard = workers::HTTP_TEST.lock().unwrap();
    let (mut vm, callback) = runtime();
    let mut effects = Effects::new("idle-read")?;
    let (listener, url) = loopback();
    let request = http(&url, 250, &callback);
    effects.submit(&value(
        abi::Effect::HttpStream as u16,
        vec![
            variant(&request)?.1[0].clone(),
            value(0, vec![]),
            value(abi::StreamFormat::Text as u16, vec![]),
            callback,
        ],
    ))?;
    let (mut socket, _, _) = receive_request(&listener);
    write!(socket, "{SSE_HEAD}")?;
    event_fields(
        &next(&mut effects, &mut vm),
        abi::StreamEvent::StreamConnected as u16,
    );
    let failed = next(&mut effects, &mut vm);
    let fields = event_fields(&failed, abi::StreamEvent::StreamFailed as u16);
    event_fields(&fields[0], abi::Error::Timeout as u16);
    disconnected(&mut socket);
    Ok(())
}

fn respond(socket: &mut std::net::TcpStream, status: u16, location: &str) {
    write!(socket, "HTTP/1.1 {status} Result\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
}

#[test]
fn http_same_origin_resolves_relative_locations_and_rewrites_post() {
    use abi::RedirectPolicy::{Manual, SameOrigin};
    let _guard = workers::HTTP_TEST.lock().unwrap();
    let (mut vm, callback) = runtime();
    let mut effects = Effects::new("effects-test").unwrap();
    let (listener, base) = loopback();
    let (other, target) = loopback();
    let url = format!("{base}/start");
    let server = thread::spawn(move || {
        for (path, status, location) in [
            ("/start", 302, "/manual"),
            ("/start", 307, "sub/next"),
            ("/sub/next", 301, "../third"),
            ("/third", 302, &format!("{base}/fourth")),
            ("/fourth", 303, "?done"),
            ("/fourth?done", 200, "/ignored"),
            ("/start", 302, "/after-post"),
            ("/after-post", 200, "/ignored"),
            ("/start", 302, &target),
        ] {
            let (mut socket, headers, body) = receive_request(&listener);
            assert!(headers.contains("\r\nauthorization: bearer test"));
            if matches!(path, "/start" | "/sub/next") {
                assert!(headers.starts_with(&format!("post {path} ")));
                assert_eq!(body, b"payload");
            } else {
                assert!(headers.starts_with(&format!("get {path} ")));
                assert!(body.is_empty());
                assert!(!headers.contains("content-type:"));
                assert!(!headers.contains("content-length:"));
            }
            respond(&mut socket, status, location);
        }
    });
    for (policy, status) in [(Manual, 302), (SameOrigin, 200), (SameOrigin, 200)] {
        effects
            .submit(&redirect_effect(&url, policy, 5, &callback))
            .unwrap();
        assert_eq!(
            ok(&next(&mut effects, &mut vm))
                .field(0)
                .unwrap()
                .int()
                .unwrap(),
            status
        );
    }
    effects
        .submit(&redirect_effect(&url, SameOrigin, 5, &callback))
        .unwrap();
    assert_eq!(
        error(&next(&mut effects, &mut vm)),
        abi::Error::Network as u16
    );
    server.join().unwrap();
    assert_eq!(
        other.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn http_follow_strips_credentials_and_replays_only_preserved_bodies() {
    let _guard = workers::HTTP_TEST.lock().unwrap();
    let (mut vm, callback) = runtime();
    let mut effects = Effects::new("effects-test").unwrap();
    let (source, url) = loopback();
    let (target, base) = loopback();
    let server = thread::spawn(move || {
        let (mut socket, headers, body) = receive_request(&source);
        assert!(headers.contains("authorization: bearer test"));
        assert!(headers.contains("cookie: session=test"));
        assert_eq!(body, b"payload");
        respond(&mut socket, 307, &format!("{base}/replay"));
        for (path, status, location) in [
            ("replay", 308, "/again"),
            ("again", 303, "/final"),
            ("final", 200, "/ignored"),
        ] {
            let (mut socket, headers, body) = receive_request(&target);
            for name in [
                "authorization:",
                "proxy-authorization:",
                "cookie:",
                "x-api-key:",
            ] {
                assert!(!headers.contains(name), "{headers}");
            }
            assert!(headers.contains("x-public: keep"));
            if path == "final" {
                assert!(headers.starts_with("get /final "));
                assert!(body.is_empty());
                assert!(!headers.contains("content-type:"));
                assert!(!headers.contains("content-length:"));
            } else {
                assert!(headers.starts_with(&format!("post /{path} ")));
                assert!(headers.contains("content-type: text/plain"));
                assert_eq!(body, b"payload");
            }
            respond(&mut socket, status, location);
        }
    });
    effects
        .submit(&redirect_effect(
            &url,
            abi::RedirectPolicy::Follow,
            5,
            &callback,
        ))
        .unwrap();
    assert_eq!(
        ok(&next(&mut effects, &mut vm))
            .field(0)
            .unwrap()
            .int()
            .unwrap(),
        200
    );
    server.join().unwrap();
}

#[test]
fn http_redirect_limits_and_url_policy() {
    use abi::RedirectPolicy::{Follow, SameOrigin};
    let _guard = workers::HTTP_TEST.lock().unwrap();
    let (mut vm, callback) = runtime();
    let mut effects = Effects::new("effects-test").unwrap();
    let (listener, url) = loopback();
    for policy in [Follow, SameOrigin] {
        for limit in [0, 11] {
            effects
                .submit(&redirect_effect(&url, policy, limit, &callback))
                .unwrap();
            assert_eq!(
                error(&next(&mut effects, &mut vm)),
                abi::Error::InvalidRequest as u16
            );
        }
    }
    let server = thread::spawn(move || {
        for _ in 0..=5 {
            let (mut socket, _, _) = receive_request(&listener);
            respond(&mut socket, 307, "/loop");
        }
    });
    effects
        .submit(&redirect_effect(&url, Follow, 5, &callback))
        .unwrap();
    let result = next(&mut effects, &mut vm);
    assert_eq!(error(&result), abi::Error::Network as u16);
    assert_eq!(
        result.field(0).unwrap().field(0).unwrap().text().unwrap(),
        "too many redirects"
    );
    server.join().unwrap();

    let base = url::Url::parse("https://example.org/dir/a").unwrap();
    for location in [
        "http://example.org",
        "file:///tmp",
        "https:///bad",
        "//user@host",
        "bad path",
        "https://[",
        "https:bad",
    ] {
        assert!(matches!(
            http::redirect_url(&base, location, false),
            Err(backend::Error::Network(_))
        ));
    }
    assert!(http::redirect_url(&base, "//EXAMPLE.org:443/ok", true).is_ok());
    assert!(http::redirect_url(&base, "//example.org:444", true).is_err());
    let base = url::Url::parse("http://example.org").unwrap();
    assert!(http::redirect_url(&base, "http://EXAMPLE.org:80", true).is_ok());
    assert!(http::redirect_url(&base, "https://example.org", true).is_err());
}

fn open_http(url: String, timeout: Duration) -> backend::Request {
    backend::Request {
        method: "GET".into(),
        url,
        headers: vec![],
        body: String::new(),
        timeout,
        redirects: backend::Redirects::Follow {
            remaining: 5,
            same_origin: false,
        },
    }
}

#[test]
fn http_slow_redirects_share_one_deadline() {
    let (listener, url) = loopback();
    let lease = http::Pool::default().lease().unwrap();
    let server = thread::spawn(move || {
        for _ in 0..2 {
            let (mut socket, _, _) = receive_request(&listener);
            thread::sleep(Duration::from_millis(150));
            let _ = write!(
                socket,
                "HTTP/1.1 302 Found\r\nLocation: /slow\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
            );
        }
    });
    let request = open_http(url, Duration::from_millis(240));
    let deadline = Instant::now() + request.timeout;
    assert!(matches!(
        http::send_request(lease.agent(), request, http::Timeout::Total(deadline), None),
        Err(backend::Error::Timeout)
    ));
    server.join().unwrap();
}

#[test]
fn http_decoded_limit_with_chunked_and_eof_framing() {
    let lease = http::Pool::default().lease().unwrap();
    for (chunked, extra) in [(true, 0), (true, 1), (false, 1)] {
        let (listener, url) = loopback();
        let size = backend::MAX_HTTP_BODY + extra;
        let server = thread::spawn(move || {
            let (mut socket, _, _) = receive_request(&listener);
            write!(socket, "HTTP/1.1 200 OK\r\nConnection: close\r\n").unwrap();
            if chunked {
                write!(socket, "Transfer-Encoding: chunked\r\n\r\n{size:x}\r\n").unwrap();
            } else {
                write!(socket, "\r\n").unwrap();
            }
            std::io::copy(&mut std::io::repeat(b'x').take(size as u64), &mut socket).unwrap();
            if chunked {
                let _ = write!(socket, "\r\n0\r\n\r\n");
            }
        });
        let request = open_http(url, Duration::from_secs(5));
        let deadline = Instant::now() + request.timeout;
        let (response, _, until) =
            http::send_request(lease.agent(), request, http::Timeout::Total(deadline), None)
                .unwrap();
        let result = http::read_text(response, until, None);
        if extra == 0 {
            assert_eq!(result.unwrap().body.len(), size);
        } else {
            assert!(
                matches!(result, Err(backend::Error::Network(message)) if message.contains("10 MiB"))
            );
        }
        server.join().unwrap();
    }
}

#[test]
fn http_cancellation_between_body_chunks_stops_reading() {
    let (listener, url) = loopback();
    let lease = http::Pool::default().lease().unwrap();
    let server = thread::spawn(move || {
        let (mut socket, _, _) = receive_request(&listener);
        write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: 32768\r\n\r\n").unwrap();
        socket.write_all(&[b'x'; 32768]).unwrap();
    });
    let request = open_http(url, Duration::from_secs(2));
    let deadline = Instant::now() + request.timeout;
    let token = Cancellation::new(None);
    let (response, _, until) = http::send_request(
        lease.agent(),
        request,
        http::Timeout::Total(deadline),
        Some(&token),
    )
    .unwrap();
    struct CancelAfterRead<'a>(ureq::BodyReader<'static>, &'a Cancellation);
    impl Read for CancelAfterRead<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            assert!(!self.1.cancelled());
            let n = self.0.read(buf)?;
            assert!((1..32768).contains(&n));
            self.1.cancel();
            Ok(n)
        }
    }
    let reader = CancelAfterRead(response.into_body().into_reader(), &token);
    assert!(matches!(
        http::read_body(reader, until, Some(&token)),
        Err(backend::Error::Network(_))
    ));
    assert!(token.cancelled());
    server.join().unwrap();
}

#[test]
fn frames_share_monotonic_samples_without_timer_wakeups() -> Result<()> {
    let (mut vm, callback) = runtime();
    let mut effects = Effects::new("effects-test")?;
    let frame = value(13, vec![callback]);
    let batch = group(1, vec![frame.clone(), frame]);
    let origin = Instant::now();
    for ms in [0, 8, 17, 250] {
        effects.subscribe(&batch)?;
        assert!(effects.has_frame());
        assert!(effects.is_idle());
        assert!(effects.deadline().is_none());
        assert!(effects.poll(&mut vm)?.is_none());
        let now = origin + Duration::from_millis(ms);
        let samples = effects.frame(&mut vm, now - origin)?;
        assert_eq!(samples.len(), 2);
        for sample in samples {
            assert_eq!(sample.int()?, ms as i64);
        }
    }
    effects.subscribe(&value(0, vec![]))?;
    assert!(!effects.has_frame());
    assert!(effects.deadline().is_none());
    assert!(effects.frame(&mut vm, Duration::from_secs(1))?.is_empty());
    Ok(())
}

#[test]
fn timer_replacement_keeps_elapsed_time_and_removal_drops_the_tick() {
    let (mut vm, callback) = runtime();
    let mut effects = Effects::new("effects-test").unwrap();
    let start = Instant::now();
    let clock = value(2, vec![Value::Int(100), callback]);
    for elapsed in [0, 50, 80] {
        let prepared = Subscriptions::prepare_subscriptions(
            &clock,
            start + Duration::from_millis(elapsed),
            Permissions::LEGACY,
        )
        .unwrap();
        effects.commit_subscriptions(prepared, false);
    }
    let tick = effects
        .subscriptions
        .poll(
            &mut effects.actions.backend,
            start + Duration::from_millis(100),
            &mut StreamBudget::default(),
        )
        .unwrap();
    assert!(tick.deliver(&mut vm).unwrap().int().unwrap() > 0);
    effects.subscribe(&value(0, vec![])).unwrap();
    assert!(effects.deadline().is_none());
}

#[test]
fn removing_a_scoped_timer_preserves_its_siblings_own_deadline() -> Result<()> {
    let (_, callback) = runtime();
    let mut effects = Effects::new("timer-test")?;
    let timer = |owner: &str| {
        value(
            14,
            vec![
                Value::string(owner),
                value(2, vec![Value::Int(100), callback.clone()]),
            ],
        )
    };
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let subs = &mut effects.subscriptions;
    for (ms, value) in [
        (0, timer("a")),
        (30, group(1, vec![timer("a"), timer("b")])),
        (70, timer("b")),
    ] {
        let prepared = Subscriptions::prepare_subscriptions(&value, at(ms), Permissions::LEGACY)?;
        subs.commit_subscriptions(prepared, None);
    }
    let mut budget = StreamBudget::default();
    assert!(
        subs.poll(&mut effects.actions.backend, at(100), &mut budget)
            .is_none()
    );
    assert!(
        subs.poll(&mut effects.actions.backend, at(130), &mut budget)
            .is_some()
    );
    Ok(())
}

#[test]
fn external_file_changes_wake_and_deliver_without_advancing_poll_time() -> Result<()> {
    let (mut vm, callback) = runtime();
    let root = tempfile::tempdir()?;
    let mut effects = Effects::at("events", root.path())?;
    let (tx, rx) = std::sync::mpsc::channel();
    effects.set_wakeup(move || {
        let _ = tx.send(());
    });
    effects.subscribe(&value(3, vec![Value::string("notes"), callback]))?;
    let now = Instant::now();
    let wait = || rx.recv_timeout(Duration::from_secs(2));
    // FIFO: watcher registration and initial absent stamp.
    wait()?;
    wait()?;
    let mut poll = || {
        effects.subscriptions.poll(
            &mut effects.actions.backend,
            now,
            &mut StreamBudget::default(),
        )
    };
    assert!(poll().is_none());
    let path = root.path().join("events/files/notes");
    for text in ["first", "second, longer"] {
        std::fs::write(&path, text)?;
        let delivery = loop {
            wait()?;
            if let Some(delivery) = poll() {
                break delivery;
            }
        };
        assert_eq!(delivery.deliver(&mut vm)?.text()?, "notes");
    }
    Ok(())
}

#[test]
fn failed_watcher_setup_falls_back_to_stamp_checks() -> Result<()> {
    let (mut vm, callback) = runtime();
    let root = tempfile::tempdir()?;
    let files = root.path().join("fallback/files");
    std::fs::create_dir(root.path().join("fallback"))?;
    std::fs::write(&files, "not a directory")?;
    let mut effects = Effects::at("fallback", root.path())?;
    let (tx, rx) = std::sync::mpsc::channel();
    effects.set_wakeup(move || {
        let _ = tx.send(());
    });
    effects.subscribe(&value(3, vec![Value::string("note"), callback]))?;
    let wait = || rx.recv_timeout(Duration::from_secs(2));
    wait()?;
    wait()?;
    let now = Instant::now();
    let mut poll = |ms| {
        effects.subscriptions.poll(
            &mut effects.actions.backend,
            now + Duration::from_millis(ms),
            &mut StreamBudget::default(),
        )
    };
    assert!(poll(0).is_none());
    std::fs::remove_file(&files)?;
    std::fs::create_dir(&files)?;
    assert!(poll(250).is_none());
    wait()?;
    assert!(poll(250).is_none());
    std::fs::write(files.join("note"), "hello")?;
    assert!(poll(500).is_none());
    wait()?;
    assert_eq!(poll(500).unwrap().deliver(&mut vm)?.text()?, "note");
    Ok(())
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

fn effect_reply(
    effects: &mut Effects,
    vm: &mut Vm,
    callback: &Value,
    tag: u16,
    mut fields: Vec<Value>,
) -> Value {
    fields.push(callback.clone());
    effects.submit(&value(tag, fields)).unwrap();
    next(effects, vm)
}

fn binary(module: &str, data: Vec<u8>, then: &Value) -> Value {
    value(
        abi::Effect::HostBytes as u16,
        vec![
            Value::string(module),
            Value::string("echo"),
            Value::bit_array(data),
            then.clone(),
        ],
    )
}

#[test]
fn host_batch_admission_reserves_exact_replies_before_dispatch() -> Result<()> {
    let (mut vm, then) = runtime();
    let mut hosts = HostRegistry::default();
    let (sent, observed) = std::sync::mpsc::channel();
    for (module, limit) in [("small", 1024), ("large", glui_vm::JSON_BYTE_LIMIT)] {
        let sent = sent.clone();
        hosts
            .register_bytes(
                module,
                "echo",
                EndpointLimits {
                    max_reply_bytes: limit,
                    ..Default::default()
                },
                ExecutionPolicy::Service,
                move |input, _| {
                    sent.send(module).unwrap();
                    Ok(input.to_vec())
                },
            )
            .unwrap();
    }
    let mut effects = Effects::new("batch-admission")?.with_hosts(hosts);
    effects.set_permissions(&["host".into()]);
    let batch = |name, n| {
        group(
            1,
            (0..n)
                .map(|i| binary(name, vec![0, 255, i], &then))
                .collect(),
        )
    };
    assert!(effects.submit(&batch("large", 7)).is_err());
    assert!(effects.is_idle());
    effects.submit(&batch("small", 16))?;
    for i in 0..16 {
        let reply = next(&mut effects, &mut vm);
        let Value::BitArray(bits) = ok(&reply) else {
            panic!()
        };
        assert_eq!(bits.bytes().unwrap(), &[0, 255, i]);
    }
    assert_eq!(observed.try_iter().collect::<Vec<_>>(), vec!["small"; 16]);
    assert_eq!(effects.pending_bytes, 0);
    Ok(())
}

#[test]
fn host_authority_is_intersected_and_revocation_discards_queued_results() -> Result<()> {
    let (mut vm, then) = runtime();
    let mut hosts = HostRegistry::default();
    hosts
        .register_bytes(
            "svc",
            "echo",
            Default::default(),
            ExecutionPolicy::ShortCpu,
            |data, _| Ok(data.to_vec()),
        )
        .unwrap();
    let mut effects = Effects::new("host-policy")?.with_hosts(hosts);
    let (wake, woke) = std::sync::mpsc::channel();
    effects.set_wakeup(move || {
        let _ = wake.send(());
    });
    let call = binary("svc", vec![1], &then);
    for grants in [
        vec!["host:svc".into()],
        vec!["host".into(), "host:other".into()],
    ] {
        effects.set_permissions(&grants);
        effects.submit(&call)?;
        assert_eq!(error(&next(&mut effects, &mut vm)), 2);
    }
    effects.submit(&binary("other", vec![], &then))?;
    assert_eq!(error(&next(&mut effects, &mut vm)), 0);
    effects.set_permissions(&["host".into(), "host:svc".into()]);
    effects.set_host_policy(Some(["svc".to_owned()].into()));
    effects.submit(&call)?;
    woke.recv_timeout(Duration::from_secs(2))?;
    effects.revoke_host("svc");
    assert!(effects.poll(&mut vm)?.is_none());
    assert_eq!(effects.pending_bytes, 0);
    effects.set_permissions(&["host".into()]);
    effects.submit(&call)?;
    assert_eq!(error(&next(&mut effects, &mut vm)), 2);
    effects.set_host_policy(Some(Default::default()));
    effects.submit(&call)?;
    assert_eq!(error(&next(&mut effects, &mut vm)), 2);
    Ok(())
}

#[test]
fn host_limits_span_forks_and_blocked_handlers_leave_markdown_live() -> Result<()> {
    let (mut vm, then) = runtime();
    let mut hosts = HostRegistry::default();
    let (started, running) = std::sync::mpsc::channel();
    let (finished, stopped) = std::sync::mpsc::channel();
    hosts
        .register_bytes(
            "svc",
            "echo",
            EndpointLimits {
                max_in_flight: 1,
                max_queued_bytes: 2,
                ..Default::default()
            },
            ExecutionPolicy::BoundedWorker,
            move |data, token| {
                match data {
                    [0] => {
                        let (tx, rx) = std::sync::mpsc::channel();
                        started.send(tx).unwrap();
                        rx.recv_timeout(Duration::from_secs(5)).unwrap();
                        finished.send(token.cancelled()).unwrap();
                    }
                    [1] => panic!("extension failure"),
                    _ => (),
                }
                Ok(data.to_vec())
            },
        )
        .unwrap();
    let mut old = Effects::new("host-forks")?.with_hosts(hosts);
    old.set_permissions(&["host".into()]);
    let mut fork = old.replacement("host-forks")?;
    old.submit(&binary("svc", vec![0], &then))?;
    let release = running.recv_timeout(Duration::from_secs(2))?;
    fork.submit(&binary("svc", vec![2], &then))?;
    assert_eq!(error(&next(&mut fork, &mut vm)), 10);
    fork.submit(&value(
        abi::Effect::Markdown as u16,
        vec![Value::string("hello"), then.clone()],
    ))?;
    assert!(ok(&next(&mut fork, &mut vm)).text()?.contains("hello"));
    drop(old);
    release.send(())?;
    assert!(stopped.recv_timeout(Duration::from_secs(2))?);
    for data in [vec![1], vec![2; 3]] {
        fork.submit(&binary("svc", data, &then))?;
        assert_eq!(error(&next(&mut fork, &mut vm)), 10);
    }
    fork.submit(&binary("svc", vec![2], &then))?;
    assert!(matches!(ok(&next(&mut fork, &mut vm)), Value::BitArray(_)));
    Ok(())
}

#[test]
fn mailbox_delivery_refunds_and_reserves_control_events() {
    use HostEvent::*;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    let shared = MailboxBudget::default();
    let wakes = Arc::new(AtomicUsize::new(0));
    let wake = backend::Wakeup::default();
    let count = wakes.clone();
    wake.install(move || {
        count.fetch_add(1, Relaxed);
    });
    let channel = |policy| {
        HostStream::channel(
            MailboxLimits {
                max_items: 2,
                max_bytes: 3,
                max_event_bytes: 3,
            },
            policy,
            shared.clone(),
            wake.clone(),
            None,
        )
        .unwrap()
    };
    let pop = |rx: &HostStream| rx.poll_next(&mut StreamBudget::default());
    let (tx, rx) = channel(DeliveryPolicy::Ordered);
    tx.try_send(vec![1, 2]).unwrap();
    tx.try_send(vec![3]).unwrap();
    assert_eq!(tx.try_send(vec![4]), Err(vec![4]));
    tx.end();
    tx.fail(HostError::Timeout);
    assert_eq!(wakes.load(Relaxed), 1);
    assert_eq!(pop(&rx), Some(Ready));
    assert_eq!(pop(&rx), Some(Data(vec![1, 2])));
    assert_eq!(shared.used(), 1);
    assert_eq!(pop(&rx), Some(Data(vec![3])));
    assert_eq!(pop(&rx), Some(End));
    assert_eq!(pop(&rx), None);
    let (tx, rx) = channel(DeliveryPolicy::Latest);
    tx.try_send(vec![1; 3]).unwrap();
    tx.try_send(vec![2]).unwrap();
    assert_eq!(shared.used(), 1);
    assert_eq!(pop(&rx), Some(Ready));
    assert_eq!(pop(&rx), Some(Data(vec![2])));
    let before = wakes.load(Relaxed);
    tx.try_send(vec![3]).unwrap();
    assert_eq!(wakes.load(Relaxed), before + 1);
    drop(rx);
    assert_eq!(shared.used(), 0);
    assert!(tx.closed());
    assert_eq!(tx.try_send(vec![4]), Err(vec![4]));
    let (tx, rx) = channel(DeliveryPolicy::Lossy);
    for data in [vec![1; 3], vec![2], vec![3]] {
        tx.try_send(data).unwrap();
    }
    assert_eq!(pop(&rx), Some(Ready));
    assert_eq!(pop(&rx), Some(Data(vec![1; 3])));
    tx.try_send(vec![4; 3]).unwrap();
    tx.try_send(vec![5]).unwrap();
    drop(tx);
    assert_eq!(pop(&rx), Some(Gap(2)));
    assert_eq!(pop(&rx), Some(Data(vec![4; 3])));
    assert_eq!(pop(&rx), Some(Gap(1)));
    assert!(matches!(pop(&rx), Some(Failed(HostError::Platform(_)))));
    assert_eq!(shared.used(), 0);
}

#[test]
fn host_stream_reconciles_by_scope_config_and_not_callback() -> Result<()> {
    let (mut vm, then) = runtime();
    let (opened, sources) = std::sync::mpsc::channel();
    let mut hosts = HostRegistry::default();
    hosts
        .register_stream(
            "svc",
            Default::default(),
            DeliveryPolicy::Ordered,
            move |_, tx| {
                opened.send(tx).unwrap();
                Ok(Box::new(()))
            },
        )
        .unwrap();
    let mut effects = Effects::new("host-streams")?.with_hosts(hosts);
    effects.set_permissions(&["host".into()]);
    let sub = |byte, handler: &Value| {
        value(
            17,
            vec![
                Value::string("key"),
                Value::string("svc"),
                Value::bit_array(vec![byte]),
                handler.clone(),
            ],
        )
    };
    let a = sub(1, &then);
    effects.stage_subscriptions(&a)?;
    assert!(sources.try_recv().is_err());
    effects.submit_startup(vec![])?;
    let first = sources.try_recv()?;
    assert!(effects.is_idle());
    assert!(
        effects
            .subscribe(&group(1, vec![a.clone(), a.clone()]))
            .is_err()
    );
    assert!(!first.closed());
    effects.subscribe(&sub(1, &vm.call(3, &[])?))?;
    assert_eq!(next(&mut effects, &mut vm).text()?, "updated");
    assert!(sources.try_recv().is_err());
    let other = value(14, vec![Value::string("scope"), a.clone()]);
    effects.subscribe(&group(1, vec![a.clone(), other]))?;
    let second = sources.try_recv()?;
    effects.subscribe(&a)?;
    assert!(second.closed());
    first.end();
    assert_eq!(variant(&next(&mut effects, &mut vm))?.0, 3);
    effects.subscribe(&a)?;
    assert!(sources.try_recv().is_err());
    assert!(effects.poll(&mut vm)?.is_none());
    effects.subscribe(&sub(2, &then))?;
    let live = sources.try_recv()?;
    live.try_send(vec![1]).unwrap();
    effects.revoke_host("svc");
    assert!(live.closed());
    assert!(effects.poll(&mut vm)?.is_none());
    Ok(())
}

#[test]
fn host_scope_signals_running_handler_and_discards_its_reply() -> Result<()> {
    let (mut vm, callback) = runtime();
    let (started, running) = std::sync::mpsc::channel();
    let (done, cancelled) = std::sync::mpsc::channel();
    let mut hosts = HostRegistry::default();
    hosts.register("test", "run", move |input, scope| {
        if input == "old" {
            let (resume, wait) = std::sync::mpsc::channel();
            started.send(resume).unwrap();
            wait.recv_timeout(Duration::from_secs(3)).unwrap();
            done.send(scope.cancelled()).unwrap();
        }
        Ok(input.into())
    });
    let mut effects = Effects::new("host-test")?.with_hosts(hosts);
    effects.set_permissions(&["host".into()]);
    let call = |input: &str| {
        value(
            31,
            vec![
                Value::string("test"),
                Value::string("run"),
                Value::string(input),
                callback.clone(),
            ],
        )
    };
    effects.submit(&value(29, vec![Value::string("owner"), call("old")]))?;
    let worker = running.recv_timeout(Duration::from_secs(2))?;
    let mut next_window = effects.replacement("host-test")?;
    next_window.submit(&value(29, vec![Value::string("owner"), call("new")]))?;
    effects.submit(&value(30, vec![Value::string("owner")]))?;
    effects.submit(&value(29, vec![Value::string("owner"), call("current")]))?;
    worker.send(())?;
    assert!(cancelled.recv_timeout(Duration::from_secs(2))?);
    assert_eq!(ok(&next(&mut effects, &mut vm)).text()?, "current");
    assert_eq!(ok(&next(&mut next_window, &mut vm)).text()?, "new");
    assert!(effects.poll(&mut vm)?.is_none());
    Ok(())
}

#[test]
fn extension_capabilities_and_size_limits_precede_execution() -> Result<()> {
    let (mut vm, callback) = runtime();
    let mut hosts = HostRegistry::default();
    hosts.register("demo", "large", |_, _| {
        Ok("x".repeat(glui_vm::JSON_BYTE_LIMIT + 1))
    });
    let mut effects = Effects::new("limits")?.with_hosts(hosts);
    let sidecar = || {
        vec![
            Value::string("helper"),
            Value::string("data"),
            Value::Int(1000),
        ]
    };
    assert_eq!(
        error(&effect_reply(
            &mut effects,
            &mut vm,
            &callback,
            32,
            sidecar()
        )),
        2
    );
    effects.set_permissions(&["host".into(), "sidecar".into()]);
    for payload in [String::new(), "x".repeat(glui_vm::JSON_BYTE_LIMIT + 1)] {
        let fields = vec![
            Value::string("demo"),
            Value::string("large"),
            Value::string(payload),
        ];
        assert_eq!(
            error(&effect_reply(&mut effects, &mut vm, &callback, 31, fields)),
            7
        );
    }
    let mut fields = sidecar();
    fields[1] = Value::string("x".repeat(glui_vm::JSON_BYTE_LIMIT + 1));
    assert_eq!(
        error(&effect_reply(&mut effects, &mut vm, &callback, 32, fields)),
        7
    );
    Ok(())
}

fn database_request(tag: u16, sql: &str, args: Vec<Value>, callback: &Value) -> Value {
    value(
        tag,
        vec![
            Value::string("test.sqlite"),
            Value::string(sql),
            Value::sequence(args).unwrap(),
            callback.clone(),
        ],
    )
}

fn database_page(
    effects: &mut Effects,
    vm: &mut Vm,
    callback: &Value,
    sql: &str,
    offset: i64,
    size: i64,
) -> Value {
    effect_reply(
        effects,
        vm,
        callback,
        24,
        vec![
            Value::string("test.sqlite"),
            Value::string(sql),
            Value::Int(offset),
            Value::Int(size),
        ],
    )
}

#[test]
fn sqlite_image_faults_invalidate_cached_reads_and_preserve_failed_writes() -> Result<()> {
    use glui_bytecode::abi::Error as ErrorTag;
    use std::fs;

    let root = tempfile::tempdir()?;
    let mut effects = Effects::at("faults", root.path())?;
    effects.set_permissions(&["database".into()]);
    let (mut vm, callback) = runtime();
    let mut request = |name: &str, tag, sql: &str| {
        effect_reply(
            &mut effects,
            &mut vm,
            &callback,
            tag,
            vec![
                Value::string(name),
                Value::string(sql),
                Value::sequence(vec![]).unwrap(),
            ],
        )
    };
    let name = "test.sqlite";
    let path = root.path().join("faults/database").join(name);
    let query = "SELECT n FROM notes";
    let read = |reply: Value| {
        ok(&reply).list().unwrap()[0].list().unwrap()[0]
            .field(0)
            .unwrap()
            .int()
            .unwrap()
    };
    ok(&request(name, 22, "CREATE TABLE notes AS SELECT 1 AS n"));
    let original = fs::read(&path)?;
    ok(&request(name, 22, "UPDATE notes SET n = 2"));
    assert_eq!(read(request(name, 23, query)), 2);
    let replacement = path.with_extension("new");
    fs::write(&replacement, &original)?;
    fs::rename(&replacement, &path)?;
    assert_eq!(read(request(name, 23, query)), 1);
    fs::remove_file(&path)?;
    assert_eq!(error(&request(name, 23, query)), ErrorTag::Database as u16);

    let mut header = original.clone();
    header[0] ^= 0xff;
    let mut page = original.clone();
    page[100] = 0xff; // invalid sqlite_schema b-tree page type
    for bytes in [header, page, vec![]] {
        // Change the file identity even on filesystems with coarse timestamps.
        fs::write(&replacement, &bytes)?;
        fs::rename(&replacement, &path)?;
        for tag in [23, 22] {
            let sql = if tag == 23 {
                query
            } else {
                "DELETE FROM notes"
            };
            assert_eq!(error(&request(name, tag, sql)), ErrorTag::Database as u16);
        }
        assert_eq!(fs::read(&path)?, bytes);
        fs::write(&path, &original)?;
        assert_eq!(read(request(name, 23, query)), 1);
    }
    fs::OpenOptions::new()
        .write(true)
        .open(&path)?
        .set_len((16 << 20) + 1)?;
    assert_eq!(error(&request(name, 23, query)), ErrorTag::Io as u16);
    fs::write(&path, &original)?;
    let permissions = fs::metadata(&path)?.permissions();
    let mut readonly = permissions.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&path, readonly)?;
    let denied = request(name, 22, "DELETE FROM notes");
    fs::set_permissions(&path, permissions)?;
    assert_eq!(error(&denied), ErrorTag::PermissionDenied as u16);
    for invalid in ["", "../test.sqlite", "a/b", "a\\b", "/tmp/x", "NUL.sqlite"] {
        assert_eq!(
            error(&request(invalid, 22, "DELETE FROM notes")),
            ErrorTag::InvalidPath as u16
        );
    }
    assert_eq!(fs::read(&path)?, original);
    assert_eq!(read(request(name, 23, query)), 1);
    ok(&request(name, 22, "UPDATE notes SET n = 3"));
    assert_eq!(read(request(name, 23, query)), 3);
    Ok(())
}

#[test]
fn sqlite_persists_bound_values_and_pages_without_crossing_app_namespaces() {
    let (mut vm, callback) = runtime();
    let root = tempfile::tempdir().unwrap();
    let mut effects = Effects::at("one", root.path()).unwrap();
    effects.set_permissions(&["database".into()]);
    effects
        .submit(&database_request(
            22,
            "CREATE TABLE notes(id INTEGER PRIMARY KEY, title TEXT, data BLOB)",
            vec![],
            &callback,
        ))
        .unwrap();
    ok(&next(&mut effects, &mut vm));
    let unsafe_as_sql = "quote ' ; DROP TABLE notes; --";
    effects
        .submit(&database_request(
            22,
            "INSERT INTO notes(title, data) VALUES (?1, ?2), ('other', NULL)",
            vec![
                value(3, vec![Value::string(unsafe_as_sql)]),
                value(4, vec![Value::string("AP8=")]),
            ],
            &callback,
        ))
        .unwrap();
    assert_eq!(ok(&next(&mut effects, &mut vm)).int().unwrap(), 2);
    let mut reopened = effects.replacement("one").unwrap();
    drop(effects);
    let first = database_page(
        &mut reopened,
        &mut vm,
        &callback,
        "SELECT title, data FROM notes ORDER BY id",
        0,
        1,
    );
    let page = ok(&first);
    assert_eq!(
        page.field(0).unwrap().list().unwrap()[1].text().unwrap(),
        "data"
    );
    let row = &page.field(1).unwrap().list().unwrap()[0].list().unwrap();
    assert_eq!(row[0].field(0).unwrap().text().unwrap(), unsafe_as_sql);
    assert_eq!(row[1].field(0).unwrap().text().unwrap(), "AP8=");
    assert!(matches!(page.field(2).unwrap(), Value::Bool(true)));
    let second = database_page(
        &mut reopened,
        &mut vm,
        &callback,
        "SELECT title, data FROM notes ORDER BY id",
        1,
        1,
    );
    let page = ok(&second);
    assert_eq!(
        page.field(1).unwrap().list().unwrap()[0].list().unwrap()[0]
            .field(0)
            .unwrap()
            .text()
            .unwrap(),
        "other"
    );
    assert!(matches!(page.field(2).unwrap(), Value::Bool(false)));

    let mut other = Effects::at("other", root.path()).unwrap();
    other.set_permissions(&["database".into()]);
    assert_eq!(
        error(&database_page(
            &mut other,
            &mut vm,
            &callback,
            "SELECT * FROM notes",
            0,
            1
        )),
        9
    );
}

#[test]
fn sqlite_rejects_ambient_files_and_mutating_queries_before_any_commit() {
    let (mut vm, callback) = runtime();
    let parent = tempfile::tempdir().unwrap();
    let data = parent.path().join("sandbox");
    let mut effects = Effects::at("query", &data).unwrap();
    effects.set_permissions(&["database".into()]);
    effects
        .submit(&database_request(
            22,
            "CREATE TABLE notes(id)",
            vec![],
            &callback,
        ))
        .unwrap();
    ok(&next(&mut effects, &mut vm));
    let external = parent.path().join("not-created.db");
    let external_name = external.to_str().unwrap().replace('\'', "''");
    for sql in [
        format!("ATTACH DATABASE '{external_name}' AS outside"),
        format!("VACUUM INTO '{external_name}'"),
        "PRAGMA writable_schema=ON".into(),
        "INSERT INTO notes VALUES(2); SELECT 99".into(),
    ] {
        effects
            .submit(&database_request(22, &sql, vec![], &callback))
            .unwrap();
        assert!(
            matches!(error(&next(&mut effects, &mut vm)), 7 | 9),
            "{sql}"
        );
    }
    for sql in [
        "INSERT INTO notes VALUES(3) RETURNING id",
        "SELECT load_extension('library')",
        "SELECT CAST(x'FF' AS TEXT)",
    ] {
        assert!(
            matches!(
                error(&database_page(&mut effects, &mut vm, &callback, sql, 0, 1)),
                7 | 9
            ),
            "{sql}"
        );
    }
    assert!(!external.exists());
    let count = database_page(
        &mut effects,
        &mut vm,
        &callback,
        "SELECT count(*) FROM notes",
        0,
        1,
    );
    assert_eq!(
        ok(&count).field(1).unwrap().list().unwrap()[0]
            .list()
            .unwrap()[0]
            .field(0)
            .unwrap()
            .int()
            .unwrap(),
        0
    );
}

#[test]
fn removing_a_directory_does_not_destroy_files_and_create_does_not_overwrite() {
    let (mut vm, callback) = runtime();
    let root = tempfile::tempdir().unwrap();
    let mut effects = Effects::at("files", root.path()).unwrap();
    let run = |effects: &mut Effects, vm: &mut Vm, tag: u16, values: &[&str]| {
        effect_reply(
            effects,
            vm,
            &callback,
            tag,
            values.iter().map(|text| Value::string(*text)).collect(),
        )
    };
    ok(&run(&mut effects, &mut vm, 20, &["notes/inner"]));
    ok(&run(
        &mut effects,
        &mut vm,
        19,
        &["notes/hello.txt", "hello"],
    ));
    assert_eq!(
        error(&run(
            &mut effects,
            &mut vm,
            19,
            &["notes/hello.txt", "different"]
        )),
        8
    );
    assert_eq!(
        ok(&run(&mut effects, &mut vm, 12, &["notes/hello.txt"]))
            .text()
            .unwrap(),
        "hello"
    );
    assert_eq!(error(&run(&mut effects, &mut vm, 21, &["notes"])), 5);
    assert_eq!(error(&run(&mut effects, &mut vm, 18, &["notes/.."])), 1);
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.path(), root.path().join("files/files/notes/symlink")).unwrap();
    #[cfg(unix)]
    std::fs::hard_link(
        root.path().join("files/files/notes/hello.txt"),
        root.path().join("outside-copy"),
    )
    .unwrap();
    #[cfg(unix)]
    assert_eq!(
        error(&run(&mut effects, &mut vm, 12, &["notes/hello.txt"])),
        1
    );
    #[cfg(unix)]
    std::fs::remove_file(root.path().join("outside-copy")).unwrap();
    let reply = run(&mut effects, &mut vm, 18, &["notes"]);
    let entries = ok(&reply).list().unwrap();
    assert_eq!(
        entries
            .iter()
            .map(|entry| entry.field(0).unwrap().text().unwrap())
            .collect::<Vec<_>>(),
        ["inner", "hello.txt"]
    );
    assert!(matches!(entries[0].field(1).unwrap(), Value::Bool(true)));
    assert_eq!(entries[1].field(2).unwrap().int().unwrap(), 5);
    ok(&run(&mut effects, &mut vm, 21, &["notes/inner"]));
}

#[test]
fn missing_grants_block_effects_and_events_without_replacing_working_subscriptions() {
    let (mut vm, callback) = runtime();
    let root = tempfile::tempdir().unwrap();
    let mut effects = Effects::at("denied", root.path()).unwrap();
    effects.set_permissions(&[]);
    effects
        .submit(&http("https://example.invalid", 1000, &callback))
        .unwrap();
    assert_eq!(error(&next(&mut effects, &mut vm)), 2);
    assert_eq!(
        error(&effect_reply(
            &mut effects,
            &mut vm,
            &callback,
            18,
            vec![Value::string("")]
        )),
        2
    );
    effects
        .subscribe(&group(
            1,
            vec![
                value(12, vec![Value::string("menu"), callback.clone()]),
                value(12, vec![Value::string("window_error"), callback.clone()]),
                value(3, vec![Value::string("watched"), callback.clone()]),
            ],
        ))
        .unwrap();
    assert!(effects.deadline().is_none());
    assert!(!root.path().join("denied").exists());
    assert!(
        effects
            .platform("menu", "file.open", &mut vm)
            .unwrap()
            .is_empty()
    );
    assert!(
        effects
            .subscribe(&value(12, vec![Value::string("INVALID"), callback]))
            .is_err()
    );
    effects
        .submit(&value(
            17,
            vec![Value::string("menu.set"), Value::string("items")],
        ))
        .unwrap();
    assert!(effects.take_window().is_none());
    assert!(
        next(&mut effects, &mut vm)
            .text()
            .unwrap()
            .contains("menu permission")
    );

    effects.set_permissions(&["menu".into()]);
    assert_eq!(
        effects.platform("menu", "file.open", &mut vm).unwrap()[0]
            .text()
            .unwrap(),
        "file.open"
    );
    effects
        .submit(&value(
            17,
            vec![Value::string("menu.set"), Value::string("items")],
        ))
        .unwrap();
    assert_eq!(
        effects.take_window(),
        Some(("menu.set".into(), "items".into()))
    );
}

#[test]
fn replacement_never_runs_a_canceled_sql_callback_or_mutation() {
    let (mut vm, callback) = runtime();
    let root = tempfile::tempdir().unwrap();
    let mut old = Effects::at("db", root.path()).unwrap();
    old.set_permissions(&["database".into()]);
    old.submit(&database_request(
        22,
        "CREATE TABLE notes(id)",
        vec![],
        &callback,
    ))
    .unwrap();
    ok(&next(&mut old, &mut vm));
    let storage = old.actions.backend.storage.clone();
    let blocked = storage.claim().unwrap();
    old.submit(&named(
        "insert",
        database_request(22, "INSERT INTO notes VALUES(1)", vec![], &callback),
    ))
    .unwrap();
    let mut replacement = old.replacement("db").unwrap();
    drop(old);
    drop(blocked);
    let result = database_page(
        &mut replacement,
        &mut vm,
        &callback,
        "SELECT * FROM notes",
        0,
        1,
    );
    assert!(ok(&result).field(1).unwrap().list().unwrap().is_empty());
}

#[test]
fn full_effect_queue_still_accepts_none_cancellation_and_replacement() {
    let (mut vm, _) = runtime();
    let mut effects = Effects::new("full-queue").unwrap();
    for index in 0..MAX_EFFECTS {
        effects
            .submit(&named(&format!("task-{index}"), after(60_000, "obsolete")))
            .unwrap();
    }
    assert!(effects.submit(&send("over capacity")).is_err());
    effects.submit(&value(0, vec![])).unwrap();
    effects
        .submit(&named("task-0", send("replacement")))
        .unwrap();
    assert_eq!(next(&mut effects, &mut vm).text().unwrap(), "replacement");
    effects
        .submit(&named("task-0", after(60_000, "obsolete")))
        .unwrap();
    effects
        .submit(&group(1, vec![cancel("task-0"), send("released")]))
        .unwrap();
    assert_eq!(next(&mut effects, &mut vm).text().unwrap(), "released");
}

#[test]
fn canceled_window_command_does_not_deliver_a_queued_permission_error() {
    let (mut vm, callback) = runtime();
    let mut effects = Effects::new("cancel-window").unwrap();
    effects
        .subscribe(&value(12, vec![Value::string("window_error"), callback]))
        .unwrap();
    let denied = value(17, vec![Value::string("menu.set"), Value::string("items")]);
    effects
        .submit(&group(
            1,
            vec![named("menu", denied.clone()), cancel("menu")],
        ))
        .unwrap();
    assert!(effects.poll(&mut vm).unwrap().is_none());
    effects.submit(&denied).unwrap();
    assert!(
        next(&mut effects, &mut vm)
            .text()
            .unwrap()
            .contains("menu permission")
    );
}

#[test]
fn denied_reads_never_charge_their_worker_reply_budgets() {
    let (mut vm, callback) = runtime();
    let mut effects = Effects::new("denied-reads").unwrap();
    effects.set_permissions(&[]);
    let read = value(12, vec![Value::string("sandbox.txt"), callback]);
    effects.submit(&group(1, vec![read; 5])).unwrap();
    for _ in 0..5 {
        assert_eq!(error(&next(&mut effects, &mut vm)), 2);
    }
    assert!(!effects.pending_io());
}

#[test]
fn startup_admission_failure_leaves_no_commands_or_disk_work_queued() {
    let (_, callback) = runtime();
    let mut effects = Effects::new("startup-budget").unwrap();
    let read = value(12, vec![Value::string("sandbox.txt"), callback]);
    let window = value(
        17,
        vec![Value::string("title"), Value::string("before validation")],
    );
    let mut staged = vec![effects.prepare(&window).unwrap()];
    for _ in 0..5 {
        staged.push(effects.prepare(&read).unwrap());
    }
    assert!(effects.submit_startup(staged).is_err());
    assert!(effects.take_window().is_none());
    assert!(!effects.pending_io());
}

#[test]
fn exclusive_file_is_recovered_after_publication_without_cleanup() {
    let (mut vm, callback) = runtime();
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("app/files");
    std::fs::create_dir_all(&folder).unwrap();
    let staged = folder.join(storage::exclusive_name("notes.txt"));
    std::fs::write(&staged, "complete before the interruption").unwrap();
    std::fs::hard_link(&staged, folder.join("notes.txt")).unwrap();

    let mut effects = Effects::at("app", root.path()).unwrap();
    let listed = effect_reply(
        &mut effects,
        &mut vm,
        &callback,
        18,
        vec![Value::string("")],
    );
    assert_eq!(
        ok(&listed).list().unwrap()[0]
            .field(0)
            .unwrap()
            .text()
            .unwrap(),
        "notes.txt"
    );
    assert!(!staged.exists());
    let read = effect_reply(
        &mut effects,
        &mut vm,
        &callback,
        12,
        vec![Value::string("notes.txt")],
    );
    assert_eq!(
        ok(&read).text().unwrap(),
        "complete before the interruption"
    );
}

#[test]
#[cfg(unix)]
fn host_records_and_images_resolve_only_their_own_capability_directories() {
    let root = tempfile::tempdir().unwrap();
    let external = root.path().join("outside");
    let namespace = root.path().join("app");
    let files = namespace.join("files");
    std::fs::create_dir_all(&external).unwrap();
    std::fs::create_dir_all(&files).unwrap();
    std::fs::write(external.join("geometry.json"), b"outside").unwrap();
    std::fs::write(files.join("image.png"), b"image bytes").unwrap();
    std::os::unix::fs::symlink(&external, files.join("link")).unwrap();
    let effects = Effects::at("app", root.path()).unwrap();
    let storage = effects.storage();
    assert_eq!(storage.read_host_state("geometry.json", 64).unwrap(), None);
    assert!(storage.read_image("link/geometry.json", 64).is_err());
    assert!(storage.read_image("image.png", 2).is_err());
    assert_eq!(storage.read_image("image.png", 64).unwrap(), b"image bytes");

    std::os::unix::fs::symlink(&external, namespace.join(".window-state")).unwrap();
    assert!(storage.read_host_state("geometry.json", 64).is_err());
    assert!(
        storage
            .write_host_state("geometry.json", b"attempt")
            .is_err()
    );
    assert_eq!(
        std::fs::read(external.join("geometry.json")).unwrap(),
        b"outside"
    );
    std::fs::remove_file(namespace.join(".window-state")).unwrap();

    storage
        .write_host_state("geometry.json", b"inside")
        .unwrap();
    assert_eq!(
        storage
            .read_host_state("geometry.json", 64)
            .unwrap()
            .unwrap(),
        b"inside"
    );
    assert!(
        storage
            .read_image("../.window-state/geometry.json", 64)
            .is_err()
    );
}
