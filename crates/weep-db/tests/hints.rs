//! The inlay hints (`weep_db::hints`) against the real engines: each hint
//! names the column the engine itself gives or fills. SQLite is compiled in,
//! DuckDB with the `duckdb` feature.

mod common;

use weep_db::hints::{self, Kind, Kinds, Side};
use weep_db::{Credentials, Driver, Options, Outcome, Session, Target, Value};

fn drivers() -> Vec<Driver> {
    let mut drivers = vec![Driver::Sqlite];
    if common::duckdb() {
        drivers.push(Driver::Duckdb);
    }
    drivers
}

fn session(driver: &Driver) -> Session {
    let mut session = Session::open(
        driver,
        &Target::Memory,
        &Options::default(),
        &Credentials::default(),
    )
    .unwrap();
    for sql in [
        "create table customers (id integer primary key, name text not null, email varchar(80))",
        "create table orders (id integer primary key, customer_id integer, total decimal(10,2))",
        "create view big_orders as select id, total as amount from orders where total > 50",
        "create table totals (net integer, gross integer generated always as (net * 2))",
        "insert into customers values (1, 'Ann', 'ann@example.com'), (2, 'Bob', null)",
        "insert into orders values (10, 1, 12.50), (11, 1, 3), (12, 2, 99.99)",
    ] {
        session.run(sql, 500).unwrap();
    }
    session
}

/// The column names a query gives.
fn columns(session: &mut Session, sql: &str) -> Vec<String> {
    match session.run(sql, 500).unwrap() {
        Outcome::Rows(rows) => rows.columns.iter().map(|c| c.name.clone()).collect(),
        other => panic!("{sql}: {other:?}"),
    }
}

fn one(session: &mut Session, sql: &str) -> String {
    match session.run(sql, 500).unwrap() {
        Outcome::Rows(rows) => match &rows.rows[0][0] {
            Value::Null => "NULL".into(),
            v => v.to_string(),
        },
        other => panic!("{sql}: {other:?}"),
    }
}

#[test]
fn a_star_names_the_columns_the_engine_gives() {
    for driver in drivers() {
        let mut s = session(&driver);
        let catalog = s.introspect(&[]).unwrap();
        for sql in [
            "select * from customers",
            "select * from big_orders",
            "select o.* from orders o join customers c on c.id = o.customer_id",
            "with b as (select id, total as amount from orders) select * from b",
            "select * from (select c.*, 1 as one from customers c) x",
            "select * from customers, orders",
        ] {
            let found = hints::hints(sql, &driver, Some(&catalog), Kinds::ALL);
            // The outermost `*` is the first.
            let star = found
                .iter()
                .find(|h| h.kind == Kind::Star)
                .unwrap_or_else(|| panic!("{driver:?} {sql}: no hint"));
            assert_eq!(star.side, Side::Previous);
            let given = columns(&mut s, sql);
            // `select o.* ...` gives only `o`'s; the others the whole row.
            assert_eq!(star.label, given.join(", "), "{driver:?} {sql}");
        }
    }
}

#[test]
fn insert_values_go_into_the_columns_hinted() {
    for driver in drivers() {
        let mut s = session(&driver);
        let catalog = s.introspect(&[]).unwrap();
        let sql = "insert into customers values (3, 'Cy', 'cy@example.com')";
        let labels: Vec<String> = hints::hints(sql, &driver, Some(&catalog), Kinds::ALL)
            .into_iter()
            .map(|h| h.label)
            .collect();
        assert_eq!(labels, ["id:", "name:", "email:"], "{driver:?}");
        s.run(sql, 500).unwrap();
        assert_eq!(one(&mut s, "select name from customers where id = 3"), "Cy");
        assert_eq!(
            one(&mut s, "select email from customers where id = 3"),
            "cy@example.com"
        );
        // A generated column: none, whatever the engine counts.
        assert!(
            hints::hints(
                "insert into totals values (1)",
                &driver,
                Some(&catalog),
                Kinds::ALL
            )
            .is_empty(),
            "{driver:?}"
        );
    }
}

#[test]
fn a_set_operation_s_columns_are_the_first_branch_s() {
    for driver in drivers() {
        let mut s = session(&driver);
        let catalog = s.introspect(&[]).unwrap();
        let sql = "select id, name as who from customers union all select id, email from customers";
        let labels: Vec<String> = hints::hints(sql, &driver, Some(&catalog), Kinds::ALL)
            .into_iter()
            .map(|h| h.label)
            .collect();
        assert_eq!(labels, ["who:"], "{driver:?}");
        assert_eq!(columns(&mut s, sql), ["id", "who"], "{driver:?}");
    }
}

#[test]
fn a_join_s_cardinality_from_the_engine_s_own_keys() {
    for driver in drivers() {
        let mut s = Session::open(
            &driver,
            &Target::Memory,
            &Options::default(),
            &Credentials::default(),
        )
        .unwrap();
        common::join_cardinalities(&mut s, &driver);
    }
}
