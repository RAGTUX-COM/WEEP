//! The MySQL and MariaDB session against a real server: a scratch one this
//! test makes in a temporary folder and stops at its end. MariaDB is used
//! where `mariadb-install-db` and `mariadbd` are on `PATH`, else MySQL where
//! `mysqld` is; without either the test is skipped. Build first, then run
//! the built test once inside each shell:
//!
//! ```text
//! cargo test -p weep-db --no-run
//! nix-shell -p mariadb --run 'target/debug/deps/mysql-<hash>'
//! nix-shell -p mysql84 --run 'target/debug/deps/mysql-<hash>'
//! ```

mod common;

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use weep_db::catalog::{RoutineKind, TableKind};
use weep_db::edit::{self, Changes, NewValue, Verb};
use weep_db::{
    Auth, Closed, Connection, Credentials, Driver, Ended, ErrorKind, Event, Isolation, Local, Open,
    Options, Origin, Outcome, ResultSet, ServerTarget, Session, Target, TransactionState,
    Transactions, Value, Worker,
};

const PASSWORD: &str = "s3cret pass'word";

struct Server {
    child: Child,
    port: u16,
    socket: PathBuf,
    mariadb: bool,
    _dir: tempfile::TempDir,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn on_path(program: &str) -> bool {
    let exe = format!("{program}{}", std::env::consts::EXE_SUFFIX);
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(&exe).is_file()))
}

fn start() -> Option<Server> {
    let mariadb = on_path("mariadb-install-db") && on_path("mariadbd");
    if !mariadb && !on_path("mysqld") {
        return None;
    }
    let holder = tempfile::tempdir().unwrap();
    let dir = holder.path().to_path_buf();
    let data = dir.join("data");
    // A temporary folder of its own: a server starting clears the `#sql`
    // files out of the one it is given, another running server's too.
    let tmp = data.with_extension("tmp");
    std::fs::create_dir_all(&tmp).unwrap();
    let made = if mariadb && cfg!(windows) {
        // Windows' `mariadb-install-db.exe` is another program, with its own
        // options; its `root` has no password from 127.0.0.1.
        Command::new("mariadb-install-db")
            .arg(format!("--datadir={}", data.display()))
            .output()
            .unwrap()
    } else if mariadb {
        Command::new("mariadb-install-db")
            .arg("--no-defaults")
            .arg(format!("--datadir={}", data.display()))
            .arg(format!("--tmpdir={}", tmp.display()))
            .args([
                "--auth-root-authentication-method=normal",
                "--skip-test-db",
                "--skip-name-resolve",
            ])
            .output()
            .unwrap()
    } else {
        Command::new("mysqld")
            .arg("--no-defaults")
            .arg("--initialize-insecure")
            .arg(format!("--datadir={}", data.display()))
            .arg(format!("--tmpdir={}", tmp.display()))
            .output()
            .unwrap()
    };
    assert!(
        made.status.success(),
        "{}",
        String::from_utf8_lossy(&made.stderr)
    );
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let socket = dir.join("sock");
    let mut server = Command::new(if mariadb { "mariadbd" } else { "mysqld" });
    server
        .arg("--no-defaults")
        .arg(format!("--datadir={}", data.display()))
        .arg(format!("--tmpdir={}", tmp.display()))
        .arg(format!("--socket={}", socket.display()))
        .arg(format!("--pid-file={}", dir.join("pid").display()))
        .arg(format!("--port={port}"))
        .args([
            "--bind-address=127.0.0.1",
            "--default-time-zone=+00:00",
            "--innodb-flush-log-at-trx-commit=0",
        ]);
    if !mariadb {
        server.arg("--mysqlx=OFF");
    }
    let child = server
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    Some(Server {
        child,
        port,
        socket,
        mariadb,
        _dir: holder,
    })
}

fn driver(server: &Server) -> Driver {
    if server.mariadb {
        Driver::Mariadb
    } else {
        Driver::Mysql
    }
}

fn target(server: &Server) -> Target {
    Target::Server(Box::new(ServerTarget {
        host: "127.0.0.1".to_string(),
        port: server.port,
        database: Some("shop".to_string()),
        user: Some("weep".to_string()),
        ..ServerTarget::default()
    }))
}

fn password() -> Credentials<'static> {
    Credentials {
        auth: Auth::Password,
        password: Some(PASSWORD),
        ..Credentials::default()
    }
}

fn open(server: &Server, options: &Options) -> Session {
    Session::open(&driver(server), &target(server), options, &password()).unwrap()
}

/// The server's own `root`, over its socket with no password (Windows,
/// where WEEP's client takes no named pipe: over TCP from 127.0.0.1).
fn root(server: &Server) -> Result<Session, weep_db::Error> {
    let target = Target::Server(Box::new(if cfg!(windows) {
        ServerTarget {
            host: "127.0.0.1".to_string(),
            port: server.port,
            user: Some("root".to_string()),
            ..ServerTarget::default()
        }
    } else {
        ServerTarget {
            host: server.socket.display().to_string(),
            port: 3306,
            user: Some("root".to_string()),
            ..ServerTarget::default()
        }
    }));
    let none = Credentials {
        auth: Auth::None,
        password: None,
        ..Credentials::default()
    };
    Session::open(&driver(server), &target, &Options::default(), &none)
}

