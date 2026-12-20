//! A data file as a table (revisit step 13): CSV and TSV through [`crate::csv`],
//! a Parquet file, and one sheet of a spreadsheet (XLSX, XLSM, XLSB, XLS, ODS).
//! The three give the same thing: columns with a portable type name, a row
//! count, pages of [`PAGE_ROWS`] and every row in turn (for an import or an
//! export of the whole file).
//!
//! What each keeps in memory:
//! - CSV: one pass over the file keeps an offset per page; a page is read
//!   from the disk on its own (`csv::CsvFile`).
//! - Parquet: the footer (the schema and each row group's row count); a page
//!   reads the row groups it lies in, and only those.
//! - A spreadsheet: the chosen sheet whole. A sheet is one compressed XML
//!   part that has to be read through to find any row of it, so it is read
//!   once at the open and the pages are cut from it.
//!
//! The column types a file names are spelled portably (`INTEGER`, `BIGINT`,
//! `DOUBLE`, `DECIMAL(p,s)`, `BOOLEAN`, `DATE`, `TIME`, `TIMESTAMP`, `TEXT`,
//! `BLOB`, and `LIST`, `MAP`, `STRUCT` for Parquet's nested ones); a CSV
//! file names none, and a sheet's are found from its cells.
//! [`crate::import::Kind::of_name`] reads them back.

use crate::csv::{self, CsvFile};
use crate::grid::PAGE_ROWS;
use crate::value::{self, Column, Error, ResultSet, Value};
use std::fs::File;
use std::path::{Path, PathBuf};

/// What kind of table file a path is, by its extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Csv,
    Parquet,
    Sheet,
}

impl Format {
    pub fn of(path: &Path) -> Option<Format> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "csv" | "tsv" | "tab" => Some(Format::Csv),
            "parquet" => Some(Format::Parquet),
            "xlsx" | "xlsm" | "xlsb" | "xls" | "ods" => Some(Format::Sheet),
            _ => None,
        }
    }

    /// A file that is no text: it opens as a table only.
    pub fn is_binary(self) -> bool {
        self != Format::Csv
    }
}

/// Whether `path` opens as a table only (a Parquet file, a spreadsheet).
pub fn is_binary_table_file(path: &Path) -> bool {
    Format::of(path).is_some_and(Format::is_binary)
}

/// What the user settles about a file's reading.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// A CSV file's delimiter, header and quote.
    pub csv: csv::Options,
    /// The sheet of a spreadsheet; the first when None or unknown.
    pub sheet: Option<String>,
    /// Whether a sheet's first row is its header; guessed when None (as a
    /// CSV file's is, `csv.header` being that one's say).
    pub header: Option<bool>,
}

impl Options {
    pub fn for_path(path: &Path) -> Options {
        Options {
            csv: csv::Options::for_path(path),
            ..Options::default()
        }
    }
}

/// An open table file.
pub struct Source {
    pub path: PathBuf,
    inner: Inner,
}

enum Inner {
    Csv(CsvFile),
    Parquet(ParquetFile),
    Sheet(SheetFile),
}

impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Source")
            .field("path", &self.path)
            .field("format", &self.format())
            .finish_non_exhaustive()
    }
}

fn io_error(path: &Path, e: impl std::fmt::Display) -> Error {
    Error::new(format!("cannot read {}: {e}", path.display()))
}

impl Source {
    /// Opens `path` by its extension; a file of no known extension is read
    /// as CSV.
    pub fn open(path: &Path, options: &Options) -> Result<Source, Error> {
        let inner = match Format::of(path).unwrap_or(Format::Csv) {
            Format::Csv => {
                Inner::Csv(CsvFile::open(path, options.csv).map_err(|e| io_error(path, e))?)
            }
            Format::Parquet => Inner::Parquet(ParquetFile::open(path)?),
            Format::Sheet => Inner::Sheet(SheetFile::open(path, options)?),
        };
        Ok(Source {
            path: path.to_path_buf(),
            inner,
        })
    }

