//! Open DDL against the real engines (the revisit's step 9): SQLite always,
//! DuckDB with its feature; PostgreSQL's is in `postgres.rs`. Each
//! definition is run again in a fresh database, which must then hold the
//! same catalog: the text makes the object again.

mod common;

use weep_db::ddl::{Kind, Object};
use weep_db::{Credentials, Driver, Options, Session, Target};

fn open(driver: &Driver) -> Session {
    Session::open(
        driver,
        &Target::Memory,
        &Options::default(),
        &Credentials::default(),
    )
    .unwrap()
}

/// Each statement of `sql` in turn.
fn run(session: &mut Session, sql: &str) {
    let driver = Driver::Sqlite;
    for statement in weep_db::script::split(sql, &driver) {
        let text = statement.text(sql);
        if !text.trim().is_empty() {
            session
                .run(text, 500)
                .unwrap_or_else(|e| panic!("{text}: {e}"));
        }
    }
}

fn object(kind: Kind, database: Option<&str>, name: &str, table: Option<&str>) -> Object {
    Object {
        kind,
        database: database.map(str::to_string),
        schema: "main".to_string(),
        name: name.to_string(),
        table: table.map(str::to_string),
        arguments: None,
    }
}

#[test]
fn sqlite_gives_each_statement_as_written() {
    let driver = Driver::Sqlite;
    let mut a = open(&driver);
    for sql in [
        "CREATE TABLE customers (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE)",
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, customer_id INTEGER REFERENCES customers(id) \
         ON DELETE CASCADE, total REAL DEFAULT 0 CHECK (total >= 0))",
        "CREATE INDEX orders_by_customer ON orders (customer_id, total DESC)",
        "CREATE TABLE log (at TEXT, what TEXT)",
        "CREATE TRIGGER orders_log AFTER INSERT ON orders BEGIN \
         INSERT INTO log VALUES (datetime('now'), 'order ' || NEW.id); END",
        "CREATE VIEW big AS SELECT * FROM orders WHERE total > 100",
    ] {
        run(&mut a, sql);
    }
    let table = a.ddl(&object(Kind::Table, None, "orders", None)).unwrap();
    assert!(
        table.starts_with("CREATE TABLE orders (id INTEGER PRIMARY KEY"),
        "{table}"
    );
    // Its index and trigger after it, each a statement of its own.
    assert!(
        table.contains(";\n\nCREATE INDEX orders_by_customer"),
        "{table}"
    );
    assert!(table.contains(";\n\nCREATE TRIGGER orders_log"), "{table}");
    assert!(table.ends_with("END;\n"), "{table}");
    let index = a
        .ddl(&object(
            Kind::Index,
            None,
            "orders_by_customer",
            Some("orders"),
        ))
        .unwrap();
    assert_eq!(
        index,
        "CREATE INDEX orders_by_customer ON orders (customer_id, total DESC);\n"
    );
    let view = a.ddl(&object(Kind::View, None, "big", None)).unwrap();
    assert_eq!(
        view,
        "CREATE VIEW big AS SELECT * FROM orders WHERE total > 100;\n"
    );
    let trigger = a
        .ddl(&object(Kind::Trigger, None, "orders_log", Some("orders")))
        .unwrap();
    assert!(
        trigger.starts_with("CREATE TRIGGER orders_log"),
        "{trigger}"
    );

    // What SQLite made for a constraint has no statement of its own.
    let auto = a
        .ddl(&object(
            Kind::Index,
            None,
            "sqlite_autoindex_customers_1",
            Some("customers"),
        ))
        .unwrap_err();
    assert!(auto.message.contains("for a constraint"), "{auto}");
    let gone = a
        .ddl(&object(Kind::Table, None, "nothing", None))
        .unwrap_err();
    assert!(gone.message.contains("any more"), "{gone}");

    // The definitions make the same catalog again.
    let mut b = open(&driver);
    for name in ["customers", "log", "orders"] {
        let sql = a.ddl(&object(Kind::Table, None, name, None)).unwrap();
        run(&mut b, &sql);
    }
    run(&mut b, &view);
    assert_eq!(a.introspect(&[]).unwrap(), b.introspect(&[]).unwrap());
}

