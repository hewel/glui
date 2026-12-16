use crate::time::Duration;
use std::io::Read;

use glui_bytecode::abi::StreamFormat;

use super::http;
use super::stream::{MAX_EVENT, StreamItem, StreamTx};
use super::workers::{Cancellation, Error, Outcome, Request, disconnected};

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Resume {
    pub(super) id: String,
    pub(super) ms: i64,
}

impl Resume {
    pub(super) fn normalized(&self) -> Self {
        Self {
            id: self.id.clone(),
            ms: self.ms.clamp(250, 60_000),
        }
    }

    pub(super) fn delay(&self) -> Duration {
        Duration::from_millis(self.ms as u64)
    }
}

#[derive(Default)]
struct Parser {
    line: Vec<u8>,
    started: bool,
    cr: bool,
    data: Option<String>,
    event: String,
    pending_id: Option<String>,
    resume: Resume,
}

fn too_large() -> Error {
    Error::InvalidRequest("SSE line or event exceeds 256 KiB".into())
}

fn invalid_utf8() -> Error {
    Error::Network("invalid UTF-8 response".into())
}

impl Parser {
    // Keep bytes until a complete line: neither a digit nor a UTF-8 code point
    // can contain CR or LF. EOF deliberately never flushes the last block.
    fn feed(
        &mut self,
        chunk: &[u8],
        mut emit: impl FnMut(StreamItem) -> Outcome<()>,
    ) -> Outcome<()> {
        for &byte in chunk {
            if std::mem::take(&mut self.cr) && byte == b'\n' {
                continue;
            }
            if !matches!(byte, b'\r' | b'\n') {
                if self.line.len() == MAX_EVENT {
                    return Err(too_large());
                }
                self.line.push(byte);
                continue;
            }
            self.cr = byte == b'\r';
            let mut line = std::str::from_utf8(&self.line).map_err(|_| invalid_utf8())?;
            if !self.started {
                self.started = true;
                line = line.strip_prefix('\u{feff}').unwrap_or(line);
            }
            if line.is_empty() {
                // Commit the cursor even for an id-only block, but never for a
                // partial event lost when the connection breaks.
                if let Some(id) = self.pending_id.take() {
                    self.resume.id = id;
                }
                if let Some(data) = self.data.take() {
                    let event = if self.event.is_empty() {
                        "message".into()
                    } else {
                        std::mem::take(&mut self.event)
                    };
                    if self.resume.id.len() + event.len() + data.len() > MAX_EVENT {
                        return Err(too_large());
                    }
                    emit(StreamItem::Event {
                        id: self.resume.id.clone(),
                        event,
                        data,
                    })?;
                }
                self.event.clear();
            } else {
                let (field, value) = line.split_once(':').map_or((line, ""), |(name, value)| {
                    (name, value.strip_prefix(' ').unwrap_or(value))
                });
                match field {
                    "data" => {
                        let separator = self.data.is_some();
                        let data = self.data.get_or_insert_with(String::new);
                        if data.len() + usize::from(separator) + value.len() > MAX_EVENT {
                            return Err(too_large());
                        }
                        if separator {
                            data.push('\n');
                        }
                        data.push_str(value);
                    }
                    "event" => value.clone_into(&mut self.event),
                    "id" if !value.contains('\0') => self.pending_id = Some(value.into()),
                    "retry" if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) => {
                        self.resume.ms = value.parse::<i64>().unwrap_or(60_000).clamp(250, 60_000);
                    }
                    _ => (), // Includes heartbeat comments and unknown fields.
                }
                if self.data.as_ref().map_or(0, String::len)
                    + self.event.len()
                    + self.pending_id.as_ref().unwrap_or(&self.resume.id).len()
                    > MAX_EVENT
                {
                    return Err(too_large());
                }
            }
            self.line.clear();
        }
        Ok(())
    }
}

