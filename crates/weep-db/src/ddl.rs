//! An object's definition as SQL (Open DDL, the revisit's step 9): what a
//! table, view, index, trigger, routine or sequence would be made with,
//! read from the database's own catalog when the user asks and never
//! before (`Session::ddl`, `Worker::ddl`).
//!
//! - **SQLite** keeps each statement as written: `sqlite_master`'s `sql`.
//! - **DuckDB** prints one: the `sql` column of `duckdb_tables()`,
//!   `duckdb_views()`, `duckdb_indexes()` and `duckdb_sequences()`; a macro
//!   is put together from `duckdb_functions()`' parameters and definition.
//! - **PostgreSQL** prints a view's query (`pg_get_viewdef`), a routine
//!   (`pg_get_functiondef`), an index (`pg_get_indexdef`), a trigger
//!   (`pg_get_triggerdef`) and a constraint (`pg_get_constraintdef`), but no
//!   table or sequence: those are put together from `pg_catalog` (columns
//!   with their types, defaults, identity, generation and `NOT NULL`, then
//!   the constraints; a partition as `PARTITION OF` its parent).
//!
//! - **MySQL and MariaDB** print each with `SHOW CREATE TABLE`, `VIEW`,
//!   `PROCEDURE`, `FUNCTION`, `TRIGGER` and MariaDB's `SEQUENCE`; a table's
//!   has its indexes and keys. An index has no `SHOW CREATE`: its
//!   `CREATE INDEX` is put together from `information_schema.STATISTICS`.
//!   The server writes a table's and a trigger's name without its database.
//!
//! A table's or a view's statement is followed by those of its indexes and
//! triggers, and in PostgreSQL by its comments, so the text makes the whole
//! object again. Every statement ends with `;`. Names are written as
//! [`crate::complete::identifier`] writes them, quoted only where needed.

use crate::catalog::{flag, name, text, Row};
use crate::complete::identifier;
use crate::connections::Driver;
use crate::value::Error;
use std::path::{Path, PathBuf};

/// What kind of object a definition is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A table, whatever its kind in the catalog (a foreign, virtual or
    /// partitioned one too).
    Table,
    /// A view or a materialized view.
    View,
    Index,
    Trigger,
    Routine,
    Sequence,
}

/// One object of the catalog, by its names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Object {
    pub kind: Kind,
    /// DuckDB's database (its catalog); ignored by the others.
    pub database: Option<String>,
    pub schema: String,
    pub name: String,
    /// The table an index or a trigger is on (PostgreSQL's trigger names
    /// are the table's own).
    pub table: Option<String>,
    /// A routine's arguments as the catalog prints them
    /// (`catalog::Routine::arguments`), to tell two of one name apart.
    pub arguments: Option<String>,
}

impl Object {
    /// The name of the file the definition is shown in: the schema and the
    /// object's name, with what a file name cannot hold made `_`.
    pub fn file_name(&self) -> String {
        let flat = |text: &str| -> String {
            text.chars()
                .map(|c| {
                    if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') {
                        c
                    } else {
                        '_'
                    }
                })
                .collect()
        };
        let mut parts: Vec<String> = Vec::new();
        parts.extend(self.database.as_deref().map(flat));
        parts.push(flat(&self.schema));
        if let (Kind::Index | Kind::Trigger, Some(table)) = (self.kind, &self.table) {
            parts.push(flat(table));
        }
        parts.push(flat(&self.name));
        format!("{}.sql", parts.join("."))
    }
}

/// Where an object's definition is written to be shown: a folder beside
/// the connection's catalog cache ([`crate::cache::path`] with `.ddl` for
/// `.json`), never in the workspace, one file per object, written again at
/// each Open DDL.
pub fn path(config_dir: &Path, root: &Path, key: &str, object: &Object) -> PathBuf {
    crate::cache::path(config_dir, root, key)
        .with_extension("ddl")
        .join(object.file_name())
}

