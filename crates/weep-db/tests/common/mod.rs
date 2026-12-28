//! What the tests against the engines share: DuckDB's library, found as
//! WEEP finds it; the join hints' check on any engine's real catalog.
#![allow(dead_code)]

pub mod plans;

/// Whether DuckDB's library is here (`weep_db::library`): on the system's
/// library path (`LD_LIBRARY_PATH` may name its folder), or, with
/// `WEEP_TEST_DUCKDB_INSTALL=1`, the pinned release installed through
/// `library::install` into `weep-test-duckdb` under the temporary folder
/// (one download of some 30 MB, kept for the next run). Without either,
/// DuckDB's tests say so and pass without running.
pub fn duckdb() -> bool {
    if std::env::var_os("WEEP_TEST_DUCKDB_INSTALL").is_some_and(|v| v == "1") {
        let own = std::env::temp_dir().join("weep-test-duckdb");
        weep_db::library::set_folder(own.clone());
        if weep_db::library::load().is_err() {
            weep_db::library::install(&own).expect("DuckDB's release installs");
        }
    }
    match weep_db::library::load() {
        Ok(_) => true,
        Err(missing) => {
            eprintln!("skipped, DuckDB's tests: {missing}");
            false
        }
    }
}

/// The join hints (`weep_db::hints`, `Kind::Join`) over the catalog the
/// engine itself gives for tables with keys, foreign keys, `NOT NULL`s and
/// a unique index: the keys as each engine reports them are what the hint
/// reads. Every engine takes this SQL (foreign keys as table constraints,
/// which MySQL needs).
pub fn join_cardinalities(session: &mut weep_db::Session, driver: &weep_db::Driver) {
    use weep_db::hints::{self, Kind, Kinds};
    for sql in [
        "create table jc_customers (id int primary key, region int)",
        "create table jc_orders (id int primary key, customer_id int not null, \
         foreign key (customer_id) references jc_customers (id))",
        "create table jc_lines (order_id int, n int, sku varchar(10), primary key (order_id, n), \
         foreign key (order_id) references jc_orders (id))",
        "create table jc_badges (code int, region int)",
        "create unique index jc_badges_code on jc_badges (code)",
    ] {
        session
            .run(sql, 10)
            .unwrap_or_else(|e| panic!("{driver:?} {sql}: {e:?}"));
    }
    let catalog = session.introspect(&[]).unwrap();
    // SQLite alone lets a composite primary key's column be NULL.
    let line_to_order = if *driver == weep_db::Driver::Sqlite {
        "0..1 ↔ 0..n"
    } else {
        "1 ↔ 0..n"
    };
    for (sql, want) in [
        (
            "select * from jc_customers c join jc_orders o on o.customer_id = c.id",
            "1 ↔ 0..n",
        ),
        (
            "select * from jc_orders o left join jc_customers c on c.id = o.customer_id",
            "0..n ↔ 1",
        ),
        (
            "select * from jc_orders o left join jc_lines l on l.order_id = o.id",
            line_to_order,
        ),
        (
            "select * from jc_customers c join jc_badges b on b.code = c.region",
            "0..n ↔ 0..1",
        ),
        (
            "select * from jc_customers c full join jc_badges b on b.region = c.region",
            "0..n ↔ 0..n",
        ),
    ] {
        if sql.contains("full join")
            && matches!(driver, weep_db::Driver::Mysql | weep_db::Driver::Mariadb)
        {
            continue;
        }
        let found: Vec<String> = hints::hints(sql, driver, Some(&catalog), Kinds::ALL)
            .into_iter()
            .filter(|h| matches!(h.kind, Kind::Join(_)))
            .map(|h| h.label)
            .collect();
        assert_eq!(found, [want], "{driver:?} {sql}");
        // The engine runs the query the hint is on.
        session
            .run(sql, 10)
            .unwrap_or_else(|e| panic!("{driver:?} {sql}: {e:?}"));
    }
}