/// Waits for the server, then makes the database and the user the test
/// connects as, by WEEP's own session over the socket.
fn prepare(server: &Server) {
    let started = Instant::now();
    let mut root = loop {
        match root(server) {
            Ok(session) => break session,
            Err(e) if started.elapsed() > Duration::from_secs(60) => panic!("no server: {e}"),
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    };
    let quoted = PASSWORD.replace('\'', "''");
    for sql in [
        "CREATE DATABASE shop".to_string(),
        "CREATE DATABASE audit".to_string(),
        format!("CREATE USER 'weep'@'%' IDENTIFIED BY '{quoted}'"),
        "GRANT ALL ON *.* TO 'weep'@'%'".to_string(),
    ] {
        root.run(&sql, 10).unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
}

fn rows(session: &mut Session, sql: &str) -> ResultSet {
    match session.run(sql, 500) {
        Ok(Outcome::Rows(rows)) => rows,
        other => panic!("{sql}: {other:?}"),
    }
}

fn one(session: &mut Session, sql: &str) -> String {
    rows(session, sql).rows[0][0].to_string()
}

fn exec(session: &mut Session, sql: &str) {
    session
        .run(sql, 10)
        .unwrap_or_else(|e| panic!("{sql}: {e}"));
}

fn origin(table: &str, column: &str) -> Option<Origin> {
    Some(Origin {
        schema: Some("shop".to_string()),
        table: table.to_string(),
        column: column.to_string(),
    })
}

#[test]
fn mysql_sessions() {
    let Some(server) = start() else {
        eprintln!("skipped: no `mariadb-install-db` and `mariadbd`, nor `mysqld`, on PATH");
        return;
    };
    prepare(&server);
    connecting(&server);
    values(&server);
    statements(&server);
    origins(&server);
    pages_and_cancel(&server);
    options(&server);
    from_a_connection_file(&server);
    worker(&server);
    catalog(&server);
    transactions(&server);
    notices(&server);
    kept_results(&server);
    edits(&server);
    ddl(&server);
    imports(&server);
    join_hints(&server);
    let own = driver(&server);
    common::plans::plans(&|options| open(&server, options), &own);
    common::plans::values(&|options| open(&server, options), &own);
}

fn join_hints(server: &Server) {
    let mut session = open(server, &Options::default());
    common::join_cardinalities(&mut session, &driver(server));
}

fn connecting(server: &Server) {
    let mut session = open(server, &Options::default());
    let info = session.info().unwrap();
    let product = if server.mariadb { "MariaDB" } else { "MySQL" };
    assert_eq!(info.product, product);
    assert!(
        info.version
            .split('.')
            .all(|part| part.parse::<u32>().is_ok()),
        "{}",
        info.version
    );
    eprintln!("{} {}", info.product, info.version);
    assert!(session.ping().unwrap() < Duration::from_secs(2));
    assert_eq!(one(&mut session, "select current_user()"), "weep@%");
    assert_eq!(one(&mut session, "select database()"), "shop");

    // A wrong password and a missing one are both the user's to put right.
    for password in [Some("wrong"), None] {
        let credentials = Credentials {
            auth: Auth::Password,
            password,
            ..Credentials::default()
        };
        let error = Session::open(
            &driver(server),
            &target(server),
            &Options::default(),
            &credentials,
        )
        .err()
        .expect("refused");
        assert_eq!(error.kind, ErrorKind::Auth, "{error}");
        assert_eq!(error.code.as_deref(), Some("1045"));
    }
    // Nothing listening: said with the place, in time.
    let closed = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let Target::Server(mut nowhere) = target(server) else {
        unreachable!()
    };
    nowhere.port = closed;
    let error = Session::open(
        &driver(server),
        &Target::Server(nowhere),
        &Options::default(),
        &password(),
    )
    .err()
    .expect("no server");
    assert!(
        error.message.contains(&format!("127.0.0.1:{closed}")),
        "{error}"
    );
    // The Unix socket, a path in `host` (Windows: `root` over TCP).
    let mut root = root(server).unwrap();
    let user = one(&mut root, "select current_user()");
    if cfg!(windows) {
        assert!(user.starts_with("root@"), "{user}");
    } else {
        assert_eq!(user, "root@localhost");
    }
    // A file is no MySQL.
    assert!(Session::open(
        &driver(server),
        &Target::Memory,
        &Options::default(),
        &password()
    )
    .is_err());
}

fn values(server: &Server) {
    let mut session = open(server, &Options::default());
    exec(&mut session, "set session sql_mode = ''");
    exec(
        &mut session,
        "create table types (\
         id int primary key, ti tinyint, iu int unsigned, bu bigint unsigned, \
         d decimal(10,2), f float, db double, b1 bit(1), b10 bit(10), j json, \
         e enum('small','large'), s set('a','b','c'), dt date, dtt datetime(3), tm time, \
         y year, vc varchar(20), tx text, bl blob, vb varbinary(4), g geometry)",
    );
    exec(
        &mut session,
        "insert into types values (1, -3, 4000000000, 18446744073709551615, 12.50, 1.5, \
         2.25, b'1', b'1000000001', '{\"a\": [1, 2]}', 'large', 'a,c', '0000-00-00', \
         '2026-12-20 10:11:12.345', '-12:30:00', 2026, 'é;', 'long', x'00ff', x'01', \
         ST_GeomFromText('POINT(1 2)'))",
    );
    exec(&mut session, "insert into types (id) values (2)");
    let result = rows(&mut session, "select * from types order by id");
    let names: Vec<&str> = result
        .columns
        .iter()
        .map(|c| c.type_name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "int",
            "tinyint",
            "int unsigned",
            "bigint unsigned",
            "decimal(10,2)",
            "float",
            "double",
            "bit(1)",
            "bit(10)",
            if server.mariadb { "text" } else { "json" },
            "enum",
            "set",
            "date",
            "datetime",
            "time",
            "year",
            "varchar",
            "text",
            "blob",
            "varbinary",
            "geometry",
        ]
    );
    let row = &result.rows[0];
    assert_eq!(row[1], Value::Int(-3));
    assert_eq!(row[2], Value::Int(4_000_000_000));
    assert_eq!(row[3], Value::Number("18446744073709551615".into()));
    assert_eq!(row[4], Value::Number("12.50".into()));
    assert_eq!(row[5], Value::Float(1.5));
    assert_eq!(row[6], Value::Float(2.25));
    assert_eq!(row[7], Value::Bool(true));
    assert_eq!(row[8], Value::Int(513));
    assert!(row[9].to_string().contains("\"a\""), "{:?}", row[9]);
    assert_eq!(row[10], Value::Text("large".into()));
    assert_eq!(row[11], Value::Text("a,c".into()));
    assert_eq!(row[12], Value::Other("0000-00-00".into()));
    assert_eq!(row[13], Value::Other("2026-12-20 10:11:12.345".into()));
    assert_eq!(row[14], Value::Other("-12:30:00".into()));
    assert_eq!(row[15], Value::Int(2026));
    assert_eq!(row[16], Value::Text("é;".into()));
    assert_eq!(row[17], Value::Text("long".into()));
    assert_eq!(row[18], Value::Bytes(vec![0, 255]));
    assert_eq!(row[19], Value::Bytes(vec![1]));
    // The SRID (0), then the WKB of POINT(1 2).
    let Value::Bytes(point) = &row[20] else {
        panic!("{:?}", row[20]);
    };
    assert_eq!(point.len(), 4 + 21);
    assert!(result.rows[1][1..].iter().all(Value::is_null));
}

fn statements(server: &Server) {
    let mut session = open(server, &Options::default());
    exec(
        &mut session,
        "create table orders (id int primary key auto_increment, item varchar(20) not null, \
         qty int not null default 1)",
    );
    assert_eq!(
        session
            .run(
                "insert into orders (item) values ('pen'), ('ink'), ('pad')",
                10
            )
            .unwrap(),
        Outcome::Changed(3)
    );
    // An update that finds a row and sets what it holds still counts it.
    assert_eq!(
        session
            .run("update orders set qty = 1 where item = 'pen'", 10)
            .unwrap(),
        Outcome::Changed(1)
    );
    assert_eq!(session.run("set @a = 1", 10).unwrap(), Outcome::Done);
    assert_eq!(one(&mut session, "select count(*) from orders"), "3");
    // A procedure's first result.
    exec(
        &mut session,
        "create procedure two() begin select 1 as a; select 2 as b; end",
    );
    let result = rows(&mut session, "call two()");
    assert_eq!(result.columns[0].name, "a");
    assert_eq!(one(&mut session, "select 3"), "3");
    // Errors: the server's number, and a syntax error's place.
    let error = session.run("select * from nowhere", 10).unwrap_err();
    assert_eq!(error.code.as_deref(), Some("1146"), "{error}");
    let error = session.run("select *\nfrm orders", 10).unwrap_err();
    assert_eq!(error.code.as_deref(), Some("1064"));
    assert_eq!(error.position, Some(9), "{error}");
    assert!(session.lost().is_none());
}

fn origins(server: &Server) {
    let mut session = open(server, &Options::default());
    exec(
        &mut session,
        "create view pens as select id, item from orders",
    );
    let result = rows(
        &mut session,
        "select o.id as k, o.item, qty + 1 as more, 'x' as x from orders o",
    );
    let found: Vec<Option<Origin>> = result.columns.iter().map(|c| c.origin.clone()).collect();
    assert_eq!(
        found,
        [origin("orders", "id"), origin("orders", "item"), None, None]
    );
    // A derived table's column is said to be the alias's, which no catalog
    // has: read-only (`edits`).
    let result = rows(&mut session, "select * from (select id from orders) d");
    eprintln!("a derived table's origin: {:?}", result.columns[0].origin);
    // A view's column: whatever the server says, the catalog tells a view.
    let result = rows(&mut session, "select id from pens");
    eprintln!("a view's origin: {:?}", result.columns[0].origin);
}

fn pages_and_cancel(server: &Server) {
    let mut session = open(server, &Options::default());
    exec(&mut session, "create table n (i int primary key)");
    exec(
        &mut session,
        "insert into n with recursive s (i) as (select 1 union all select i + 1 from s \
         where i < 999) select i from s",
    );
    // A statement that only reads is stopped once the page is full, and the
    // next statement is not the one stopped, however soon it follows.
    for round in 0..25 {
        let started = Instant::now();
        let Outcome::Rows(result) = session
            .run("select a.i, b.i, c.i from n a, n b, n c", 10)
            .unwrap()
        else {
            panic!("rows");
        };
        assert_eq!(result.rows.len(), 10);
        assert!(result.more);
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "{round}: {:?}",
            started.elapsed()
        );
        assert_eq!(one(&mut session, "select 7"), "7", "round {round}");
    }
    // Exactly the limit is not more.
    let result = rows(&mut session, "select i from n where i <= 500");
    assert!(!result.more);
    // One that writes runs to its end whatever the page.
    exec(&mut session, "create table log (i int)");
    assert_eq!(
        session.run("insert into log select i from n", 3).unwrap(),
        Outcome::Changed(999)
    );

    // Cancelled from another thread: a lock wait, stopped.
    let mut other = open(server, &Options::default());
    exec(&mut other, "begin");
    exec(&mut other, "select * from n where i = 1 for update");
    let canceller = session.canceller();
    let started = Instant::now();
    let stopper = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        canceller.cancel();
    });
    let error = session
        .run("select * from n where i = 1 for update", 500)
        .unwrap_err();
    stopper.join().unwrap();
    assert_eq!(error.kind, ErrorKind::Cancelled, "{error}");
    assert_eq!(error.code.as_deref(), Some("1317"));
    assert!(started.elapsed() < Duration::from_secs(15));
    assert_eq!(one(&mut session, "select 8"), "8");
    exec(&mut other, "rollback");
}

