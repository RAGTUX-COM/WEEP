//! A data file imported into a table of a connection (revisit step 13).
//!
//! The source is a [`crate::datafile::Source`] (CSV or TSV with the reader's
//! options, Parquet, a spreadsheet's sheet). The target is a table that
//! exists, its columns from the catalog, or a new one made from the source's
//! columns with a type each inferred for the dialect ([`Kind::sql`]); the
//! dialect is the connection's [`Driver`].
//!
//! Columns are mapped by name ([`auto_map`]: the same name, then the same
//! name whatever its case, then the same letters and digits), each source
//! column to one target column or to none; the user changes any of it. The
//! mapping is checked whole before anything is written ([`check`]): every
//! problem at once, a blocker keeping the import from starting.
//!
//! [`run`] inserts the rows in batches of [`BATCH_ROWS`] (`INSERT ... VALUES`
//! with many rows, the values literals of the dialect as the grid's edits
//! write them) inside one transaction, the table's `CREATE` first when it is
//! new, so that a failure leaves the database as it was. Progress is told
//! after each batch, and a cancel is looked at before each. A failure rolls
//! back and says which row: a value that does not fit its column is found
//! before it is sent; one the database refuses is found by running the
//! batches before it again and that batch's rows one by one, then rolling
//! back again (this costs time only when an import fails, and works the same
//! on DuckDB, which has no savepoint).
//!
//! The import always commits its own transaction, whatever the connection's
//! mode, and refuses to start inside one the user has open.
//!
//! MySQL and MariaDB commit before a `CREATE TABLE` whatever is open, so
//! there a new table is made before the transaction, and dropped again
//! when the import fails or is cancelled.

use crate::catalog::Column as TableColumn;
use crate::connections::Driver;
use crate::datafile::{Options, Source};
use crate::edit::{self, Family};
use crate::session::{Session, TransactionState};
use crate::value::{Column, Error, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

/// Rows in one `INSERT`.
pub const BATCH_ROWS: usize = 500;
/// An `INSERT` is sent before its text passes this, whatever its rows.
pub const BATCH_BYTES: usize = 4 * 1024 * 1024;
/// Rows of a CSV file looked at for a column's type.
pub const SAMPLE_ROWS: usize = 10_000;

/// A column's type, portably: what a file names or its values show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Integer,
    Float,
    /// An exact number with its precision and scale where known.
    Decimal(Option<(u32, u32)>),
    Boolean,
    Date,
    Time,
    Timestamp,
    Text,
    Bytes,
}

impl Kind {
    /// The kind of a portable type name (`datafile`'s), None for none.
    pub fn of_name(name: &str) -> Option<Kind> {
        let upper = name.trim().to_ascii_uppercase();
        if upper.is_empty() {
            return None;
        }
        let base = upper.split('(').next().unwrap_or("").trim();
        Some(match base {
            "SMALLINT" | "INTEGER" | "INT" | "BIGINT" | "TINYINT" => Kind::Integer,
            "REAL" | "FLOAT" | "DOUBLE" | "DOUBLE PRECISION" => Kind::Float,
            "DECIMAL" | "NUMERIC" => {
                let inside = upper
                    .split_once('(')
                    .and_then(|(_, rest)| rest.strip_suffix(')'))
                    .and_then(|args| args.split_once(','))
                    .and_then(|(p, s)| Some((p.trim().parse().ok()?, s.trim().parse().ok()?)));
                Kind::Decimal(inside)
            }
            "BOOLEAN" | "BOOL" => Kind::Boolean,
            "DATE" => Kind::Date,
            "TIME" => Kind::Time,
            "TIMESTAMP" | "DATETIME" => Kind::Timestamp,
            "BLOB" | "BYTES" | "BYTEA" => Kind::Bytes,
            _ => Kind::Text,
        })
    }

