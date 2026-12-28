//! The query plan (the databases pack, step 18): how the database would run
//! a statement, or ran it, read from each one's own `EXPLAIN` into one tree
//! ([`Plan`]), with the database's text beside it as it came.
//!
//! | | the plan ([`Form::Plan`]) | the statement run ([`Form::Analyze`]) |
//! |---|---|---|
//! | SQLite | `EXPLAIN QUERY PLAN` | has none |
//! | DuckDB | `EXPLAIN (FORMAT JSON)` | `EXPLAIN (ANALYZE, FORMAT JSON)` |
//! | PostgreSQL | `EXPLAIN (FORMAT JSON)` | `EXPLAIN (ANALYZE, FORMAT JSON)` |
//! | MySQL | `EXPLAIN FORMAT=JSON` | `EXPLAIN ANALYZE` (its tree as text) |
//! | MariaDB | `EXPLAIN FORMAT=JSON` | `ANALYZE FORMAT=JSON` |
//!
//! A number the database does not give is absent, never guessed; what has no
//! field of its own is among a node's details under the database's own name.
//! A text of a shape not known gives a plan without a tree, whose raw text
//! is still there.
//!
//! **The analyzing form runs the statement.** The rule ([`check`], and
//! `Session::ask` which carries it out), so that nothing is written that
//! stays:
//!
//! - It always runs in a transaction of its own that is rolled back, never
//!   in one that could be committed. In an open transaction only PostgreSQL
//!   does it, in a savepoint rolled back to; the others are refused in words.
//! - A statement that reads runs in a *read-only* transaction (or
//!   savepoint), so a function in it that writes is refused by the database.
//! - A statement that writes runs on PostgreSQL and DuckDB, whose rollback
//!   takes the rows back whatever the table, and the plan says so
//!   ([`Plan::undone`]). On MySQL and MariaDB it is refused: a table of an
//!   engine without transactions would keep the change.
//! - What a rollback leaves in both: a sequence a write drew from has moved
//!   on.

use crate::connections::Driver;
use crate::script;
use crate::value::Error;
use serde_json::{Map, Value as Json};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// Planned, not run.
    Plan,
    /// Run and measured.
    Analyze,
}

/// What a node's time counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TimeOf {
    /// One loop, with the nodes under it (PostgreSQL, MySQL).
    #[default]
    LoopWithChildren,
    /// The node alone (DuckDB).
    Alone,
    /// All loops (MariaDB: a table's own, a block's with what is under it).
    AllLoops,
}

/// One step of a plan.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    /// What it does: `Seq Scan`, `Nested loop`.
    pub operation: String,
    /// The table, index or function it does it to.
    pub object: Option<String>,
    /// Its condition, key or index, shown beside it.
    pub note: Option<String>,
    /// Rows per loop, as the planner thinks and as it was.
    pub estimated_rows: Option<f64>,
    pub actual_rows: Option<f64>,
    pub loops: Option<f64>,
    /// The planner's own unit, with what is under it.
    pub cost: Option<f64>,
    /// In milliseconds; see [`Plan::time_of`].
    pub time: Option<f64>,
    /// Everything else, under the database's names.
    pub details: Vec<(String, String)>,
    pub children: Vec<Node>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// More than one where a rule made several statements of it.
    pub roots: Vec<Node>,
    /// Of the whole: the planning's time, the triggers'.
    pub facts: Vec<(String, String)>,
    /// The database's text.
    pub raw: String,
    /// The statement was run.
    pub ran: bool,
    /// It writes, and what it wrote was rolled back.
    pub undone: bool,
    pub time_of: TimeOf,
}

/// What an `EXPLAIN` answered: each row's cells as text.
pub(crate) type Rows = [Vec<Option<String>>];

/// Whether a statement that may be explained writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Reads,
    Writes,
}