fn options(server: &Server) {
    let options = Options {
        read_only: true,
        isolation: Isolation::Serializable,
        time_zone: Some("+09:00".to_string()),
        startup_script: Some("set @weep = 'started'".to_string()),
        ..Options::default()
    };
    let mut session = open(server, &options);
    assert_eq!(one(&mut session, "select @@session.time_zone"), "+09:00");
    assert_eq!(
        one(&mut session, "select @@session.transaction_isolation"),
        "SERIALIZABLE"
    );
    assert_eq!(one(&mut session, "select @weep"), "started");
    let error = session
        .run("insert into orders (item) values ('no')", 10)
        .unwrap_err();
    assert_eq!(error.code.as_deref(), Some("1792"), "{error}");
}

fn from_a_connection_file(server: &Server) {
    let connection: Connection = serde_json::from_str(&format!(
        r#"{{"name": "scratch", "driver": "{}",
            "url": "jdbc:mysql://ignored:in-the-file@127.0.0.1:{}/shop"}}"#,
        driver(server).id(),
        server.port
    ))
    .unwrap();
    assert_eq!(connection.leaks().len(), 1);
    let local = Local {
        user: Some("weep".to_string()),
        ..Local::default()
    };
    let target = connection
        .target(Path::new("/nowhere"), Some(&local))
        .unwrap();
    let mut session = Session::open(
        &connection.driver,
        &target,
        &connection.options,
        &password(),
    )
    .unwrap();
    assert_eq!(one(&mut session, "select database()"), "shop");
    // A property of the driver's, through the URL (the socket: Unix's).
    #[cfg(unix)]
    {
        let connection: Connection = serde_json::from_str(&format!(
            r#"{{"name": "socket", "driver": "mariadb",
                "url": "mariadb://root@localhost/audit?socket={}"}}"#,
            server.socket.display()
        ))
        .unwrap();
        let mut local = Local {
            auth: Auth::None,
            ..Local::default()
        };
        local.user = None;
        let target = connection.target(Path::new("/"), Some(&local)).unwrap();
        let none = Credentials {
            auth: Auth::None,
            password: None,
            ..Credentials::default()
        };
        let mut session = Session::open(&connection.driver, &target, &connection.options, &none)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(one(&mut session, "select database()"), "audit");
    }
}

