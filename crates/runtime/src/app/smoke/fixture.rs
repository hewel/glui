//! Explicit opt-in local peer for transport tests. Never started by an app.
use crate::time::Duration;
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

pub(super) struct Server {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Server {
    pub(super) fn start() -> io::Result<Self> {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
        let addr = listener.local_addr()?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let worker = thread::spawn(move || {
            let mut stalled = Vec::new();
            for socket in listener.incoming().flatten() {
                if stopped.load(Ordering::Acquire) {
                    break;
                }
                // Keep a stalled request open until the client cancels or times out.
                if let Ok(Some(stream)) = serve(socket)
                    && stalled.len() < 4
                {
                    stalled.push(stream);
                }
            }
        });
        Ok(Self {
            addr,
            stop,
            worker: Some(worker),
        })
    }

    pub(super) fn origin(&self) -> String {
        format!("http://{}", self.addr)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = TcpStream::connect(self.addr);
        if let Some(thread) = self.worker.take() {
            let _ = thread.join();
        }
    }
}

fn serve(mut stream: TcpStream) -> io::Result<Option<TcpStream>> {
    stream.set_read_timeout(Some(Duration::from_secs(1)))?;
    let mut input = BufReader::new((&stream).take(16384));
    let mut line = String::new();
    input.read_line(&mut line)?;
    let mut len = 0usize;
    let (mut local, mut json) = (false, false);
    for header in (&mut input).lines() {
        let header = header?;
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            match name.to_ascii_lowercase().as_str() {
                "content-length" => len = value.trim().parse().unwrap_or_default(),
                "x-smoke" => local = value.trim() == "local",
                "content-type" => json = value.trim() == "application/json",
                _ => (),
            }
        }
    }
    let mut data = vec![0; len.min(4096)];
    input.read_exact(&mut data)?;
    let (status, kind, body) = match line.trim() {
        "GET /json HTTP/1.1" => ("200 OK", "application/json", r#"{"answer":42}"#),
        "POST /echo HTTP/1.1" if json && local && data == br#"{"count":2}"# => (
            "201 Created",
            "application/json",
            r#"{"sent":true,"trace":"local","token":"fixture-secret"}"#,
        ),
        "GET /slow HTTP/1.1" => return Ok(Some(stream)),
        _ => ("404 Not Found", "text/plain", "Not here"),
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    Ok(None)
}
