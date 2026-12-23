//! A connection through the clipboard (the revisit's step 12): Copy puts
//! WEEP's JSON row on it, Paste takes that row (or several, or a whole
//! connections file) and DataGrip's data source XML.
//!
//! **Why WEEP's JSON row is what Copy writes**: it is the format of the file
//! itself, so it carries every key a row can have (the options, `ssl`,
//! `ssh`, `properties`, the keys WEEP does not know) where DataGrip's XML
//! has no place for most of them; it pastes into a connections file by hand
//! as it is; and it never holds a password, as the file never does. The row
//! is copied without its `id` (a paste is a new connection, with an id of
//! its own) and without the user's part (the user's name is the copier's,
//! not the reader's). DataGrip's XML is read on Paste so a data source
//! copied in DataGrip comes across (`datagrip`).

use crate::connections::{Connection, Local};
use crate::datagrip;
use serde_json::Value;
use std::path::Path;

/// The text Copy puts on the clipboard: the row as the shared file writes
/// it, without its id and without any password.
pub fn copy_text(connection: &Connection) -> String {
    let mut row = connection.without_passwords();
    row.id.clear();
    let mut text = serde_json::to_string_pretty(&row).unwrap_or_default();
    text.push('\n');
    text
}

/// What Paste found on the clipboard.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pasted {
    pub rows: Vec<(Connection, Local)>,
    /// The connections left out: the name and why.
    pub skipped: Vec<(String, String)>,
    /// The passwords found and left out.
    pub passwords: usize,
    /// The connections taken with something left out: the name and what.
    pub notes: Vec<(String, String)>,
}

/// Reads the clipboard's text: WEEP's row (an object), rows (an array) or
/// a connections file (`{"connections": [...]}`), or DataGrip's XML.
/// `root` is the workspace (DataGrip's `$PROJECT_DIR$`, and the folder a
/// file inside it is kept relative to).
pub fn paste(text: &str, root: &Path) -> Result<Pasted, String> {
    let trimmed = text.trim_start();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return paste_json(trimmed);
    }
    if trimmed.contains("<data-source") {
        let imported = datagrip::parse(trimmed, None, root, root)?;
        return Ok(Pasted {
            rows: imported.rows,
            skipped: imported.skipped,
            passwords: imported.passwords,
            notes: imported.notes,
        });
    }
    Err("the clipboard holds no connection: WEEP's JSON row or DataGrip's data source".to_string())
}

fn paste_json(text: &str) -> Result<Pasted, String> {
    let value: Value =
        serde_json::from_str(text).map_err(|e| format!("the clipboard's JSON: {e}"))?;
    let rows: Vec<Value> = match value {
        Value::Array(rows) => rows,
        Value::Object(ref map) if map.get("connections").is_some_and(Value::is_array) => {
            map["connections"].as_array().cloned().unwrap_or_default()
        }
        Value::Object(_) => vec![value],
        _ => Vec::new(),
    };
    if rows.is_empty() {
        return Err("the clipboard's JSON holds no connection".to_string());
    }
    let mut out = Pasted::default();
    for (ix, row) in rows.into_iter().enumerate() {
        let names_driver = row.get("driver").is_some();
        let mut connection: Connection = match serde_json::from_value(row) {
            Ok(connection) => connection,
            Err(e) => {
                out.skipped
                    .push((format!("connection {}", ix + 1), e.to_string()));
                continue;
            }
        };
        if !names_driver {
            connection.driver_from_url();
        }
        let shown = if connection.name.is_empty() {
            format!("connection {}", ix + 1)
        } else {
            connection.name.clone()
        };
        if !connection.driver.is_supported() {
            let why = format!("WEEP has no driver for `{}`", connection.driver.id());
            out.skipped.push((shown, why));
            continue;
        }
        if connection.file.is_none()
            && connection.host.is_none()
            && connection.url.is_none()
            && connection.database.is_none()
        {
            out.skipped
                .push((shown, "it names no file, host or URL".to_string()));
            continue;
        }
        out.passwords += connection.leaks().len();
        out.rows
            .push((connection.without_passwords(), Local::default()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connections::{Driver, SharedFile};

    #[test]
    fn copy_is_the_row_without_its_id_or_a_password() {
        let file = SharedFile::parse(
            r#"{"connections": [{"id": "6f0c", "name": "app", "driver": "postgresql",
                "url": "postgresql://ann:hunter2@db/app", "options": {"readOnly": true},
                "ssl": {"mode": "verify-ca"}, "team": "shop"}]}"#,
        )
        .unwrap();
        let text = copy_text(&file.connections[0]);
        assert!(
            !text.contains("hunter2") && !text.contains("6f0c"),
            "{text}"
        );
        assert!(
            text.contains("verify-ca") && text.contains("team"),
            "{text}"
        );
        // And it pastes back as the same row, but for the id.
        let pasted = paste(&text, Path::new("/w")).unwrap();
        let (row, local) = &pasted.rows[0];
        assert_eq!(row.id, "");
        assert_eq!(row.name, "app");
        assert!(row.options.read_only);
        assert_eq!(row.url.as_deref(), Some("postgresql://ann@db/app"));
        assert_eq!(local, &Local::default());
    }

    #[test]
    fn a_whole_file_or_a_list_pastes_each_row() {
        let text = r#"{"connections": [
            {"name": "a", "driver": "sqlite", "file": "a.db"},
            {"name": "lake", "url": "duckdb:lake.duckdb"},
            {"name": "ora", "driver": "oracle", "host": "x"},
            {"name": "empty", "driver": "sqlite"},
            {"name": "pw", "driver": "postgresql", "host": "db", "password": "swordfish"}
        ]}"#;
        let pasted = paste(text, Path::new("/w")).unwrap();
        let names: Vec<&str> = pasted.rows.iter().map(|(c, _)| c.name.as_str()).collect();
        assert_eq!(names, ["a", "lake", "pw"]);
        assert_eq!(pasted.rows[1].0.driver, Driver::Duckdb);
        assert_eq!(pasted.passwords, 1);
        assert!(!format!("{pasted:?}").contains("swordfish"));
        let skipped: Vec<&str> = pasted.skipped.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(skipped, ["ora", "empty"]);
        let list = r#"[{"name": "b", "driver": "duckdb", "file": ":memory:"}]"#;
        assert_eq!(paste(list, Path::new("/w")).unwrap().rows.len(), 1);
    }

    #[test]
    fn datagrips_xml_pastes_too() {
        let text = "<data-source source=\"LOCAL\" name=\"s\" uuid=\"u-1\"><driver-ref>sqlite.xerial</driver-ref><jdbc-url>jdbc:sqlite:$PROJECT_DIR$/s.db</jdbc-url></data-source>";
        let pasted = paste(text, Path::new("/w")).unwrap();
        assert_eq!(pasted.rows[0].0.file.as_deref(), Some("s.db"));
        assert_eq!(pasted.rows[0].0.id, "u-1");
    }

    #[test]
    fn other_text_is_no_connection() {
        for text in ["select 1", "", "42", "{\"name\": 3}"] {
            let result = paste(text, Path::new("/w"));
            assert!(
                result.is_err() || result.as_ref().unwrap().rows.is_empty(),
                "{text}: {result:?}"
            );
        }
    }
}