/// Whether the statement can be explained in this form, and if so whether
/// it writes; the words why not.
pub fn check(sql: &str, driver: &Driver, form: Form) -> Result<Effect, Error> {
    let refuse = |words: &str| Err(Error::new(words));
    if script::split(sql, driver).len() != 1 {
        return refuse("a plan is of one statement");
    }
    let words = script::keywords_in(sql, driver);
    let first = words.first().map_or("", String::as_str);
    let has = |wanted: &[&str]| words.iter().any(|word| wanted.contains(&word.as_str()));
    let into = has(&["INTO"]);
    // `FOR UPDATE` and its kin lock rows, which a read-only transaction
    // refuses.
    let locks = words.windows(2).any(|pair| {
        pair[0] == "FOR" && matches!(pair[1].as_str(), "UPDATE" | "SHARE" | "NO" | "KEY")
    });
    let effect = match first {
        "WITH" if has(&["INSERT", "UPDATE", "DELETE", "MERGE"]) => Effect::Writes,
        "SELECT" | "WITH" | "VALUES" | "TABLE" | "FROM" => {
            if into || (locks && *driver == Driver::Postgresql) {
                Effect::Writes
            } else {
                Effect::Reads
            }
        }
        "INSERT" | "UPDATE" | "DELETE" | "REPLACE" | "MERGE" => Effect::Writes,
        "EXPLAIN" => return refuse("it is an EXPLAIN already: run it as it is"),
        "ANALYZE" if *driver == Driver::Mariadb => {
            return refuse("it is an ANALYZE already: run it as it is")
        }
        _ => return refuse("only a query or a change of rows has a plan"),
    };
    if form == Form::Plan {
        return Ok(effect);
    }
    match driver {
        Driver::Sqlite => {
            refuse("SQLite has no EXPLAIN that runs a statement: Explain Plan shows its plan")
        }
        Driver::Mysql | Driver::Mariadb
            if effect == Effect::Writes || script::hides_code(sql, driver) =>
        {
            refuse(
                "it would run the statement, which writes, and a table without transactions \
                 would keep the change: Explain Plan shows its plan without running it",
            )
        }
        Driver::Other(_) => refuse("WEEP has no plan for this database"),
        _ => Ok(effect),
    }
}

/// The `EXPLAIN` in front of the statement.
pub(crate) fn head(driver: &Driver, form: Form) -> &'static str {
    match (driver, form) {
        (Driver::Sqlite, _) => "EXPLAIN QUERY PLAN ",
        (Driver::Mysql | Driver::Mariadb, Form::Plan) => "EXPLAIN FORMAT=JSON ",
        (Driver::Mariadb, Form::Analyze) => "ANALYZE FORMAT=JSON ",
        (Driver::Mysql, Form::Analyze) => "EXPLAIN ANALYZE ",
        (_, Form::Plan) => "EXPLAIN (FORMAT JSON) ",
        (_, Form::Analyze) => "EXPLAIN (ANALYZE, FORMAT JSON) ",
    }
}

/// The plan in an `EXPLAIN`'s answer ([`head`]).
pub(crate) fn read(driver: &Driver, form: Form, rows: &Rows) -> Plan {
    let mut plan = match driver {
        Driver::Sqlite => sqlite(rows),
        _ => {
            // The text is the last column: DuckDB has the plan's kind before
            // it, PostgreSQL may give a row a line.
            let raw: Vec<&str> = rows
                .iter()
                .filter_map(|row| row.last()?.as_deref())
                .collect();
            let raw = raw.join("\n");
            let mut plan = match serde_json::from_str::<Json>(&raw) {
                Ok(json) => match driver {
                    Driver::Postgresql => postgres(&json),
                    Driver::Duckdb => duckdb(&json),
                    _ => mysql(&json, driver),
                },
                Err(_) => mysql_tree(&raw),
            };
            plan.raw = raw;
            plan
        }
    };
    plan.ran = form == Form::Analyze;
    plan
}

// ---- shared ----------------------------------------------------------------------

/// A scalar as text; none for a list of objects or an object.
fn scalar(json: &Json) -> Option<String> {
    match json {
        Json::String(text) => Some(text.clone()),
        Json::Bool(true) => Some("yes".into()),
        Json::Bool(false) => Some("no".into()),
        Json::Number(number) => Some(number.to_string()),
        Json::Array(items) => {
            let items: Option<Vec<String>> = items
                .iter()
                .map(|item| (!item.is_array()).then(|| scalar(item)).flatten())
                .collect();
            items.map(|items| items.join(", "))
        }
        Json::Null | Json::Object(_) => None,
    }
}

