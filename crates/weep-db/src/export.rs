//! A result's rows written out in a format (revisit step 13): the grid's
//! export menu, a file table's whole export, and the agents' export (the MCP
//! lane) all go through [`Writer`].
//!
//! The formats are the cheap and useful ones, each a few lines over what the
//! grid already had, with no crate added:
//! - CSV (RFC 4180, as before): what every tool reads.
//! - TSV: what a spreadsheet pastes and `cut` and `awk` split.
//! - JSON: an array of objects by column name, numbers as numbers and NULL
//!   as `null`: what scripts and web tools eat.
//! - Markdown: a GFM table for an issue, a review or a document.
//! - SQL `INSERT` statements: rows moved to another database or kept as a
//!   fixture, one statement a row in the connection's dialect, into the
//!   table the result came from when it came from one.
//!
//! Left out: XLSX and Parquet (each a writer crate in the binary, and the
//! files read back as tables already), HTML and XML (nothing reads them
//! that does not read one of the above).

use crate::connections::Driver;
use crate::edit;
use crate::grid::csv_field;
use crate::value::{Column, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    Csv,
    Tsv,
    Json,
    Markdown,
    SqlInserts,
}

impl Format {
    pub const ALL: [Format; 5] = [
        Format::Csv,
        Format::Tsv,
        Format::Json,
        Format::Markdown,
        Format::SqlInserts,
    ];

    /// The file extension, without the dot.
    pub fn extension(self) -> &'static str {
        match self {
            Format::Csv => "csv",
            Format::Tsv => "tsv",
            Format::Json => "json",
            Format::Markdown => "md",
            Format::SqlInserts => "sql",
        }
    }

    /// The format's name in a menu.
    pub fn label(self) -> &'static str {
        match self {
            Format::Csv => "CSV",
            Format::Tsv => "TSV",
            Format::Json => "JSON",
            Format::Markdown => "Markdown",
            Format::SqlInserts => "SQL INSERT Statements",
        }
    }

    /// A short name for an id or an agent's argument: `csv`, `tsv`, `json`,
    /// `markdown`, `sql-inserts`.
    pub fn id(self) -> &'static str {
        match self {
            Format::Csv => "csv",
            Format::Tsv => "tsv",
            Format::Json => "json",
            Format::Markdown => "markdown",
            Format::SqlInserts => "sql-inserts",
        }
    }

    pub fn from_id(id: &str) -> Option<Format> {
        Format::ALL.into_iter().find(|f| f.id() == id)
    }

    /// The format a file name's extension asks for.
    pub fn of_extension(ext: &str) -> Option<Format> {
        match ext.to_ascii_lowercase().as_str() {
            "csv" => Some(Format::Csv),
            "tsv" | "tab" => Some(Format::Tsv),
            "json" => Some(Format::Json),
            "md" | "markdown" => Some(Format::Markdown),
            "sql" => Some(Format::SqlInserts),
            _ => None,
        }
    }
}

/// The table a result's rows are, when every column says it is one table's:
/// its schema where known, and its name.
pub fn origin_table(columns: &[Column]) -> Option<(Option<String>, String)> {
    let first = columns.first()?.origin.as_ref()?;
    columns
        .iter()
        .all(|c| {
            c.origin
                .as_ref()
                .is_some_and(|o| o.table == first.table && o.schema == first.schema)
        })
        .then(|| (first.schema.clone(), first.table.clone()))
}

/// A name for an `INSERT`, each part quoted in the dialect's quotes.
fn qualified(schema: Option<&str>, table: &str, driver: &Driver) -> String {
    match schema {
        Some(schema) => format!("{}.{}", driver.quote(schema), driver.quote(table)),
        None => driver.quote(table),
    }
}

/// Writes rows in a format, a row at a time, so a whole file streams.
pub struct Writer {
    format: Format,
    names: Vec<String>,
    /// SQL: the table's quoted name and the column list.
    table: String,
    columns_sql: String,
    driver: Driver,
    rows: usize,
}

impl Writer {
    /// `table` is the `INSERT`'s target (schema, name), the result's own
    /// table when None and it has one, else `result`; `driver` the dialect
    /// of its literals.
    pub fn new(
        format: Format,
        columns: &[Column],
        table: Option<(Option<String>, String)>,
        driver: &Driver,
    ) -> Writer {
        let names: Vec<String> = columns.iter().map(|c| c.name.clone()).collect();
        let (schema, name) = table
            .or_else(|| origin_table(columns))
            .unwrap_or((None, "result".to_string()));
        let columns_sql = names
            .iter()
            .map(|n| driver.quote(n))
            .collect::<Vec<_>>()
            .join(", ");
        Writer {
            format,
            names,
            table: qualified(schema.as_deref(), &name, driver),
            columns_sql,
            driver: driver.clone(),
            rows: 0,
        }
    }