/// Writes `text` to `path` and makes it read-only, so the editor shows it
/// read-only (its rule: a file the system says cannot be written). One
/// written before is replaced.
pub fn write_read_only(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    if let Ok(meta) = std::fs::metadata(path) {
        let mut permissions = meta.permissions();
        if permissions.readonly() {
            #[allow(clippy::permissions_set_readonly_false)]
            permissions.set_readonly(false);
            std::fs::set_permissions(path, permissions)?;
        }
    }
    std::fs::write(path, text)?;
    let mut permissions = std::fs::metadata(path)?.permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(path, permissions)
}

/// A catalog query's runner: the rows of one statement, every value as
/// text (each driver's `rows`).
pub(crate) type Rows<'a> = &'a mut dyn FnMut(&str) -> Result<Vec<Row>, Error>;

/// A text as an SQL string literal.
fn literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// A statement made to end with one `;`.
fn statement(sql: &str) -> String {
    let sql = sql.trim_end();
    if sql.ends_with(';') {
        sql.to_string()
    } else {
        format!("{sql};")
    }
}

fn not_there(object: &Object) -> Error {
    let what = match object.kind {
        Kind::Table => "table",
        Kind::View => "view",
        Kind::Index => "index",
        Kind::Trigger => "trigger",
        Kind::Routine => "routine",
        Kind::Sequence => "sequence",
    };
    Error::new(format!(
        "There is no {what} {} in {} any more: refresh the catalog",
        object.name, object.schema
    ))
}

/// The definition of `object`, read through `rows` from `driver`'s
/// catalog.
pub(crate) fn read(driver: &Driver, object: &Object, rows: Rows) -> Result<String, Error> {
    let text = match driver {
        Driver::Sqlite => sqlite(object, rows)?,
        Driver::Duckdb => duckdb(object, rows)?,
        Driver::Postgresql => postgres(object, rows)?,
        Driver::Mysql | Driver::Mariadb => mysql(driver, object, rows)?,
        Driver::Other(id) => return Err(Error::new(format!("WEEP has no driver for `{id}`"))),
    };
    Ok(format!("{}\n", text.trim_end()))
}

// ---- SQLite -----------------------------------------------------------------------

fn sqlite(object: &Object, rows: Rows) -> Result<String, Error> {
    let master = format!("{}.sqlite_master", crate::catalog::quote(&object.schema));
    let kind = match object.kind {
        Kind::Table => "table",
        Kind::View => "view",
        Kind::Index => "index",
        Kind::Trigger => "trigger",
        Kind::Routine => return Err(Error::new("SQLite has no routines")),
        Kind::Sequence => return Err(Error::new("SQLite has no sequences")),
    };
    let own = rows(&format!(
        "SELECT sql FROM {master} WHERE type = {} AND name = {}",
        literal(kind),
        literal(&object.name)
    ))?;
    let Some(row) = own.first() else {
        return Err(not_there(object));
    };
    let Some(sql) = text(row, 0) else {
        // An index SQLite made for a key or a unique constraint.
        return Err(Error::new(format!(
            "{} was made by SQLite for a constraint: the table's statement has it",
            object.name
        )));
    };
    let mut out = vec![statement(&sql)];
    if matches!(object.kind, Kind::Table | Kind::View) {
        for row in rows(&format!(
            "SELECT sql FROM {master} WHERE type IN ('index', 'trigger') AND tbl_name = {} \
             AND sql IS NOT NULL ORDER BY type, name",
            literal(&object.name)
        ))? {
            out.extend(text(&row, 0).map(|sql| statement(&sql)));
        }
    }
    Ok(out.join("\n\n"))
}

// ---- DuckDB -----------------------------------------------------------------------