    /// The portable name, as `datafile` spells a file's types.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Integer => "BIGINT",
            Kind::Float => "DOUBLE",
            Kind::Decimal(_) => "DECIMAL",
            Kind::Boolean => "BOOLEAN",
            Kind::Date => "DATE",
            Kind::Time => "TIME",
            Kind::Timestamp => "TIMESTAMP",
            Kind::Text => "TEXT",
            Kind::Bytes => "BLOB",
        }
    }

    /// The type a new table's column gets in `driver`'s dialect.
    pub fn sql(self, driver: &Driver) -> String {
        let pg = *driver == Driver::Postgresql;
        let sqlite = *driver == Driver::Sqlite;
        let duck = *driver == Driver::Duckdb;
        if driver.is_mysql() {
            return match self {
                Kind::Integer => "BIGINT".into(),
                Kind::Float => "DOUBLE".into(),
                // MySQL's decimal holds 65 digits, 30 after the point; a
                // `DECIMAL` with none is `DECIMAL(10,0)`, so a number of no
                // known size is a double, as DuckDB's.
                Kind::Decimal(Some((p, s))) if p <= 65 && s <= 30 => format!("DECIMAL({p},{s})"),
                Kind::Decimal(_) => "DOUBLE".into(),
                Kind::Boolean => "BOOLEAN".into(),
                Kind::Date => "DATE".into(),
                Kind::Time => "TIME(6)".into(),
                // `TIMESTAMP` is 1970 to 2038 and moved by the time zone.
                Kind::Timestamp => "DATETIME(6)".into(),
                Kind::Text => "LONGTEXT".into(),
                Kind::Bytes => "LONGBLOB".into(),
            };
        }
        match self {
            Kind::Integer if sqlite => "INTEGER".into(),
            Kind::Integer if pg => "bigint".into(),
            Kind::Integer => "BIGINT".into(),
            Kind::Float if sqlite => "REAL".into(),
            Kind::Float if pg => "double precision".into(),
            Kind::Float if duck => "DOUBLE".into(),
            Kind::Float => "DOUBLE PRECISION".into(),
            Kind::Decimal(_) if sqlite => "NUMERIC".into(),
            // DuckDB's decimal holds 38 digits at most.
            Kind::Decimal(Some((p, _))) if duck && p > 38 => "DOUBLE".into(),
            Kind::Decimal(Some((p, s))) if pg => format!("numeric({p},{s})"),
            Kind::Decimal(Some((p, s))) => format!("DECIMAL({p},{s})"),
            Kind::Decimal(None) if pg => "numeric".into(),
            Kind::Decimal(None) if duck => "DOUBLE".into(),
            Kind::Decimal(None) => "DECIMAL".into(),
            Kind::Boolean if pg => "boolean".into(),
            Kind::Boolean => "BOOLEAN".into(),
            Kind::Date if pg => "date".into(),
            Kind::Date => "DATE".into(),
            Kind::Time if pg => "time".into(),
            Kind::Time => "TIME".into(),
            Kind::Timestamp if pg => "timestamp".into(),
            Kind::Timestamp => "TIMESTAMP".into(),
            Kind::Text if pg => "text".into(),
            Kind::Text if duck => "VARCHAR".into(),
            Kind::Text => "TEXT".into(),
            Kind::Bytes if pg => "bytea".into(),
            Kind::Bytes => "BLOB".into(),
        }
    }

    /// What a value alone looks like; None for NULL and an empty text.
    fn of_value(value: &Value) -> Option<Kind> {
        Some(match value {
            Value::Null => return None,
            Value::Bool(_) => Kind::Boolean,
            Value::Int(_) => Kind::Integer,
            Value::Float(_) => Kind::Float,
            Value::Number(text) | Value::Text(text) | Value::Other(text) => {
                let t = text.trim();
                if t.is_empty() {
                    return None;
                }
                if crate::csv::is_number(t) {
                    match t.contains(['.', 'e', 'E']) || t.parse::<i64>().is_err() {
                        true => Kind::Float,
                        false => Kind::Integer,
                    }
                } else if matches!(t.to_ascii_lowercase().as_str(), "true" | "false") {
                    Kind::Boolean
                } else if is_date(t) {
                    Kind::Date
                } else if is_time(t) {
                    Kind::Time
                } else if t.len() > 11
                    && is_date(&t[..10])
                    && matches!(t.as_bytes()[10], b' ' | b'T')
                    && is_time(t[11..].trim_end_matches('Z'))
                {
                    Kind::Timestamp
                } else {
                    Kind::Text
                }
            }
            Value::Bytes(_) => Kind::Bytes,
        })
    }

    /// The kind a column's values share: whole numbers and numbers make
    /// numbers, dates and timestamps timestamps, anything else mixed text;
    /// a column of nothing but NULLs is text.
    pub fn of_values<'a>(values: impl Iterator<Item = &'a Value>) -> Kind {
        let mut kind = None;
        for value in values {
            let Some(this) = Kind::of_value(value) else {
                continue;
            };
            kind = Some(match (kind, this) {
                (None, this) => this,
                (Some(a), b) if a == b => a,
                (Some(Kind::Integer | Kind::Float), Kind::Integer | Kind::Float) => Kind::Float,
                (Some(Kind::Date | Kind::Timestamp), Kind::Date | Kind::Timestamp) => {
                    Kind::Timestamp
                }
                _ => return Kind::Text,
            });
        }
        kind.unwrap_or(Kind::Text)
    }
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// `YYYY-MM-DD`.
fn is_date(t: &str) -> bool {
    let b = t.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && digits(&t[..4])
        && digits(&t[5..7])
        && digits(&t[8..])
        && (1..=12).contains(&t[5..7].parse::<u8>().unwrap_or(0))
        && (1..=31).contains(&t[8..].parse::<u8>().unwrap_or(0))
}