fn wait(worker: &mut Worker) -> Event {
    worker.wait(Duration::from_secs(40)).expect("an event")
}

fn worker(server: &Server) {
    let open = Open {
        driver: driver(server),
        target: target(server),
        options: Options {
            keep_alive_seconds: Some(1),
            ..Options::default()
        },
        auth: Auth::Password,
        password: Some(PASSWORD.to_string()),
        ssh_secret: None,
        home: None,
    };
    let mut worker = Worker::spawn(open.clone(), || {});
    let Event::Opened(Ok((info, _))) = wait(&mut worker) else {
        panic!("opened");
    };
    assert_eq!(info.product == "MariaDB", server.mariadb);
    let mut locker = self::open(server, &Options::default());
    exec(&mut locker, "begin");
    exec(&mut locker, "select * from n where i = 2 for update");
    let slow = worker.run("select * from n where i = 2 for update", 500);
    let after = worker.run("select count(*) from orders", 500);
    std::thread::sleep(Duration::from_millis(400));
    worker.cancel();
    let Event::Ran {
        id,
        result: Err(error),
        ..
    } = wait(&mut worker)
    else {
        panic!("cancelled");
    };
    assert_eq!((id, error.kind), (slow, ErrorKind::Cancelled));
    let Event::Ran {
        id,
        result: Ok(Outcome::Rows(result)),
        ..
    } = wait(&mut worker)
    else {
        panic!("ran");
    };
    assert_eq!((id, result.rows), (after, vec![vec![Value::Int(3)]]));
    exec(&mut locker, "rollback");
    // Idle past the keep-alive interval, the connection is still there.
    std::thread::sleep(Duration::from_millis(2300));
    assert_eq!(worker.poll(), []);
    worker.close();
    assert_eq!(wait(&mut worker), Event::Closed(Closed::Asked));

    // A connection the server ends is found lost by the request that meets
    // it, and the worker ends.
    let quiet = Open {
        options: Options::default(),
        ..open.clone()
    };
    let mut worker = Worker::spawn(quiet.clone(), || {});
    assert!(matches!(wait(&mut worker), Event::Opened(Ok(_))));
    worker.run("select connection_id()", 500);
    let Event::Ran {
        result: Ok(Outcome::Rows(result)),
        ..
    } = wait(&mut worker)
    else {
        panic!("its id");
    };
    let Value::Int(id) = result.rows[0][0] else {
        panic!("an id");
    };
    exec(&mut locker, &format!("kill {id}"));
    let asked = worker.run_kept(3, "select 1", 500);
    let Event::Ran {
        id, result: Err(_), ..
    } = wait(&mut worker)
    else {
        panic!("failed");
    };
    assert_eq!(id, asked);
    let Event::Closed(Closed::Lost(error)) = wait(&mut worker) else {
        panic!("lost");
    };
    assert!(!error.message.is_empty());

    // The idle disconnect.
    let mut worker = Worker::spawn(
        Open {
            options: Options {
                auto_disconnect_seconds: Some(1),
                ..Options::default()
            },
            ..quiet
        },
        || {},
    );
    assert!(matches!(wait(&mut worker), Event::Opened(Ok(_))));
    assert_eq!(wait(&mut worker), Event::Closed(Closed::Idle));

    // A wrong password ends the worker with the reason.
    let mut worker = Worker::spawn(
        Open {
            password: Some("wrong".to_string()),
            ssh_secret: None,
            ..open
        },
        || {},
    );
    let Event::Opened(Err(error)) = wait(&mut worker) else {
        panic!("refused");
    };
    assert_eq!(error.kind, ErrorKind::Auth);
}

