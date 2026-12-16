use crate::time::{Duration, Instant};
use std::sync::Arc;

use base64::{Engine, engine::general_purpose::STANDARD};
use glui_bytecode::abi::SqlValue as SqlTag;
use glui_vm::Value;
use rusqlite::config::DbConfig;
use rusqlite::fallible_iterator::FallibleIterator;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::limits::Limit;
use rusqlite::types::{Value as SqlValue, ValueRef};
use rusqlite::{Batch, Connection, MAIN_DB, params_from_iter};

use super::storage::{self, Storage};
use super::workers::{Cancellation, Error, Outcome, Reply, cancelled};

const MAX_BYTES: usize = 16 * 1024 * 1024;
pub(super) const MAX_SQL: usize = 64 * 1024;
const MAX_VALUE: usize = 128 * 1024;
const MAX_PARAMS: usize = 128;
pub(super) const MAX_RESULT_BYTES: usize = 2 * 1024 * 1024;
const MAX_ROWS: usize = 1024;
const MAX_OFFSET: usize = 100_000;

pub(super) enum Operation {
    Execute,
    Query,
    Page { offset: i64, limit: i64 },
}

pub(super) struct Command {
    pub(super) name: String,
    pub(super) sql: String,
    pub(super) params: Vec<SqlValue>,
    pub(super) operation: Operation,
}

#[derive(Debug)]
pub(super) struct Page {
    pub(super) columns: Vec<String>,
    pub(super) rows: Vec<Vec<SqlValue>>,
    pub(super) has_more: bool,
}

pub(super) fn params(
    value: &Value,
    charge_input: impl Fn(usize) -> Outcome<()>,
) -> Outcome<Vec<SqlValue>> {
    let list = value.list_iter().map_err(invalid)?;
    if list.len() > MAX_PARAMS {
        return Err(invalid("too many SQLite parameters"));
    }
    let mut budget = MAX_RESULT_BYTES;
    list.map(|value| {
        charge_input(std::mem::size_of::<SqlValue>())?;
        let (tag, fields) = super::variant(value).map_err(invalid)?;
        let tag = SqlTag::get(tag).ok_or_else(|| invalid("invalid SQL value"))?;
        match (tag, fields) {
            (SqlTag::SqlNull, []) => Ok(SqlValue::Null),
            (SqlTag::SqlInt, [value]) => Ok(SqlValue::Integer(value.int().map_err(invalid)?)),
            (SqlTag::SqlFloat, [value]) => {
                let number = value.float().map_err(invalid)?;
                if !number.is_finite() {
                    return Err(invalid("expected a finite SQLite float"));
                }
                Ok(SqlValue::Real(number))
            }
            (SqlTag::SqlText | SqlTag::SqlBlob, [value]) => {
                let text = parameter_text(value, &mut budget)?;
                charge_input(text.len())?;
                if tag == SqlTag::SqlText {
                    Ok(SqlValue::Text(text.to_owned()))
                } else {
                    Ok(SqlValue::Blob(STANDARD.decode(text).map_err(invalid)?))
                }
            }
            _ => Err(invalid("invalid native.SqlValue")),
        }
    })
    .collect()
}

fn parameter_text<'a>(value: &'a Value, budget: &mut usize) -> Outcome<&'a str> {
    let text = value.text().map_err(invalid)?;
    if text.len() > MAX_VALUE || text.len() > *budget {
        return Err(invalid("SQLite parameters exceed the size limit"));
    }
    *budget -= text.len();
    Ok(text)
}

pub(super) struct Snapshot {
    name: String,
    stamp: storage::DatabaseStamp,
    connection: Connection,
}

pub(super) type Cache = Option<Snapshot>;

