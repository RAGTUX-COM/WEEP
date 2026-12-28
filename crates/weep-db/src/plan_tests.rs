//! The readers over what each real database answered (`plan_fixtures/`, taken
//! from PostgreSQL 17.12, MariaDB 11.4.13, MySQL 8.4.11 and DuckDB 2.0.1), and
//! the rule of what may be analyzed. The engines themselves:
//! `tests/common/plans.rs`.

use super::*;

fn from(driver: Driver, form: Form, text: &str) -> Plan {
    read(&driver, form, &[vec![Some(text.to_string())]])
}

/// The tree as lines: `operation | object | note | figures`.
fn lines(plan: &Plan) -> Vec<String> {
    let figures = plan.figures();
    plan.rows(&HashSet::new())
        .iter()
        .map(|row| {
            let node = row.node;
            let mut out = format!("{}{}", "  ".repeat(row.depth), node.operation);
            for part in [&node.object, &node.note].into_iter().flatten() {
                out.push_str(" | ");
                out.push_str(part);
            }
            for figure in &figures {
                let value = figure.shown(node);
                out.push_str(&format!(" {}", if value.is_empty() { "-" } else { &value }));
            }
            out
        })
        .collect()
}

#[test]
fn sqlite_s_rows_are_a_tree() {
    let row = |id: &str, parent: &str, detail: &str| -> Vec<Option<String>> {
        [id, parent, "0", detail]
            .iter()
            .map(|cell| Some(cell.to_string()))
            .collect()
    };
    let plan = read(
        &Driver::Sqlite,
        Form::Plan,
        &[
            row("2", "0", "COMPOUND QUERY"),
            row("3", "2", "LEFT-MOST SUBQUERY"),
            row("5", "3", "SCAN orders"),
            row(
                "9",
                "3",
                "SEARCH c USING INTEGER PRIMARY KEY (rowid=?) LEFT-JOIN",
            ),
            row("20", "0", "SCAN CONSTANT ROW"),
            row("21", "0", "SCAN (subquery-1)"),
            row("22", "0", "USE TEMP B-TREE FOR ORDER BY"),
        ],
    );
    assert_eq!(
        lines(&plan),
        [
            "COMPOUND QUERY",
            "  LEFT-MOST SUBQUERY",
            "    SCAN | orders",
            "    SEARCH | c | USING INTEGER PRIMARY KEY (rowid=?) LEFT-JOIN",
            "SCAN CONSTANT ROW",
            "SCAN | (subquery-1)",
            "USE TEMP B-TREE FOR ORDER BY",
        ]
    );
    assert!(plan.figures().is_empty());
    assert!(plan
        .raw
        .starts_with("COMPOUND QUERY\n  LEFT-MOST SUBQUERY\n    SCAN"));
    // Folded, the rows under it are left out.
    let rows = plan.rows(&HashSet::from([vec![0, 0]]));
    assert_eq!(rows.len(), 5);
    assert!(rows[1].folded);
    assert_eq!(rows[2].path, [1]);
    // A row that is its own parent ends the reading.
    let looped = read(&Driver::Sqlite, Form::Plan, &[row("0", "0", "SCAN t")]);
    assert!(looped.roots.is_empty());
}

#[test]
fn the_arrows_fold_and_walk() {
    let leaf = |name: &str| Node {
        operation: name.into(),
        ..Node::default()
    };
    let plan = Plan {
        roots: vec![Node {
            children: vec![leaf("b"), leaf("c")],
            estimated_rows: Some(2.),
            details: vec![("Width".into(), "4".into())],
            ..leaf("a")
        }],
        ..Plan::default()
    };
    let mut folded = HashSet::new();
    assert_eq!(plan.left(&[0, 1], &mut folded), [0]);
    assert_eq!(plan.right(&[0], &mut folded), [0, 0]);
    assert_eq!(plan.right(&[0, 0], &mut folded), [0, 0]);
    assert!(folded.is_empty());
    assert_eq!(plan.left(&[0], &mut folded), [0]);
    assert_eq!(plan.rows(&folded).len(), 1);
    assert_eq!(plan.left(&[0], &mut folded), [0]);
    assert_eq!(plan.right(&[0], &mut folded), [0]);
    assert_eq!(plan.rows(&folded).len(), 3);
    assert_eq!(plan.roots[0].text(), "a\nEst. rows: 2\nWidth: 4");
    assert!(plan.at(&[0, 2]).is_none() && plan.at(&[]).is_none());
}