    /// Rows written so far.
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// What comes before the rows: the header, JSON's bracket.
    pub fn head(&mut self, out: &mut String) {
        match self.format {
            Format::Csv => line(out, self.names.iter().map(|n| csv_field(n)), ",", "\r\n"),
            Format::Tsv => line(out, self.names.iter().map(|n| tsv_field(n)), "\t", "\n"),
            Format::Markdown => {
                let names = self.names.iter().map(|n| markdown_cell(n));
                out.push_str("| ");
                line(out, names, " | ", " |\n");
                out.push('|');
                for _ in &self.names {
                    out.push_str(" --- |");
                }
                out.push('\n');
            }
            Format::Json => out.push('['),
            Format::SqlInserts => {}
        }
    }

    pub fn row(&mut self, values: &[Value], out: &mut String) {
        let first = self.rows == 0;
        self.rows += 1;
        let text = |v: &Value| v.to_string();
        match self.format {
            Format::Csv => line(out, values.iter().map(|v| csv_field(&text(v))), ",", "\r\n"),
            Format::Tsv => line(out, values.iter().map(|v| tsv_field(&text(v))), "\t", "\n"),
            Format::Markdown => {
                out.push_str("| ");
                line(
                    out,
                    values.iter().map(|v| markdown_cell(&text(v))),
                    " | ",
                    " |\n",
                );
            }
            Format::Json => {
                out.push_str(if first { "\n  {" } else { ",\n  {" });
                let keys = unique_keys(&self.names);
                for (ix, (key, value)) in keys.iter().zip(values).enumerate() {
                    if ix > 0 {
                        out.push_str(", ");
                    }
                    out.push_str(&json_string(key));
                    out.push_str(": ");
                    out.push_str(&json_value(value));
                }
                out.push('}');
            }
            Format::SqlInserts => {
                let literals: Vec<String> = values
                    .iter()
                    .map(|v| edit::literal(v, &self.driver))
                    .collect();
                out.push_str(&format!(
                    "INSERT INTO {} ({}) VALUES ({});\n",
                    self.table,
                    self.columns_sql,
                    literals.join(", ")
                ));
            }
        }
    }

    /// What ends the text: JSON's bracket.
    pub fn tail(&mut self, out: &mut String) {
        if self.format == Format::Json {
            out.push_str(if self.rows == 0 { "]\n" } else { "\n]\n" });
        }
    }
}

/// Rows in `format`, whole.
pub fn export<'a>(
    format: Format,
    columns: &[Column],
    rows: impl IntoIterator<Item = &'a [Value]>,
    table: Option<(Option<String>, String)>,
    driver: &Driver,
) -> String {
    let mut writer = Writer::new(format, columns, table, driver);
    let mut out = String::new();
    writer.head(&mut out);
    for row in rows {
        writer.row(row, &mut out);
    }
    writer.tail(&mut out);
    out
}

fn line(out: &mut String, fields: impl Iterator<Item = String>, between: &str, end: &str) {
    for (ix, field) in fields.enumerate() {
        if ix > 0 {
            out.push_str(between);
        }
        out.push_str(&field);
    }
    out.push_str(end);
}

/// A field of a tab-separated row: one holding a tab, a quote or a line end
/// in quotes with its quotes doubled.
pub fn tsv_field(text: &str) -> String {
    match text.contains(['\t', '"', '\n', '\r']) {
        true => format!("\"{}\"", text.replace('"', "\"\"")),
        false => text.to_string(),
    }
}

/// A Markdown table's cell: a bar escaped, a line end as `<br>`.
fn markdown_cell(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('|', "\\|")
        .replace("\r\n", "<br>")
        .replace(['\n', '\r'], "<br>")
}

fn json_string(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into())
}

/// A value in JSON: numbers as numbers (an exact one as written, so no digit
/// is lost), NULL as `null`, everything else as its text.
fn json_value(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Int(n) => n.to_string(),
        Value::Float(n) if n.is_finite() => format!("{n:?}"),
        Value::Number(text) if serde_json::from_str::<serde_json::Number>(text).is_ok() => {
            text.clone()
        }
        other => json_string(&other.to_string()),
    }
}