fn catalog(server: &Server) {
    let mut session = open(server, &Options::default());
    for sql in [
        "create table customers (id int primary key, email varchar(80) not null unique, \
         name varchar(40) comment 'shown', created datetime default current_timestamp, \
         status varchar(10) default 'new', shout varchar(40) as (upper(name)) virtual, \
         check (char_length(email) > 3)) comment 'who buys'",
        "create table lineitems (id int, part int, customer int, note text, \
         primary key (id, part), \
         constraint lines_customer foreign key (customer) references customers (id) \
         on delete cascade on update set null, \
         index by_note (note(10), part))",
        "create table audit.events (id bigint primary key)",
        "create trigger stamp before insert on customers for each row set new.status = 'stamped'",
        "create function twice(x int) returns int deterministic return x * 2",
    ] {
        exec(&mut session, sql);
    }
    if server.mariadb {
        exec(&mut session, "create sequence numbers");
    }
    let catalog = session.introspect(&[]).unwrap();
    let names: Vec<(&str, bool, bool, bool)> = catalog
        .schemas
        .iter()
        .map(|s| (s.name.as_str(), s.current, s.loaded, s.system))
        .collect();
    assert!(names.contains(&("shop", true, true, false)), "{names:?}");
    assert!(names.contains(&("audit", false, false, false)), "{names:?}");
    assert!(names.contains(&("mysql", false, false, true)), "{names:?}");
    let shop = catalog.schema("shop").unwrap();
    assert_eq!(shop.database, None);

    let customers = shop.table("customers").unwrap();
    assert_eq!(customers.kind, TableKind::Table);
    assert_eq!(customers.comment.as_deref(), Some("who buys"));
    let column = |name: &str| customers.column(name).unwrap();
    assert!(column("id").not_null);
    assert!(column("email").type_name.starts_with("varchar(80)"));
    assert_eq!(column("name").comment.as_deref(), Some("shown"));
    assert_eq!(column("status").default.as_deref(), Some("'new'"));
    assert!(column("created")
        .default
        .as_deref()
        .is_some_and(|d| d.to_lowercase().starts_with("current_timestamp")));
    assert!(column("shout").generated);
    assert!(!column("status").generated);
    assert_eq!(customers.primary_key().unwrap().columns, ["id"]);
    assert_eq!(customers.primary_key().unwrap().name, None);
    let unique = customers.keys.iter().find(|k| !k.primary).unwrap();
    assert_eq!(unique.columns, ["email"]);
    assert_eq!(customers.checks.len(), 1, "{:?}", customers.checks);
    assert!(customers.checks[0].expression.contains("email"));
    assert_eq!(customers.triggers[0].name, "stamp");
    assert!(customers.triggers[0]
        .source
        .as_deref()
        .unwrap()
        .contains("BEFORE INSERT ON `customers`"));

    let lines = shop.table("lineitems").unwrap();
    assert_eq!(lines.primary_key().unwrap().columns, ["id", "part"]);
    let fk = &lines.foreign_keys[0];
    assert_eq!(fk.name.as_deref(), Some("lines_customer"));
    assert_eq!(
        (fk.table.as_str(), &fk.columns[..], &fk.to[..]),
        (
            "customers",
            &["customer".to_string()][..],
            &["id".to_string()][..]
        )
    );
    assert_eq!(fk.on_delete.as_deref(), Some("CASCADE"));
    assert_eq!(fk.on_update.as_deref(), Some("SET NULL"));
    assert_eq!(fk.schema, None);
    let by_note = lines.indexes.iter().find(|i| i.name == "by_note").unwrap();
    assert_eq!(by_note.columns, ["note(10)", "part"]);

    let pens = shop.table("pens").unwrap();
    assert_eq!(pens.kind, TableKind::View);
    assert!(pens.source.as_deref().unwrap().contains("orders"));
    assert_eq!(pens.comment, None);

    let routine = |name: &str| shop.routines.iter().find(|r| r.name == name).unwrap();
    assert_eq!(routine("two").kind, RoutineKind::Procedure);
    let twice = routine("twice");
    assert_eq!(twice.kind, RoutineKind::Function);
    assert!(twice.arguments.starts_with("x int"), "{}", twice.arguments);
    assert!(twice.returns.as_deref().unwrap().starts_with("int"));
    assert!(twice.source.as_deref().unwrap().contains("x * 2"));
    if server.mariadb {
        assert_eq!(shop.sequences, ["numbers"]);
        assert!(shop.table("numbers").is_none());
    } else {
        assert!(shop.sequences.is_empty());
    }
    // A schema chosen by name, the current one then left out.
    let catalog = session.introspect(&["audit".to_string()]).unwrap();
    assert!(!catalog.schema("shop").unwrap().loaded);
    let audit = catalog.schema("audit").unwrap();
    assert_eq!(audit.tables[0].name, "events");
}

fn transactions(server: &Server) {
    let mut session = open(
        server,
        &Options {
            transactions: Transactions::Manual,
            ..Options::default()
        },
    );
    let mut other = open(server, &Options::default());
    exec(&mut session, "insert into orders (item) values ('cap')");
    assert_eq!(session.transaction(), TransactionState::Open);
    assert_eq!(one(&mut other, "select count(*) from orders"), "3");
    // A failed statement leaves the transaction as it was.
    assert!(session
        .run("insert into orders (id, item) values (1, 'x')", 10)
        .is_err());
    assert_eq!(session.transaction(), TransactionState::Open);
    assert_eq!(one(&mut session, "select count(*) from orders"), "4");
    assert_eq!(session.rollback().unwrap(), Ended::RolledBack);
    assert_eq!(session.transaction(), TransactionState::Idle);
    assert_eq!(one(&mut session, "select count(*) from orders"), "3");
    assert_eq!(session.transaction(), TransactionState::Open);
    exec(&mut session, "insert into orders (item) values ('cap')");
    assert_eq!(session.commit().unwrap(), Ended::Committed);
    assert_eq!(one(&mut other, "select count(*) from orders"), "4");
    // A definition commits by itself, and opens nothing.
    session.rollback().unwrap();
    exec(&mut session, "insert into orders (item) values ('hat')");
    exec(&mut session, "create table later (a int)");
    assert_eq!(session.transaction(), TransactionState::Idle);
    assert_eq!(one(&mut other, "select count(*) from orders"), "5");
    // Savepoints of the user's own.
    exec(&mut session, "delete from orders where item = 'hat'");
    exec(&mut session, "savepoint a");
    exec(&mut session, "delete from orders where item = 'cap'");
    exec(&mut session, "rollback to savepoint a");
    assert_eq!(session.commit().unwrap(), Ended::Committed);
    assert_eq!(one(&mut other, "select count(*) from orders"), "4");
    // Auto mode with a `BEGIN` of the user's.
    session.set_transactions(Transactions::Auto).unwrap();
    exec(&mut session, "begin");
    assert_eq!(session.transaction(), TransactionState::Open);
    exec(&mut session, "insert into orders (item) values ('kit')");
    // Closing rolls it back, and says so.
    assert_eq!(session.close(), Some(Ok(())));
    assert_eq!(one(&mut other, "select count(*) from orders"), "4");
}

fn notices(server: &Server) {
    let mut session = open(server, &Options::default());
    let result = rows(&mut session, "select cast('12abc' as signed)");
    assert_eq!(result.rows[0][0], Value::Int(12));
    let notices = session.notices();
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(notices[0].severity, "WARNING");
    assert_eq!(notices[0].code.as_deref(), Some("1292"));
    assert!(session.notices().is_empty());
    exec(&mut session, "drop table if exists not_there");
    let notices = session.notices();
    assert_eq!(notices[0].severity, "NOTE");
}

fn kept(session: &mut Session, key: u64, sql: &str, limit: usize) -> ResultSet {
    match session.run_kept(key, sql, limit).unwrap() {
        Outcome::Rows(rows) => rows,
        other => panic!("{sql}: {other:?}"),
    }
}