pub(super) fn execute(
    storage: &Storage,
    cache: &mut Cache,
    command: Command,
    scope: Option<&Arc<Cancellation>>,
) -> Outcome<Reply> {
    let Command {
        name,
        sql,
        params,
        operation,
    } = command;
    if !storage::component(&name) {
        return Err(Error::InvalidPath);
    }
    if sql.is_empty() || sql.len() > MAX_SQL || sql.contains('\0') {
        return Err(invalid(
            "expected a nonempty SQLite statement within the size limit",
        ));
    }
    let (offset, limit) = match operation {
        Operation::Page { offset, limit } => {
            if !(0..=MAX_OFFSET as i64).contains(&offset) || !(1..=MAX_ROWS as i64).contains(&limit)
            {
                return Err(invalid("SQLite page offset or size is out of range"));
            }
            (offset as usize, limit as usize)
        }
        _ => (0, MAX_ROWS),
    };
    let is_write = matches!(operation, Operation::Execute);
    // Validate the current file even on hits. Never keep a read snapshot
    // alongside a writable copy under SQLite's process-wide heap limit.
    let cached = cache.take();
    let image = match storage.open_database(&name) {
        Ok(image) => Some(image),
        Err(Error::NotFound) => None,
        Err(err) => return Err(err),
    };
    let fresh;
    let conn = if !is_write && let Some((file, stamp)) = image {
        &cache
            .insert(match cached {
                Some(entry) if entry.name == name && entry.stamp == stamp => entry,
                other => {
                    drop(other);
                    Snapshot {
                        name: name.clone(),
                        connection: open(Some((file, stamp.size)), true)?,
                        stamp,
                    }
                }
            })
            .connection
    } else {
        drop(cached);
        fresh = open(image.map(|(file, stamp)| (file, stamp.size)), !is_write)?;
        &fresh
    };
    let deadline = Instant::now() + Duration::from_millis(750);
    let interrupt = scope.cloned();
    conn.progress_handler(
        500,
        Some(move || cancelled(interrupt.as_ref()) || Instant::now() >= deadline),
    )
    .map_err(db_error)?;
    let mut batch = Batch::new(conn, &sql);
    let mut stmt = batch
        .next()
        .map_err(db_error)?
        .ok_or_else(|| invalid("expected a SQLite statement"))?;
    if batch.next().map_err(db_error)?.is_some() {
        return Err(invalid(
            "only one SQLite statement is permitted per request",
        ));
    }
    let column_count = stmt.column_count();
    let readonly = stmt.readonly();
    if is_write {
        if readonly || column_count != 0 || stmt.is_explain() != 0 {
            return Err(invalid("db_execute requires a write without returned rows"));
        }
        let changed = stmt.execute(params_from_iter(&params)).map_err(db_error)?;
        drop(stmt);
        if cancelled(scope) || Instant::now() >= deadline {
            return Err(Error::Timeout);
        }
        // Preparing and executing app SQL is complete. The serializer itself
        // reads page_count internally; the app SQL authorizer would deny it.
        conn.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)
            .map_err(db_error)?;
        let image = conn.serialize(MAIN_DB).map_err(db_error)?;
        if image.len() > MAX_BYTES {
            return Err(Error::Database(
                "SQLite image exceeds the size limit".into(),
            ));
        }
        storage.write_database(&name, &image)?;
        return Ok(Reply::Count(changed as i64));
    }
    if !readonly || column_count == 0 {
        return Err(invalid("db_query and db_page require a read-only query"));
    }
    let paged = matches!(operation, Operation::Page { .. });
    let mut budget = MAX_RESULT_BYTES;
    let columns = if paged {
        stmt.column_names()
            .into_iter()
            .map(|name| {
                charge(&mut budget, name.len())?;
                Ok(name.to_owned())
            })
            .collect::<Outcome<_>>()?
    } else {
        Vec::new()
    };
    let mut cursor = stmt.query(params_from_iter(&params)).map_err(db_error)?;
    for _ in 0..offset {
        if cursor.next().map_err(db_error)?.is_none() {
            return Ok(Reply::Page(Page {
                columns,
                rows: Vec::new(),
                has_more: false,
            }));
        }
    }
    let mut rows = Vec::new();
    let mut has_more = false;
    while let Some(row) = cursor.next().map_err(db_error)? {
        if rows.len() == limit {
            if !paged {
                return Err(Error::Database(
                    "too many rows; use a smaller LIMIT or db_page".into(),
                ));
            }
            has_more = true;
            break;
        }
        let mut cells = Vec::with_capacity(column_count);
        for index in 0..column_count {
            let value = row.get_ref(index).map_err(db_error)?;
            charge(
                &mut budget,
                match value {
                    ValueRef::Text(text) => text.len(),
                    ValueRef::Blob(blob) => blob.len().div_ceil(3) * 4,
                    _ => 0,
                } + std::mem::size_of::<SqlValue>(),
            )?;
            cells.push(match value {
                ValueRef::Text(text) => SqlValue::Text(
                    std::str::from_utf8(text)
                        .map_err(|_| Error::Database("SQLite text is not valid UTF-8".into()))?
                        .to_owned(),
                ),
                ValueRef::Real(number) if !number.is_finite() => {
                    return Err(Error::Database("non-finite SQLite float".into()));
                }
                other => SqlValue::from(other),
            });
        }
        rows.push(cells);
    }
    if paged {
        Ok(Reply::Page(Page {
            columns,
            rows,
            has_more,
        }))
    } else {
        Ok(Reply::Rows(rows))
    }
}