#[test]
fn postgresql_s_json_is_a_tree_with_its_figures() {
    let plan = from(
        Driver::Postgresql,
        Form::Analyze,
        include_str!("plan_fixtures/pg-analyze.json"),
    );
    let lines = lines(&plan);
    assert_eq!(lines[0], "Sort | (count(*)) DESC 1 3 1 9.31 0.127");
    assert_eq!(
        lines[4],
        "        Seq Scan | orders o | ((status)::text = 'paid'::text) 1 3 1 1.05 0.014"
    );
    assert!(lines[5].starts_with("        Index Scan | customers c | using customers_pkey, (id ="));
    assert_eq!(plan.figures(), Figure::ALL);
    assert!(plan.ran);
    let names: Vec<&str> = plan.facts.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["Planning Time", "Execution Time"]);
    let scan = &plan.roots[0].children[0].children[0].children[0].children[0];
    assert!(scan
        .details
        .contains(&("Rows Removed by Filter".into(), "1".into())));

    let delete = from(
        Driver::Postgresql,
        Form::Analyze,
        include_str!("plan_fixtures/pg-del.json"),
    );
    assert_eq!(delete.roots[0].operation, "Delete");
    assert_eq!(delete.roots[0].object.as_deref(), Some("orders"));
}

#[test]
fn duckdb_s_wrapping_steps_are_left_out() {
    let plan = from(
        Driver::Duckdb,
        Form::Analyze,
        include_str!("plan_fixtures/duckdb-del.json"),
    );
    assert_eq!(
        lines(&plan),
        [
            "DELETE - 1 0.521",
            "  SEQ_SCAN | memory.main.orders | (id = 1) 1 1 0.047",
        ]
    );
    assert_eq!(plan.time_of, TimeOf::Alone);
    let plain = from(
        Driver::Duckdb,
        Form::Plan,
        r#"[{"name": "SEQ_SCAN", "children": [], "extra_info":
            {"Table": "memory.main.t", "Estimated Cardinality": "0"}}]"#,
    );
    assert_eq!(lines(&plain), ["SEQ_SCAN | memory.main.t 0"]);
    assert!(!plain.ran);
}

#[test]
fn mariadb_s_json_is_a_tree() {
    let plan = from(
        Driver::Mariadb,
        Form::Analyze,
        include_str!("plan_fixtures/maria-analyze.txt"),
    );
    assert_eq!(
        lines(&plan),
        [
            "Query block - - 1 0.02 0.086",
            "  Filesort | count(0) desc - 3 1 - 0.011",
            "    Temporary table - - - - -",
            "      Nested loop - - - - -",
            "        Table scan | o | o.`status` = 'paid' 4 4 1 0.01 0.028",
            "        Unique index lookup | c | using PRIMARY 1 1 3 0.00 0.029",
        ]
    );
    let union = from(
        Driver::Mariadb,
        Form::Plan,
        include_str!("plan_fixtures/maria-union.json"),
    );
    let shown = lines(&union);
    assert!(
        shown[1].starts_with("  Union result | <union1,3>"),
        "{shown:#?}"
    );
    assert_eq!(
        shown.iter().filter(|l| l.contains("Query block")).count(),
        3
    );
    let delete = from(
        Driver::Mariadb,
        Form::Plan,
        include_str!("plan_fixtures/maria-del.json"),
    );
    assert_eq!(
        lines(&delete)[1],
        "  Delete | orders | index range scan, using PRIMARY, orders.`id` = 1 1"
    );
}

