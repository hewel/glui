use super::backend::SqlValue;
use anyhow::{Context, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use glui_bytecode::abi::{self, Error as ErrorTag, SqlValue as SqlTag};
use glui_vm::{Value, Vm};

use super::backend::{Error, HostReply, Outcome};

pub enum Delivery {
    Message(Value),
    Response(Value, Result<Value>),
    Invoke(Value, Value),
}

impl Delivery {
    pub fn response(then: Value, result: Outcome<HostReply>) -> Self {
        Self::Response(then, result_value(result))
    }

    pub fn deliver(self, vm: &mut Vm) -> Result<Value> {
        match self {
            Self::Message(message) => Ok(message),
            Self::Invoke(then, data) => vm
                .apply(&then, &[&data])
                .context("running subscription callback"),
            Self::Response(then, result) => vm
                .apply(&then, &[&result?])
                .context("running effect callback"),
        }
    }
}

fn result_value(result: Outcome<HostReply>) -> Result<Value> {
    let reply = match result {
        Ok(HostReply::Unit) => Value::variant(abi::NIL, vec![])?,
        Ok(HostReply::Text(text)) => Value::string(text),
        Ok(HostReply::Bytes(bytes)) => Value::bit_array(bytes),
        Ok(HostReply::Count(count)) => Value::Int(count),
        Ok(HostReply::Files(entries)) => Value::sequence(
            entries
                .into_iter()
                .map(|entry| {
                    Value::variant(
                        abi::FileEntry::FileEntry as u16,
                        vec![
                            Value::string(entry.name),
                            Value::Bool(entry.is_directory),
                            Value::Int(i64::try_from(entry.size).unwrap_or(i64::MAX)),
                        ],
                    )
                })
                .collect::<Result<_>>()?,
        )?,
        Ok(HostReply::Rows(rows)) => sql_rows(rows)?,
        Ok(HostReply::Page(page)) => Value::variant(
            abi::Page::Page as u16,
            vec![
                Value::sequence(page.columns.into_iter().map(Value::string).collect())?,
                sql_rows(page.rows)?,
                Value::Bool(page.has_more),
            ],
        )?,
        Ok(HostReply::Http(reply)) => {
            let headers = header_value(reply.headers)?;
            Value::variant(
                abi::Response::Response as u16,
                vec![
                    Value::Int(i64::from(reply.status)),
                    headers,
                    Value::string(reply.body),
                ],
            )?
        }
        Err(error) => return Value::variant(abi::ERROR_RESULT, vec![error_value(error)?]),
    };
    Value::variant(abi::OK, vec![reply])
}

pub(super) fn host_value(event: super::HostEvent) -> Result<Value> {
    use super::HostEvent::*;
    use abi::HostEvent as H;
    let (tag, fields) = match event {
        Ready => (H::Ready, vec![]),
        Data(bytes) => (H::Data, vec![Value::bit_array(bytes)]),
        Gap(n) => (
            H::Gap,
            vec![Value::Int(i64::try_from(n).unwrap_or(i64::MAX))],
        ),
        End => (H::End, vec![]),
        Failed(error) => (H::Failed, vec![error_value(error)?]),
    };
    Value::variant(tag as u16, fields)
}

fn header_value(headers: Vec<(String, String)>) -> Result<Value> {
    Value::sequence(
        headers
            .into_iter()
            .map(|(name, value)| {
                Value::variant(abi::TUPLE, vec![Value::string(name), Value::string(value)])
            })
            .collect::<Result<_>>()?,
    )
}

fn error_value(error: Error) -> Result<Value> {
    let (tag, detail) = match error {
        Error::NotFound => (ErrorTag::NotFound, None),
        Error::InvalidPath => (ErrorTag::InvalidPath, None),
        Error::PermissionDenied => (ErrorTag::PermissionDenied, None),
        Error::Timeout => (ErrorTag::Timeout, None),
        Error::Network(message) => (ErrorTag::Network, Some(message)),
        Error::Io(message) => (ErrorTag::Io, Some(message)),
        Error::Clipboard(message) => (ErrorTag::Clipboard, Some(message)),
        Error::InvalidRequest(message) => (ErrorTag::InvalidRequest, Some(message)),
        Error::AlreadyExists => (ErrorTag::AlreadyExists, None),
        Error::Database(message) => (ErrorTag::Database, Some(message)),
        Error::Platform(message) => (ErrorTag::Platform, Some(message)),
    };
    Value::variant(tag as u16, detail.into_iter().map(Value::string).collect())
}

pub fn transfer_value(item: super::backend::StreamEvent) -> Result<Value> {
    use super::backend::StreamEvent::*;
    use abi::TransferEvent::*;
    let (tag, fields) = match item {
        Progress { transferred, total } => (
            TransferProgress,
            vec![
                Value::Int(transferred as i64),
                Value::Int(total.map_or(-1, |n| n as i64)),
            ],
        ),
        Transferred(status, headers, bytes) => (
            TransferCompleted,
            vec![
                Value::Int(status.into()),
                header_value(headers)?,
                Value::Int(bytes as i64),
            ],
        ),
        Terminal(Err(error)) => (TransferFailed, vec![error_value(error)?]),
        _ => unreachable!("unexpected file transfer event"),
    };
    Value::variant(tag as u16, fields)
}

pub fn stream_value(item: super::backend::StreamEvent, persistent: bool) -> Result<Value> {
    use super::backend::StreamEvent::*;
    use abi::{SseEvent as S, StreamEvent as F};
    let (tag, fields) = match item {
        Connected(status, headers) => (
            if persistent {
                S::SseConnected as u16
            } else {
                F::StreamConnected as u16
            },
            vec![Value::Int(status.into()), header_value(headers)?],
        ),
        Event { id, event, data } => (
            if persistent {
                S::SseMessage as u16
            } else {
                F::ServerEvent as u16
            },
            vec![Value::string(id), Value::string(event), Value::string(data)],
        ),
        Text(text) => (F::StreamText as u16, vec![Value::string(text)]),
        Reconnect(resume, error) => (
            S::SseReconnecting as u16,
            vec![Value::Int(resume.ms), error_value(error)?],
        ),
        Terminal(Ok(())) => (F::StreamCompleted as u16, vec![]),
        Terminal(Err(error)) => (
            if persistent {
                S::SseStopped as u16
            } else {
                F::StreamFailed as u16
            },
            vec![error_value(error)?],
        ),
        Progress { .. } | Transferred(..) => unreachable!("unexpected file transfer event"),
    };
    Value::variant(tag, fields)
}

fn sql_rows(rows: Vec<Vec<SqlValue>>) -> Result<Value> {
    Value::sequence(
        rows.into_iter()
            .map(|row| {
                Value::sequence(
                    row.into_iter()
                        .map(|cell| {
                            let (tag, value) = match cell {
                                SqlValue::Null => (SqlTag::SqlNull, None),
                                SqlValue::Integer(value) => {
                                    (SqlTag::SqlInt, Some(Value::Int(value)))
                                }
                                SqlValue::Real(value) => {
                                    (SqlTag::SqlFloat, Some(Value::Float(value)))
                                }
                                SqlValue::Text(value) => {
                                    (SqlTag::SqlText, Some(Value::string(value)))
                                }
                                SqlValue::Blob(value) => {
                                    (SqlTag::SqlBlob, Some(Value::string(STANDARD.encode(value))))
                                }
                            };
                            Value::variant(tag as u16, value.into_iter().collect())
                        })
                        .collect::<Result<_>>()?,
                )
            })
            .collect::<Result<_>>()?,
    )
}