// SQLite never receives an ambient path. Deserialize directly from the
// same capability-checked handle that supplied the stamp.
fn open(image: Option<(cap_std::fs::File, u64)>, readonly: bool) -> Outcome<Connection> {
    let mut conn = Connection::open_in_memory().map_err(db_error)?;
    conn.pragma_update(None, "hard_heap_limit", 64 * 1024 * 1024_i64)
        .map_err(db_error)?;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)
        .map_err(db_error)?;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)
        .map_err(db_error)?;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_FKEY, true)
        .map_err(db_error)?;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_ATTACH_WRITE, false)
        .map_err(db_error)?;
    if let Some((file, size)) = image {
        if size == 0 {
            return Err(Error::Database("empty SQLite image".into()));
        }
        if size > MAX_BYTES as u64 {
            return Err(Error::Io("file exceeds the size limit".into()));
        }
        conn.deserialize_read_exact(MAIN_DB, file, size as usize, readonly)
            .map_err(db_error)?;
    }
    conn.pragma_update(None, "temp_store", "MEMORY")
        .map_err(db_error)?;
    let page_size: i64 = conn
        .pragma_query_value(None, "page_size", |row| row.get(0))
        .map_err(db_error)?;
    if !(512..=65_536).contains(&page_size) {
        return Err(Error::Database("invalid SQLite page size".into()));
    }
    conn.pragma_update(None, "max_page_count", MAX_BYTES as i64 / page_size)
        .map_err(db_error)?;
    for (limit, value) in [
        (Limit::SQLITE_LIMIT_ATTACHED, 0),
        (Limit::SQLITE_LIMIT_LENGTH, MAX_VALUE as i32),
        (Limit::SQLITE_LIMIT_SQL_LENGTH, MAX_SQL as i32),
        (Limit::SQLITE_LIMIT_VARIABLE_NUMBER, MAX_PARAMS as i32),
        (Limit::SQLITE_LIMIT_COLUMN, 128),
        (Limit::SQLITE_LIMIT_EXPR_DEPTH, 100),
        (Limit::SQLITE_LIMIT_TRIGGER_DEPTH, 16),
        (Limit::SQLITE_LIMIT_WORKER_THREADS, 0),
    ] {
        conn.set_limit(limit, value).map_err(db_error)?;
    }
    conn.authorizer(Some(authorize)).map_err(db_error)?;
    Ok(conn)
}

fn charge(budget: &mut usize, bytes: usize) -> Outcome<()> {
    *budget = budget
        .checked_sub(bytes)
        .ok_or_else(|| Error::Database("SQLite result exceeds the size limit".into()))?;
    Ok(())
}