/// A number, or a text holding one (MySQL quotes its costs).
fn number(json: Option<&Json>) -> Option<f64> {
    match json? {
        Json::Number(number) => number.as_f64(),
        Json::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

fn text(object: &Map<String, Json>, key: &str) -> Option<String> {
    object.get(key).and_then(scalar).filter(|t| !t.is_empty())
}

/// An object's scalars, those inside its objects under `outer: inner`.
fn flatten(prefix: &str, json: &Json, out: &mut Vec<(String, String)>) {
    if let Some(value) = scalar(json) {
        if !value.is_empty() {
            out.push((prefix.to_string(), value));
        }
        return;
    }
    let under = |key: &str| match prefix {
        "" => key.to_string(),
        prefix => format!("{prefix}: {key}"),
    };
    match json {
        Json::Object(object) => {
            for (key, value) in object {
                flatten(&under(key), value, out);
            }
        }
        Json::Array(items) => {
            for (at, item) in items.iter().enumerate() {
                flatten(&under(&(at + 1).to_string()), item, out);
            }
        }
        _ => {}
    }
}

// ---- SQLite ----------------------------------------------------------------------

/// `id`, `parent`, a column not used, `detail`.
fn sqlite(rows: &Rows) -> Plan {
    let mut nodes: Vec<(i64, i64, Node, String)> = Vec::new();
    for row in rows {
        let cell = |at: usize| row.get(at).cloned().flatten().unwrap_or_default();
        let detail = cell(3);
        nodes.push((
            cell(0).parse().unwrap_or_default(),
            cell(1).parse().unwrap_or_default(),
            sqlite_node(&detail),
            detail,
        ));
    }
    fn raw(nodes: &[(i64, i64, Node, String)], parent: i64, depth: usize, out: &mut Vec<String>) {
        for (id, _, _, detail) in nodes.iter().filter(|n| n.1 == parent && n.0 != parent) {
            out.push(format!("{}{detail}", "  ".repeat(depth)));
            if depth < DEPTH {
                raw(nodes, *id, depth + 1, out);
            }
        }
    }
    fn under(nodes: &[(i64, i64, Node, String)], parent: i64, depth: usize) -> Vec<Node> {
        nodes
            .iter()
            .filter(|n| n.1 == parent && n.0 != parent && depth < DEPTH)
            .map(|(id, _, node, _)| Node {
                children: under(nodes, *id, depth + 1),
                ..node.clone()
            })
            .collect()
    }
    let mut lines = Vec::new();
    raw(&nodes, 0, 0, &mut lines);
    Plan {
        roots: under(&nodes, 0, 0),
        raw: lines.join("\n"),
        ..Plan::default()
    }
}

/// The deepest a plan is read (a text that loops, or nests past reason).
const DEPTH: usize = 200;

/// `SEARCH o USING INDEX i (a=?)`: what it does, to what, how. SQLite does
/// not quote the names in it.
fn sqlite_node(detail: &str) -> Node {
    let plain = || Node {
        operation: detail.to_string(),
        ..Node::default()
    };
    let (operation, rest) = match detail.split_once(' ') {
        Some((verb @ ("SCAN" | "SEARCH"), rest)) => (verb, rest),
        _ => match detail.strip_prefix("BLOOM FILTER ON ") {
            Some(rest) => ("BLOOM FILTER ON", rest),
            None => return plain(),
        },
    };
    if operation == "SCAN" && rest.contains("CONSTANT ROW") {
        return plain();
    }
    let cut = [" USING ", " VIRTUAL TABLE ", " LEFT-JOIN", " ("]
        .iter()
        .filter_map(|mark| rest.find(mark))
        .min()
        .unwrap_or(rest.len());
    let (object, note) = rest.split_at(cut);
    // `(subquery-1)` starts with the bracket.
    let (object, note) = match object.is_empty() {
        true => (rest, ""),
        false => (object, note.trim()),
    };
    Node {
        operation: operation.to_string(),
        object: Some(object.to_string()),
        note: (!note.is_empty()).then(|| note.to_string()),
        ..Node::default()
    }
}

// ---- PostgreSQL ------------------------------------------------------------------

fn postgres(json: &Json) -> Plan {
    let mut plan = Plan::default();
    for part in json.as_array().map(Vec::as_slice).unwrap_or_default() {
        let Some(object) = part.as_object() else {
            continue;
        };
        for (key, value) in object {
            match value {
                Json::Object(node) if key == "Plan" => plan.roots.push(postgres_node(node, 0)),
                // `Planning Time` and `Execution Time` are in milliseconds.
                Json::Number(ms) if key.ends_with(" Time") => {
                    plan.facts.push((key.clone(), format!("{ms} ms")))
                }
                _ => flatten(key, value, &mut plan.facts),
            }
        }
    }
    plan
}

fn postgres_node(object: &Map<String, Json>, depth: usize) -> Node {
    let mut node = Node {
        operation: text(object, "Node Type").unwrap_or_default(),
        estimated_rows: number(object.get("Plan Rows")),
        actual_rows: number(object.get("Actual Rows")),
        loops: number(object.get("Actual Loops")),
        cost: number(object.get("Total Cost")),
        time: number(object.get("Actual Total Time")),
        ..Node::default()
    };
    // `ModifyTable` says what it does in a key of its own.
    if node.operation == "ModifyTable" {
        if let Some(operation) = text(object, "Operation") {
            node.operation = operation;
        }
    }
    let named = ["Relation Name", "Function Name", "CTE Name", "Index Name"]
        .iter()
        .find_map(|key| text(object, key));
    let alias = text(object, "Alias");
    node.object = match (named, alias) {
        (Some(name), Some(alias)) if alias != name => Some(format!("{name} {alias}")),
        (Some(name), _) => Some(match text(object, "Schema") {
            Some(schema) => format!("{schema}.{name}"),
            None => name,
        }),
        (None, alias) => alias,
    };
    let mut notes = Vec::new();
    if let Some(kind) = text(object, "Join Type").filter(|kind| kind != "Inner") {
        notes.push(kind.to_lowercase());
    }
    notes.extend(text(object, "Subplan Name"));
    if object.contains_key("Relation Name") {
        notes.extend(text(object, "Index Name").map(|index| format!("using {index}")));
    }
    let conditions = [
        "Index Cond",
        "Recheck Cond",
        "TID Cond",
        "Hash Cond",
        "Merge Cond",
        "Join Filter",
        "Sort Key",
        "Group Key",
        "Filter",
    ];
    notes.extend(conditions.iter().find_map(|key| text(object, key)));
    node.note = (!notes.is_empty()).then(|| notes.join(", "));
    for (key, value) in object {
        match key.as_str() {
            "Node Type" | "Plan Rows" | "Actual Rows" | "Actual Loops" | "Total Cost"
            | "Actual Total Time" => {}
            "Plans" if depth < DEPTH => {
                let plans = value.as_array().map(Vec::as_slice).unwrap_or_default();
                node.children = plans
                    .iter()
                    .filter_map(Json::as_object)
                    .map(|child| postgres_node(child, depth + 1))
                    .collect();
            }
            _ => flatten(key, value, &mut node.details),
        }
    }
    node
}

// ---- DuckDB ----------------------------------------------------------------------

/// The plan is a list of its roots; the measured one an object with them
/// under `operator`, and the whole's figures beside them.
fn duckdb(json: &Json) -> Plan {
    let mut plan = Plan {
        time_of: TimeOf::Alone,
        ..Plan::default()
    };
    let nodes = |list: &Json, depth: usize| -> Vec<Node> {
        list.as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter_map(Json::as_object)
            .map(|node| duckdb_node(node, depth))
            .collect()
    };
    match json {
        Json::Array(_) => plan.roots = nodes(json, 0),
        Json::Object(object) => {
            for (key, value) in object {
                match (key.as_str(), value) {
                    ("operator", list) => {
                        plan.roots = nodes(list, 0);
                        // What wraps a measured statement is not its plan.
                        while let [Node {
                            operation,
                            children,
                            ..
                        }] = plan.roots.as_mut_slice()
                        {
                            if !matches!(operation.as_str(), "RESULT_COLLECTOR" | "EXPLAIN_ANALYZE")
                            {
                                break;
                            }
                            plan.roots = std::mem::take(children);
                        }
                    }
                    ("query", Json::Object(query)) => {
                        let mut query = query.clone();
                        query.remove("sql");
                        flatten(key, &Json::Object(query), &mut plan.facts);
                    }
                    // The parser's and each optimizer's own times: in the raw
                    // text.
                    _ => {}
                }
            }
        }
        _ => {}
    }
    plan
}

fn duckdb_node(object: &Map<String, Json>, depth: usize) -> Node {
    let empty = Map::new();
    let extra = object
        .get("extra_info")
        .and_then(Json::as_object)
        .unwrap_or(&empty);
    let note = ["Filters", "Conditions", "Order By", "Groups"]
        .iter()
        .find_map(|key| text(extra, key));
    let mut node = Node {
        operation: text(object, "name").unwrap_or_default().trim().to_string(),
        object: text(extra, "Table").or_else(|| text(extra, "Function")),
        note,
        estimated_rows: number(extra.get("Estimated Cardinality")),
        actual_rows: number(object.get("intermediate_rows")),
        // In seconds.
        time: number(object.get("timing")).map(|seconds| seconds * 1_000.),
        ..Node::default()
    };
    for (key, value) in extra {
        if key != "Estimated Cardinality" {
            flatten(key, value, &mut node.details);
        }
    }
    for (key, value) in object {
        match key.as_str() {
            "name" | "extra_info" | "intermediate_rows" | "timing" => {}
            "children" if depth < DEPTH => {
                let children = value.as_array().map(Vec::as_slice).unwrap_or_default();
                node.children = children
                    .iter()
                    .filter_map(Json::as_object)
                    .map(|child| duckdb_node(child, depth + 1))
                    .collect();
            }
            _ => flatten(key, value, &mut node.details),
        }
    }
    node
}

// ---- MySQL and MariaDB -----------------------------------------------------------

/// Either of the servers' JSON: `query_block`s with an object per step
/// (MariaDB's, MySQL's version 1), or MySQL's version 2, a tree of
/// `operation`s.
fn mysql(json: &Json, driver: &Driver) -> Plan {
    let mut plan = Plan {
        time_of: match driver {
            Driver::Mariadb => TimeOf::AllLoops,
            _ => TimeOf::LoopWithChildren,
        },
        ..Plan::default()
    };
    let Some(object) = json.as_object() else {
        return plan;
    };
    // Version 2: the plan itself, or (9.x) under `query_plan`.
    let tree = match object.get("query_plan").and_then(Json::as_object) {
        Some(inner) => Some(inner),
        None => object.contains_key("operation").then_some(object),
    };
    if let Some(tree) = tree {
        plan.roots = vec![mysql_operation(tree, 0)];
        return plan;
    }
    for (key, value) in object {
        match value {
            Json::Object(_) if key == "query_block" => {
                plan.roots.extend(mysql_step(key, value, 0));
            }
            _ => flatten(key, value, &mut plan.facts),
        }
    }
    plan
}

/// How a table is read, by the servers' `access_type`.
fn mysql_access(access: &str) -> String {
    match access {
        "ALL" => "Table scan",
        "index" => "Index scan",
        "range" => "Index range scan",
        "ref" | "ref_or_null" => "Index lookup",
        "eq_ref" => "Unique index lookup",
        "const" | "system" => "One row",
        "fulltext" => "Full-text index lookup",
        "index_merge" => "Index merge",
        other => return other.to_string(),
    }
    .to_string()
}

/// `ordering_operation` as `Ordering operation`.
fn mysql_words(key: &str) -> String {
    let words = key.replace(['_', '-'], " ");
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => words,
    }
}

/// A key's object or list as steps: one for an object or a `nested_loop`,
/// one an item for any other list.
fn mysql_step(key: &str, json: &Json, depth: usize) -> Vec<Node> {
    if depth >= DEPTH {
        return Vec::new();
    }
    match json {
        Json::Object(object) => vec![mysql_node(key, object, depth)],
        Json::Array(items) => {
            let children: Vec<Node> = items
                .iter()
                .filter_map(Json::as_object)
                .flat_map(|item| mysql_item(key, item, depth + 1))
                .collect();
            if key == "nested_loop" && children.len() > 1 {
                vec![Node {
                    operation: mysql_words(key),
                    children,
                    ..Node::default()
                }]
            } else {
                children
            }
        }
        _ => Vec::new(),
    }
}

/// An item of a list: `{"table": {...}}` is that table, and what stands
/// beside its one step belongs to it.
fn mysql_item(key: &str, item: &Map<String, Json>, depth: usize) -> Vec<Node> {
    let steps: Vec<(&String, &Json)> = item
        .iter()
        .filter(|(key, value)| is_step(key, value))
        .collect();
    let [(step, value)] = steps.as_slice() else {
        return vec![mysql_node(key, item, depth)];
    };
    let mut nodes = mysql_step(step, value, depth);
    if let Some(node) = nodes.first_mut() {
        for (key, value) in item.iter().filter(|(key, _)| key != step) {
            flatten(key, value, &mut node.details);
        }
    }
    nodes
}

/// Whether a key holds a step of the plan, not figures about one.
fn is_step(key: &str, value: &Json) -> bool {
    match value {
        Json::Object(_) => !key.ends_with("_info") && !key.ends_with("_stats"),
        Json::Array(items) => items.iter().any(Json::is_object) && !key.ends_with("_stats"),
        _ => false,
    }
}

fn mysql_node(key: &str, object: &Map<String, Json>, depth: usize) -> Node {
    let info = object.get("cost_info").and_then(Json::as_object);
    let cost = number(object.get("cost")).or_else(|| {
        let info = info?;
        number(info.get("prefix_cost")).or_else(|| number(info.get("query_cost")))
    });
    // MariaDB's times: a block's whole, a table's own in two parts.
    let time = number(object.get("r_total_time_ms")).or_else(|| {
        let table = number(object.get("r_table_time_ms"))?;
        Some(table + number(object.get("r_other_time_ms")).unwrap_or(0.))
    });
    let access = text(object, "access_type").map(|access| mysql_access(&access));
    let change = ["insert", "update", "delete", "replace"]
        .into_iter()
        .find(|key| object.get(*key).is_some_and(|value| !value.is_object()));
    let is_table = key == "table";
    let mut notes = Vec::new();
    if is_table {
        if change.is_some_and(|change| change != "insert") {
            notes.extend(access.clone().map(|access| access.to_lowercase()));
        }
        notes.extend(text(object, "key").map(|key| format!("using {key}")));
        notes.extend(text(object, "attached_condition"));
    } else {
        notes.extend(text(object, "sort_key"));
    }
    let mut node = Node {
        operation: match (change, access) {
            (Some(change), _) if is_table => mysql_words(change),
            (_, Some(access)) if is_table => access,
            _ => mysql_words(key),
        },
        object: text(object, "table_name"),
        note: (!notes.is_empty()).then(|| notes.join(", ")),
        estimated_rows: number(object.get("rows"))
            .or_else(|| number(object.get("rows_examined_per_scan"))),
        actual_rows: number(object.get("r_rows")).or_else(|| number(object.get("r_output_rows"))),
        loops: number(object.get("r_loops")),
        cost,
        time,
        ..Node::default()
    };
    for (key, value) in object {
        match key.as_str() {
            "table_name"
            | "cost"
            | "rows"
            | "rows_examined_per_scan"
            | "r_rows"
            | "r_loops"
            | "r_output_rows"
            | "r_total_time_ms" => {}
            _ if is_step(key, value) => node.children.extend(mysql_step(key, value, depth + 1)),
            _ => flatten(key, value, &mut node.details),
        }
    }
    node
}

/// A step's words in MySQL's tree: what it does, to what, the rest.
fn mysql_said(words: &str) -> (String, Option<String>, Option<String>) {
    let own = |text: &str| Some(text.trim().to_string()).filter(|text| !text.is_empty());
    for kind in [" scan on ", " lookup on "] {
        if let Some(at) = words.find(kind) {
            let operation = &words[..at + kind.len() - " on ".len()];
            // The rest of `Filter: ... scan on` is a condition's text.
            if operation.contains(':') {
                break;
            }
            let rest = &words[at + kind.len()..];
            let (object, note) = rest.split_once(' ').unwrap_or((rest, ""));
            return (operation.to_string(), own(object), own(note));
        }
    }
    match words.split_once(": ") {
        Some((operation, note)) => (operation.to_string(), None, own(note)),
        None => (words.to_string(), None, None),
    }
}

fn mysql_operation(object: &Map<String, Json>, depth: usize) -> Node {
    let words = text(object, "operation").unwrap_or_default();
    let (operation, named, note) = mysql_said(&words);
    let mut node = Node {
        operation,
        object: named,
        note,
        estimated_rows: number(object.get("estimated_rows")),
        actual_rows: number(object.get("actual_rows")),
        loops: number(object.get("actual_loops")),
        cost: number(object.get("estimated_total_cost")),
        time: number(object.get("actual_last_row_ms")),
        ..Node::default()
    };
    for (key, value) in object {
        let steps = value.as_array().map(Vec::as_slice).unwrap_or_default();
        match key.as_str() {
            "operation"
            | "estimated_rows"
            | "actual_rows"
            | "actual_loops"
            | "estimated_total_cost"
            | "actual_last_row_ms"
            | "query" => {}
            _ if depth < DEPTH && steps.iter().any(Json::is_object) => node.children.extend(
                steps
                    .iter()
                    .filter_map(Json::as_object)
                    .map(|step| mysql_operation(step, depth + 1)),
            ),
            _ => flatten(key, value, &mut node.details),
        }
    }
    node
}

/// MySQL's `EXPLAIN ANALYZE`: a line a step, `-> ` after four blanks a
/// level, its figures in brackets at the end:
/// `(cost=0.65 rows=4) (actual time=0.036..0.04 rows=4 loops=1)`.
fn mysql_tree(raw: &str) -> Plan {
    let mut steps: Vec<(usize, Node)> = Vec::new();
    for line in raw.lines() {
        let blanks = line.chars().take_while(|c| *c == ' ').count();
        let Some(mut words) = line[blanks..].strip_prefix("-> ") else {
            // A step's own text may hold a line break.
            if let Some((_, node)) = steps.last_mut().filter(|_| !line.trim().is_empty()) {
                let note = node.note.get_or_insert_default();
                note.push(' ');
                note.push_str(line.trim());
            }
            continue;
        };
        let mut node = Node::default();
        // From the end, so a bracket of the step's own words stays its own.
        while let Some((before, figures)) = words
            .trim_end()
            .strip_suffix(')')
            .and_then(|text| text.rsplit_once('('))
        {
            let actual = figures.starts_with("actual ") || figures == "never executed";
            if !actual && !figures.starts_with("cost=") && !figures.starts_with("rows=") {
                break;
            }
            if figures == "never executed" {
                node.details.push(("Ran".into(), "never".into()));
            }
            for figure in figures.split_whitespace() {
                let Some((name, value)) = figure.split_once('=') else {
                    continue;
                };
                // `0.036..0.04`: to the first row, to the last.
                let last = value.rsplit("..").next().unwrap_or(value);
                let read = last.parse().ok();
                if let Some((first, _)) = value.split_once("..") {
                    node.details
                        .push((format!("First row {name}"), first.into()));
                }
                match (name, actual) {
                    ("cost", _) => node.cost = read,
                    ("rows", false) => node.estimated_rows = read,
                    ("rows", true) => node.actual_rows = read,
                    ("time", _) => node.time = read,
                    ("loops", _) => node.loops = read,
                    _ => {}
                }
            }
            words = before;
        }
        (node.operation, node.object, node.note) = mysql_said(words.trim());
        steps.push((blanks / 4, node));
    }
    // Folded from the end: each step under the last before it that is less
    // deep.
    let mut roots: Vec<Node> = Vec::new();
    let mut open: Vec<(usize, Node)> = Vec::new();
    let close = |open: &mut Vec<(usize, Node)>, roots: &mut Vec<Node>| {
        if let Some((_, node)) = open.pop() {
            match open.last_mut() {
                Some((_, parent)) => parent.children.push(node),
                None => roots.push(node),
            }
        }
    };
    for (depth, node) in steps {
        while open.last().is_some_and(|(above, _)| *above >= depth) {
            close(&mut open, &mut roots);
        }
        open.push((depth, node));
    }
    while !open.is_empty() {
        close(&mut open, &mut roots);
    }
    Plan {
        roots,
        ..Plan::default()
    }
}

// ---- shown -----------------------------------------------------------------------

/// A node as a row of the foldable tree.
#[derive(Clone, Debug, PartialEq)]
pub struct Row<'a> {
    /// Its place: the child to take at each level.
    pub path: Vec<usize>,
    pub node: &'a Node,
    pub depth: usize,
    pub folded: bool,
}