fn duckdb(object: &Object, rows: Rows) -> Result<String, Error> {
    let mut place = format!("schema_name = {}", literal(&object.schema));
    if let Some(database) = &object.database {
        place = format!("database_name = {} AND {place}", literal(database));
    }
    let one = |rows: Rows, sql: String| -> Result<String, Error> {
        let found = rows(&sql)?;
        let row = found.first().ok_or_else(|| not_there(object))?;
        Ok(statement(&name(row, 0)))
    };
    let named = literal(&object.name);
    match object.kind {
        Kind::Table | Kind::View => {
            let (function, column) = match object.kind {
                Kind::Table => ("duckdb_tables", "table_name"),
                _ => ("duckdb_views", "view_name"),
            };
            let mut out = vec![one(
                rows,
                format!("SELECT sql FROM {function}() WHERE {place} AND {column} = {named}"),
            )?];
            for row in rows(&format!(
                "SELECT sql FROM duckdb_indexes() WHERE {place} AND table_name = {named} \
                 AND sql IS NOT NULL ORDER BY index_name"
            ))? {
                out.extend(text(&row, 0).map(|sql| statement(&sql)));
            }
            Ok(out.join("\n\n"))
        }
        Kind::Index => one(
            rows,
            format!(
                "SELECT sql FROM duckdb_indexes() WHERE {place} AND index_name = {named} \
                 AND sql IS NOT NULL"
            ),
        ),
        Kind::Sequence => one(
            rows,
            format!("SELECT sql FROM duckdb_sequences() WHERE {place} AND sequence_name = {named}"),
        ),
        Kind::Trigger => Err(Error::new("DuckDB has no triggers")),
        Kind::Routine => {
            let found = rows(&format!(
                "SELECT database_name, function_type, to_json(parameters)::VARCHAR, \
                 macro_definition FROM duckdb_functions() \
                 WHERE {place} AND function_name = {named} AND NOT internal \
                 AND function_type IN ('macro', 'table_macro')"
            ))?;
            let parameters = |row: &Row| -> Vec<String> {
                text(row, 2)
                    .and_then(|json| serde_json::from_str(&json).ok())
                    .unwrap_or_default()
            };
            let row = found
                .iter()
                .find(|row| {
                    object
                        .arguments
                        .as_ref()
                        .is_none_or(|wanted| parameters(row).join(", ") == *wanted)
                })
                .ok_or_else(|| not_there(object))?;
            let mut parts = Vec::new();
            parts.extend(text(row, 0).map(|d| identifier(&d, &Driver::Duckdb)));
            parts.push(identifier(&object.schema, &Driver::Duckdb));
            parts.push(identifier(&object.name, &Driver::Duckdb));
            let arguments: Vec<String> = parameters(row)
                .iter()
                .map(|p| identifier(p, &Driver::Duckdb))
                .collect();
            let table = if name(row, 1) == "table_macro" {
                "TABLE "
            } else {
                ""
            };
            Ok(statement(&format!(
                "CREATE MACRO {}({}) AS {table}{}",
                parts.join("."),
                arguments.join(", "),
                name(row, 3).trim()
            )))
        }
    }
}

// ---- MySQL and MariaDB ------------------------------------------------------------