    pub fn format(&self) -> Format {
        match self.inner {
            Inner::Csv(_) => Format::Csv,
            Inner::Parquet(_) => Format::Parquet,
            Inner::Sheet(_) => Format::Sheet,
        }
    }

    pub fn columns(&self) -> Vec<Column> {
        match &self.inner {
            Inner::Csv(file) => file.csv.columns(),
            Inner::Parquet(file) => file.columns.clone(),
            Inner::Sheet(file) => file.columns.clone(),
        }
    }

    /// Rows of data, a header not counted.
    pub fn rows(&self) -> usize {
        match &self.inner {
            Inner::Csv(file) => file.csv.rows(),
            Inner::Parquet(file) => file.groups.iter().sum(),
            Inner::Sheet(file) => file.rows.len(),
        }
    }

    /// Pages of [`PAGE_ROWS`]; an empty file has one, empty.
    pub fn pages(&self) -> usize {
        self.rows().div_ceil(PAGE_ROWS).max(1)
    }

    /// Whether the first row is the columns' names (always for Parquet).
    pub fn has_header(&self) -> bool {
        match &self.inner {
            Inner::Csv(file) => file.csv.has_header(),
            Inner::Parquet(_) => true,
            Inner::Sheet(file) => file.header,
        }
    }

    /// A CSV file's delimiter, as given or found.
    pub fn delimiter(&self) -> Option<char> {
        match &self.inner {
            Inner::Csv(file) => Some(file.csv.delimiter),
            _ => None,
        }
    }

    /// A spreadsheet's sheets, in its order; none for the other formats.
    pub fn sheets(&self) -> &[String] {
        match &self.inner {
            Inner::Sheet(file) => &file.sheets,
            _ => &[],
        }
    }

    /// The sheet shown.
    pub fn sheet(&self) -> Option<&str> {
        match &self.inner {
            Inner::Sheet(file) => Some(&file.sheet),
            _ => None,
        }
    }

    /// Page `page`, from 0.
    pub fn page(&self, page: usize) -> Result<ResultSet, Error> {
        let mut result = match &self.inner {
            Inner::Csv(file) => return file.page(page).map_err(|e| io_error(&self.path, e)),
            Inner::Parquet(file) => ResultSet {
                columns: file.columns.clone(),
                rows: file.rows(&self.path, page * PAGE_ROWS, PAGE_ROWS)?,
                more: false,
            },
            Inner::Sheet(file) => ResultSet {
                columns: file.columns.clone(),
                rows: file
                    .rows
                    .iter()
                    .skip(page * PAGE_ROWS)
                    .take(PAGE_ROWS)
                    .cloned()
                    .collect(),
                more: false,
            },
        };
        result.more = page + 1 < self.pages();
        Ok(result)
    }

    /// Hands every row to `f` in order, until it returns false.
    pub fn each_row(&self, mut f: impl FnMut(Vec<Value>) -> bool) -> Result<(), Error> {
        match &self.inner {
            Inner::Csv(file) => {
                for page in 0..file.csv.pages() {
                    let result = file.page(page).map_err(|e| io_error(&self.path, e))?;
                    let width = result.columns.len();
                    for mut row in result.rows {
                        // A ragged row's missing fields are NULL, as the grid
                        // shows them.
                        row.resize(width, Value::Null);
                        if !f(row) {
                            return Ok(());
                        }
                    }
                }
                Ok(())
            }
            Inner::Parquet(file) => file.each_row(&self.path, f),
            Inner::Sheet(file) => {
                for row in &file.rows {
                    if !f(row.clone()) {
                        break;
                    }
                }
                Ok(())
            }
        }
    }
}

// ---- Parquet ---------------------------------------------------------------------

use parquet::basic::{ConvertedType, Type as Physical};
use parquet::file::reader::{FileReader, SerializedFileReader};
use parquet::record::Field;