/// `HH:MM:SS` with an optional fraction.
fn is_time(t: &str) -> bool {
    let (whole, fraction) = t.split_once('.').unwrap_or((t, "0"));
    let b = whole.as_bytes();
    b.len() == 8
        && b[2] == b':'
        && b[5] == b':'
        && digits(&whole[..2])
        && digits(&whole[3..5])
        && digits(&whole[6..])
        && digits(fraction)
}

/// Each source column's kind: by the type the file names, else from its
/// first [`SAMPLE_ROWS`] rows' values.
pub fn source_kinds(source: &Source) -> Result<Vec<Kind>, Error> {
    let columns = source.columns();
    let named: Vec<Option<Kind>> = columns
        .iter()
        .map(|c| Kind::of_name(&c.type_name))
        .collect();
    if named.iter().all(Option::is_some) {
        return Ok(named.into_iter().flatten().collect());
    }
    let mut sample: Vec<Vec<Value>> = vec![Vec::new(); columns.len()];
    let mut seen = 0;
    source.each_row(|row| {
        for (col, value) in row.into_iter().enumerate() {
            if let Some(values) = sample.get_mut(col) {
                values.push(value);
            }
        }
        seen += 1;
        seen < SAMPLE_ROWS
    })?;
    Ok(named
        .into_iter()
        .zip(sample)
        .map(|(named, values)| named.unwrap_or_else(|| Kind::of_values(values.iter())))
        .collect())
}

// ---- the mapping ---------------------------------------------------------------------

/// A name's letters and digits, lower case: `Order ID` and `order_id` meet.
fn loose(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Each source column's target column by name: the same name, else the same
/// whatever the case, else the same letters and digits; None where no
/// target column is left with such a name. A generated column is never a
/// target.
pub fn auto_map(sources: &[Column], targets: &[TableColumn]) -> Vec<Option<String>> {
    let mut taken = vec![false; targets.len()];
    let mut out = vec![None; sources.len()];
    let passes: [fn(&str, &str) -> bool; 3] = [
        |a, b| a == b,
        |a, b| a.to_lowercase() == b.to_lowercase(),
        |a, b| !loose(a).is_empty() && loose(a) == loose(b),
    ];
    for pass in passes {
        for (ix, source) in sources.iter().enumerate() {
            if out[ix].is_some() {
                continue;
            }
            let found = targets.iter().enumerate().find(|(t, target)| {
                !taken[*t] && !target.generated && pass(&source.name, &target.name)
            });
            if let Some((t, target)) = found {
                taken[t] = true;
                out[ix] = Some(target.name.clone());
            }
        }
    }
    out
}

/// What keeps an import from starting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// No source column is mapped.
    Nothing,
    /// A source column's target is no column of the table.
    NoSuchColumn { source: String, target: String },
    /// Two source columns or more go to one target.
    Claimed {
        target: String,
        sources: Vec<String>,
    },
    /// A target column computed by the database.
    Generated { target: String },
    /// A target column that is `NOT NULL` with no default gets no value.
    Required { target: String },
    /// A new table's column has no name, or one that comes twice.
    BadName { name: String },
    /// A table's name is missing.
    NoTable,
}