fn mysql(driver: &Driver, object: &Object, rows: Rows) -> Result<String, Error> {
    let quote = |name: &str| driver.quote(name);
    let place = |name: &str| format!("{}.{}", quote(&object.schema), quote(name));
    let schema = crate::mysql::literal(&object.schema);
    // `SHOW CREATE`'s statement, in column `at` of its one row.
    let show = |rows: Rows, what: &str, name: &str, at: usize| -> Result<String, Error> {
        let found = rows(&format!("SHOW CREATE {what} {}", place(name))).map_err(|e| {
            // No such table, routine, trigger: it was dropped meanwhile.
            match e.code.as_deref() {
                Some("1146" | "1305" | "1360" | "1347") => not_there(object),
                _ => e,
            }
        })?;
        let row = found.first().ok_or_else(|| not_there(object))?;
        text(row, at).map(|sql| statement(&sql)).ok_or_else(|| {
            Error::new(format!(
                "the server shows {} only to its owner or a user with the right to see it",
                object.name
            ))
        })
    };
    match object.kind {
        Kind::Table => {
            let mut out = vec![show(rows, "TABLE", &object.name, 1)?];
            for row in rows(&format!(
                "SELECT TRIGGER_NAME FROM information_schema.TRIGGERS                  WHERE EVENT_OBJECT_SCHEMA = {schema} AND EVENT_OBJECT_TABLE = {}                  ORDER BY ACTION_ORDER, TRIGGER_NAME",
                crate::mysql::literal(&object.name)
            ))? {
                out.push(show(rows, "TRIGGER", &name(&row, 0), 2)?);
            }
            Ok(out.join("\n\n"))
        }
        Kind::View => show(rows, "VIEW", &object.name, 1),
        Kind::Trigger => show(rows, "TRIGGER", &object.name, 2),
        Kind::Sequence => show(rows, "SEQUENCE", &object.name, 1),
        Kind::Routine => {
            let found = rows(&format!(
                "SELECT ROUTINE_TYPE FROM information_schema.ROUTINES                  WHERE ROUTINE_SCHEMA = {schema} AND ROUTINE_NAME = {}                  AND ROUTINE_TYPE IN ('PROCEDURE', 'FUNCTION')",
                crate::mysql::literal(&object.name)
            ))?;
            let row = found.first().ok_or_else(|| not_there(object))?;
            show(rows, &name(row, 0), &object.name, 2)
        }
        Kind::Index => mysql_index(driver, object, rows),
    }
}

/// An index's `CREATE INDEX`, from `information_schema.STATISTICS` (the
/// server has no `SHOW CREATE INDEX`). A key's index is its table's.
fn mysql_index(driver: &Driver, object: &Object, rows: Rows) -> Result<String, Error> {
    let quote = |name: &str| identifier(name, driver);
    let mut wanted = format!(
        "TABLE_SCHEMA = {} AND INDEX_NAME = {}",
        crate::mysql::literal(&object.schema),
        crate::mysql::literal(&object.name)
    );
    if let Some(table) = &object.table {
        wanted.push_str(&format!(
            " AND TABLE_NAME = {}",
            crate::mysql::literal(table)
        ));
    }
    let query = |expression: &str| {
        format!(
            "SELECT TABLE_NAME, NON_UNIQUE, INDEX_TYPE, COLUMN_NAME, SUB_PART, COLLATION, \
             {expression} FROM information_schema.STATISTICS WHERE {wanted} \
             ORDER BY TABLE_NAME, SEQ_IN_INDEX"
        )
    };
    // MySQL 8's functional parts have their expression; MariaDB has no
    // such column.
    let found = match rows(&query("EXPRESSION")) {
        Err(e) if e.code.as_deref() == Some("1054") => rows(&query("NULL"))?,
        found => found?,
    };
    let Some(first) = found.first() else {
        return Err(not_there(object));
    };
    if object.name == "PRIMARY" {
        return Err(Error::new(
            "the primary key is the table's: Open DDL of the table shows it",
        ));
    }
    let table = name(first, 0);
    let kind = match (name(first, 2).as_str(), flag(first, 1)) {
        ("FULLTEXT", _) => "FULLTEXT ",
        ("SPATIAL", _) => "SPATIAL ",
        (_, false) => "UNIQUE ",
        _ => "",
    };
    let parts: Vec<String> = found
        .iter()
        .filter(|row| name(row, 0) == table)
        .map(|row| {
            let mut part = match (text(row, 3), text(row, 6)) {
                (Some(column), _) => quote(&column),
                (None, Some(expression)) => format!("({expression})"),
                (None, None) => crate::catalog::EXPRESSION.to_string(),
            };
            if let Some(length) = text(row, 4) {
                part.push_str(&format!("({length})"));
            }
            if name(row, 5) == "D" {
                part.push_str(" DESC");
            }
            part
        })
        .collect();
    let using = match name(first, 2).as_str() {
        "HASH" => " USING HASH",
        _ => "",
    };
    Ok(statement(&format!(
        "CREATE {kind}INDEX {} ON {}.{} ({}){using}",
        quote(&object.name),
        quote(&object.schema),
        quote(&table),
        parts.join(", ")
    )))
}

