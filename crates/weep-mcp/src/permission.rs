//! The four permissions an agent's tool call is gated by, and what kind a
//! SQL statement is for them.
//!
//! Each category is allowed, asked or denied by a `weep.` setting, asked by
//! default ([`SETTINGS`]). A statement is read by `weep_db::script`'s lexer
//! (past comments, strings and quoted names): its first word decides, and
//! anything not known is taken as the most dangerous kind, a change of the
//! schema. A text of several statements needs each of them allowed.

use weep_db::script;
use weep_db::Driver;

/// What a tool call does to a database, from the least to the most
/// dangerous: the order [`classify`] takes the worst of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Category {
    /// What the database holds: schemas, tables, columns, the server.
    ReadSchema,
    /// Rows: `SELECT`, `SHOW`, `EXPLAIN`.
    ReadData,
    /// Rows changed: `INSERT`, `UPDATE`, `DELETE`, `MERGE`, `COPY`, `CALL`,
    /// and the transaction statements (a `COMMIT` keeps what was written).
    WriteData,
    /// What the database holds changed: `CREATE`, `ALTER`, `DROP`,
    /// `TRUNCATE`, `GRANT`; and whatever is not known.
    WriteSchema,
}

impl Category {
    pub const ALL: [Category; 4] = [
        Category::ReadSchema,
        Category::WriteSchema,
        Category::ReadData,
        Category::WriteData,
    ];

    /// The settings key that holds this category's [`Mode`].
    pub fn key(self) -> &'static str {
        match self {
            Category::ReadSchema => "weep.database.mcp.permissions.readSchema",
            Category::WriteSchema => "weep.database.mcp.permissions.writeSchema",
            Category::ReadData => "weep.database.mcp.permissions.readData",
            Category::WriteData => "weep.database.mcp.permissions.writeData",
        }
    }

    /// Its words, as a prompt and an error say them.
    pub fn words(self) -> &'static str {
        match self {
            Category::ReadSchema => "read the schema",
            Category::WriteSchema => "change the schema",
            Category::ReadData => "read data",
            Category::WriteData => "change data",
        }
    }
}

/// The settings keys of the four permissions, in the Settings page's order.
pub const SETTINGS: [&str; 4] = [
    "weep.database.mcp.permissions.readSchema",
    "weep.database.mcp.permissions.writeSchema",
    "weep.database.mcp.permissions.readData",
    "weep.database.mcp.permissions.writeData",
];

/// What a category's setting says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    Allow,
    #[default]
    Ask,
    Deny,
}

impl Mode {
    /// A setting's value: `"allow"`, `"ask"` or `"deny"`, case ignored; any
    /// other value (or none) asks.
    pub fn parse(text: Option<&str>) -> Mode {
        match text.map(str::to_ascii_lowercase).as_deref() {
            Some("allow") => Mode::Allow,
            Some("deny") => Mode::Deny,
            _ => Mode::Ask,
        }
    }
}

/// The four modes, as the settings give them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Permissions {
    pub read_schema: Mode,
    pub write_schema: Mode,
    pub read_data: Mode,
    pub write_data: Mode,
}

impl Permissions {
    /// Every category allowed (tests).
    pub fn all_allowed() -> Permissions {
        Permissions {
            read_schema: Mode::Allow,
            write_schema: Mode::Allow,
            read_data: Mode::Allow,
            write_data: Mode::Allow,
        }
    }