pub(super) fn receive(
    agent: &ureq::Agent,
    tx: &StreamTx,
    token: &Cancellation,
    request: Request,
    format: StreamFormat,
    resume: Option<Resume>,
) -> Outcome<()> {
    let persistent = resume.is_some();
    let mut parser = Parser {
        resume: resume.unwrap_or_default(),
        ..Parser::default()
    };
    let idle = if persistent {
        Duration::from_secs(60)
    } else {
        request.timeout
    };
    let result = http::send_request(agent, request, http::Timeout::Stream(idle), Some(token))
        .and_then(|(response, _, _)| {
            let status = response.status().as_u16();
            if persistent && status != 200 {
                return Err(Error::InvalidRequest(format!(
                    "EventSource stopped: HTTP {status}"
                )));
            }
            if persistent
                && !response
                    .body()
                    .mime_type()
                    .is_some_and(|mime| mime.eq_ignore_ascii_case("text/event-stream"))
            {
                return Err(Error::InvalidRequest("expected text/event-stream".into()));
            }
            tx.send(StreamItem::Connected(
                status,
                http::headers(response.headers()),
            ))?;
            let mut reader = response.into_body().into_reader();
            let mut bytes = [0; 16 * 1024];
            let mut carry = 0;
            loop {
                if token.cancelled() {
                    return Err(disconnected());
                }
                let count = reader
                    .read(&mut bytes[carry..])
                    .map_err(|e| http::network_error(e.into()))?;
                if count == 0 {
                    return if carry == 0 {
                        Ok(())
                    } else {
                        Err(invalid_utf8())
                    };
                }
                let end = carry + count;
                match format {
                    StreamFormat::Sse => parser.feed(&bytes[..end], |item| tx.send(item))?,
                    StreamFormat::Text => {
                        let text = match std::str::from_utf8(&bytes[..end]) {
                            Ok(text) => text,
                            Err(e) if e.error_len().is_none() => {
                                std::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap()
                            }
                            Err(_) => return Err(invalid_utf8()),
                        };
                        let len = text.len();
                        if len != 0 {
                            tx.send(StreamItem::Text(text.into()))?;
                        }
                        carry = end - len;
                        bytes.copy_within(len..end, 0);
                    }
                }
            }
        });
    if !persistent || token.cancelled() {
        return result;
    }
    let error = match result {
        Ok(()) => Error::Network("event stream closed".into()),
        Err(error @ (Error::Network(_) | Error::Timeout)) => error,
        Err(error) => return Err(error),
    };
    tx.send(StreamItem::Reconnect(parser.resume, error))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_byte_boundary_and_incomplete_eof() {
        let mut p = Parser::default();
        let mut events = Vec::new();
        for byte in "\u{feff}id: α\r\n: keepalive\rretry: 10\nevent: custom\rdata:  雪\r\ndata:β\n\nid: bad\0id\nevent:\ndata\r\rid: lost\ndata: partial\n".bytes() {
            p.feed(&[byte], |item| {
                let StreamItem::Event { id, event, data } = item else { panic!() };
                events.push((id, event, data));
                Ok(())
            }).unwrap();
        }
        assert_eq!(
            events,
            [
                ("α".into(), "custom".into(), " 雪\nβ".into()),
                ("α".into(), "message".into(), "".into())
            ]
        );
        assert_eq!(p.resume.id, "α");
        assert_eq!(p.resume.ms, 250);
        p.feed(
            b"retry: 999999999999999999999999\nretry: +400\n",
            |_| unreachable!(),
        )
        .unwrap();
        assert_eq!(p.resume.ms, 60_000);
    }

    #[test]
    fn bounds_lines_and_accumulated_data_and_rejects_invalid_encoding() {
        for input in [
            "x".repeat(MAX_EVENT + 1),
            format!("data:{}\n", "x".repeat(MAX_EVENT / 2)).repeat(2),
        ] {
            assert!(matches!(
                Parser::default().feed(input.as_bytes(), |_| unreachable!()),
                Err(Error::InvalidRequest(_))
            ));
        }
        assert!(matches!(
            Parser::default().feed(b"data:\xff\n", |_| unreachable!()),
            Err(Error::Network(_))
        ));
    }
}