struct ParquetFile {
    columns: Vec<Column>,
    /// Each row group's rows.
    groups: Vec<usize>,
}

fn parquet_error(path: &Path, e: parquet::errors::ParquetError) -> Error {
    Error::new(format!("cannot read {} as Parquet: {e}", path.display()))
}

fn parquet_reader(path: &Path) -> Result<SerializedFileReader<File>, Error> {
    let file = File::open(path).map_err(|e| io_error(path, e))?;
    SerializedFileReader::new(file).map_err(|e| parquet_error(path, e))
}

/// A Parquet column's type, spelled portably.
fn parquet_type(field: &parquet::schema::types::Type) -> String {
    let info = field.get_basic_info();
    if !field.is_primitive() {
        return match info.converted_type() {
            ConvertedType::LIST => "LIST",
            ConvertedType::MAP | ConvertedType::MAP_KEY_VALUE => "MAP",
            _ => match info.logical_type_ref().map(|t| format!("{t:?}")) {
                Some(t) if t.starts_with("List") => "LIST",
                Some(t) if t.starts_with("Map") => "MAP",
                _ => "STRUCT",
            },
        }
        .into();
    }
    let logical = info
        .logical_type_ref()
        .map(|t| format!("{t:?}"))
        .unwrap_or_default();
    match info.converted_type() {
        ConvertedType::UTF8 | ConvertedType::ENUM | ConvertedType::JSON => return "TEXT".into(),
        ConvertedType::DECIMAL => {
            return format!("DECIMAL({},{})", field.get_precision(), field.get_scale())
        }
        ConvertedType::DATE => return "DATE".into(),
        ConvertedType::TIME_MILLIS | ConvertedType::TIME_MICROS => return "TIME".into(),
        ConvertedType::TIMESTAMP_MILLIS | ConvertedType::TIMESTAMP_MICROS => {
            return "TIMESTAMP".into()
        }
        ConvertedType::INT_8 | ConvertedType::INT_16 | ConvertedType::UINT_8 => {
            return "SMALLINT".into()
        }
        ConvertedType::INT_32 | ConvertedType::UINT_16 => return "INTEGER".into(),
        ConvertedType::INT_64 | ConvertedType::UINT_32 => return "BIGINT".into(),
        ConvertedType::UINT_64 => return "DECIMAL(20,0)".into(),
        _ => {}
    }
    if logical.starts_with("String") || logical.starts_with("Enum") || logical.starts_with("Json") {
        return "TEXT".into();
    }
    if logical.starts_with("Timestamp") {
        return "TIMESTAMP".into();
    }
    if logical.starts_with("Uuid") {
        return "UUID".into();
    }
    match field.get_physical_type() {
        Physical::BOOLEAN => "BOOLEAN",
        Physical::INT32 => "INTEGER",
        Physical::INT64 => "BIGINT",
        Physical::INT96 => "TIMESTAMP",
        Physical::FLOAT => "REAL",
        Physical::DOUBLE => "DOUBLE",
        _ => "BLOB",
    }
    .into()
}

