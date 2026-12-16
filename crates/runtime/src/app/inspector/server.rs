#[cfg(unix)]
use super::unix as local;
#[cfg(windows)]
use super::windows as local;
use super::{COMMANDS, Command, InspectorConfig, MAX_CLIENTS, MAX_RESPONSE_BYTES, Reply, Request};
use crate::time::{Duration, Instant};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Read, Write},
    path::PathBuf,
    sync::{Arc, mpsc},
    thread,
};

const MAX_REQUEST_BYTES: usize = 16 * 1024;
const AUTH_TIMEOUT: Duration = Duration::from_secs(5);
const IDLE: Duration = Duration::from_secs(30);
const WRITE_TIMEOUT: Duration = Duration::from_secs(3);

pub(super) enum Interest {
    Read,
    Write,
    Pending,
}

pub(super) struct InspectorServer {
    stop: mpsc::Sender<()>,
    waker: local::Waker,
    worker: Option<thread::JoinHandle<()>>,
    _token: Cleanup,
}

pub(super) struct Cleanup(pub PathBuf);
impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

impl Drop for InspectorServer {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        self.wake();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl InspectorServer {
    pub(super) fn wake(&self) {
        self.waker.wake();
    }

    pub(super) fn start(
        config: InspectorConfig,
        tx: mpsc::SyncSender<Request>,
        wake: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        if config.endpoint.as_os_str().is_empty() || config.token_file.as_os_str().is_empty() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut random = [0; 32];
        local::random(&mut random)?;
        let mut token = [0; 64];
        for (pair, b) in token.chunks_exact_mut(2).zip(random) {
            const HEX: &[u8] = b"0123456789abcdef";
            pair[0] = HEX[usize::from(b >> 4)];
            pair[1] = HEX[usize::from(b & 15)];
        }
        let mut listener = local::Listener::bind(config.endpoint)?;
        let mut file = local::private_file(&config.token_file)?;
        let cleanup = Cleanup(config.token_file);
        file.write_all(&token)?;
        drop(file);
        let (stop, shutdown) = mpsc::channel();
        let (waker, mut waiter) = local::waker()?;
        let worker = thread::Builder::new()
            .name("glui-inspector".into())
            .spawn(move || {
                let mut clients = Vec::<Client>::new();
                // All handles are nonblocking. One bounded read/write per client per
                // pass, including during authentication, backpressure and long waits.
                while shutdown.try_recv().is_err() {
                    clients.retain_mut(|client| {
                        if client.step(&token, &tx, &wake).unwrap_or(false) {
                            return true;
                        }
                        if client.pending.is_some() {
                            client.connected.take();
                            wake();
                        }
                        false
                    });
                    for _ in 0..=MAX_CLIENTS {
                        let Ok(Some(mut stream)) = listener.accept() else {
                            break;
                        };
                        if clients.len() == MAX_CLIENTS {
                            send_busy(&mut stream);
                        } else {
                            clients.push(Client::new(stream));
                        }
                    }
                    let deadline = clients.iter().map(|c| c.deadline).min();
                    let streams = clients.iter().map(|c| (&c.stream, c.interest()));
                    if waiter.wait(&listener, streams, deadline).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            stop,
            waker,
            worker: Some(worker),
            _token: cleanup,
        })
    }
}

fn send_busy(stream: &mut local::Stream) {
    let frame = response(&Value::Null, Err("busy"));
    let mut remaining = frame.as_slice();
    let deadline = Instant::now() + Duration::from_millis(10);
    while !remaining.is_empty() && Instant::now() < deadline {
        match stream.write(remaining) {
            Ok(0) => break,
            Ok(n) => remaining = &remaining[n..],
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(1));
            }
            Err(_) => break,
        }
    }
}

struct Client {
    stream: local::Stream,
    connected: Option<Arc<()>>,
    authenticated: bool,
    input: Vec<u8>,
    pending: Option<mpsc::Receiver<Reply>>,
    id: Value,
    output: Vec<u8>,
    written: usize,
    deadline: Instant,
    closing: bool,
}

impl Client {
    fn new(stream: local::Stream) -> Self {
        Self {
            stream,
            connected: Some(Arc::new(())),
            authenticated: false,
            input: Vec::new(),
            pending: None,
            id: Value::Null,
            output: Vec::new(),
            written: 0,
            deadline: Instant::now() + AUTH_TIMEOUT,
            closing: false,
        }
    }

    fn interest(&self) -> Interest {
        if self.pending.is_some() {
            Interest::Pending
        } else if !self.output.is_empty() {
            Interest::Write
        } else {
            Interest::Read
        }
    }

    fn respond(&mut self, reply: Reply) {
        self.output = response(&self.id, reply);
        self.written = 0;
        self.deadline = Instant::now() + WRITE_TIMEOUT;
    }