impl Problem {
    pub fn words(&self) -> String {
        match self {
            Problem::Nothing => "No column is mapped".into(),
            Problem::NoSuchColumn { source, target } => {
                format!("“{source}” goes to “{target}”, which the table does not have")
            }
            Problem::Claimed { target, sources } => format!(
                "“{target}” gets more than one column: {}",
                sources
                    .iter()
                    .map(|s| format!("“{s}”"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Problem::Generated { target } => {
                format!("“{target}” is computed by the database and takes no value")
            }
            Problem::Required { target } => {
                format!("“{target}” is NOT NULL with no default and gets no column")
            }
            Problem::BadName { name } if name.trim().is_empty() => {
                "A new column has no name".into()
            }
            Problem::BadName { name } => format!("“{name}” is the name of two new columns"),
            Problem::NoTable => "The table has no name".into(),
        }
    }
}

/// The mapping checked against an existing table's columns (`create`
/// false) or as a new table's (true: the targets are new names, each once).
pub fn check(
    sources: &[Column],
    mapping: &[Option<String>],
    table: &str,
    targets: &[TableColumn],
    create: bool,
) -> Vec<Problem> {
    let mut problems = Vec::new();
    if table.trim().is_empty() {
        problems.push(Problem::NoTable);
    }
    let mapped: Vec<(usize, &str)> = mapping
        .iter()
        .enumerate()
        .filter_map(|(ix, t)| Some((ix, t.as_deref()?)))
        .collect();
    if mapped.is_empty() {
        problems.push(Problem::Nothing);
    }
    let source_name = |ix: usize| sources.get(ix).map(|c| c.name.clone()).unwrap_or_default();
    let mut seen: Vec<&str> = Vec::new();
    for (ix, target) in &mapped {
        if seen.contains(target) {
            continue;
        }
        seen.push(target);
        let claimants: Vec<String> = mapped
            .iter()
            .filter(|(_, t)| t == target)
            .map(|(i, _)| source_name(*i))
            .collect();
        if create {
            if target.trim().is_empty() {
                problems.push(Problem::BadName {
                    name: String::new(),
                });
            } else if claimants.len() > 1 {
                problems.push(Problem::BadName {
                    name: target.to_string(),
                });
            }
            continue;
        }
        if claimants.len() > 1 {
            problems.push(Problem::Claimed {
                target: target.to_string(),
                sources: claimants,
            });
        }
        match targets.iter().find(|c| c.name == *target) {
            None => problems.push(Problem::NoSuchColumn {
                source: source_name(*ix),
                target: target.to_string(),
            }),
            Some(c) if c.generated => problems.push(Problem::Generated {
                target: target.to_string(),
            }),
            Some(_) => {}
        }
    }
    if !create {
        for column in targets {
            let required = column.not_null && column.default.is_none() && !column.generated;
            if required && !seen.contains(&column.name.as_str()) {
                problems.push(Problem::Required {
                    target: column.name.clone(),
                });
            }
        }
    }
    problems
}

/// A table's name for a statement, the schema before it where given.
pub fn table_name(schema: Option<&str>, table: &str, driver: &Driver) -> String {
    match schema {
        Some(schema) => format!("{}.{}", driver.quote(schema), driver.quote(table)),
        None => driver.quote(table),
    }
}

/// The `CREATE TABLE` of a new table: each column with its type.
pub fn create_sql(
    schema: Option<&str>,
    table: &str,
    columns: &[(String, String)],
    driver: &Driver,
) -> String {
    let columns: Vec<String> = columns
        .iter()
        .map(|(name, type_name)| format!("{} {type_name}", driver.quote(name)))
        .collect();
    format!(
        "CREATE TABLE {} ({})",
        table_name(schema, table, driver),
        columns.join(", ")
    )
}

/// One `INSERT` of several rows.
pub fn insert_sql(table: &str, columns: &[String], rows: &[Vec<Value>], driver: &Driver) -> String {
    let names: Vec<String> = columns.iter().map(|c| driver.quote(c)).collect();
    let mut sql = format!("INSERT INTO {table} ({}) VALUES ", names.join(", "));
    for (ix, row) in rows.iter().enumerate() {
        if ix > 0 {
            sql.push_str(", ");
        }
        sql.push('(');
        for (c, value) in row.iter().enumerate() {
            if c > 0 {
                sql.push_str(", ");
            }
            sql.push_str(&edit::literal(value, driver));
        }
        sql.push(')');
    }
    sql
}

/// A source value as its target column takes it (`family` is the column
/// type's, `edit::family`): a text a number column reads as a number, an
/// empty text as NULL in any column that is not text. A value that cannot
/// be one is an error with the reason.
pub fn convert(value: Value, family: Family, driver: &Driver) -> Result<Value, String> {
    let text = match &value {
        Value::Null => return Ok(Value::Null),
        Value::Text(t) | Value::Number(t) | Value::Other(t) => Some(t.trim().to_string()),
        _ => None,
    };
    if text.as_deref() == Some("") && !matches!(family, Family::Text | Family::None) {
        return Ok(Value::Null);
    }
    let shown = || value.to_string();
    match family {
        Family::Integer => match (&value, text.as_deref()) {
            (Value::Int(_), _) => Ok(value),
            (Value::Bool(b), _) => Ok(Value::Int((*b).into())),
            (Value::Float(f), _) if f.fract() == 0. && f.abs() < 9.0e15 => {
                Ok(Value::Int(*f as i64))
            }
            (_, Some(t)) => match t.trim_start_matches('+').parse::<i64>() {
                Ok(n) => Ok(Value::Int(n)),
                Err(_) if digits(t.trim_start_matches(['+', '-'])) => {
                    Ok(Value::Number(t.trim_start_matches('+').to_string()))
                }
                Err(_) => Err(format!("a whole number column, not “{}”", shown())),
            },
            _ => Err(format!("a whole number column, not “{}”", shown())),
        },
        Family::Float => match (&value, text.as_deref()) {
            (Value::Float(_), _) => Ok(value),
            (Value::Int(n), _) => Ok(Value::Float(*n as f64)),
            (_, Some(t)) => t
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .map(Value::Float)
                .ok_or_else(|| format!("a number column, not “{}”", shown())),
            _ => Err(format!("a number column, not “{}”", shown())),
        },
        Family::Exact => match (&value, text.as_deref()) {
            (Value::Int(_), _) => Ok(value),
            (Value::Float(f), _) if f.is_finite() => Ok(Value::Number(format!("{f:?}"))),
            (_, Some(t)) if crate::csv::is_number(t) || t.parse::<f64>().is_ok() => {
                Ok(Value::Number(t.trim_start_matches('+').to_string()))
            }
            // SQLite's NUMERIC affinity (a `DATE`, a `DATETIME`) keeps text.
            (_, Some(t)) if *driver == Driver::Sqlite => Ok(Value::Text(t.to_string())),
            _ => Err(format!("a number column, not “{}”", shown())),
        },
        Family::Bool => match (&value, text.as_deref().map(str::to_ascii_lowercase)) {
            (Value::Bool(_), _) => Ok(value),
            (Value::Int(0), _) => Ok(Value::Bool(false)),
            (Value::Int(1), _) => Ok(Value::Bool(true)),
            (_, Some(t)) => match t.as_str() {
                "true" | "t" | "yes" | "y" | "on" | "1" => Ok(Value::Bool(true)),
                "false" | "f" | "no" | "n" | "off" | "0" => Ok(Value::Bool(false)),
                _ => Err(format!("a true or false column, not “{}”", shown())),
            },
            _ => Err(format!("a true or false column, not “{}”", shown())),
        },
        Family::Bytes => Ok(value),
        Family::Text => match value {
            Value::Text(_) => Ok(value),
            other => Ok(Value::Text(other.to_string())),
        },
        Family::None => Ok(value),
    }
}

// ---- running ---------------------------------------------------------------------------

/// What an import is asked to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub path: PathBuf,
    pub options: Options,
    pub schema: Option<String>,
    pub table: String,
    /// A new table's columns with their types, made first; None: the table
    /// is there.
    pub create: Option<Vec<(String, String)>>,
    /// Each mapped source column (by index) with its target column and that
    /// column's type name (the new type, or the catalog's).
    pub pairs: Vec<(usize, String, String)>,
}

/// An import that ended well.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Imported {
    pub rows: usize,
    pub created: bool,
}

/// An import that ended otherwise; nothing it did is left.
#[derive(Clone, Debug, PartialEq)]
pub struct Failed {
    /// The row of data (from 1, a header not counted) it failed at.
    pub row: Option<usize>,
    pub error: Error,
    pub cancelled: bool,
}

impl Failed {
    fn at(row: Option<usize>, error: Error) -> Failed {
        Failed {
            row,
            error,
            cancelled: false,
        }
    }

