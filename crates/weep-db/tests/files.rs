//! Data files as tables and their import, against real files and engines
//! (revisit step 13): a Parquet file written here in several row groups, a
//! spreadsheet zipped here by hand, a CSV file; imported into SQLite (and
//! DuckDB with the `duckdb` feature) through a session and a worker.

mod common;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;
use weep_db::datafile::{Format, Options as FileOptions, Source};
use weep_db::export::{self, Format as ExportFormat};
use weep_db::import::{self, Job, Kind};
use weep_db::{Credentials, Driver, Options, Outcome, Session, Target, Value};

const ROWS: usize = 1_200;
const GROUP: usize = 400;

/// `ROWS` rows in row groups of `GROUP`: an id, a name with every seventh
/// missing, a price, a date.
fn write_parquet(path: &Path) {
    use parquet::basic::Compression;
    use parquet::data_type::{ByteArray, ByteArrayType, DoubleType, Int32Type, Int64Type};
    use parquet::file::properties::WriterProperties;
    use parquet::file::writer::SerializedFileWriter;
    use parquet::schema::parser::parse_message_type;
    let schema = parse_message_type(
        "message s { REQUIRED INT64 id; OPTIONAL BYTE_ARRAY name (UTF8); \
         REQUIRED DOUBLE price; REQUIRED INT32 day (DATE); }",
    )
    .unwrap();
    let props = WriterProperties::builder()
        .set_compression(Compression::SNAPPY)
        .build();
    let file = std::fs::File::create(path).unwrap();
    let mut writer = SerializedFileWriter::new(file, Arc::new(schema), Arc::new(props)).unwrap();
    for start in (0..ROWS).step_by(GROUP) {
        let ids: Vec<i64> = (start..start + GROUP).map(|i| i as i64).collect();
        let present: Vec<i16> = ids.iter().map(|i| i16::from(i % 7 != 0)).collect();
        let names: Vec<ByteArray> = ids
            .iter()
            .filter(|i| *i % 7 != 0)
            .map(|i| ByteArray::from(format!("item {i}").as_str()))
            .collect();
        let prices: Vec<f64> = ids.iter().map(|i| *i as f64 / 4.).collect();
        let days: Vec<i32> = ids.iter().map(|i| 19_000 + *i as i32).collect();
        let mut group = writer.next_row_group().unwrap();
        let mut ix = 0;
        while let Some(mut column) = group.next_column().unwrap() {
            match ix {
                0 => {
                    column
                        .typed::<Int64Type>()
                        .write_batch(&ids, None, None)
                        .unwrap();
                }
                1 => {
                    column
                        .typed::<ByteArrayType>()
                        .write_batch(&names, Some(&present), None)
                        .unwrap();
                }
                2 => {
                    column
                        .typed::<DoubleType>()
                        .write_batch(&prices, None, None)
                        .unwrap();
                }
                _ => {
                    column
                        .typed::<Int32Type>()
                        .write_batch(&days, None, None)
                        .unwrap();
                }
            }
            column.close().unwrap();
            ix += 1;
        }
        group.close().unwrap();
    }
    writer.close().unwrap();
}