    /// From a lookup of a settings key's string value.
    pub fn from_settings<'a>(value: impl Fn(&str) -> Option<&'a str>) -> Permissions {
        Permissions {
            read_schema: Mode::parse(value(Category::ReadSchema.key())),
            write_schema: Mode::parse(value(Category::WriteSchema.key())),
            read_data: Mode::parse(value(Category::ReadData.key())),
            write_data: Mode::parse(value(Category::WriteData.key())),
        }
    }

    pub fn mode(&self, category: Category) -> Mode {
        match category {
            Category::ReadSchema => self.read_schema,
            Category::WriteSchema => self.write_schema,
            Category::ReadData => self.read_data,
            Category::WriteData => self.write_data,
        }
    }

    /// What a call needing `needed` comes to: denied by the first category
    /// denied, else asked where any is asked, else allowed.
    pub fn decide(&self, needed: &[Category]) -> Decision {
        if let Some(denied) = needed.iter().copied().find(|c| self.mode(*c) == Mode::Deny) {
            return Decision::Deny(denied);
        }
        let mut asked: Vec<Category> = needed
            .iter()
            .copied()
            .filter(|c| self.mode(*c) == Mode::Ask)
            .collect();
        asked.sort();
        asked.dedup();
        if asked.is_empty() {
            Decision::Allow
        } else {
            Decision::Ask(asked)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    /// The user is to be asked about these categories.
    Ask(Vec<Category>),
    /// This category's setting denies it.
    Deny(Category),
}

/// The words that start a statement which changes rows.
const WRITES_DATA: &[&str] = &[
    "INSERT", "UPDATE", "DELETE", "MERGE", "COPY", "CALL", "REPLACE", "UPSERT",
];

/// The transaction statements: a `COMMIT` keeps writes, and the session is
/// the user's too, so they count as changing data.
const TRANSACTION: &[&str] = &[
    "BEGIN",
    "START",
    "COMMIT",
    "END",
    "ROLLBACK",
    "ABORT",
    "SAVEPOINT",
    "RELEASE",
];

/// The words that start a statement which changes the schema.
const WRITES_SCHEMA: &[&str] = &[
    "CREATE", "ALTER", "DROP", "TRUNCATE", "GRANT", "REVOKE", "COMMENT", "RENAME",
];

/// The words that start a statement which only reads rows.
const READS: &[&str] = &[
    "SELECT",
    "TABLE",
    "VALUES",
    "SHOW",
    "DESCRIBE",
    "DESC",
    "SUMMARIZE",
    "FROM",
];

/// What one statement is, by its words ([`script::keywords`]); `text` is
/// its text, for what the words do not show (MySQL's `@` of a user
/// variable).
fn by_words(words: &[String], text: &str) -> Category {
    let Some(first) = words.first().map(String::as_str) else {
        // Nothing but comments: nothing runs.
        return Category::ReadData;
    };
    let has = |wanted: &str| words.iter().skip(1).any(|word| word == wanted);
    match first {
        // `WITH ... INSERT`; a word of a write anywhere counts.
        "WITH" => {
            if words.iter().any(|w| WRITES_DATA.contains(&w.as_str())) {
                Category::WriteData
            } else {
                Category::ReadData
            }
        }
        // PostgreSQL's `SELECT ... INTO t` makes a table.
        "SELECT" if has("INTO") => Category::WriteSchema,
        // MySQL's `HANDLER t OPEN | READ | CLOSE` reads a table's rows.
        "HANDLER" => Category::ReadData,
        // MySQL's `LOAD DATA` and `LOAD XML` add rows; DuckDB's `LOAD` an
        // extension (below, unknown).
        "LOAD" if matches!(words.get(1).map(String::as_str), Some("DATA" | "XML")) => {
            Category::WriteData
        }
        // MySQL's `LOCK TABLES` and `UNLOCK TABLES` hold others' writes,
        // as a transaction does.
        "LOCK" | "UNLOCK" if has("TABLES") || has("TABLE") || has("INSTANCE") => {
            Category::WriteData
        }
        // MySQL's user variables (`SET @a = ...`) are the session's own;
        // any other `SET` (a system variable, a password, `NAMES`) is
        // unknown.
        "SET" if user_variables(text, words) => Category::ReadData,
        // `PRAGMA user_version = 3` sets; `PRAGMA table_info(t)` reads.
        "PRAGMA" => Category::WriteSchema,
        w if READS.contains(&w) => Category::ReadData,
        w if WRITES_DATA.contains(&w) => Category::WriteData,
        w if TRANSACTION.contains(&w) => Category::WriteData,
        w if WRITES_SCHEMA.contains(&w) => Category::WriteSchema,
        _ => Category::WriteSchema,
    }
}

/// Whether a `SET` sets MySQL's user variables alone: `@name`, never
/// `@@name` nor a word that reaches past the session.
fn user_variables(text: &str, words: &[String]) -> bool {
    let rest = text.trim_start();
    let rest = rest.get(3..).unwrap_or_default().trim_start();
    rest.starts_with('@')
        && !text.contains("@@")
        && !words.iter().any(|word| {
            matches!(
                word.as_str(),
                "GLOBAL" | "PERSIST" | "PERSIST_ONLY" | "PASSWORD"
            )
        })
}

/// What one statement's text is, read by `driver`'s lexer.
pub fn classify_in(statement: &str, driver: &Driver) -> Category {
    // MySQL runs what a versioned comment holds; its words are not among
    // the statement's, so it is not known.
    if script::hides_code(statement, driver) {
        return Category::WriteSchema;
    }
    let Some(explained) = script::explained(statement, driver) else {
        return classify_words(statement, script::keywords_in(statement, driver));
    };
    let inner: String = match explained.inner {
        Some(at) => statement.chars().skip(at).collect(),
        None => return Category::ReadData,
    };
    // SQLite runs some pragmas as it compiles them, `EXPLAIN` or not.
    let pragma = script::keywords_in(&inner, driver)
        .first()
        .is_some_and(|word| word == "PRAGMA");
    if explained.runs || pragma {
        // The statement's own kind, by its own first word; what is not
        // known (`EXECUTE`) is a change of the schema.
        classify_in(&inner, driver).max(Category::ReadData)
    } else {
        Category::ReadData
    }
}

fn classify_words(statement: &str, words: Vec<String>) -> Category {
    if words.first().is_some_and(|w| w == "PRAGMA") {
        // An `=` (or a call's brackets with a value) sets; read through
        // `script::kind`, which knows the `=`.
        return match script::kind(statement) {
            script::Kind::Reads => Category::ReadData,
            _ => Category::WriteSchema,
        };
    }
    by_words(&words, statement)
}

/// A text's statements in order, each with its kind, split by the
/// connection's dialect.
pub fn classify_text(text: &str, driver: &Driver) -> Vec<(String, Category)> {
    script::split(text, driver)
        .iter()
        .map(|statement| {
            let sql = statement.text(text).to_string();
            let category = classify_in(&sql, driver);
            (sql, category)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use Category::*;

    /// By PostgreSQL's lexer, where the dialect does not matter.
    fn classify(statement: &str) -> Category {
        classify_in(statement, &Driver::Postgresql)
    }

    #[test]
    fn statements_are_their_first_words_kind() {
        let cases = [
            ("select 1", ReadData),
            ("  -- a comment\n SELECT * FROM t", ReadData),
            ("SHOW search_path", ReadData),
            ("EXPLAIN SELECT * FROM t", ReadData),
            ("explain query plan select 1", ReadData),
            ("VALUES (1), (2)", ReadData),
            ("TABLE orders", ReadData),
            ("FROM 'x.csv'", ReadData),
            ("DESCRIBE t", ReadData),
            ("WITH a AS (SELECT 1) SELECT * FROM a", ReadData),
            ("insert into t values (1)", WriteData),
            ("UPDATE t SET a = 1", WriteData),
            ("DELETE FROM t", WriteData),
            (
                "MERGE INTO t USING s ON true WHEN MATCHED THEN DELETE",
                WriteData,
            ),
            ("COPY t FROM '/tmp/x.csv'", WriteData),
            ("CALL refresh()", WriteData),
            ("REPLACE INTO t VALUES (1)", WriteData),
            (
                "WITH a AS (DELETE FROM t RETURNING *) SELECT * FROM a",
                WriteData,
            ),
            ("BEGIN", WriteData),
            ("COMMIT", WriteData),
            ("ROLLBACK", WriteData),
            ("CREATE TABLE t (a int)", WriteSchema),
            ("create temp table t (a int)", WriteSchema),
            ("ALTER TABLE t ADD b int", WriteSchema),
            ("DROP TABLE t", WriteSchema),
            ("TRUNCATE t", WriteSchema),
            ("GRANT SELECT ON t TO bob", WriteSchema),
            ("REVOKE ALL ON t FROM bob", WriteSchema),
            ("COMMENT ON TABLE t IS 'x'", WriteSchema),
            ("SELECT * INTO copy FROM t", WriteSchema),
            ("PRAGMA table_info(t)", ReadData),
            ("PRAGMA user_version = 3", WriteSchema),
        ];
        for (sql, expected) in cases {
            assert_eq!(classify(sql), expected, "{sql}");
        }
    }

    #[test]
    fn what_is_not_known_is_the_most_dangerous() {
        for sql in [
            "VACUUM",
            "ATTACH 'x.db' AS x",
            "SET search_path TO x",
            "DO $$ BEGIN DELETE FROM t; END $$",
            "LOAD httpfs",
            "frobnicate the database",
        ] {
            assert_eq!(classify(sql), WriteSchema, "{sql}");
        }
    }

    #[test]
    fn words_in_strings_and_comments_do_not_count() {
        assert_eq!(classify("SELECT 'DELETE FROM t' AS x"), ReadData);
        assert_eq!(classify("/* DROP TABLE t */ SELECT 1"), ReadData);
        assert_eq!(classify("SELECT \"into\" FROM t"), ReadData);
        assert_eq!(
            classify("WITH a AS (SELECT 'INSERT' AS w) SELECT * FROM a"),
            ReadData
        );
    }

    #[test]
    fn explain_analyze_is_the_statement_it_runs() {
        assert_eq!(classify("EXPLAIN ANALYZE SELECT 1"), ReadData);
        assert_eq!(classify("EXPLAIN ANALYZE DELETE FROM t"), WriteData);
        assert_eq!(
            classify("EXPLAIN (ANALYZE, BUFFERS) UPDATE t SET a = 1"),
            WriteData
        );
        assert_eq!(
            classify("EXPLAIN ANALYZE CREATE TABLE x AS SELECT 1"),
            WriteSchema
        );
    }

    /// Each was run against the real engine, where it changed the rows.
    #[test]
    fn an_explain_that_runs_a_write_cannot_pass_for_a_read() {
        let (pg, duck) = (&Driver::Postgresql, &Driver::Duckdb);
        let (lite, my) = (&Driver::Sqlite, &Driver::Mysql);
        for (sql, driver, expected) in [
            ("EXPLAIN (\"analyze\") DELETE FROM t", pg, WriteData),
            ("EXPLAIN (\"analyze\") DELETE FROM t", duck, WriteData),
            ("EXPLAIN (U&\"\\0061nalyze\") DELETE FROM t", pg, WriteData),
            ("EXPLAIN /*!80000 ANALYZE */ DELETE FROM t", my, WriteSchema),
            ("DESC ANALYZE DELETE t FROM t JOIN u", my, WriteData),
            ("/*!50000 DELETE FROM t */", my, WriteSchema),
            ("/*M! DELETE FROM t */", &Driver::Mariadb, WriteSchema),
            (
                "ANALYZE FORMAT=JSON DELETE FROM t",
                &Driver::Mariadb,
                WriteSchema,
            ),
            // What it runs is a prepared statement: not known.
            ("EXPLAIN ANALYZE EXECUTE p((SELECT 1))", pg, WriteSchema),
            ("EXPLAIN ANALYZE COPY t TO 'x.csv'", duck, WriteData),
            ("EXPLAIN ANALYZE ATTACH 'x' AS x", duck, WriteSchema),
            // SQLite sets some pragmas while it compiles them.
            ("EXPLAIN PRAGMA foreign_keys = OFF", lite, WriteSchema),
            ("EXPLAIN QUERY PLAN DELETE FROM t", lite, ReadData),
            ("EXPLAIN DELETE FROM t", pg, ReadData),
            ("EXPLAIN (ANALYZE) SELECT 1", pg, ReadData),
        ] {
            assert_eq!(classify_in(sql, driver), expected, "{driver:?} {sql}");
        }
    }

    #[test]
    fn mysql_s_own_statements_have_their_kinds() {
        let cases = [
            ("SHOW TABLES", ReadData),
            ("SHOW CREATE TABLE t", ReadData),
            ("DESCRIBE t", ReadData),
            ("DESC t", ReadData),
            ("HANDLER t OPEN", ReadData),
            ("HANDLER t READ FIRST", ReadData),
            (
                "LOAD DATA LOCAL INFILE '/tmp/x.csv' INTO TABLE t",
                WriteData,
            ),
            ("LOAD XML INFILE 'x.xml' INTO TABLE t", WriteData),
            ("REPLACE INTO t VALUES (1)", WriteData),
            ("LOCK TABLES t WRITE", WriteData),
            ("UNLOCK TABLES", WriteData),
            ("SET @a = 1", ReadData),
            ("SET @a := (SELECT max(id) FROM t), @b = 2", ReadData),
            ("SET @@global.max_connections = 10", WriteSchema),
            ("SET GLOBAL max_connections = 10", WriteSchema),
            ("SET sql_mode = ''", WriteSchema),
            ("SET NAMES utf8mb4", WriteSchema),
            ("SET PASSWORD = 'x'", WriteSchema),
            ("SELECT * FROM t INTO OUTFILE '/tmp/x'", WriteSchema),
            ("LOAD httpfs", WriteSchema),
        ];
        for (sql, expected) in cases {
            assert_eq!(classify_in(sql, &Driver::Mysql), expected, "{sql}");
        }
        // MySQL's lexer: a backslash escape and a `#` comment hide words.
        let my = Driver::Mariadb;
        assert_eq!(
            classify_in(r"WITH a AS (SELECT 'it\'s DELETE') SELECT * FROM a", &my),
            ReadData
        );
        assert_eq!(
            classify_in("WITH a AS (SELECT 1) SELECT * FROM a # DELETE", &my),
            ReadData
        );
        let text = "DELIMITER //\nCREATE PROCEDURE p() BEGIN DELETE FROM t; END //\n\
                    DELIMITER ;\nSELECT `delete` FROM t; SELECT \"x;y\"";
        let kinds: Vec<Category> = classify_text(text, &Driver::Mysql)
            .into_iter()
            .map(|(_, c)| c)
            .collect();
        assert_eq!(kinds, [WriteSchema, ReadData, ReadData]);
    }

    #[test]
    fn a_text_is_split_by_its_dialect() {
        let text = "SELECT 1; INSERT INTO t VALUES ('a;b'); -- done\nDROP TABLE t;";
        let kinds: Vec<Category> = classify_text(text, &Driver::Sqlite)
            .into_iter()
            .map(|(_, c)| c)
            .collect();
        assert_eq!(kinds, [ReadData, WriteData, WriteSchema]);
        let pg =
            "SELECT $$;DROP$$; CREATE FUNCTION f() RETURNS int AS $x$ SELECT 1; $x$ LANGUAGE sql";
        let kinds: Vec<Category> = classify_text(pg, &Driver::Postgresql)
            .into_iter()
            .map(|(_, c)| c)
            .collect();
        assert_eq!(kinds, [ReadData, WriteSchema]);
    }

    #[test]
    fn settings_ask_by_default_and_deny_first() {
        let p = Permissions::from_settings(|key| match key {
            "weep.database.mcp.permissions.readData" => Some("allow"),
            "weep.database.mcp.permissions.writeSchema" => Some("DENY"),
            "weep.database.mcp.permissions.writeData" => Some("nonsense"),
            _ => None,
        });
        assert_eq!(p.read_schema, Mode::Ask);
        assert_eq!(p.read_data, Mode::Allow);
        assert_eq!(p.write_data, Mode::Ask);
        assert_eq!(p.write_schema, Mode::Deny);
        assert_eq!(p.decide(&[ReadData]), Decision::Allow);
        assert_eq!(
            p.decide(&[ReadData, WriteData, WriteData]),
            Decision::Ask(vec![WriteData])
        );
        assert_eq!(
            p.decide(&[WriteData, WriteSchema]),
            Decision::Deny(WriteSchema)
        );
        assert_eq!(
            Permissions::default().decide(&[ReadSchema]),
            Decision::Ask(vec![ReadSchema])
        );
        assert_eq!(p.decide(&[]), Decision::Allow);
    }

    #[test]
    fn the_keys_are_weeps_own() {
        for category in Category::ALL {
            assert!(category.key().starts_with("weep.database.mcp.permissions."));
            assert!(SETTINGS.contains(&category.key()));
        }
    }
}