fn firsts(result: &ResultSet) -> Vec<String> {
    result.rows.iter().map(|row| row[0].to_string()).collect()
}

fn kept_results(server: &Server) {
    let mut session = open(server, &Options::default());
    let sql = "select i, rand() from n order by i";
    let first = kept(&mut session, 1, sql, 300);
    assert!(first.more);
    assert_eq!(firsts(&first)[..2], ["1", "2"]);
    assert_eq!(session.kept(), [1]);
    let second = session.fetch(1, 300, 300).unwrap();
    assert_eq!(firsts(&second)[0], "301");
    // Seen again: the same values, so not run again.
    assert_eq!(session.fetch(1, 0, 300).unwrap().rows, first.rows);
    assert_eq!(session.count(1).unwrap(), 999);
    let last = session.fetch(1, 900, 300).unwrap();
    assert_eq!(last.rows.len(), 99);
    assert!(!last.more);
    // Another statement reads an open result to its end first, so its pages
    // are still there after.
    kept(&mut session, 2, "select i from n order by i desc", 10);
    assert_eq!(one(&mut session, "select 9"), "9");
    assert_eq!(
        firsts(&session.fetch(2, 990, 5).unwrap()),
        ["9", "8", "7", "6", "5"]
    );
    assert_eq!(session.count(2).unwrap(), 999);
    // A huge result dropped unread is stopped, not read.
    kept(&mut session, 3, "select a.i from n a, n b, n c", 10);
    session.discard(3);
    let started = Instant::now();
    assert_eq!(one(&mut session, "select 10"), "10");
    assert!(started.elapsed() < Duration::from_secs(20));
    // A write that gives no rows is kept as what it did.
    assert_eq!(
        session
            .run_kept(4, "update n set i = i where i < 10", 5)
            .unwrap(),
        Outcome::Changed(9)
    );
    // In a transaction of the user's, the result is read in it.
    exec(&mut session, "begin");
    exec(&mut session, "insert into log values (-1)");
    let mine = kept(&mut session, 5, "select i from log order by i", 3);
    assert_eq!(firsts(&mine), ["-1", "1", "2"]);
    assert_eq!(session.transaction(), TransactionState::Open);
    session.rollback().unwrap();
    assert_eq!(session.transaction(), TransactionState::Idle);
    assert_eq!(firsts(&session.fetch(5, 3, 1).unwrap()), ["3"]);
    let error = session
        .run_kept(6, "select nothing from n", 10)
        .unwrap_err();
    assert_eq!(error.code.as_deref(), Some("1054"));
}

fn edits(server: &Server) {
    let driver = driver(server);
    let mut session = open(server, &Options::default());
    exec(
        &mut session,
        "create table items (id int primary key, name varchar(20) not null, \
         price decimal(10,2) default 0, flag bit(1), data varbinary(8), note text)",
    );
    exec(
        &mut session,
        "insert into items values (1, 'pen', 1.50, b'0', x'00', 'blue'), \
         (2, 'ink', 7.00, b'1', null, null)",
    );
    let catalog = session.introspect(&[]).unwrap();
    let sql = "select * from items order by id";
    let mut loaded = rows(&mut session, sql);
    let target = edit::target(&driver, sql, &loaded, Some(&catalog)).unwrap();
    assert_eq!(target.qualified, "`shop`.`items`");
    assert_eq!(target.key, [0]);
    // A join, a view and a subquery stay read-only.
    let derived = "select * from (select * from items) d";
    let found = rows(&mut session, derived);
    match edit::target(&driver, derived, &found, Some(&catalog)) {
        // MySQL 8 merges the derived table into the query and gives the
        // base table's own columns, key included: their rows are items'.
        Ok(t) if !server.mariadb => assert_eq!(t.table, "items"),
        Ok(t) => panic!("{t:?}"),
        Err(why) => assert!(why.contains("subquery"), "{why}"),
    }
    let join = "select items.id, orders.id from items join orders on orders.id = items.id";
    let joined = rows(&mut session, join);
    assert!(edit::target(&driver, join, &joined, Some(&catalog)).is_err());
    let view = "select * from pens";
    let viewed = rows(&mut session, view);
    let why = edit::target(&driver, view, &viewed, Some(&catalog)).unwrap_err();
    assert!(why.contains("view") || why.contains("computed"), "{why}");

    let mut changes = Changes::default();
    let set = |changes: &mut Changes, loaded: &ResultSet, row, col, value| {
        changes.set(row, col, value, &loaded.rows[row][col]);
    };
    set(
        &mut changes,
        &loaded,
        0,
        1,
        NewValue::Value(Value::Text("pen's \\ nib".into())),
    );
    set(
        &mut changes,
        &loaded,
        0,
        3,
        NewValue::Value(Value::Bool(true)),
    );
    set(
        &mut changes,
        &loaded,
        0,
        4,
        NewValue::Value(Value::Bytes(vec![1, 2])),
    );
    // The value it already has: still the one row found.
    set(
        &mut changes,
        &loaded,
        1,
        1,
        NewValue::Value(Value::Text("ink".into())),
    );
    set(&mut changes, &loaded, 1, 2, NewValue::Default);
    loaded.rows.push(vec![Value::Null; 6]);
    changes.insert(2);
    changes.set(2, 0, NewValue::Value(Value::Int(3)), &Value::Null);
    changes.set(
        2,
        1,
        NewValue::Value(Value::Text("cap".into())),
        &Value::Null,
    );
    let statements = edit::statements(&target, &changes, |row| {
        loaded.rows.get(row).map(Vec::as_slice)
    });
    let verbs: Vec<Verb> = statements.iter().map(|s| s.verb).collect();
    assert_eq!(verbs, [Verb::Update, Verb::Update, Verb::Insert]);
    assert!(
        statements.iter().all(|s| !s.sql.contains("RETURNING")),
        "{}",
        edit::preview(&statements)
    );
    let sql_texts: Vec<String> = statements.iter().map(|s| s.sql.clone()).collect();
    let applied = edit::submit(&mut session, &driver, &sql_texts)
        .unwrap_or_else(|e| panic!("{e:?}\n{}", edit::preview(&statements)));
    assert!(applied.committed);
    let now = rows(&mut session, "select * from items order by id");
    assert_eq!(now.rows[0][1], Value::Text("pen's \\ nib".into()));
    assert_eq!(now.rows[0][3], Value::Bool(true));
    assert_eq!(now.rows[0][4], Value::Bytes(vec![1, 2]));
    assert_eq!(now.rows[1][2], Value::Number("0.00".into()));
    assert_eq!(now.rows[2][1], Value::Text("cap".into()));
    // An empty added row takes every default.
    let mut changes = Changes::default();
    changes.insert(3);
    let added = edit::statements(&target, &changes, |_| None);
    assert_eq!(added[0].sql, "INSERT INTO `shop`.`items` () VALUES ()");
    // A row gone since it was read fails the submit, which takes all back.
    let gone = "DELETE FROM `shop`.`items` WHERE `id` = 99".to_string();
    let fine = "UPDATE `shop`.`items` SET `name` = 'x' WHERE `id` = 1".to_string();
    let failed = edit::submit(&mut session, &driver, &[fine, gone]).unwrap_err();
    assert_eq!(failed.statement, Some(1));
    assert_eq!(
        one(&mut session, "select name from items where id = 1"),
        "pen's \\ nib"
    );
}