/// A spreadsheet of two sheets, the smallest XLSX a reader takes: `People`
/// (a header, numbers, a boolean, a date as Excel's serial number with a
/// date style) and `Empty`.
fn write_xlsx(path: &Path) {
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    let parts = [
        (
            "[Content_Types].xml",
            r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
<Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
<Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>
</Types>"#,
        ),
        (
            "_rels/.rels",
            r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#,
        ),
        (
            "xl/workbook.xml",
            r#"<?xml version="1.0" encoding="UTF-8"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
<sheets><sheet name="People" sheetId="1" r:id="rId1"/><sheet name="Empty" sheetId="2" r:id="rId2"/></sheets>
</workbook>"#,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/>
<Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
</Relationships>"#,
        ),
        (
            "xl/styles.xml",
            r#"<?xml version="1.0" encoding="UTF-8"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
<cellXfs count="2"><xf numFmtId="0"/><xf numFmtId="14" applyNumberFormat="1"/></cellXfs>
</styleSheet>"#,
        ),
        (
            "xl/worksheets/sheet1.xml",
            r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>
<row r="1"><c r="A1" t="inlineStr"><is><t>name</t></is></c><c r="B1" t="inlineStr"><is><t>age</t></is></c><c r="C1" t="inlineStr"><is><t>score</t></is></c><c r="D1" t="inlineStr"><is><t>member</t></is></c><c r="E1" t="inlineStr"><is><t>joined</t></is></c></row>
<row r="2"><c r="A2" t="inlineStr"><is><t>Ada</t></is></c><c r="B2"><v>36</v></c><c r="C2"><v>9.5</v></c><c r="D2" t="b"><v>1</v></c><c r="E2" s="1"><v>45292</v></c></row>
<row r="3"><c r="A3" t="inlineStr"><is><t>Bo</t></is></c><c r="B3"><v>41</v></c><c r="C3"><v>7</v></c><c r="D3" t="b"><v>0</v></c></row>
</sheetData></worksheet>"#,
        ),
        (
            "xl/worksheets/sheet2.xml",
            r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/></worksheet>"#,
        ),
    ];
    let file = std::fs::File::create(path).unwrap();
    let mut zip = zip::ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, text) in parts {
        zip.start_file(name, options).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

fn dir() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

#[test]
fn a_parquet_file_pages_across_its_row_groups() {
    let dir = dir();
    let path = dir.path().join("items.parquet");
    write_parquet(&path);
    let source = Source::open(&path, &FileOptions::default()).unwrap();
    assert_eq!(source.format(), Format::Parquet);
    assert_eq!(source.rows(), ROWS);
    assert_eq!(source.pages(), 3);
    let columns = source.columns();
    let names: Vec<(&str, &str)> = columns
        .iter()
        .map(|c| (c.name.as_str(), c.type_name.as_str()))
        .collect();
    assert_eq!(
        names,
        [
            ("id", "BIGINT"),
            ("name", "TEXT"),
            ("price", "DOUBLE"),
            ("day", "DATE")
        ]
    );
    let first = source.page(0).unwrap();
    assert!(first.more);
    assert_eq!(first.rows.len(), 500);
    assert_eq!(
        first.rows[1],
        [
            Value::Int(1),
            Value::Text("item 1".into()),
            Value::Float(0.25),
            Value::Other("2022-01-09".into())
        ]
    );
    assert_eq!(first.rows[0][1], Value::Null);
    // Page 1 starts inside the second row group and ends in the third.
    let second = source.page(1).unwrap();
    assert_eq!(second.rows.len(), 500);
    assert_eq!(second.rows[0][0], Value::Int(500));
    assert_eq!(second.rows[499][0], Value::Int(999));
    let last = source.page(2).unwrap();
    assert!(!last.more);
    assert_eq!(last.rows.len(), 200);
    assert_eq!(last.rows[199][0], Value::Int(1_199));
    let mut count = 0;
    source
        .each_row(|row| {
            assert_eq!(row[0], Value::Int(count));
            count += 1;
            true
        })
        .unwrap();
    assert_eq!(count, ROWS as i64);
    assert_eq!(
        import::source_kinds(&source).unwrap(),
        [Kind::Integer, Kind::Text, Kind::Float, Kind::Date]
    );
    // Not a Parquet file: an error, no panic.
    let bad = dir.path().join("bad.parquet");
    std::fs::write(&bad, "not parquet").unwrap();
    let error = Source::open(&bad, &FileOptions::default()).unwrap_err();
    assert!(error.message.contains("as Parquet"), "{error}");
}

#[test]
fn a_spreadsheet_shows_one_sheet_at_a_time() {
    let dir = dir();
    let path = dir.path().join("people.xlsx");
    write_xlsx(&path);
    let source = Source::open(&path, &FileOptions::default()).unwrap();
    assert_eq!(source.format(), Format::Sheet);
    assert_eq!(source.sheets(), ["People", "Empty"]);
    assert_eq!(source.sheet(), Some("People"));
    assert!(source.has_header());
    let page = source.page(0).unwrap();
    let names: Vec<(&str, &str)> = page
        .columns
        .iter()
        .map(|c| (c.name.as_str(), c.type_name.as_str()))
        .collect();
    assert_eq!(
        names,
        [
            ("name", "TEXT"),
            ("age", "BIGINT"),
            ("score", "DOUBLE"),
            ("member", "BOOLEAN"),
            ("joined", "DATE")
        ]
    );
    assert_eq!(
        page.rows,
        [
            vec![
                Value::Text("Ada".into()),
                Value::Int(36),
                Value::Float(9.5),
                Value::Bool(true),
                Value::Other("2024-01-01".into())
            ],
            vec![
                Value::Text("Bo".into()),
                Value::Int(41),
                Value::Int(7),
                Value::Bool(false),
                Value::Null
            ],
        ]
    );
    // The header as a row: the columns are named by their letters.
    let options = FileOptions {
        header: Some(false),
        ..FileOptions::default()
    };
    let rows = Source::open(&path, &options).unwrap();
    assert_eq!(rows.rows(), 3);
    assert_eq!(rows.columns()[0].name, "A");
    assert_eq!(rows.columns()[4].name, "E");
    // The other sheet, empty.
    let options = FileOptions {
        sheet: Some("Empty".into()),
        ..FileOptions::default()
    };
    let empty = Source::open(&path, &options).unwrap();
    assert_eq!(empty.sheet(), Some("Empty"));
    assert_eq!(empty.rows(), 0);
    assert_eq!(empty.pages(), 1);
    assert!(empty.page(0).unwrap().rows.is_empty());
}

fn memory(driver: &Driver) -> Session {
    Session::open(
        driver,
        &Target::Memory,
        &Options::default(),
        &Credentials::default(),
    )
    .unwrap()
}

fn texts(session: &mut Session, sql: &str) -> Vec<Vec<String>> {
    match session.run(sql, 10_000).unwrap() {
        Outcome::Rows(rows) => rows
            .rows
            .iter()
            .map(|r| {
                r.iter()
                    .map(|v| match v {
                        Value::Null => "NULL".into(),
                        v => v.to_string(),
                    })
                    .collect()
            })
            .collect(),
        other => panic!("{sql}: {other:?}"),
    }
}

fn csv_file(dir: &Path, rows: usize, bad_at: Option<usize>) -> PathBuf {
    let path = dir.join("people.csv");
    let mut text = String::from("id;Full Name;score;joined\n");
    for i in 1..=rows {
        // `bad_at` repeats the id before it: the key refuses it.
        let id = if Some(i) == bad_at { i - 1 } else { i };
        text.push_str(&format!(
            "{id};person {i};{}.5;2024-01-{:02}\n",
            i % 10,
            i % 28 + 1
        ));
    }
    std::fs::write(&path, text).unwrap();
    path
}

/// A new table made from a CSV file's columns, the types inferred.
fn new_table_job(path: &Path, driver: &Driver) -> Job {
    let source = Source::open(path, &FileOptions::default()).unwrap();
    let kinds = import::source_kinds(&source).unwrap();
    let columns = source.columns();
    let create: Vec<(String, String)> = columns
        .iter()
        .zip(&kinds)
        .map(|(c, k)| (c.name.clone(), k.sql(driver)))
        .collect();
    Job {
        path: path.to_path_buf(),
        options: FileOptions::default(),
        schema: None,
        table: "people".into(),
        pairs: create
            .iter()
            .enumerate()
            .map(|(ix, (name, ty))| (ix, name.clone(), ty.clone()))
            .collect(),
        create: Some(create),
    }
}

fn import_into(driver: &Driver) {
    let dir = dir();
    let path = csv_file(dir.path(), 1_234, None);
    let mut session = memory(driver);
    let job = new_table_job(&path, driver);
    let mut told = Vec::new();
    let done = import::run(&mut session, driver, &job, &AtomicBool::new(false), |n| {
        told.push(n)
    })
    .unwrap();
    assert_eq!(done.rows, 1_234);
    assert!(done.created);
    assert_eq!(told, [500, 1_000, 1_234]);
    assert_eq!(
        texts(&mut session, "select count(*), sum(id) from people"),
        [["1234", "761995"]]
    );
    assert_eq!(
        texts(
            &mut session,
            "select id, \"Full Name\", score, joined from people where id = 3"
        )[0][..3],
        ["3", "person 3", "3.5"]
    );

    // A key the 700th row repeats: nothing is left, and the row is named.
    let path = csv_file(dir.path(), 1_000, Some(700));
    let mut job = new_table_job(&path, driver);
    job.table = "keyed".into();
    if let Some(create) = &mut job.create {
        create[0].1 = format!("{} PRIMARY KEY", create[0].1);
    }
    let failed =
        import::run(&mut session, driver, &job, &AtomicBool::new(false), |_| {}).unwrap_err();
    assert_eq!(failed.row, Some(700), "{failed:?}");
    assert!(
        failed.words().starts_with("Row 700: "),
        "{}",
        failed.words()
    );
    // Rolled back: the table made by the import is gone too.
    assert!(session.run("select * from keyed", 1).is_err());

    // A value that does not fit its column is found before it is sent.
    std::fs::write(&path, "id;Full Name\n1;a\nx;b\n").unwrap();
    let mut job = new_table_job(&path, driver);
    job.table = "people".into();
    job.create = None;
    job.pairs = vec![(0, "id".into(), import::Kind::Integer.sql(driver))];
    let failed =
        import::run(&mut session, driver, &job, &AtomicBool::new(false), |_| {}).unwrap_err();
    assert_eq!(failed.row, Some(2));
    assert!(failed.error.message.contains("whole number"), "{failed:?}");
    assert_eq!(
        texts(&mut session, "select count(*) from people"),
        [["1234"]]
    );

    // Into the existing table, mapped by hand; cancelled before the first
    // batch.
    std::fs::write(&path, "who;n\nzed;5\n").unwrap();
    let mut job = new_table_job(&path, driver);
    job.table = "people".into();
    job.create = None;
    job.pairs = vec![
        (1, "id".into(), import::Kind::Integer.sql(driver)),
        (0, "Full Name".into(), import::Kind::Text.sql(driver)),
    ];
    let cancel = AtomicBool::new(true);
    let failed = import::run(&mut session, driver, &job, &cancel, |_| {}).unwrap_err();
    assert!(failed.cancelled);
    let done = import::run(&mut session, driver, &job, &AtomicBool::new(false), |_| {}).unwrap();
    assert_eq!(done.rows, 1);
    assert_eq!(
        texts(
            &mut session,
            "select \"Full Name\", score from people where id = 5 order by 1"
        )
        .last()
        .unwrap(),
        &["zed", "NULL"]
    );

    // A transaction of the user's open: refused.
    session.run("BEGIN", 1).unwrap();
    let failed =
        import::run(&mut session, driver, &job, &AtomicBool::new(false), |_| {}).unwrap_err();
    assert!(failed.error.message.contains("transaction"));
    session.rollback().unwrap();
}

#[test]
fn a_csv_file_is_imported_into_sqlite() {
    import_into(&Driver::Sqlite);
}

#[test]
fn a_csv_file_is_imported_into_duckdb() {
    if !common::duckdb() {
        return;
    }
    import_into(&Driver::Duckdb);
}

#[test]
fn a_parquet_file_is_imported_through_a_worker() {
    let dir = dir();
    let path = dir.path().join("items.parquet");
    write_parquet(&path);
    let db = dir.path().join("shop.db");
    let open = weep_db::session::Open {
        driver: Driver::Sqlite,
        target: Target::File(db.clone()),
        options: Options::default(),
        auth: weep_db::Auth::default(),
        password: None,
        ssh_secret: None,
        home: None,
    };
    let mut worker = weep_db::Worker::spawn(open, || {});
    let source = Source::open(&path, &FileOptions::default()).unwrap();
    let kinds = import::source_kinds(&source).unwrap();
    let driver = Driver::Sqlite;
    let create: Vec<(String, String)> = source
        .columns()
        .iter()
        .zip(&kinds)
        .map(|(c, k)| (c.name.clone(), k.sql(&driver)))
        .collect();
    let job = Job {
        path: path.clone(),
        options: FileOptions::default(),
        schema: None,
        table: "items".into(),
        pairs: create
            .iter()
            .enumerate()
            .map(|(i, (n, t))| (i, n.clone(), t.clone()))
            .collect(),
        create: Some(create),
    };
    let id = worker.import(job, Arc::new(AtomicBool::new(false)));
    let mut result = None;
    while result.is_none() {
        match worker.wait(Duration::from_secs(30)).expect("an event") {
            weep_db::Event::Imported {
                id: done,
                result: r,
                ..
            } if done == id => result = Some(r),
            _ => {}
        }
    }
    assert_eq!(result.unwrap().unwrap().rows, ROWS);
    worker.close();
    let mut session = Session::open(
        &Driver::Sqlite,
        &Target::File(db),
        &Options::default(),
        &Credentials::default(),
    )
    .unwrap();
    assert_eq!(
        texts(
            &mut session,
            "select count(*), count(name), max(day), typeof(price) from items"
        ),
        [["1200", "1028", "2025-04-21", "real"]]
    );
}

#[test]
fn a_whole_file_exports_in_each_format() {
    let dir = dir();
    let path = dir.path().join("people.xlsx");
    write_xlsx(&path);
    let source = Source::open(&path, &FileOptions::default()).unwrap();
    let mut writer = export::Writer::new(
        ExportFormat::SqlInserts,
        &source.columns(),
        Some((None, "people".into())),
        &Driver::Sqlite,
    );
    let mut out = String::new();
    writer.head(&mut out);
    source
        .each_row(|row| {
            writer.row(&row, &mut out);
            true
        })
        .unwrap();
    writer.tail(&mut out);
    // What the statements write reads back the same.
    let mut session = memory(&Driver::Sqlite);
    session
        .run(
            "create table people (name text, age integer, score real, member boolean, joined date)",
            1,
        )
        .unwrap();
    for statement in out.lines() {
        session.run(statement, 1).unwrap();
    }
    assert_eq!(
        texts(&mut session, "select * from people order by name"),
        [
            ["Ada", "36", "9.5", "1", "2024-01-01"],
            ["Bo", "41", "7.0", "0", "NULL"]
        ]
    );
}