impl Plan {
    /// The rows shown, in order, those under a folded one left out.
    pub fn rows(&self, folded: &HashSet<Vec<usize>>) -> Vec<Row<'_>> {
        fn walk<'a>(
            nodes: &'a [Node],
            path: &mut Vec<usize>,
            folded: &HashSet<Vec<usize>>,
            out: &mut Vec<Row<'a>>,
        ) {
            for (at, node) in nodes.iter().enumerate() {
                path.push(at);
                let shut = !node.children.is_empty() && folded.contains(path);
                out.push(Row {
                    path: path.clone(),
                    node,
                    depth: path.len() - 1,
                    folded: shut,
                });
                if !shut {
                    walk(&node.children, path, folded, out);
                }
                path.pop();
            }
        }
        let mut out = Vec::new();
        walk(&self.roots, &mut Vec::new(), folded, &mut out);
        out
    }

    /// The node at a path of [`Row::path`].
    pub fn at(&self, path: &[usize]) -> Option<&Node> {
        let (last, above) = path.split_last()?;
        let nodes = match above {
            [] => &self.roots,
            above => &self.at(above)?.children,
        };
        nodes.get(*last)
    }

    /// Left on a row: it is folded, or where there is nothing to fold its
    /// parent is selected. The row selected after it.
    pub fn left(&self, path: &[usize], folded: &mut HashSet<Vec<usize>>) -> Vec<usize> {
        let open = self.at(path).is_some_and(|node| !node.children.is_empty());
        if open && folded.insert(path.to_vec()) || path.len() < 2 {
            return path.to_vec();
        }
        path[..path.len() - 1].to_vec()
    }

    /// Right on a row: it is unfolded, or its first child is selected.
    pub fn right(&self, path: &[usize], folded: &mut HashSet<Vec<usize>>) -> Vec<usize> {
        let open = self.at(path).is_some_and(|node| !node.children.is_empty());
        if folded.remove(path) || !open {
            return path.to_vec();
        }
        [path, &[0]].concat()
    }

    /// Whether the statement was run for it, in words.
    pub fn state_words(&self) -> &'static str {
        match (self.ran, self.undone) {
            (false, _) => "Planned, not run",
            (true, false) => "Run, its rows not fetched",
            (true, true) => "Run, its changes rolled back",
        }
    }

    /// The figures some node has, in the order they are shown: a column no
    /// node fills is not there.
    pub fn figures(&self) -> Vec<Figure> {
        let rows = self.rows(&Default::default());
        Figure::ALL
            .into_iter()
            .filter(|figure| rows.iter().any(|row| figure.of(row.node).is_some()))
            .collect()
    }

    /// What a node's time counts, in words.
    pub fn time_words(&self) -> &'static str {
        match self.time_of {
            TimeOf::LoopWithChildren => "Milliseconds a loop, with the steps under it",
            TimeOf::Alone => "Milliseconds of the step alone",
            TimeOf::AllLoops => "Milliseconds over all loops",
        }
    }
}