fn authorize(context: AuthContext<'_>) -> Authorization {
    use AuthAction::*;
    if context.database_name.is_some_and(|name| name != "main") {
        return Authorization::Deny;
    }
    let allowed = match context.action {
        // No ATTACH, DETACH, VACUUM (which invokes ATTACH), transaction control,
        // extension loading, writable PRAGMAs, or external virtual tables.
        Select
        | Read { .. }
        | Recursive
        | CreateTable { .. }
        | CreateIndex { .. }
        | CreateView { .. }
        | CreateTrigger { .. }
        | DropTable { .. }
        | DropIndex { .. }
        | DropView { .. }
        | DropTrigger { .. }
        | Insert { .. }
        | Delete { .. }
        | Update { .. }
        | Reindex { .. } => true,
        AlterTable {
            database_name: "main",
            ..
        } => true,
        Pragma { pragma_name, .. } => [
            "table_info",
            "table_xinfo",
            "table_list",
            "index_list",
            "index_info",
            "index_xinfo",
            "foreign_key_list",
        ]
        .iter()
        .any(|allowed| pragma_name.eq_ignore_ascii_case(allowed)),
        Function { function_name } => ![
            "load_extension",
            "readfile",
            "writefile",
            "edit",
            "fts3_tokenizer",
        ]
        .iter()
        .any(|denied| function_name.eq_ignore_ascii_case(denied)),
        _ => false,
    };
    if allowed {
        Authorization::Allow
    } else {
        Authorization::Deny
    }
}

fn db_error(error: rusqlite::Error) -> Error {
    if error.sqlite_error_code() == Some(rusqlite::ErrorCode::OperationInterrupted) {
        Error::Timeout
    } else {
        Error::Database(error.to_string())
    }
}

fn invalid(error: impl std::fmt::Display) -> Error {
    Error::InvalidRequest(error.to_string())
}

#[test]
fn reads_share_one_snapshot_until_write_or_external_replacement() {
    let root = tempfile::tempdir().unwrap();
    let storage = Storage::at("test", Some(root.path().to_owned()));
    let _lease = storage.claim().unwrap();
    let mut cache = None;
    let run = |cache: &mut Cache, operation, sql: &str| {
        execute(
            &storage,
            cache,
            Command {
                name: "notes".into(),
                sql: sql.into(),
                params: vec![],
                operation,
            },
            None,
        )
        .unwrap()
    };
    let query = "SELECT value FROM notes";
    let read = |cache: &mut Cache| {
        let Reply::Rows(rows) = run(cache, Operation::Query, query) else {
            panic!()
        };
        rows
    };
    run(
        &mut cache,
        Operation::Execute,
        "CREATE TABLE notes AS SELECT 1 AS value",
    );
    assert_eq!(read(&mut cache), vec![vec![SqlValue::Integer(1)]]);
    // A connection-local limit distinguishes reuse from reopening identical bytes.
    let limit = Limit::SQLITE_LIMIT_COLUMN;
    cache
        .as_ref()
        .unwrap()
        .connection
        .set_limit(limit, 12)
        .unwrap();
    let Reply::Page(page) = run(
        &mut cache,
        Operation::Page {
            offset: 0,
            limit: 1,
        },
        query,
    ) else {
        panic!()
    };
    assert_eq!(page.rows, vec![vec![SqlValue::Integer(1)]]);
    assert_eq!(cache.as_ref().unwrap().connection.limit(limit).unwrap(), 12);
    run(&mut cache, Operation::Execute, "UPDATE notes SET value = 2");
    assert!(cache.is_none());
    assert_eq!(read(&mut cache), vec![vec![SqlValue::Integer(2)]]);

    let external = Connection::open_in_memory().unwrap();
    external
        .execute("CREATE TABLE notes AS SELECT 3 AS value", [])
        .unwrap();
    storage
        .write_database("notes", &external.serialize(MAIN_DB).unwrap())
        .unwrap();
    assert_eq!(read(&mut cache), vec![vec![SqlValue::Integer(3)]]);
}
