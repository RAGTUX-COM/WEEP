//! Query plans and statements with values (step 18), the same checks for
//! every engine: each is run on its real one by `drivers.rs`, `postgres.rs`
//! and `mysql.rs`.
#![allow(dead_code)]

use weep_db::plan::{Form, Node, Plan};
use weep_db::{
    Ask, Driver, Error, Options, Outcome, Session, TransactionState, Transactions, Value,
};

/// A session on the same database each time.
pub type Open<'a> = &'a dyn Fn(&Options) -> Session;

fn run(session: &mut Session, sql: &str) {
    session
        .run(sql, 10)
        .unwrap_or_else(|e| panic!("{sql}: {e}"));
}

fn one(session: &mut Session, sql: &str) -> String {
    match session.run(sql, 10) {
        Ok(Outcome::Rows(rows)) => rows.rows[0][0].to_string(),
        other => panic!("{sql}: {other:?}"),
    }
}

fn plan(session: &mut Session, sql: &str, form: Form) -> Result<Plan, Error> {
    let ask = Ask {
        explain: Some(form),
        ..Ask::of(sql)
    };
    match session.ask(&ask, 10, None)? {
        Outcome::Plan(plan) => Ok(*plan),
        other => panic!("{sql}: {other:?}"),
    }
}

fn all(nodes: &[Node]) -> Vec<&Node> {
    nodes
        .iter()
        .flat_map(|node| [vec![node], all(&node.children)].concat())
        .collect()
}

const COUNT: &str = "select count(*) from pl_orders";
const JOIN: &str = "select c.name, count(*) from pl_customers c \
                    join pl_orders o on o.customer_id = c.id \
                    where o.total > 5 group by c.name order by 2 desc";
const WRITES: [&str; 4] = [
    "delete from pl_orders where id > 1",
    "update pl_orders set total = 0",
    "insert into pl_orders values (9, 1, 9)",
    "insert into pl_orders select id + 100, customer_id, total from pl_orders",
];