#[test]
fn mysql_s_three_forms_are_trees() {
    let plan = from(
        Driver::Mysql,
        Form::Plan,
        include_str!("plan_fixtures/mysql-plan.json"),
    );
    assert_eq!(
        lines(&plan),
        [
            "Query block - 1.00",
            "  Ordering operation - -",
            "    Grouping operation - -",
            "      Nested loop - -",
            "        Table scan | o | (`shop`.`o`.`status` = 'paid') 4 0.65",
            "        Unique index lookup | c | using PRIMARY 1 1.00",
        ]
    );
    for (text, first) in [
        (
            include_str!("plan_fixtures/mysql-plan2.json"),
            "Sort | count(*) DESC",
        ),
        (
            include_str!("plan_fixtures/mysql-union.json"),
            "Query block",
        ),
        (include_str!("plan_fixtures/mysql-del.json"), "Query block"),
    ] {
        let plan = from(Driver::Mysql, Form::Plan, text);
        assert!(lines(&plan)[0].starts_with(first), "{:#?}", lines(&plan));
        assert!(lines(&plan).len() > 1);
    }
    let analyzed = from(
        Driver::Mysql,
        Form::Analyze,
        include_str!("plan_fixtures/mysql-analyze.txt"),
    );
    assert_eq!(
        lines(&analyzed),
        [
            "Sort | `count(*)` DESC - 3 1 - 0.176",
            "  Table scan | <temporary> - 3 1 - 0.149",
            "    Aggregate using temporary table - 3 1 - 0.147",
            "      Nested loop inner join 1 3 1 1.00 0.069",
            "        Filter | (o.`status` = 'paid') 1 3 1 0.65 0.044",
            "          Table scan | o 4 4 1 0.65 0.040",
            "        Single-row index lookup | c | using PRIMARY (id=o.customer) 1 1 3 0.35 0.007",
        ]
    );
}

#[test]
fn a_shape_not_known_is_a_text_without_a_tree() {
    for text in [
        "",
        "nothing known",
        "{}",
        "[]",
        "[1, null]",
        "{\"a\": [[{}]]}",
    ] {
        for driver in [
            Driver::Postgresql,
            Driver::Mysql,
            Driver::Mariadb,
            Driver::Duckdb,
        ] {
            let plan = from(driver, Form::Plan, text);
            assert!(plan.roots.is_empty(), "{text}");
            assert_eq!(plan.raw, text);
        }
    }
}

#[test]
fn what_may_be_explained_and_what_analyzing_it_would_do() {
    use Effect::*;
    let pg = &Driver::Postgresql;
    for (sql, effect) in [
        ("select 1", Reads),
        ("with a as (select 1) select * from a", Reads),
        (
            "with a as (delete from t returning *) select * from a",
            Writes,
        ),
        ("select * into copy from t", Writes),
        ("select * from t for update", Writes),
        ("select * from t for no key update", Writes),
        ("insert into t values (1);", Writes),
        (
            "merge into t using s on true when matched then delete",
            Writes,
        ),
    ] {
        for form in [Form::Plan, Form::Analyze] {
            assert_eq!(check(sql, pg, form), Ok(effect), "{sql}");
        }
    }
    for (sql, driver, form) in [
        ("select 1; delete from t", pg, Form::Plan),
        ("", pg, Form::Plan),
        ("explain select 1", pg, Form::Plan),
        ("create table t as select 1", pg, Form::Analyze),
        ("execute p", pg, Form::Analyze),
        ("pragma foreign_keys = off", &Driver::Sqlite, Form::Plan),
        ("select 1", &Driver::Sqlite, Form::Analyze),
        ("delete from t", &Driver::Mysql, Form::Analyze),
        ("delete from t", &Driver::Mariadb, Form::Analyze),
        ("select 1 into outfile 'x'", &Driver::Mysql, Form::Analyze),
        ("select /*! 1 into @a */", &Driver::Mysql, Form::Analyze),
        ("/*! delete from t */", &Driver::Mysql, Form::Analyze),
        ("analyze format=json select 1", &Driver::Mariadb, Form::Plan),
        ("copy t to 'x'", &Driver::Duckdb, Form::Analyze),
        ("attach 'x' as x", &Driver::Duckdb, Form::Analyze),
    ] {
        assert!(check(sql, driver, form).is_err(), "{driver:?} {sql}");
    }
    assert_eq!(
        check("delete from t", &Driver::Mysql, Form::Plan),
        Ok(Writes)
    );
    assert_eq!(check("from t", &Driver::Duckdb, Form::Analyze), Ok(Reads));
}