/// A Parquet value as a grid's.
fn parquet_value(field: &Field) -> Value {
    match field {
        Field::Null => Value::Null,
        Field::Bool(b) => Value::Bool(*b),
        Field::Byte(n) => Value::Int((*n).into()),
        Field::Short(n) => Value::Int((*n).into()),
        Field::Int(n) => Value::Int((*n).into()),
        Field::Long(n) => Value::Int(*n),
        Field::UByte(n) => Value::Int((*n).into()),
        Field::UShort(n) => Value::Int((*n).into()),
        Field::UInt(n) => Value::Int((*n).into()),
        Field::ULong(n) => match i64::try_from(*n) {
            Ok(n) => Value::Int(n),
            Err(_) => Value::Number(n.to_string()),
        },
        Field::Float16(n) => Value::Float(n.to_f64()),
        // Through its shortest text: `0.1f32` stays 0.1, not 0.100000001.
        Field::Float(n) => Value::Float(n.to_string().parse().unwrap_or(f64::from(*n))),
        Field::Double(n) => Value::Float(*n),
        Field::Decimal(_) => Value::Number(field.to_string()),
        Field::Str(s) => Value::Text(s.clone()),
        Field::Bytes(b) => Value::Bytes(b.data().to_vec()),
        Field::Date(days) => Value::Other(value::date((*days).into())),
        Field::TimeMillis(ms) => Value::Other(value::time(i64::from(*ms) * 1_000_000)),
        Field::TimeMicros(us) => Value::Other(value::time(us * 1_000)),
        Field::TimestampMillis(ms) => Value::Other(value::timestamp(*ms, 1_000)),
        Field::TimestampMicros(us) => Value::Other(value::timestamp(*us, 1_000_000)),
        Field::Group(_) | Field::ListInternal(_) | Field::MapInternal(_) => {
            Value::Other(field.to_string())
        }
    }
}

fn parquet_row(row: &parquet::record::Row) -> Vec<Value> {
    row.get_column_iter()
        .map(|(_, field)| parquet_value(field))
        .collect()
}

impl ParquetFile {
    fn open(path: &Path) -> Result<ParquetFile, Error> {
        let reader = parquet_reader(path)?;
        let meta = reader.metadata();
        let columns = meta
            .file_metadata()
            .schema()
            .get_fields()
            .iter()
            .map(|field| Column {
                name: field.name().to_string(),
                type_name: parquet_type(field),
                origin: None,
            })
            .collect();
        let groups = meta
            .row_groups()
            .iter()
            .map(|g| g.num_rows().max(0) as usize)
            .collect();
        Ok(ParquetFile { columns, groups })
    }

    /// `count` rows from row `from`, reading only the row groups they lie in.
    fn rows(&self, path: &Path, from: usize, count: usize) -> Result<Vec<Vec<Value>>, Error> {
        let reader = parquet_reader(path)?;
        let mut rows = Vec::new();
        let mut start = 0;
        for (ix, &len) in self.groups.iter().enumerate() {
            if rows.len() >= count {
                break;
            }
            let end = start + len;
            if end <= from {
                start = end;
                continue;
            }
            let skip = from.saturating_sub(start);
            let group = reader
                .get_row_group(ix)
                .map_err(|e| parquet_error(path, e))?;
            let iter = group
                .get_row_iter(None)
                .map_err(|e| parquet_error(path, e))?;
            for row in iter.skip(skip).take(count - rows.len()) {
                let row = row.map_err(|e| parquet_error(path, e))?;
                rows.push(parquet_row(&row));
            }
            start = end;
        }
        Ok(rows)
    }

    fn each_row(&self, path: &Path, mut f: impl FnMut(Vec<Value>) -> bool) -> Result<(), Error> {
        let reader = parquet_reader(path)?;
        let iter = reader
            .get_row_iter(None)
            .map_err(|e| parquet_error(path, e))?;
        for row in iter {
            let row = row.map_err(|e| parquet_error(path, e))?;
            if !f(parquet_row(&row)) {
                break;
            }
        }
        Ok(())
    }
}

// ---- spreadsheets --------------------------------------------------------------------

use calamine::{open_workbook_auto, Data, Reader};

struct SheetFile {
    sheets: Vec<String>,
    sheet: String,
    header: bool,
    columns: Vec<Column>,
    rows: Vec<Vec<Value>>,
}

