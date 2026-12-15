//! The thin C-API wrapper over SQLite
//! that keeps the on-disk contract.
//!
//! It calls `sqlite3_open`/`sqlite3_exec` directly and keeps the
//! same two operations and the same error text: `sqlite open failed` for a
//! failed open, `sqlite: <errmsg>` for a failed statement. Values come back as
//! text, exactly like `sqlite3_column_text` would render them.
//!
//! The file bytes a fresh database has are part of the recording
//! (`trap-110-export`/`trap-111-audit`/`trap-251-audit` compare them), so the
//! open flags match `sqlite3_open`'s: read-write, create, no URI handling.

use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};

const OPEN_FLAGS: OpenFlags =
    OpenFlags::SQLITE_OPEN_READ_WRITE.union(OpenFlags::SQLITE_OPEN_CREATE);

/// `Database`: an open handle, or `None` after `close`.
pub struct Database {
    connection: Option<Connection>,
}

fn sqlite_message(error: &rusqlite::Error) -> String {
    match error {
        rusqlite::Error::SqliteFailure(_, Some(message)) => message.clone(),
        other => other.to_string(),
    }
}

/// `openDatabase`: `sqlite3_open` only, no pragmas, no schema.
pub fn open_database(path: &str) -> Result<Database, String> {
    match Connection::open_with_flags(path, OPEN_FLAGS) {
        Ok(connection) => Ok(Database {
            connection: Some(connection),
        }),
        Err(_) => Err("sqlite open failed".to_string()),
    }
}

/// `sqliteRealText`: `sqlite3_column_text`'s rendering of a REAL value.
fn sqlite_real_text(number: f64) -> Vec<u8> {
    if number.is_finite() && number.fract() == 0.0 && number.abs() < 1e15 {
        return format!("{number:.1}").into_bytes();
    }
    format!("{number}").into_bytes()
}

fn value_bytes(value: ValueRef<'_>) -> Vec<u8> {
    match value {
        ValueRef::Null => Vec::new(),
        ValueRef::Integer(number) => number.to_string().into_bytes(),
        ValueRef::Real(number) => sqlite_real_text(number),
        ValueRef::Text(text) => text.to_vec(),
        ValueRef::Blob(bytes) => bytes.to_vec(),
    }
}

/// `quoteSql`: single quotes doubled, wrapped in single quotes.
pub fn quote_sql(value: &[u8]) -> Vec<u8> {
    let mut quoted = Vec::with_capacity(value.len() + 2);
    quoted.push(b'\'');
    for byte in value {
        quoted.push(*byte);
        if *byte == b'\'' {
            quoted.push(b'\'');
        }
    }
    quoted.push(b'\'');
    quoted
}

/// `quoteSql` over a string, for the literals that are already text.
pub fn quote_sql_text(value: &str) -> String {
    String::from_utf8_lossy(&quote_sql(value.as_bytes())).into_owned()
}

impl Database {
    fn connection(&self) -> Result<&Connection, String> {
        self.connection
            .as_ref()
            .ok_or_else(|| "sqlite: database is closed".to_string())
    }

    /// `close`: the return code is ignored.
    pub fn close(&mut self) {
        if let Some(connection) = self.connection.take() {
            let _ = connection.close();
        }
    }

    /// `exec`: one or many statements, no rows.
    pub fn exec(&self, sql: &str) -> Result<(), String> {
        self.connection()?
            .execute_batch(sql)
            .map_err(|error| format!("sqlite: {}", sqlite_message(&error)))
    }

    /// `query`: the rows as text, `NULL` as `""`.
    pub fn query(&self, sql: &str) -> Result<Vec<Vec<Vec<u8>>>, String> {
        let connection = self.connection()?;
        let mut statement = connection
            .prepare(sql)
            .map_err(|error| format!("sqlite: {}", sqlite_message(&error)))?;
        let column_count = statement.column_count();
        let mut rows = statement
            .query([])
            .map_err(|error| format!("sqlite: {}", sqlite_message(&error)))?;
        let mut collected = Vec::new();
        loop {
            match rows.next() {
                Ok(Some(row)) => {
                    let mut values = Vec::with_capacity(column_count);
                    for index in 0..column_count {
                        let value = row
                            .get_ref(index)
                            .map_err(|error| format!("sqlite: {}", sqlite_message(&error)))?;
                        values.push(value_bytes(value));
                    }
                    collected.push(values);
                }
                Ok(None) => return Ok(collected),
                Err(error) => return Err(format!("sqlite: {}", sqlite_message(&error))),
            }
        }
    }
}

/// SQL text is a `String` boundary; the SQLite C API takes UTF-8, and every
/// value stored through `quoteSql` comes from UTF-8 documents.
pub fn sql_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(test)]
#[path = "sqlite_tests.rs"]
mod tests;