    fn step(
        &mut self,
        token: &[u8; 64],
        tx: &mpsc::SyncSender<Request>,
        wake: &impl Fn(),
    ) -> io::Result<bool> {
        if Instant::now() >= self.deadline {
            return Ok(false);
        }
        if let Some(rx) = &self.pending {
            if !local::connected(&self.stream) {
                return Ok(false);
            }
            match rx.try_recv() {
                Ok(result) => {
                    self.pending = None;
                    self.respond(result);
                }
                Err(mpsc::TryRecvError::Empty) => return Ok(true),
                Err(_) => return Ok(false),
            }
        }
        if self.written < self.output.len() {
            match self.stream.write(&self.output[self.written..]) {
                Ok(0) => return Ok(false),
                Ok(n) => self.written += n,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(true),
                Err(e) => return Err(e),
            }
            if self.written < self.output.len() {
                return Ok(true);
            }
            if self.closing {
                return Ok(false);
            }
            self.output = Vec::new();
            self.written = 0;
            self.deadline = Instant::now() + IDLE;
            // A pipelined frame may already be buffered, with no new read event.
        }
        if !self.input.contains(&b'\n') {
            let mut buf = [0; 8192];
            let room = (MAX_REQUEST_BYTES + 1 - self.input.len()).min(buf.len());
            match self.stream.read(&mut buf[..room]) {
                Ok(0) => return Ok(false),
                Ok(n) => self.input.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(true),
                Err(e) => return Err(e),
            }
        }
        let Some(end) = self.input.iter().position(|b| *b == b'\n') else {
            if self.input.len() > MAX_REQUEST_BYTES {
                self.id = Value::Null;
                self.closing = true;
                self.respond(Err("request_too_large"));
            }
            return Ok(true);
        };
        self.id = Value::Null;
        let parsed = serde_json::from_slice(&self.input[..end])
            .map_err(|_| "parse_error")
            .and_then(|request| self.parse(request, token));
        self.input.drain(..=end);
        let command = match parsed {
            Ok(command) => command,
            Err(code) => {
                self.closing = !self.authenticated;
                self.respond(Err(code));
                return Ok(true);
            }
        };
        let (reply, rx) = mpsc::sync_channel(1);
        self.deadline = Instant::now() + IDLE;
        let query = Request {
            command,
            received: Instant::now(),
            connected: Arc::downgrade(self.connected.as_ref().unwrap()),
            reply,
        };
        if tx.try_send(query).is_err() {
            self.respond(Err("busy"));
        } else {
            self.pending = Some(rx);
            wake();
        }
        Ok(true)
    }

    fn parse(&mut self, mut request: Value, token: &[u8; 64]) -> Result<Command, &'static str> {
        let fields = request.as_object_mut().ok_or("invalid_request")?;
        self.id = fields
            .remove("id")
            .filter(|id| id.is_string() || id.is_i64() || id.is_u64())
            .ok_or("invalid_request")?;
        let method = fields
            .get("method")
            .and_then(Value::as_str)
            .ok_or("invalid_request")?;
        let params = fields
            .get("params")
            .and_then(Value::as_object)
            .ok_or("invalid_request")?;
        if fields.len() != 2 {
            return Err("invalid_request");
        }
        if method == "hello" {
            if params.keys().any(|k| k != "protocol" && k != "token") {
                return Err("invalid_params");
            }
            if params.get("protocol").and_then(Value::as_u64) != Some(1) {
                return Err("unsupported_protocol");
            }
            let supplied = params
                .get("token")
                .and_then(Value::as_str)
                .ok_or("unauthorized")?
                .as_bytes();
            if supplied.len() != token.len() {
                return Err("unauthorized");
            }
            let mut difference = 0;
            for (a, b) in supplied.iter().zip(token) {
                difference |= std::hint::black_box(a ^ b);
            }
            if difference != 0 {
                return Err("unauthorized");
            }
            self.authenticated = true;
            return Ok(Command::Hello {});
        }
        if !self.authenticated {
            return Err("unauthorized");
        }
        if !COMMANDS.contains(&method) {
            return Err("method_not_found");
        }
        if params
            .get("cursor")
            .is_some_and(|cursor| !cursor.is_string())
        {
            return Err("invalid_params");
        }
        serde_json::from_value(request).map_err(|_| "invalid_params")
    }
}

fn response(id: &Value, reply: Reply) -> Vec<u8> {
    let mut bytes = Vec::new();
    if let Ok(result) = &reply {
        #[derive(serde::Serialize)]
        struct Success<'a> {
            id: &'a Value,
            ok: bool,
            result: &'a Value,
        }
        if serde_json::to_writer(
            Bounded(&mut bytes),
            &Success {
                id,
                ok: true,
                result,
            },
        )
        .is_ok()
        {
            bytes.push(b'\n');
            return bytes;
        }
    }
    let code = reply.err().unwrap_or("response_too_large");
    bytes.clear();
    serde_json::to_writer(
        &mut bytes,
        &json!({"id":id,"ok":false,"error":{"code":code,"message":code.replace('_'," ")}}),
    )
    .unwrap();
    bytes.push(b'\n');
    bytes
}

struct Bounded<'a>(&'a mut Vec<u8>);
impl Write for Bounded<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.0.len() + buf.len() >= MAX_RESPONSE_BYTES {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.0.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