impl Node {
    /// The step as text, for the clipboard: what it does, its figures and
    /// its details, a line each.
    pub fn text(&self) -> String {
        let parts = [
            Some(&self.operation),
            self.object.as_ref(),
            self.note.as_ref(),
        ];
        let words: Vec<&str> = parts.into_iter().flatten().map(String::as_str).collect();
        let mut lines = vec![words.join("  ")];
        for figure in Figure::ALL {
            let value = figure.shown(self);
            if !value.is_empty() {
                lines.push(format!("{}: {value}", figure.title()));
            }
        }
        lines.extend(
            self.details
                .iter()
                .map(|(name, value)| format!("{name}: {value}")),
        );
        lines.join("\n")
    }
}

/// A column of figures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Figure {
    Estimated,
    Actual,
    Loops,
    Cost,
    Time,
}

impl Figure {
    pub const ALL: [Figure; 5] = [
        Figure::Estimated,
        Figure::Actual,
        Figure::Loops,
        Figure::Cost,
        Figure::Time,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Figure::Estimated => "Est. rows",
            Figure::Actual => "Rows",
            Figure::Loops => "Loops",
            Figure::Cost => "Cost",
            Figure::Time => "Time, ms",
        }
    }

    fn of(self, node: &Node) -> Option<f64> {
        match self {
            Figure::Estimated => node.estimated_rows,
            Figure::Actual => node.actual_rows,
            Figure::Loops => node.loops,
            Figure::Cost => node.cost,
            Figure::Time => node.time,
        }
    }

    /// A node's figure as it is shown; empty where it has none.
    pub fn shown(self, node: &Node) -> String {
        let Some(value) = self.of(node) else {
            return String::new();
        };
        let decimals = match self {
            Figure::Time => 3,
            Figure::Cost => 2,
            _ if value.fract() == 0. => 0,
            _ => 2,
        };
        format!("{value:.decimals$}")
    }
}

#[cfg(test)]
#[path = "plan_tests.rs"]
mod tests;