/// A cell as a grid's value. A date and time cell is its ISO text, the time
/// left out where it is midnight.
pub fn cell_value(cell: &Data) -> Value {
    match cell {
        Data::Empty => Value::Null,
        Data::Int(n) => Value::Int(*n),
        // Excel keeps every number as a double: a whole one shows as one.
        Data::Float(n) if n.fract() == 0. && n.abs() < 1e15 => Value::Int(*n as i64),
        Data::Float(n) => Value::Float(*n),
        Data::String(s) => Value::Text(s.clone()),
        Data::Bool(b) => Value::Bool(*b),
        Data::DateTime(dt) if dt.is_datetime() => {
            let (y, mo, d, h, mi, s, ms) = dt.to_ymd_hms_milli();
            let date = format!("{y:04}-{mo:02}-{d:02}");
            Value::Other(match (h, mi, s, ms) {
                (0, 0, 0, 0) => date,
                (_, _, _, 0) => format!("{date} {h:02}:{mi:02}:{s:02}"),
                _ => format!("{date} {h:02}:{mi:02}:{s:02}.{ms:03}"),
            })
        }
        Data::DateTime(dt) => Value::Other(dt.to_string()),
        Data::DateTimeIso(s) | Data::DurationIso(s) => Value::Other(s.clone()),
        Data::Error(e) => Value::Other(format!("#{e}")),
    }
}

/// The portable type a column's filled cells share: `BIGINT` all whole,
/// `DOUBLE` all numbers, `BOOLEAN`, `DATE` (dates at midnight),
/// `TIMESTAMP`, else `TEXT`; an empty column is `TEXT`.
fn sheet_type<'a>(cells: impl Iterator<Item = &'a Data>) -> &'static str {
    let mut kind: Option<&'static str> = None;
    for cell in cells {
        let this = match cell {
            Data::Empty => continue,
            Data::Int(_) => "BIGINT",
            Data::Float(n) if n.fract() == 0. && n.abs() < 1e15 => "BIGINT",
            Data::Float(_) => "DOUBLE",
            Data::Bool(_) => "BOOLEAN",
            Data::DateTime(dt) if dt.is_datetime() && dt.as_f64().fract() == 0. => "DATE",
            Data::DateTime(dt) if dt.is_datetime() => "TIMESTAMP",
            _ => "TEXT",
        };
        kind = Some(match (kind, this) {
            (None, this) => this,
            (Some(a), b) if a == b => a,
            (Some("BIGINT" | "DOUBLE"), "BIGINT" | "DOUBLE") => "DOUBLE",
            (Some("DATE" | "TIMESTAMP"), "DATE" | "TIMESTAMP") => "TIMESTAMP",
            _ => return "TEXT",
        });
    }
    kind.unwrap_or("TEXT")
}

/// The guess for a sheet, as for a CSV file: two rows or more, the first's
/// cells all filled text, all different.
fn sheet_header(rows: &[Vec<Data>]) -> bool {
    let Some(first) = rows.first() else {
        return false;
    };
    rows.len() >= 2
        && !first.is_empty()
        && first.iter().enumerate().all(|(ix, cell)| match cell {
            Data::String(s) => {
                !s.trim().is_empty()
                    && !csv::is_number(s)
                    && !first[..ix]
                        .iter()
                        .any(|c| matches!(c, Data::String(o) if o == s))
            }
            _ => false,
        })
}