pub fn plans(open: Open, driver: &Driver) {
    let mut session = open(&Options::default());
    for sql in [
        "create table pl_customers (id int primary key, name varchar(40))",
        "create table pl_orders (id int primary key, customer_id int, total int)",
        "insert into pl_customers values (1, 'Ann'), (2, 'Bob')",
        "insert into pl_orders values (1, 1, 10), (2, 1, 3), (3, 2, 7), (4, 2, 8)",
    ] {
        run(&mut session, sql);
    }

    // The plan of a query, and of each write, which does not run.
    let read = plan(&mut session, JOIN, Form::Plan).unwrap();
    let nodes = all(&read.roots);
    assert!(nodes.len() > 2, "{driver:?} {:#?}", read.roots);
    assert!(
        nodes.iter().any(|n| n
            .object
            .as_deref()
            .is_some_and(|o| o.contains("pl_orders") || o == "o")),
        "{driver:?} {:#?}",
        read.roots
    );
    assert!(!read.ran && !read.raw.is_empty());
    assert!(nodes
        .iter()
        .all(|n| n.actual_rows.is_none() && n.time.is_none()));
    let estimates = nodes.iter().any(|n| n.estimated_rows.is_some());
    assert_eq!(estimates, *driver != Driver::Sqlite, "{driver:?}");
    for sql in WRITES {
        let write = plan(&mut session, sql, Form::Plan).unwrap();
        assert!(!write.ran && !write.undone, "{driver:?} {sql}");
        // SQLite has nothing to say of an `INSERT ... VALUES`.
        let none = *driver == Driver::Sqlite && sql.contains("values");
        assert_eq!(write.raw.is_empty(), none, "{driver:?} {sql}");
    }
    assert_eq!(one(&mut session, COUNT), "4");
    // The trailing `;` and a comment do not matter.
    plan(&mut session, "select 1; -- done", Form::Plan).unwrap();

    // An error is placed in the statement as written.
    let wrong = "select nope from pl_orders";
    let error = plan(&mut session, wrong, Form::Plan).unwrap_err();
    if matches!(driver, Driver::Postgresql) {
        assert_eq!(error.position, Some(7), "{error:?}");
    }

    if *driver == Driver::Sqlite {
        let refused = plan(&mut session, JOIN, Form::Analyze).unwrap_err();
        assert!(refused.message.contains("SQLite has no EXPLAIN"));
        assert_eq!(one(&mut session, COUNT), "4");
        return;
    }

    let writes_run = matches!(driver, Driver::Postgresql | Driver::Duckdb);
    let read = plan(&mut session, JOIN, Form::Analyze).unwrap();
    let nodes = all(&read.roots);
    assert!(read.ran && !read.undone, "{driver:?}");
    assert!(nodes.iter().any(|n| n.actual_rows.is_some()), "{read:#?}");
    assert!(nodes.iter().any(|n| n.time.is_some()), "{read:#?}");
    assert_eq!(session.transaction(), TransactionState::Idle);

    // A write: rolled back, or refused before anything is sent.
    let check = |session: &mut Session| {
        for sql in WRITES {
            let write = plan(session, sql, Form::Analyze);
            match (writes_run, write) {
                (true, Ok(write)) => assert!(write.ran && write.undone, "{driver:?} {sql}"),
                (false, Err(e)) => assert!(e.message.contains("it would run"), "{e}"),
                (_, other) => panic!("{driver:?} {sql}: {other:?}"),
            }
        }
    };
    check(&mut session);
    assert_eq!(session.transaction(), TransactionState::Idle);
    assert_eq!(one(&mut session, COUNT), "4");
    assert_eq!(one(&mut session, "select sum(total) from pl_orders"), "28");
    // A failing one leaves no transaction behind.
    plan(&mut session, wrong, Form::Analyze).unwrap_err();
    assert_eq!(session.transaction(), TransactionState::Idle);

    // A query that writes through a function is refused by the database.
    match driver {
        Driver::Postgresql => {
            run(
                &mut session,
                "create function pl_write() returns int language sql \
                 as 'delete from pl_orders returning 1'",
            );
            let refused = plan(&mut session, "select pl_write()", Form::Analyze).unwrap_err();
            assert!(refused.message.contains("read-only"), "{refused}");
        }
        Driver::Duckdb => {
            run(&mut session, "create sequence pl_ids");
            let sql = "select nextval('pl_ids')";
            let refused = plan(&mut session, sql, Form::Analyze).unwrap_err();
            assert!(refused.message.contains("read-only"), "{refused}");
            assert_eq!(one(&mut session, sql), "1");
        }
        Driver::Mariadb => {
            // Of an engine a rollback does nothing for.
            run(
                &mut session,
                "create table pl_kept (id int) engine = myisam",
            );
            run(&mut session, "insert into pl_kept values (1)");
            run(
                &mut session,
                "create function pl_write() returns int modifies sql data \
                 begin delete from pl_kept; return 1; end",
            );
            let refused = plan(&mut session, "select pl_write()", Form::Analyze).unwrap_err();
            assert!(refused.message.contains("READ ONLY"), "{refused}");
            assert_eq!(one(&mut session, "select count(*) from pl_kept"), "1");
        }
        _ => {}
    }
    assert_eq!(one(&mut session, COUNT), "4");
    drop(session);

    open_transaction(open, driver, &check);

    // A read-only connection stays one: reads are analyzed, writes are not.
    let mut session = open(&Options {
        read_only: true,
        ..Options::default()
    });
    plan(&mut session, JOIN, Form::Analyze).unwrap();
    for sql in WRITES {
        assert!(
            plan(&mut session, sql, Form::Analyze).is_err(),
            "{driver:?}"
        );
    }
    assert_eq!(one(&mut session, COUNT), "4");
}

/// Inside the user's transaction: only PostgreSQL analyzes there, and what
/// the user changed before stays theirs to commit or roll back.
fn open_transaction(open: Open, driver: &Driver, check: &dyn Fn(&mut Session)) {
    let mut session = open(&Options {
        transactions: Transactions::Manual,
        ..Options::default()
    });
    run(&mut session, "delete from pl_orders where id = 4");
    assert_eq!(session.transaction(), TransactionState::Open);
    // A plan is no end to it, nor a failed one.
    plan(&mut session, JOIN, Form::Plan).unwrap();
    if *driver == Driver::Postgresql {
        plan(&mut session, "select nope from pl_orders", Form::Plan).unwrap_err();
        assert_eq!(session.transaction(), TransactionState::Open);
        plan(&mut session, JOIN, Form::Analyze).unwrap();
        check(&mut session);
        let refused = plan(&mut session, "select pl_write()", Form::Analyze).unwrap_err();
        assert!(refused.message.contains("read-only"), "{refused}");
        // The transaction still writes.
        run(&mut session, "delete from pl_orders where id = 3");
        assert_eq!(one(&mut session, COUNT), "2");
    } else {
        let refused = plan(&mut session, JOIN, Form::Analyze).unwrap_err();
        assert!(refused.message.contains("one is open"), "{refused}");
        assert_eq!(one(&mut session, COUNT), "3");
    }
    assert_eq!(session.transaction(), TransactionState::Open);
    session.rollback().unwrap();
    assert_eq!(one(&mut session, COUNT), "4");
}