/// Column names as object keys: a name that comes again gets `_2`, `_3`.
fn unique_keys(names: &[String]) -> Vec<String> {
    let mut keys: Vec<String> = Vec::with_capacity(names.len());
    for name in names {
        let mut key = name.clone();
        let mut n = 2;
        while keys.contains(&key) {
            key = format!("{name}_{n}");
            n += 1;
        }
        keys.push(key);
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::Origin;

    fn columns(names: &[&str]) -> Vec<Column> {
        names
            .iter()
            .map(|n| Column {
                name: n.to_string(),
                ..Column::default()
            })
            .collect()
    }

    fn rows() -> Vec<Vec<Value>> {
        vec![
            vec![Value::Int(1), Value::Text("a|b".into()), Value::Null],
            vec![
                Value::Float(2.5),
                Value::Text("it's\n\"x\"".into()),
                Value::Number("12345678901234567890.5".into()),
            ],
        ]
    }

    fn run(format: Format, table: Option<(Option<String>, String)>) -> String {
        let rows = rows();
        export(
            format,
            &columns(&["id", "name", "n"]),
            rows.iter().map(Vec::as_slice),
            table,
            &Driver::Sqlite,
        )
    }

    #[test]
    fn csv_and_tsv() {
        assert_eq!(
            run(Format::Csv, None),
            "id,name,n\r\n1,a|b,\r\n2.5,\"it's\n\"\"x\"\"\",12345678901234567890.5\r\n"
        );
        assert_eq!(
            run(Format::Tsv, None),
            "id\tname\tn\n1\ta|b\t\n2.5\t\"it's\n\"\"x\"\"\"\t12345678901234567890.5\n"
        );
    }

    #[test]
    fn json_keeps_numbers_and_nulls() {
        let text = run(Format::Json, None);
        assert_eq!(
            text,
            "[\n  {\"id\": 1, \"name\": \"a|b\", \"n\": null},\n  {\"id\": 2.5, \"name\": \"it's\\n\\\"x\\\"\", \"n\": 12345678901234567890.5}\n]\n"
        );
        let parsed: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed[1]["name"], "it's\n\"x\"");
        // No rows: an empty array.
        let empty = export(Format::Json, &columns(&["a"]), [], None, &Driver::Sqlite);
        assert_eq!(empty, "[]\n");
        // A name twice.
        assert_eq!(
            unique_keys(&["id".into(), "id".into(), "id_2".into()]),
            ["id", "id_2", "id_2_2"]
        );
    }

    #[test]
    fn markdown_escapes_bars_and_line_ends() {
        assert_eq!(
            run(Format::Markdown, None),
            "| id | name | n |\n| --- | --- | --- |\n| 1 | a\\|b |  |\n| 2.5 | it's<br>\"x\" | 12345678901234567890.5 |\n"
        );
    }

    #[test]
    fn inserts_name_the_table() {
        assert_eq!(
            run(Format::SqlInserts, Some((Some("main".into()), "people".into()))),
            "INSERT INTO \"main\".\"people\" (\"id\", \"name\", \"n\") VALUES (1, 'a|b', NULL);\n\
             INSERT INTO \"main\".\"people\" (\"id\", \"name\", \"n\") VALUES (2.5, 'it''s\n\"x\"', 12345678901234567890.5);\n"
        );
        // The result's own table when every column is its.
        let mut cols = columns(&["id", "name"]);
        for c in &mut cols {
            c.origin = Some(Origin {
                schema: Some("public".into()),
                table: "t".into(),
                column: c.name.clone(),
            });
        }
        assert_eq!(
            origin_table(&cols),
            Some((Some("public".into()), "t".into()))
        );
        let text = export(
            Format::SqlInserts,
            &cols,
            [[Value::Int(1), Value::Text("a\\b".into())].as_slice()],
            None,
            &Driver::Postgresql,
        );
        assert_eq!(
            text,
            "INSERT INTO \"public\".\"t\" (\"id\", \"name\") VALUES (1, E'a\\\\b');\n"
        );
        // MySQL's names in backticks, a backslash's text as its bytes.
        let text = export(
            Format::SqlInserts,
            &cols,
            [[Value::Int(1), Value::Text("a\\b".into())].as_slice()],
            None,
            &Driver::Mysql,
        );
        assert_eq!(
            text,
            "INSERT INTO `public`.`t` (`id`, `name`) VALUES (1, _utf8mb4 X'615C62');\n"
        );
        // Two tables: no origin, `result`.
        cols[1].origin.as_mut().unwrap().table = "u".into();
        assert_eq!(origin_table(&cols), None);
        let text = export(Format::SqlInserts, &cols, [], None, &Driver::Sqlite);
        assert_eq!(text, "");
    }

    #[test]
    fn formats_by_extension_and_id() {
        for f in Format::ALL {
            assert_eq!(Format::of_extension(f.extension()), Some(f));
            assert_eq!(Format::from_id(f.id()), Some(f));
        }
        assert_eq!(Format::of_extension("TXT"), None);
    }
}
