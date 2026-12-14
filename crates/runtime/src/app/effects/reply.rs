use anyhow::{Context, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use gleam_ui_vm::{Value, Vm};
use rusqlite::types::Value as SqlValue;

use super::workers::{Error, Outcome, Reply};

pub(in crate::app) enum Delivery {
    Message(Value),
    Response(Value, Result<Value>),
    Invoke(Value, Value),
}

impl Delivery {
    pub(super) fn response(then: Value, result: Outcome<Reply>) -> Self {
        Self::Response(then, result_value(result))
    }

    pub(super) fn deliver(self, vm: &mut Vm) -> Result<Value> {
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

fn result_value(result: Outcome<Reply>) -> Result<Value> {
    let reply = match result {
        Ok(Reply::Unit) => Value::variant(0, vec![])?,
        Ok(Reply::Text(text)) => Value::string(text),
        Ok(Reply::Count(count)) => Value::Int(count),
        Ok(Reply::Files(entries)) => Value::sequence(
            entries
                .into_iter()
                .map(|entry| {
                    Value::variant(
                        0,
                        vec![
                            Value::string(entry.name),
                            Value::Bool(entry.is_directory),
                            Value::Int(i64::try_from(entry.size).unwrap_or(i64::MAX)),
                        ],
                    )
                })
                .collect::<Result<_>>()?,
        )?,
        Ok(Reply::Rows(rows)) => sql_rows(rows)?,
        Ok(Reply::Page(page)) => Value::variant(
            0,
            vec![
                Value::sequence(page.columns.into_iter().map(Value::string).collect())?,
                sql_rows(page.rows)?,
                Value::Bool(page.has_more),
            ],
        )?,
        Ok(Reply::Http(reply)) => {
            let headers = reply
                .headers
                .into_iter()
                .map(|(name, value)| {
                    Value::variant(0, vec![Value::string(name), Value::string(value)])
                })
                .collect::<Result<_>>()?;
            Value::variant(
                0,
                vec![
                    Value::Int(i64::from(reply.status)),
                    Value::sequence(headers)?,
                    Value::string(reply.body),
                ],
            )?
        }
        Err(error) => {
            let (tag, detail) = match error {
                Error::NotFound => (0, None),
                Error::InvalidPath => (1, None),
                Error::PermissionDenied => (2, None),
                Error::Timeout => (3, None),
                Error::Network(message) => (4, Some(message)),
                Error::Io(message) => (5, Some(message)),
                Error::Clipboard(message) => (6, Some(message)),
                Error::InvalidRequest(message) => (7, Some(message)),
                Error::AlreadyExists => (8, None),
                Error::Database(message) => (9, Some(message)),
                Error::Platform(message) => (10, Some(message)),
            };
            let error = Value::variant(tag, detail.into_iter().map(Value::string).collect())?;
            return Value::variant(1, vec![error]);
        }
    };
    Value::variant(0, vec![reply])
}

fn sql_rows(rows: Vec<Vec<SqlValue>>) -> Result<Value> {
    Value::sequence(
        rows.into_iter()
            .map(|row| {
                Value::sequence(
                    row.into_iter()
                        .map(|cell| {
                            let (tag, value) = match cell {
                                SqlValue::Null => (0, None),
                                SqlValue::Integer(value) => (1, Some(Value::Int(value))),
                                SqlValue::Real(value) => (2, Some(Value::Float(value))),
                                SqlValue::Text(value) => (3, Some(Value::string(value))),
                                SqlValue::Blob(value) => {
                                    (4, Some(Value::string(STANDARD.encode(value))))
                                }
                            };
                            Value::variant(tag, value.into_iter().collect())
                        })
                        .collect::<Result<_>>()?,
                )
            })
            .collect::<Result<_>>()?,
    )
}
