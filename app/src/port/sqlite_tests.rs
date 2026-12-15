//! `sqlite.rs`: quoting, the exec/query surface and the text rendering of
//! values.

use super::*;
use crate::port::store_test_support::{drop_database, fresh_database, fresh_path};

#[test]
fn quote_sql_doubles_single_quotes() {
    assert_eq!(quote_sql(b""), b"''".to_vec());
    assert_eq!(quote_sql(b"plain"), b"'plain'".to_vec());
    assert_eq!(quote_sql(b"O'Brien"), b"'O''Brien'".to_vec());
    assert_eq!(quote_sql(b"''"), b"''''''".to_vec());
    assert_eq!(quote_sql_text("a'b"), "'a''b'");
}

#[test]
fn exec_and_query_round_trip_with_text_rendering() {
    let (mut database, path) = fresh_database("roundtrip");
    database
        .exec("CREATE TABLE t(a TEXT, b TEXT, c TEXT)")
        .expect("create");
    database
        .exec("INSERT INTO t(a, b, c) VALUES ('x', NULL, '')")
        .expect("insert");
    let rows = database.query("SELECT a, b, c FROM t").expect("select");
    // NULL comes back as "".
    assert_eq!(rows, vec![vec![b"x".to_vec(), Vec::new(), Vec::new()]]);
    let numbers = database
        .query("SELECT 200 + 1, 2.5, 4.0, count(*) FROM t")
        .expect("numbers");
    assert_eq!(
        numbers,
        vec![vec![
            b"201".to_vec(),
            b"2.5".to_vec(),
            b"4.0".to_vec(),
            b"1".to_vec()
        ]]
    );
    database.close();
    drop_database(&path);
}

#[test]
fn a_failed_statement_reports_the_sqlite_message() {
    let (mut database, path) = fresh_database("failure");
    let error = database
        .exec("SELECT * FROM missing")
        .expect_err("no such table");
    assert!(error.starts_with("sqlite: "), "{error}");
    assert!(error.contains("missing"), "{error}");
    let error = database
        .query("SELECT nope()")
        .expect_err("no such function");
    assert!(error.starts_with("sqlite: "), "{error}");
    database.close();
    drop_database(&path);
}

#[test]
fn a_closed_database_refuses_work() {
    let (mut database, path) = fresh_database("closed");
    database.close();
    assert_eq!(
        database.exec("SELECT 1"),
        Err("sqlite: database is closed".to_string())
    );
    assert_eq!(
        database.query("SELECT 1"),
        Err("sqlite: database is closed".to_string())
    );
    drop_database(&path);
}

#[test]
fn an_unopenable_path_is_sqlite_open_failed() {
    let path = fresh_path("missing-dir")
        .with_file_name("no-such-directory")
        .join("x.sqlite");
    let opened = open_database(&path.to_string_lossy());
    assert!(opened.is_err(), "an unopenable path must fail");
    assert_eq!(opened.err(), Some("sqlite open failed".to_string()));
}

#[test]
fn an_empty_query_returns_no_rows() {
    let (mut database, path) = fresh_database("empty");
    database.exec("CREATE TABLE t(a TEXT)").expect("create");
    assert!(database.query("SELECT a FROM t").expect("empty").is_empty());
    database.close();
    drop_database(&path);
}