fn ddl_object(kind: weep_db::ddl::Kind, name: &str, table: Option<&str>) -> weep_db::ddl::Object {
    weep_db::ddl::Object {
        kind,
        database: None,
        schema: "shapes".to_string(),
        name: name.to_string(),
        table: table.map(str::to_string),
        arguments: None,
    }
}

/// Open DDL (the revisit's step 9): every object's definition, run again
/// in the database made anew, makes the same catalog.
fn ddl(server: &Server) {
    use weep_db::ddl::Kind;
    let mut session = open(server, &Options::default());
    let mut definitions = vec![
        "create database shapes",
        "create table shapes.owners (id int auto_increment primary key, \
         name varchar(40) not null unique comment 'who')",
        "create table shapes.items (id int primary key, \
         owner int, price decimal(10,2) not null default 0 check (price >= 0), \
         doubled decimal(12,2) as (price * 2) stored, code varchar(10) unique, \
         `select` text, \
         constraint items_owner foreign key (owner) references shapes.owners (id) \
         on delete cascade, \
         index by_owner (owner, price desc), index by_note (`select`(8))) comment 'sold'",
        "create view shapes.dear as select id, price from shapes.items where price > 100",
        "create trigger shapes.items_stamp before insert on shapes.items \
         for each row set new.code = upper(new.code)",
        "create procedure shapes.clear(in below decimal(10,2)) \
         begin delete from shapes.items where price < below; select row_count(); end",
        "create function shapes.twice(x int) returns int deterministic return x * 2",
    ];
    if server.mariadb {
        definitions.push("create sequence shapes.serials start with 20 increment by 5");
    }
    for sql in definitions {
        exec(&mut session, sql);
    }
    let read = |session: &mut Session, kind, name: &str, table: Option<&str>| {
        session
            .ddl(&ddl_object(kind, name, table))
            .unwrap_or_else(|e| panic!("{name}: {e}"))
    };
    let items = read(&mut session, Kind::Table, "items", None);
    for part in [
        "CREATE TABLE `items` (",
        "`price` decimal(10,2) NOT NULL DEFAULT",
        "KEY `by_owner` (`owner`,`price` DESC)",
        "CONSTRAINT `items_owner` FOREIGN KEY (`owner`) REFERENCES `owners` (`id`) ON DELETE CASCADE",
        "COMMENT='sold';",
    ] {
        assert!(items.contains(part), "{part}\n---\n{items}");
    }
    // A trigger's statement after the table's: MySQL writes it again,
    // MariaDB keeps it as written.
    let lower = items.to_lowercase();
    assert!(
        lower.contains("trigger shapes.items_stamp before insert")
            || lower.contains("trigger `items_stamp` before insert on `items`"),
        "{items}"
    );
    let owners = read(&mut session, Kind::Table, "owners", None);
    let dear = read(&mut session, Kind::View, "dear", None);
    assert!(
        dear.contains("VIEW `dear` AS") || dear.contains("VIEW `shapes`.`dear` AS"),
        "{dear}"
    );
    let trigger = read(&mut session, Kind::Trigger, "items_stamp", Some("items"));
    assert!(trigger.contains("CREATE DEFINER="), "{trigger}");
    assert!(items.contains(trigger.trim()), "{trigger}");
    let clear = read(&mut session, Kind::Routine, "clear", None);
    assert!(
        clear.contains("PROCEDURE `clear`(in below decimal(10,2))"),
        "{clear}"
    );
    let twice = read(&mut session, Kind::Routine, "twice", None);
    assert!(
        twice.contains("FUNCTION `twice`(x int) RETURNS int"),
        "{twice}"
    );
    assert_eq!(
        read(&mut session, Kind::Index, "by_owner", Some("items")),
        "CREATE INDEX by_owner ON shapes.items (owner, price DESC);\n"
    );
    assert_eq!(
        read(&mut session, Kind::Index, "by_note", None),
        "CREATE INDEX by_note ON shapes.items (`select`(8));\n"
    );
    assert_eq!(
        read(&mut session, Kind::Index, "code", Some("items")),
        "CREATE UNIQUE INDEX code ON shapes.items (code);\n"
    );
    let primary = session
        .ddl(&ddl_object(Kind::Index, "PRIMARY", Some("items")))
        .unwrap_err();
    assert!(primary.message.contains("table"), "{primary}");
    let gone = session
        .ddl(&ddl_object(Kind::Table, "nothing", None))
        .unwrap_err();
    assert!(gone.message.contains("any more"), "{gone}");
    let gone = session
        .ddl(&ddl_object(Kind::Routine, "nothing", None))
        .unwrap_err();
    assert!(gone.message.contains("any more"), "{gone}");
    let mut all = vec![owners, items, dear, clear, twice];
    if server.mariadb {
        let serials = read(&mut session, Kind::Sequence, "serials", None);
        assert!(
            serials.starts_with("CREATE SEQUENCE `serials`"),
            "{serials}"
        );
        all.push(serials);
    } else {
        assert!(session
            .ddl(&ddl_object(Kind::Sequence, "serials", None))
            .is_err());
    }

    // Inside a transaction of the user's a read, failed or not, leaves it
    // open: `SHOW` commits nothing.
    session.set_transactions(Transactions::Manual).unwrap();
    exec(
        &mut session,
        "insert into shapes.owners (name) values ('x')",
    );
    assert!(session
        .ddl(&ddl_object(Kind::Table, "nothing", None))
        .is_err());
    read(&mut session, Kind::Table, "owners", None);
    assert_eq!(session.transaction(), TransactionState::Open);
    session.rollback().unwrap();
    session.set_transactions(Transactions::Auto).unwrap();

    // Everything again from its definitions alone, in the database made
    // anew (the server writes a table's name without its database).
    let key = ["shapes".to_string()];
    let before = session.introspect(&key).unwrap();
    exec(&mut session, "drop database shapes");
    exec(&mut session, "create database shapes");
    exec(&mut session, "use shapes");
    for sql in &all {
        for statement in weep_db::script::split(sql, &driver(server)) {
            let text = statement.text(sql);
            session
                .run(text, 0)
                .unwrap_or_else(|e| panic!("{text}: {e}"));
        }
    }
    exec(&mut session, "use shop");
    let after = session.introspect(&key).unwrap();
    let shapes = |c: &weep_db::Catalog| c.schema("shapes").cloned().unwrap();
    assert_eq!(shapes(&before), shapes(&after));
}