// ---- PostgreSQL -------------------------------------------------------------------

const PG: Driver = Driver::Postgresql;

fn pg_name(schema: &str, name: &str) -> String {
    format!("{}.{}", identifier(schema, &PG), identifier(name, &PG))
}

fn postgres(object: &Object, rows: Rows) -> Result<String, Error> {
    let schema = literal(&object.schema);
    let named = literal(&object.name);
    let one = |rows: Rows, sql: String| -> Result<Row, Error> {
        rows(&sql)?
            .into_iter()
            .next()
            .ok_or_else(|| not_there(object))
    };
    match object.kind {
        Kind::Table | Kind::View => pg_relation(object, rows),
        Kind::Index => {
            let row = one(
                rows,
                format!(
                    "SELECT pg_catalog.pg_get_indexdef(c.oid) FROM pg_catalog.pg_class c \
                     JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
                     WHERE n.nspname = {schema} AND c.relname = {named} \
                     AND c.relkind IN ('i', 'I')"
                ),
            )?;
            Ok(statement(&name(&row, 0)))
        }
        Kind::Trigger => {
            let on_table = object
                .table
                .as_ref()
                .map(|table| format!(" AND c.relname = {}", literal(table)))
                .unwrap_or_default();
            let row = one(
                rows,
                format!(
                    "SELECT pg_catalog.pg_get_triggerdef(t.oid, true) FROM pg_catalog.pg_trigger t \
                     JOIN pg_catalog.pg_class c ON c.oid = t.tgrelid \
                     JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
                     WHERE n.nspname = {schema} AND t.tgname = {named}{on_table} \
                     AND NOT t.tgisinternal"
                ),
            )?;
            Ok(statement(&name(&row, 0)))
        }
        Kind::Routine => {
            let arguments = object
                .arguments
                .as_ref()
                .map(|arguments| {
                    format!(
                        " AND pg_catalog.pg_get_function_arguments(p.oid) = {}",
                        literal(arguments)
                    )
                })
                .unwrap_or_default();
            let row = one(
                rows,
                format!(
                    "SELECT p.prokind, CASE WHEN p.prokind <> 'a' \
                     THEN pg_catalog.pg_get_functiondef(p.oid) END \
                     FROM pg_catalog.pg_proc p \
                     JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace \
                     WHERE n.nspname = {schema} AND p.proname = {named}{arguments} \
                     ORDER BY p.oid LIMIT 1"
                ),
            )?;
            match text(&row, 1) {
                Some(sql) => Ok(statement(&sql)),
                None => Err(Error::new(
                    "PostgreSQL prints no definition of an aggregate",
                )),
            }
        }
        Kind::Sequence => {
            let row = one(
                rows,
                format!(
                    "SELECT pg_catalog.format_type(s.seqtypid, NULL), s.seqincrement, s.seqmin, \
                     s.seqmax, s.seqstart, s.seqcache, s.seqcycle, \
                     (SELECT pg_catalog.quote_ident(tn.nspname) || '.' || \
                       pg_catalog.quote_ident(tc.relname) || '.' || \
                       pg_catalog.quote_ident(a.attname) \
                      FROM pg_catalog.pg_depend d \
                      JOIN pg_catalog.pg_class tc ON tc.oid = d.refobjid \
                      JOIN pg_catalog.pg_namespace tn ON tn.oid = tc.relnamespace \
                      JOIN pg_catalog.pg_attribute a \
                        ON a.attrelid = d.refobjid AND a.attnum = d.refobjsubid \
                      WHERE d.classid = 'pg_catalog.pg_class'::pg_catalog.regclass \
                        AND d.objid = c.oid AND d.deptype = 'a' LIMIT 1) \
                     FROM pg_catalog.pg_sequence s \
                     JOIN pg_catalog.pg_class c ON c.oid = s.seqrelid \
                     JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
                     WHERE n.nspname = {schema} AND c.relname = {named}"
                ),
            )?;
            let sequence = pg_name(&object.schema, &object.name);
            let mut out = format!(
                "CREATE SEQUENCE {sequence}\n    AS {}\n    INCREMENT BY {}\n    MINVALUE {}\n    \
                 MAXVALUE {}\n    START WITH {}\n    CACHE {}\n    {}CYCLE;",
                name(&row, 0),
                name(&row, 1),
                name(&row, 2),
                name(&row, 3),
                name(&row, 4),
                name(&row, 5),
                if flag(&row, 6) { "" } else { "NO " }
            );
            if let Some(owner) = text(&row, 7) {
                out.push_str(&format!("\n\nALTER SEQUENCE {sequence} OWNED BY {owner};"));
            }
            Ok(out)
        }
    }
}

