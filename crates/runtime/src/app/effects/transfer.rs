use crate::time::{Duration, Instant};
use std::io::{self, Read, Write};

use super::stream::{StreamItem, StreamTx};
use super::workers::{Cancellation, Error, Outcome, Request, disconnected};
use super::{Permissions, Storage, http};

const MAX_BYTES: u64 = 256 * 1024 * 1024;
const INTERVAL: Duration = Duration::from_millis(50);

pub(super) enum Transfer {
    Download(Request, String, bool),
    Upload(Request, String),
}

impl Transfer {
    pub(super) fn authorize(permissions: Permissions) -> Outcome<()> {
        if permissions.allows("network") && permissions.allows("filesystem") {
            Ok(())
        } else {
            Err(Error::PermissionDenied)
        }
    }

    pub(super) fn run(
        self,
        storage: &Storage,
        agent: &ureq::Agent,
        tx: &StreamTx,
        token: &Cancellation,
    ) -> Outcome<StreamItem> {
        if token.cancelled() {
            return Err(disconnected());
        }
        match self {
            Self::Download(request, path, replace) => {
                storage.check_download(&path)?;
                let timeout = http::Timeout::Stream(request.timeout);
                let (response, _, _) = http::send_request(agent, request, timeout, Some(token))?;
                let status = response.status().as_u16();
                if !response.status().is_success() {
                    return Err(Error::Network(format!("HTTP {status}")));
                }
                // ureq returns None for chunked and transparently decoded bodies.
                let total = response.body().content_length();
                let (parts, body) = response.into_parts();
                let mut reader = body.into_reader();
                let (staged, mut file) = storage.stage()?;
                let mut progress = Progress::new(tx, total);
                let mut buffer = [0; 32 * 1024];
                loop {
                    if token.cancelled() {
                        return Err(disconnected());
                    }
                    let count = reader
                        .read(&mut buffer)
                        .map_err(|err| http::network_error(err.into()))?;
                    if count == 0 {
                        break;
                    }
                    check_size(progress.bytes + count as u64)?;
                    file.write_all(&buffer[..count])?;
                    progress.advance(count, Instant::now())?;
                }
                if total.is_some_and(|length| length != progress.bytes) {
                    return Err(Error::Network("incomplete HTTP response".into()));
                }
                if token.cancelled() {
                    return Err(disconnected());
                }
                file.sync_all()?;
                drop(file);
                storage.publish(staged, &path, replace, token)?;
                Ok(StreamItem::Transferred(
                    status,
                    http::headers(&parts.headers),
                    progress.bytes,
                ))
            }
            Self::Upload(request, path) => {
                let (file, length) = storage.open_upload(&path)?;
                check_size(length)?;
                let mut reader = Upload {
                    file: file.take(length),
                    progress: Progress::new(tx, Some(length)),
                    token,
                };
                let response = http::send_upload(agent, request, token, &mut reader, length)?;
                if reader.progress.bytes != length {
                    return Err(Error::Io("incomplete file upload".into()));
                }
                // This lease is never recycled. Drop the response without buffering its body.
                Ok(StreamItem::Transferred(
                    response.status().as_u16(),
                    http::headers(response.headers()),
                    length,
                ))
            }
        }
    }
}

fn check_size(bytes: u64) -> Outcome<()> {
    if bytes > MAX_BYTES {
        Err(Error::Io("transfer exceeds 256 MiB".into()))
    } else {
        Ok(())
    }
}

struct Upload<'a> {
    file: io::Take<cap_std::fs::File>,
    progress: Progress<'a>,
    token: &'a Cancellation,
}

impl Read for Upload<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.token.cancelled() {
            return Err(io::ErrorKind::ConnectionAborted.into());
        }
        let count = self.file.read(buffer)?;
        if count > 0 {
            self.progress
                .advance(count, Instant::now())
                .map_err(|_| io::ErrorKind::ConnectionAborted)?;
        } else if self.file.limit() > 0 && !buffer.is_empty() {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(count)
    }
}

struct Progress<'a> {
    tx: &'a StreamTx,
    total: Option<u64>,
    bytes: u64,
    next: Instant,
}

impl<'a> Progress<'a> {
    fn new(tx: &'a StreamTx, total: Option<u64>) -> Self {
        Self {
            tx,
            total,
            bytes: 0,
            next: Instant::now(),
        }
    }

    fn advance(&mut self, count: usize, now: Instant) -> Outcome<()> {
        self.bytes += count as u64;
        if now >= self.next {
            self.next = now + INTERVAL;
            self.tx.send(StreamItem::Progress {
                transferred: self.bytes,
                total: self.total,
            })?;
        }
        Ok(())
    }
}

#[test]
fn progress_counts_suppressed_chunks_and_coalesces() {
    use super::{StreamBudget, Workers};
    let workers = Workers::new(Storage::at("progress", None));
    let (tx, rx) = workers.stream(None);
    let mut progress = Progress::new(&tx, None);
    let now = Instant::now();
    let poll = || rx.poll_next(&mut StreamBudget::default());
    progress.advance(3, now).unwrap();
    assert!(matches!(
        poll(),
        Some(StreamItem::Progress { transferred: 3, .. })
    ));
    progress
        .advance(5, now + Duration::from_millis(49))
        .unwrap();
    assert!(poll().is_none());
    progress
        .advance(7, now + Duration::from_millis(50))
        .unwrap();
    progress
        .advance(11, now + Duration::from_millis(100))
        .unwrap();
    assert!(matches!(
        poll(),
        Some(StreamItem::Progress {
            transferred: 26,
            ..
        })
    ));
    assert!(poll().is_none());
}