fn texts(session: &mut Session, sql: &str) -> Vec<Vec<String>> {
    rows(session, sql)
        .rows
        .iter()
        .map(|row| {
            row.iter()
                .map(|v| match v {
                    Value::Null => "NULL".into(),
                    v => v.to_string(),
                })
                .collect()
        })
        .collect()
}

fn people_csv(dir: &Path, rows: usize, bad_at: Option<usize>) -> PathBuf {
    let path = dir.join("people.csv");
    let mut text = String::from("id;Full Name;score;joined;note\n");
    for i in 1..=rows {
        // `bad_at` repeats the id before it: the key refuses it.
        let id = if Some(i) == bad_at { i - 1 } else { i };
        text.push_str(&format!(
            "{id};person {i};{}.5;2024-01-{:02} 10:00:00;a\\b 'q'\n",
            i % 10,
            i % 28 + 1
        ));
    }
    std::fs::write(&path, text).unwrap();
    path
}

fn new_table_job(path: &Path, driver: &Driver, table: &str) -> weep_db::import::Job {
    use weep_db::datafile::{Options as FileOptions, Source};
    let source = Source::open(path, &FileOptions::default()).unwrap();
    let kinds = weep_db::import::source_kinds(&source).unwrap();
    let create: Vec<(String, String)> = source
        .columns()
        .iter()
        .zip(&kinds)
        .map(|(c, k)| (c.name.clone(), k.sql(driver)))
        .collect();
    weep_db::import::Job {
        path: path.to_path_buf(),
        options: FileOptions::default(),
        schema: Some("shop".into()),
        table: table.into(),
        pairs: create
            .iter()
            .enumerate()
            .map(|(ix, (name, ty))| (ix, name.clone(), ty.clone()))
            .collect(),
        create: Some(create),
    }
}

/// A file into a table (the revisit's step 13): a new table made before the
/// transaction (MySQL commits before a `CREATE`), the rows in batches, a
/// failure or a cancel leaving nothing, through a session and a worker.
fn imports(server: &Server) {
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;
    use weep_db::import;
    let driver = driver(server);
    let dir = tempfile::tempdir().unwrap();
    let path = people_csv(dir.path(), 1_234, None);
    let mut session = open(server, &Options::default());
    let job = new_table_job(&path, &driver, "people");
    assert_eq!(
        job.create.as_ref().unwrap()[3].1,
        "DATETIME(6)",
        "{:?}",
        job.create
    );
    let mut told = Vec::new();
    let done = import::run(&mut session, &driver, &job, &AtomicBool::new(false), |n| {
        told.push(n)
    })
    .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!((done.rows, done.created), (1_234, true));
    assert_eq!(told, [500, 1_000, 1_234]);
    assert_eq!(
        texts(&mut session, "select count(*), sum(id) from people"),
        [["1234", "761995"]]
    );
    assert_eq!(
        texts(
            &mut session,
            "select id, `Full Name`, score, note from people where id = 3"
        ),
        [["3", "person 3", "3.5", "a\\b 'q'"]]
    );
    assert_eq!(session.transaction(), TransactionState::Idle);

    // A key the 700th row repeats: nothing is left, the table made by the
    // import dropped again, and the row named.
    let path = people_csv(dir.path(), 1_000, Some(700));
    let mut job = new_table_job(&path, &driver, "keyed");
    if let Some(create) = &mut job.create {
        create[0].1 = format!("{} PRIMARY KEY", create[0].1);
    }
    let failed =
        import::run(&mut session, &driver, &job, &AtomicBool::new(false), |_| {}).unwrap_err();
    assert_eq!(failed.row, Some(700), "{failed:?}");
    assert!(session.run("select * from keyed", 1).is_err());
    // Cancelled before its first batch: the same.
    let cancel = AtomicBool::new(true);
    let failed = import::run(&mut session, &driver, &job, &cancel, |_| {}).unwrap_err();
    assert!(failed.cancelled);
    assert!(session.run("select * from keyed", 1).is_err());
    // Into the existing table, by a worker.
    let mut job = new_table_job(&path, &driver, "people");
    job.create = None;
    let open = Open {
        driver: driver.clone(),
        target: target(server),
        options: Options::default(),
        auth: Auth::Password,
        password: Some(PASSWORD.to_string()),
        ssh_secret: None,
        home: None,
    };
    let mut worker = Worker::spawn(open, || {});
    assert!(matches!(wait(&mut worker), Event::Opened(Ok(_))));
    let id = worker.import(job, Arc::new(AtomicBool::new(false)));
    let result = loop {
        match wait(&mut worker) {
            Event::Imported {
                id: done, result, ..
            } if done == id => break result,
            _ => {}
        }
    };
    assert_eq!(result.unwrap().rows, 1_000);
    worker.close();
    assert_eq!(
        texts(&mut session, "select count(*) from people"),
        [["2234"]]
    );
}