impl SheetFile {
    fn open(path: &Path, options: &Options) -> Result<SheetFile, Error> {
        let fail = |e: calamine::Error| {
            Error::new(format!(
                "cannot read {} as a spreadsheet: {e}",
                path.display()
            ))
        };
        let mut book = open_workbook_auto(path).map_err(fail)?;
        let sheets = book.sheet_names();
        let sheet = options
            .sheet
            .clone()
            .filter(|s| sheets.contains(s))
            .or_else(|| sheets.first().cloned())
            .ok_or_else(|| Error::new(format!("{} has no sheet", path.display())))?;
        let range = book.worksheet_range(&sheet).map_err(fail)?;
        // From the first used row and column; a column with no header is
        // named by its letters as the sheet has them.
        let left = range.start().map(|(_, c)| c as usize).unwrap_or(0);
        let cells: Vec<Vec<Data>> = range.rows().map(<[Data]>::to_vec).collect();
        let header = options.header.unwrap_or_else(|| sheet_header(&cells));
        let width = cells.iter().map(Vec::len).max().unwrap_or(0);
        let body = &cells[usize::from(header && !cells.is_empty())..];
        let columns = (0..width)
            .map(|col| {
                let name = match cells.first().filter(|_| header).and_then(|r| r.get(col)) {
                    Some(cell) if !cell.to_string().trim().is_empty() => cell.to_string(),
                    _ => column_letters(left + col),
                };
                Column {
                    name,
                    type_name: sheet_type(body.iter().filter_map(|r| r.get(col))).into(),
                    origin: None,
                }
            })
            .collect();
        let rows = body
            .iter()
            .map(|row| {
                let mut values: Vec<Value> = row.iter().map(cell_value).collect();
                values.resize(width, Value::Null);
                values
            })
            .collect();
        Ok(SheetFile {
            sheets,
            sheet,
            header,
            columns,
            rows,
        })
    }
}

/// A sheet's column letters: 0 is `A`, 26 `AA`.
pub fn column_letters(mut col: usize) -> String {
    let mut letters = Vec::new();
    loop {
        letters.push(b'A' + (col % 26) as u8);
        if col < 26 {
            break;
        }
        col = col / 26 - 1;
    }
    letters.reverse();
    String::from_utf8(letters).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_known_by_its_extension() {
        let of = |p: &str| Format::of(Path::new(p));
        assert_eq!(of("a.csv"), Some(Format::Csv));
        assert_eq!(of("a.TSV"), Some(Format::Csv));
        assert_eq!(of("a.parquet"), Some(Format::Parquet));
        assert_eq!(of("a.xlsx"), Some(Format::Sheet));
        assert_eq!(of("a.ods"), Some(Format::Sheet));
        assert_eq!(of("a.txt"), None);
        assert!(is_binary_table_file(Path::new("x.parquet")));
        assert!(!is_binary_table_file(Path::new("x.csv")));
    }

    #[test]
    fn column_letters_run_as_a_sheet_s() {
        assert_eq!(column_letters(0), "A");
        assert_eq!(column_letters(25), "Z");
        assert_eq!(column_letters(26), "AA");
        assert_eq!(column_letters(27), "AB");
        assert_eq!(column_letters(701), "ZZ");
        assert_eq!(column_letters(702), "AAA");
    }

    #[test]
    fn a_sheet_column_s_type_is_its_cells_common_one() {
        let t = |cells: &[Data]| sheet_type(cells.iter());
        assert_eq!(t(&[Data::Int(1), Data::Float(2.0)]), "BIGINT");
        assert_eq!(t(&[Data::Int(1), Data::Float(2.5)]), "DOUBLE");
        assert_eq!(t(&[Data::Int(1), Data::Empty]), "BIGINT");
        assert_eq!(t(&[Data::Bool(true)]), "BOOLEAN");
        assert_eq!(t(&[Data::Int(1), Data::String("x".into())]), "TEXT");
        assert_eq!(t(&[Data::Empty]), "TEXT");
        assert_eq!(t(&[]), "TEXT");
    }

    #[test]
    fn a_sheet_header_is_guessed_as_a_csv_one() {
        let s = |t: &str| Data::String(t.into());
        assert!(sheet_header(&[
            vec![s("a"), s("b")],
            vec![Data::Int(1), Data::Int(2)]
        ]));
        assert!(!sheet_header(&[
            vec![s("a"), s("a")],
            vec![Data::Int(1), Data::Int(2)]
        ]));
        assert!(!sheet_header(&[
            vec![s("a"), Data::Int(3)],
            vec![Data::Int(1), Data::Int(2)]
        ]));
        assert!(!sheet_header(&[vec![s("a"), s("b")]]));
        assert!(!sheet_header(&[vec![s("a"), s("1")], vec![s("x"), s("y")]]));
    }
}