/// Values given to a statement's parameters, of each kind, through a kept
/// result as the console runs it, a plan and an error.
pub fn values(open: Open, driver: &Driver) {
    let mut session = open(&Options::default());
    let postgres = *driver == Driver::Postgresql;
    let mysql = matches!(driver, Driver::Mysql | Driver::Mariadb);
    for sql in [
        "create table pv (id int primary key, name varchar(60), price decimal(10,2), day date)",
        "insert into pv values (1, 'it''s \\ \"x\"', 12.50, '2026-01-02'), \
         (2, 'b', 3, '2026-02-03'), (3, null, null, null)",
    ] {
        // MySQL's backslash is an escape in a plain literal.
        let sql = if mysql {
            sql.replace('\\', "\\\\")
        } else {
            sql.to_string()
        };
        run(&mut session, &sql);
    }
    let mut ask = |sql: &str, typed: &[&str]| -> Result<Vec<Vec<String>>, Error> {
        let ask = Ask {
            values: typed.iter().map(|t| weep_db::params::parse(t)).collect(),
            ..Ask::of(sql)
        };
        assert_eq!(
            weep_db::params::find(sql, driver).len(),
            typed.len(),
            "{sql}"
        );
        match session.ask(&ask, 10, Some(7))? {
            Outcome::Rows(rows) => Ok(rows
                .rows
                .iter()
                .map(|row| row.iter().map(Value::to_string).collect())
                .collect()),
            Outcome::Changed(count) => Ok(vec![vec![count.to_string()]]),
            other => panic!("{sql}: {other:?}"),
        }
    };
    // One marker of each dialect's.
    let mark = |n: usize| match driver {
        Driver::Postgresql => format!("${n}"),
        _ => "?".to_string(),
    };
    let ids = |rows: Vec<Vec<String>>| -> Vec<String> {
        rows.into_iter().map(|row| row[0].clone()).collect()
    };
    let by = |column: &str| format!("select id from pv where {column} = {} order by id", mark(1));
    assert_eq!(ids(ask(&by("id"), &["2"]).unwrap()), ["2"]);
    assert_eq!(ids(ask(&by("name"), &["it's \\ \"x\""]).unwrap()), ["1"]);
    assert_eq!(ids(ask(&by("name"), &["'b'"]).unwrap()), ["2"]);
    assert_eq!(ids(ask(&by("price"), &["12.50"]).unwrap()), ["1"]);
    assert_eq!(ids(ask(&by("day"), &["2026-02-03"]).unwrap()), ["2"]);
    // Text that would be SQL is a text; `NULL` equals nothing.
    let bad = "b' or '1'='1";
    assert!(ask(&by("name"), &[bad]).unwrap().is_empty());
    assert!(ask(&by("name"), &["null"]).unwrap().is_empty());
    // Two, a write among them, and a name used twice.
    let sql = format!("update pv set name = {} where id = {}", mark(1), mark(2));
    assert_eq!(ids(ask(&sql, &["'42'", "3"]).unwrap()), ["1"]);
    assert_eq!(ids(ask(&by("name"), &["'42'"]).unwrap()), ["3"]);
    let named = match driver {
        Driver::Duckdb => "select id from pv where id = $a or id = $a + 1 order by id",
        _ => "select id from pv where id = :a or id = :a + 1 order by id",
    };
    assert_eq!(ids(ask(named, &["1"]).unwrap()), ["1", "2"]);
    // With a minus, which would open a comment beside another.
    let sql = format!("select 1-{}", mark(1));
    assert_eq!(ids(ask(&sql, &["-5"]).unwrap()), ["6"]);
    if postgres {
        // Beside a cast, and an error after a value longer than its marker.
        assert_eq!(ids(ask("select :a::int + 1", &["'41'"]).unwrap()), ["42"]);
        let sql = "select $1::text, nope from pv";
        let error = ask(sql, &["a long value here"]).unwrap_err();
        assert_eq!(error.position, sql.find("nope"));
    }
    // A plan takes them too.
    let ask = Ask {
        sql: by("id"),
        values: vec![Value::Int(2)],
        explain: Some(Form::Plan),
    };
    assert!(matches!(session.ask(&ask, 10, None), Ok(Outcome::Plan(_))));
    if *driver != Driver::Sqlite {
        let ask = Ask {
            explain: Some(Form::Analyze),
            ..ask
        };
        assert!(matches!(session.ask(&ask, 10, None), Ok(Outcome::Plan(_))));
    }
}