/// A table or a view, then its indexes, triggers and comments.
fn pg_relation(object: &Object, rows: Rows) -> Result<String, Error> {
    let wanted = match object.kind {
        Kind::View => "('v', 'm')",
        _ => "('r', 'p', 'f')",
    };
    let found = rows(&format!(
        "SELECT c.oid, c.relkind, c.relpersistence, \
         CASE WHEN c.relkind = 'p' THEN pg_catalog.pg_get_partkeydef(c.oid) END, \
         pg_catalog.obj_description(c.oid, 'pg_class'), \
         CASE WHEN c.relkind IN ('v', 'm') THEN pg_catalog.pg_get_viewdef(c.oid, true) END, \
         (SELECT pg_catalog.quote_ident(s.srvname) FROM pg_catalog.pg_foreign_table f \
          JOIN pg_catalog.pg_foreign_server s ON s.oid = f.ftserver WHERE f.ftrelid = c.oid), \
         CASE WHEN c.relispartition THEN pg_catalog.pg_get_expr(c.relpartbound, c.oid) END, \
         (SELECT pg_catalog.quote_ident(pn.nspname) || '.' || pg_catalog.quote_ident(p.relname) \
          FROM pg_catalog.pg_inherits i JOIN pg_catalog.pg_class p ON p.oid = i.inhparent \
          JOIN pg_catalog.pg_namespace pn ON pn.oid = p.relnamespace \
          WHERE i.inhrelid = c.oid AND c.relispartition LIMIT 1) \
         FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname = {} AND c.relname = {} AND c.relkind IN {wanted}",
        literal(&object.schema),
        literal(&object.name)
    ))?;
    let relation = found.first().ok_or_else(|| not_there(object))?;
    let oid = name(relation, 0);
    let kind = name(relation, 1);
    let qualified = pg_name(&object.schema, &object.name);
    let mut out = Vec::new();

    match kind.as_str() {
        "v" | "m" => {
            let what = if kind == "m" {
                "MATERIALIZED VIEW"
            } else {
                "VIEW"
            };
            let query = name(relation, 5);
            let query = query.trim().trim_end_matches(';');
            out.push(format!("CREATE {what} {qualified} AS\n{query};"));
        }
        _ => out.push(pg_table(&oid, &qualified, &kind, relation, rows)?),
    }

    let indexes = rows(&format!(
        "SELECT pg_catalog.pg_get_indexdef(i.indexrelid) FROM pg_catalog.pg_index i \
         JOIN pg_catalog.pg_class ic ON ic.oid = i.indexrelid \
         WHERE i.indrelid = {oid} AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_constraint o \
           WHERE o.conindid = i.indexrelid AND o.contype IN ('p', 'u', 'x')) \
         ORDER BY ic.relname"
    ))?;
    out.extend(indexes.iter().map(|row| statement(&name(row, 0))));
    let triggers = rows(&format!(
        "SELECT pg_catalog.pg_get_triggerdef(t.oid, true) FROM pg_catalog.pg_trigger t \
         WHERE t.tgrelid = {oid} AND NOT t.tgisinternal ORDER BY t.tgname"
    ))?;
    out.extend(triggers.iter().map(|row| statement(&name(row, 0))));

    let mut comments = Vec::new();
    if let Some(comment) = text(relation, 4) {
        let what = match kind.as_str() {
            "v" => "VIEW",
            "m" => "MATERIALIZED VIEW",
            "f" => "FOREIGN TABLE",
            _ => "TABLE",
        };
        comments.push(format!(
            "COMMENT ON {what} {qualified} IS {};",
            literal(&comment)
        ));
    }
    for row in rows(&format!(
        "SELECT a.attname, pg_catalog.col_description(a.attrelid, a.attnum) \
         FROM pg_catalog.pg_attribute a \
         WHERE a.attrelid = {oid} AND a.attnum > 0 AND NOT a.attisdropped \
         AND pg_catalog.col_description(a.attrelid, a.attnum) IS NOT NULL ORDER BY a.attnum"
    ))? {
        comments.push(format!(
            "COMMENT ON COLUMN {qualified}.{} IS {};",
            identifier(&name(&row, 0), &PG),
            literal(&name(&row, 1))
        ));
    }
    if !comments.is_empty() {
        out.push(comments.join("\n"));
    }
    Ok(out.join("\n\n"))
}