#[test]
fn a_ddl_read_goes_through_the_worker() {
    use std::time::Duration;
    use weep_db::{Auth, Event, Open, Worker};
    let mut worker = Worker::spawn(
        Open {
            driver: Driver::Sqlite,
            target: Target::Memory,
            options: Options::default(),
            auth: Auth::None,
            password: None,
            ssh_secret: None,
            home: None,
        },
        || {},
    );
    let wait = |worker: &mut Worker| worker.wait(Duration::from_secs(10)).expect("an event");
    assert!(matches!(wait(&mut worker), Event::Opened(Ok(_))));
    worker.run("CREATE TABLE t (a INTEGER)", 10);
    let asked = worker.ddl(object(Kind::Table, None, "t", None));
    loop {
        match wait(&mut worker) {
            Event::Ddl { id, result, .. } => {
                assert_eq!(id, asked);
                assert_eq!(result.unwrap(), "CREATE TABLE t (a INTEGER);\n");
                break;
            }
            Event::Ran { result, .. } => {
                result.unwrap();
            }
            _ => {}
        }
    }
}

#[test]
fn duckdb_prints_each_statement_and_puts_a_macro_together() {
    if !common::duckdb() {
        return;
    }
    let driver = Driver::Duckdb;
    let mut a = open(&driver);
    for sql in [
        "CREATE SEQUENCE order_ids START 100 INCREMENT BY 2",
        "CREATE TABLE customers (id INTEGER PRIMARY KEY, name VARCHAR NOT NULL)",
        "CREATE TABLE orders (id INTEGER DEFAULT nextval('order_ids') PRIMARY KEY, \
         customer_id INTEGER REFERENCES customers(id), total DECIMAL(10,2) CHECK (total >= 0))",
        "CREATE INDEX orders_by_customer ON orders (customer_id)",
        "CREATE VIEW big AS SELECT * FROM orders WHERE total > 100",
        "CREATE MACRO add_one(x) AS x + 1",
        "CREATE MACRO orders_of(c) AS TABLE SELECT * FROM orders WHERE customer_id = c",
    ] {
        run(&mut a, sql);
    }
    let memory = Some("memory");
    let table = a.ddl(&object(Kind::Table, memory, "orders", None)).unwrap();
    assert!(table.starts_with("CREATE TABLE orders("), "{table}");
    assert!(
        table.contains(";\n\nCREATE INDEX orders_by_customer"),
        "{table}"
    );
    let sequence = a
        .ddl(&object(Kind::Sequence, memory, "order_ids", None))
        .unwrap();
    assert!(
        sequence.starts_with("CREATE SEQUENCE order_ids"),
        "{sequence}"
    );
    let add_one = a
        .ddl(&object(Kind::Routine, memory, "add_one", None))
        .unwrap();
    assert!(
        add_one.starts_with("CREATE MACRO memory.main.add_one(x) AS "),
        "{add_one}"
    );
    let orders_of = a
        .ddl(&object(Kind::Routine, memory, "orders_of", None))
        .unwrap();
    assert!(
        orders_of.starts_with("CREATE MACRO memory.main.orders_of(c) AS TABLE "),
        "{orders_of}"
    );
    let view = a.ddl(&object(Kind::View, memory, "big", None)).unwrap();
    assert!(view.starts_with("CREATE VIEW big AS"), "{view}");
    assert!(a
        .ddl(&object(Kind::Trigger, memory, "t", Some("orders")))
        .is_err());

    // The definitions make the same catalog again.
    let mut b = open(&driver);
    run(&mut b, &sequence);
    for name in ["customers", "orders"] {
        let sql = a.ddl(&object(Kind::Table, memory, name, None)).unwrap();
        run(&mut b, &sql);
    }
    run(&mut b, &view);
    run(&mut b, &add_one);
    run(&mut b, &orders_of);
    assert_eq!(
        b.run("SELECT add_one(41)", 1).unwrap(),
        a.run("SELECT add_one(41)", 1).unwrap()
    );
    let (ca, cb) = (a.introspect(&[]).unwrap(), b.introspect(&[]).unwrap());
    let user = |c: &weep_db::Catalog| {
        c.schemas
            .iter()
            .filter(|s| !s.system)
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(user(&ca), user(&cb));
}