    /// The words for the form and the log.
    pub fn words(&self) -> String {
        match (self.cancelled, self.row) {
            (true, _) => "Cancelled; nothing was imported".into(),
            (false, Some(row)) => format!(
                "Row {}: {}. Nothing was imported",
                crate::grid::thousands(row),
                self.error.message
            ),
            (false, None) => format!("{}. Nothing was imported", self.error.message),
        }
    }
}

/// The rows of a source, mapped and converted, to `f` in batches: the
/// first row's number (from 0) and the rows. `f` returns false to stop.
/// Converting a value that does not fit is an error at its row.
fn batches(
    source: &Source,
    job: &Job,
    families: &[Family],
    driver: &Driver,
    mut f: impl FnMut(usize, &[Vec<Value>], &str) -> Result<bool, Failed>,
    table: &str,
    columns: &[String],
) -> Result<(), Failed> {
    let mut batch: Vec<Vec<Value>> = Vec::with_capacity(BATCH_ROWS);
    let mut bytes = 0;
    let mut first = 0;
    let mut row_ix = 0;
    let mut failure: Option<Failed> = None;
    let mut stop = false;
    let read = source.each_row(|row| {
        let mut mapped = Vec::with_capacity(job.pairs.len());
        for ((source_col, target, _), family) in job.pairs.iter().zip(families) {
            let value = row.get(*source_col).cloned().unwrap_or(Value::Null);
            match convert(value, *family, driver) {
                Ok(v) => {
                    bytes += v.to_string().len() + 4;
                    mapped.push(v);
                }
                Err(why) => {
                    failure = Some(Failed::at(
                        Some(row_ix + 1),
                        Error::new(format!("“{target}” is {why}")),
                    ));
                    return false;
                }
            }
        }
        batch.push(mapped);
        row_ix += 1;
        if batch.len() >= BATCH_ROWS || bytes >= BATCH_BYTES {
            let sql = insert_sql(table, columns, &batch, driver);
            match f(first, &batch, &sql) {
                Ok(true) => {}
                Ok(false) => {
                    stop = true;
                    return false;
                }
                Err(e) => {
                    failure = Some(e);
                    return false;
                }
            }
            first = row_ix;
            batch.clear();
            bytes = 0;
        }
        true
    });
    if let Some(failure) = failure {
        return Err(failure);
    }
    read.map_err(|e| Failed::at(None, e))?;
    if !batch.is_empty() && !stop {
        let sql = insert_sql(table, columns, &batch, driver);
        f(first, &batch, &sql)?;
    }
    Ok(())
}

/// Runs `job` on `session`: the table made where it is new, the rows in
/// batches inside one transaction, committed at the end. `progress` hears
/// the rows sent after each batch; `cancel` is looked at before each.
pub fn run(
    session: &mut Session,
    driver: &Driver,
    job: &Job,
    cancel: &AtomicBool,
    mut progress: impl FnMut(usize),
) -> Result<Imported, Failed> {
    if session.transaction() != TransactionState::Idle {
        return Err(Failed::at(
            None,
            Error::new("A transaction is open: commit or roll back first"),
        ));
    }
    let source = Source::open(&job.path, &job.options).map_err(|e| Failed::at(None, e))?;
    let table = table_name(job.schema.as_deref(), &job.table, driver);
    let columns: Vec<String> = job.pairs.iter().map(|(_, t, _)| t.clone()).collect();
    let families: Vec<Family> = job
        .pairs
        .iter()
        .map(|(_, _, type_name)| edit::family(type_name, driver))
        .collect();
    // MySQL commits before a definition: its new table is made first, out
    // of the transaction, and dropped again where the import ends without
    // its rows.
    let made_first = driver.is_mysql() && job.create.is_some();
    if let (true, Some(create)) = (made_first, &job.create) {
        let sql = create_sql(job.schema.as_deref(), &job.table, create, driver);
        session.run(&sql, 1).map_err(|e| Failed::at(None, e))?;
    }
    let drop_made = |session: &mut Session| {
        if made_first {
            let _ = session.run(&format!("DROP TABLE {table}"), 1);
        }
    };
    let begin = |session: &mut Session| -> Result<(), Failed> {
        session.run("BEGIN", 1).map_err(|e| Failed::at(None, e))?;
        if let (false, Some(create)) = (made_first, &job.create) {
            let sql = create_sql(job.schema.as_deref(), &job.table, create, driver);
            if let Err(e) = session.run(&sql, 1) {
                let _ = session.rollback();
                return Err(Failed::at(None, e));
            }
        }
        Ok(())
    };
    if let Err(e) = begin(session) {
        drop_made(session);
        return Err(e);
    }
    let mut sent = 0;
    // The first row of the batch the database refused, and its rows.
    let mut refused: Option<(usize, Vec<Vec<Value>>, Error)> = None;
    let mut cancelled = false;
    let result = batches(
        &source,
        job,
        &families,
        driver,
        |first, rows, sql| {
            if cancel.load(Ordering::Relaxed) {
                cancelled = true;
                return Ok(false);
            }
            match session.run(sql, 1) {
                Ok(_) => {
                    sent += rows.len();
                    progress(sent);
                    Ok(true)
                }
                Err(e) => {
                    refused = Some((first, rows.to_vec(), e));
                    Ok(false)
                }
            }
        },
        &table,
        &columns,
    );
    if cancelled || cancel.load(Ordering::Relaxed) {
        let _ = session.rollback();
        drop_made(session);
        return Err(Failed {
            row: None,
            error: Error::new("cancelled"),
            cancelled: true,
        });
    }
    if let Err(failure) = result {
        let _ = session.rollback();
        drop_made(session);
        return Err(failure);
    }
    if let Some((first, rows, error)) = refused {
        let _ = session.rollback();
        let row = find_refused_row(
            session, driver, job, &source, &families, first, &rows, begin,
        )
        .map(|(row, e)| (Some(row), e))
        .unwrap_or((None, error));
        drop_made(session);
        return Err(Failed::at(row.0, row.1));
    }
    let ended = match session.commit() {
        Ok(crate::session::Ended::Committed) => Ok(Imported {
            rows: sent,
            created: job.create.is_some(),
        }),
        Ok(_) => Err(Failed::at(
            None,
            Error::new("The transaction had failed and was rolled back"),
        )),
        Err(e) => Err(Failed::at(None, e)),
    };
    if ended.is_err() {
        drop_made(session);
    }
    ended
}

/// After a batch was refused: the same import again up to that batch, then
/// its rows one at a time, the first refused found; rolled back either way.
#[allow(clippy::too_many_arguments)]
fn find_refused_row(
    session: &mut Session,
    driver: &Driver,
    job: &Job,
    source: &Source,
    families: &[Family],
    first: usize,
    rows: &[Vec<Value>],
    begin: impl Fn(&mut Session) -> Result<(), Failed>,
) -> Option<(usize, Error)> {
    begin(session).ok()?;
    let table = table_name(job.schema.as_deref(), &job.table, driver);
    let columns: Vec<String> = job.pairs.iter().map(|(_, t, _)| t.clone()).collect();
    let mut ok = true;
    if first > 0 {
        let _ = batches(
            source,
            job,
            families,
            driver,
            |start, batch, sql| {
                if start >= first {
                    return Ok(false);
                }
                // The batches stay the same as the first run's: the same rows
                // in the same order.
                let _ = batch;
                if session.run(sql, 1).is_err() {
                    ok = false;
                    return Ok(false);
                }
                Ok(true)
            },
            &table,
            &columns,
        );
    }
    let mut found = None;
    if ok {
        for (ix, row) in rows.iter().enumerate() {
            let sql = insert_sql(&table, &columns, std::slice::from_ref(row), driver);
            if let Err(e) = session.run(&sql, 1) {
                found = Some((first + ix + 1, e));
                break;
            }
        }
    }
    let _ = session.rollback();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn col(name: &str) -> Column {
        Column {
            name: name.into(),
            ..Column::default()
        }
    }

    fn tcol(name: &str, not_null: bool, default: Option<&str>) -> TableColumn {
        TableColumn {
            name: name.into(),
            type_name: "TEXT".into(),
            not_null,
            default: default.map(Into::into),
            ..TableColumn::default()
        }
    }

    #[test]
    fn kinds_from_names_and_values() {
        assert_eq!(Kind::of_name("BIGINT"), Some(Kind::Integer));
        assert_eq!(
            Kind::of_name("DECIMAL(10,2)"),
            Some(Kind::Decimal(Some((10, 2))))
        );
        assert_eq!(Kind::of_name("TIMESTAMP"), Some(Kind::Timestamp));
        assert_eq!(Kind::of_name("STRUCT"), Some(Kind::Text));
        assert_eq!(Kind::of_name(""), None);
        for kind in [
            Kind::Integer,
            Kind::Float,
            Kind::Date,
            Kind::Text,
            Kind::Bytes,
        ] {
            assert_eq!(Kind::of_name(kind.name()), Some(kind));
        }
        let t = |v: &[&str]| {
            let values: Vec<Value> = v.iter().map(|s| Value::Text(s.to_string())).collect();
            Kind::of_values(values.iter())
        };
        assert_eq!(t(&["1", "2", ""]), Kind::Integer);
        assert_eq!(t(&["1", "2.5"]), Kind::Float);
        assert_eq!(t(&["true", "FALSE"]), Kind::Boolean);
        assert_eq!(t(&["2024-01-31", ""]), Kind::Date);
        assert_eq!(t(&["2024-01-31", "2024-02-01 10:00:00"]), Kind::Timestamp);
        assert_eq!(t(&["2024-02-01T10:00:00.5Z"]), Kind::Timestamp);
        assert_eq!(t(&["10:00:00"]), Kind::Time);
        assert_eq!(t(&["1", "x"]), Kind::Text);
        assert_eq!(t(&["2024-13-01"]), Kind::Text);
        assert_eq!(t(&["007"]), Kind::Text);
        assert_eq!(t(&[]), Kind::Text);
        // Bigger than 64 bits: a number still, not a whole one.
        assert_eq!(t(&["99999999999999999999"]), Kind::Float);
    }

    #[test]
    fn types_per_dialect() {
        let all = |k: Kind| [Driver::Sqlite, Driver::Postgresql, Driver::Duckdb].map(|d| k.sql(&d));
        assert_eq!(all(Kind::Integer), ["INTEGER", "bigint", "BIGINT"]);
        assert_eq!(all(Kind::Float), ["REAL", "double precision", "DOUBLE"]);
        assert_eq!(
            all(Kind::Decimal(Some((12, 3)))),
            ["NUMERIC", "numeric(12,3)", "DECIMAL(12,3)"]
        );
        assert_eq!(all(Kind::Decimal(Some((40, 0))))[2], "DOUBLE");
        assert_eq!(all(Kind::Text), ["TEXT", "text", "VARCHAR"]);
        assert_eq!(all(Kind::Bytes), ["BLOB", "bytea", "BLOB"]);
        let my = |k: Kind| k.sql(&Driver::Mysql);
        assert_eq!(my(Kind::Decimal(Some((12, 3)))), "DECIMAL(12,3)");
        assert_eq!(my(Kind::Decimal(Some((70, 3)))), "DOUBLE");
        assert_eq!(my(Kind::Decimal(None)), "DOUBLE");
        assert_eq!(my(Kind::Timestamp), "DATETIME(6)");
        assert_eq!(my(Kind::Text), "LONGTEXT");
        assert_eq!(Kind::Bytes.sql(&Driver::Mariadb), "LONGBLOB");
        // A dialect WEEP has no arm for gets the standard's names.
        let other = Driver::Other("oracle".into());
        assert_eq!(Kind::Float.sql(&other), "DOUBLE PRECISION");
        assert_eq!(Kind::Timestamp.sql(&other), "TIMESTAMP");
    }

    #[test]
    fn columns_map_by_name() {
        let sources = [col("id"), col("Name"), col("order date"), col("extra")];
        let mut generated = tcol("total", false, None);
        generated.generated = true;
        let targets = [
            tcol("ID", true, None),
            tcol("id", true, None),
            tcol("name", false, None),
            tcol("order_date", false, None),
            generated,
        ];
        assert_eq!(
            auto_map(&sources, &targets),
            [
                Some("id".into()),
                Some("name".into()),
                Some("order_date".into()),
                None
            ]
        );
    }

    #[test]
    fn a_mapping_is_checked_whole() {
        let sources = [col("a"), col("b"), col("c")];
        let mut gen = tcol("g", false, None);
        gen.generated = true;
        let targets = [
            tcol("x", true, None),
            tcol("y", false, None),
            tcol("z", true, Some("0")),
            gen,
        ];
        let map = |m: &[Option<&str>]| -> Vec<Option<String>> {
            m.iter().map(|t| t.map(Into::into)).collect()
        };
        assert_eq!(
            check(
                &sources,
                &map(&[Some("x"), None, None]),
                "t",
                &targets,
                false
            ),
            []
        );
        let problems = check(
            &sources,
            &map(&[Some("y"), Some("y"), Some("nope")]),
            "t",
            &targets,
            false,
        );
        assert_eq!(
            problems,
            [
                Problem::Claimed {
                    target: "y".into(),
                    sources: vec!["a".into(), "b".into()]
                },
                Problem::NoSuchColumn {
                    source: "c".into(),
                    target: "nope".into()
                },
                Problem::Required { target: "x".into() },
            ]
        );
        assert_eq!(
            check(
                &sources,
                &map(&[Some("g"), Some("x"), None]),
                "t",
                &targets,
                false
            ),
            [Problem::Generated { target: "g".into() }]
        );
        assert_eq!(
            check(&sources, &map(&[None, None, None]), "", &targets, false),
            [
                Problem::NoTable,
                Problem::Nothing,
                Problem::Required { target: "x".into() }
            ]
        );
        // A new table: names given once each.
        assert_eq!(
            check(
                &sources,
                &map(&[Some("a"), Some("a"), Some(" ")]),
                "t",
                &[],
                true
            ),
            [
                Problem::BadName { name: "a".into() },
                Problem::BadName { name: "".into() }
            ]
        );
        assert!(Problem::Required { target: "x".into() }
            .words()
            .contains("NOT NULL"));
    }

    #[test]
    fn statements() {
        assert_eq!(
            create_sql(
                Some("main"),
                "t",
                &[("a b".into(), "INTEGER".into())],
                &Driver::Sqlite
            ),
            "CREATE TABLE \"main\".\"t\" (\"a b\" INTEGER)"
        );
        assert_eq!(
            create_sql(
                Some("shop"),
                "t`s",
                &[("a b".into(), "BIGINT".into())],
                &Driver::Mysql
            ),
            "CREATE TABLE `shop`.`t``s` (`a b` BIGINT)"
        );
        assert_eq!(
            insert_sql(
                "`t`",
                &["a".into()],
                &[vec![Value::Text("x\\y".into())]],
                &Driver::Mariadb
            ),
            "INSERT INTO `t` (`a`) VALUES (_utf8mb4 X'785C79')"
        );
        assert_eq!(
            insert_sql(
                "\"t\"",
                &["a".into(), "b".into()],
                &[
                    vec![Value::Int(1), Value::Text("x'y".into())],
                    vec![Value::Null, Value::Bool(true)]
                ],
                &Driver::Sqlite
            ),
            "INSERT INTO \"t\" (\"a\", \"b\") VALUES (1, 'x''y'), (NULL, TRUE)"
        );
    }

    #[test]
    fn values_are_converted_for_their_column() {
        let s = |t: &str| Value::Text(t.into());
        let d = Driver::Postgresql;
        assert_eq!(convert(s(" 12 "), Family::Integer, &d), Ok(Value::Int(12)));
        assert_eq!(convert(s(""), Family::Integer, &d), Ok(Value::Null));
        assert_eq!(convert(s(""), Family::Text, &d), Ok(s("")));
        assert!(convert(s("1.5"), Family::Integer, &d).is_err());
        assert_eq!(
            convert(s("123456789012345678901"), Family::Integer, &d),
            Ok(Value::Number("123456789012345678901".into()))
        );
        assert_eq!(
            convert(Value::Float(3.0), Family::Integer, &d),
            Ok(Value::Int(3))
        );
        assert_eq!(convert(s("2.5"), Family::Float, &d), Ok(Value::Float(2.5)));
        assert!(convert(s("x"), Family::Float, &d).is_err());
        assert_eq!(
            convert(s("1.50"), Family::Exact, &d),
            Ok(Value::Number("1.50".into()))
        );
        assert_eq!(convert(s("yes"), Family::Bool, &d), Ok(Value::Bool(true)));
        assert!(convert(s("maybe"), Family::Bool, &d).is_err());
        assert_eq!(convert(Value::Int(5), Family::Text, &d), Ok(s("5")));
        // SQLite's DATE is NUMERIC: a date stays text.
        assert_eq!(
            convert(s("2024-01-01"), Family::Exact, &Driver::Sqlite),
            Ok(s("2024-01-01"))
        );
    }
}