/// A table's `CREATE TABLE`, from its columns and constraints.
fn pg_table(
    oid: &str,
    qualified: &str,
    kind: &str,
    relation: &Row,
    rows: Rows,
) -> Result<String, Error> {
    let partition = text(relation, 7).zip(text(relation, 8));
    let mut lines = Vec::new();
    // A partition's columns are its parent's.
    if partition.is_none() {
        for row in rows(&format!(
            "SELECT a.attname, pg_catalog.format_type(a.atttypid, a.atttypmod), a.attnotnull, \
             pg_catalog.pg_get_expr(d.adbin, d.adrelid), a.attidentity, a.attgenerated, \
             CASE WHEN a.attcollation <> 0 AND a.attcollation <> t.typcollation \
               THEN pg_catalog.quote_ident(co.collname) END \
             FROM pg_catalog.pg_attribute a \
             LEFT JOIN pg_catalog.pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum \
             LEFT JOIN pg_catalog.pg_type t ON t.oid = a.atttypid \
             LEFT JOIN pg_catalog.pg_collation co ON co.oid = a.attcollation \
             WHERE a.attrelid = {oid} AND a.attnum > 0 AND NOT a.attisdropped \
             ORDER BY a.attnum"
        ))? {
            let mut line = format!("{} {}", identifier(&name(&row, 0), &PG), name(&row, 1));
            if let Some(collation) = text(&row, 6) {
                line.push_str(&format!(" COLLATE {collation}"));
            }
            let expression = text(&row, 3);
            match (name(&row, 5).as_str(), name(&row, 4).as_str(), expression) {
                ("s", _, Some(expression)) => {
                    line.push_str(&format!(" GENERATED ALWAYS AS ({expression}) STORED"))
                }
                ("v", _, Some(expression)) => {
                    line.push_str(&format!(" GENERATED ALWAYS AS ({expression})"))
                }
                (_, "a", _) => line.push_str(" GENERATED ALWAYS AS IDENTITY"),
                (_, "d", _) => line.push_str(" GENERATED BY DEFAULT AS IDENTITY"),
                (_, _, Some(expression)) => line.push_str(&format!(" DEFAULT {expression}")),
                _ => {}
            }
            if flag(&row, 2) {
                line.push_str(" NOT NULL");
            }
            lines.push(line);
        }
    }
    for row in rows(&format!(
        "SELECT o.conname, pg_catalog.pg_get_constraintdef(o.oid, true) \
         FROM pg_catalog.pg_constraint o \
         WHERE o.conrelid = {oid} AND o.contype IN ('p', 'u', 'c', 'f', 'x') AND o.conislocal \
         ORDER BY CASE o.contype WHEN 'p' THEN 0 WHEN 'u' THEN 1 WHEN 'c' THEN 2 \
           WHEN 'f' THEN 3 ELSE 4 END, o.conname"
    ))? {
        lines.push(format!(
            "CONSTRAINT {} {}",
            identifier(&name(&row, 0), &PG),
            name(&row, 1)
        ));
    }
    let unlogged = if name(relation, 2) == "u" {
        "UNLOGGED "
    } else {
        ""
    };
    let foreign = if kind == "f" { "FOREIGN " } else { "" };
    let body = if lines.is_empty() {
        String::new()
    } else {
        format!(" (\n    {}\n)", lines.join(",\n    "))
    };
    let mut sql = match partition {
        Some((bound, parent)) => {
            format!("CREATE {unlogged}TABLE {qualified} PARTITION OF {parent}{body}\n{bound}")
        }
        None if body.is_empty() => format!("CREATE {unlogged}{foreign}TABLE {qualified} ()"),
        None => format!("CREATE {unlogged}{foreign}TABLE {qualified}{body}"),
    };
    if let Some(key) = text(relation, 3) {
        sql.push_str(&format!("\nPARTITION BY {key}"));
    }
    if let Some(server) = text(relation, 6) {
        sql.push_str(&format!("\nSERVER {server}"));
    }
    Ok(statement(&sql))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(kind: Kind, schema: &str, name: &str) -> Object {
        Object {
            kind,
            database: None,
            schema: schema.to_string(),
            name: name.to_string(),
            table: None,
            arguments: None,
        }
    }

    #[test]
    fn a_file_is_named_by_the_schema_and_the_object() {
        assert_eq!(
            object(Kind::Table, "main", "users").file_name(),
            "main.users.sql"
        );
        let mut index = object(Kind::Index, "public", "by name");
        index.table = Some("users".to_string());
        assert_eq!(index.file_name(), "public.users.by_name.sql");
        let mut duck = object(Kind::View, "main", "a/b");
        duck.database = Some("lake".to_string());
        assert_eq!(duck.file_name(), "lake.main.a_b.sql");
    }

    #[test]
    fn a_definition_is_written_read_only_beside_the_cache_and_replaced() {
        let config = tempfile::tempdir().unwrap();
        let object = object(Kind::Table, "main", "users");
        let at = path(config.path(), Path::new("/work/shop"), "app", &object);
        assert_eq!(
            at,
            config
                .path()
                .join("db-cache/_work_shop/app.ddl/main.users.sql")
        );
        write_read_only(&at, "CREATE TABLE users (id);\n").unwrap();
        assert!(std::fs::metadata(&at).unwrap().permissions().readonly());
        write_read_only(&at, "CREATE TABLE users (id, name);\n").unwrap();
        assert_eq!(
            std::fs::read_to_string(&at).unwrap(),
            "CREATE TABLE users (id, name);\n"
        );
        assert!(std::fs::metadata(&at).unwrap().permissions().readonly());
    }

    #[test]
    fn a_statement_ends_with_one_semicolon() {
        assert_eq!(statement("CREATE TABLE t (a)"), "CREATE TABLE t (a);");
        assert_eq!(statement("CREATE TABLE t (a);\n"), "CREATE TABLE t (a);");
        assert_eq!(literal("it's"), "'it''s'");
    }

    #[test]
    fn what_a_database_has_none_of_is_said() {
        let mut never = |_: &str| -> Result<Vec<Row>, Error> { panic!("nothing is asked") };
        let e = read(
            &Driver::Sqlite,
            &object(Kind::Routine, "main", "f"),
            &mut never,
        )
        .unwrap_err();
        assert_eq!(e.message, "SQLite has no routines");
        let e = read(
            &Driver::Duckdb,
            &object(Kind::Trigger, "main", "t"),
            &mut never,
        )
        .unwrap_err();
        assert_eq!(e.message, "DuckDB has no triggers");
    }
}
