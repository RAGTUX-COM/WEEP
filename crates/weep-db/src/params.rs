//! A statement's parameters (the databases pack, step 18): the places a
//! value is asked for before the statement runs, found by `script`'s lexer,
//! so never inside a string, a quoted name or a comment; the value a typed
//! text stands for; and the statement with its values, bound where the
//! driver binds them, else written as the dialect's literals by the grid's
//! own writer ([`crate::edit::literal`]).
//!
//! What each dialect takes ([`find`], tested, the first two against the
//! engines):
//!
//! | | taken | bound |
//! |---|---|---|
//! | SQLite | `?`, `?1`, `:name`, `@name`, `$name` | yes |
//! | DuckDB | `?`, `?1`, `$1`, `$name` | yes |
//! | PostgreSQL | `$1`, and `:name` as `psql` has it | as literals |
//! | MySQL, MariaDB | `?`, and `:name` | as literals |
//!
//! A `?` is one of PostgreSQL's operators and `@name` MySQL's own variable:
//! neither is asked for there. DuckDB has no `:name` (it is a slice, a
//! struct's field or an alias there). A cast's `::`, an assignment's `:=`
//! and anything after a `:` directly inside `[ ]` (an array's slice) are no
//! parameters.
//!
//! PostgreSQL's and MySQL's results are read through the protocols' text
//! form, which take no bound values, so there the value is a literal. A
//! literal is not another reading of the value: PostgreSQL types a quoted
//! one by its place, as it does a parameter.

use crate::connections::Driver;
use crate::edit::literal;
use crate::script::{lex, Tok};
use crate::value::Value;
use std::ops::Range;

/// One parameter of a statement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Param {
    /// As written: `:id`, `$1`, `?`.
    pub name: String,
    /// The number the engine binds it under, from 1 (SQLite's rule: a `?`
    /// is one past the largest so far, a name the number of its first use).
    pub index: usize,
    /// Every place it is written, as char ranges of the statement.
    pub places: Vec<Range<usize>>,
}

impl Param {
    /// Whether the name says which it is; a bare `?` does not.
    pub fn named(&self) -> bool {
        self.name != "?"
    }
}

/// The parameters of one statement, in the order they are first written.
/// A statement that defines something (`CREATE FUNCTION ... $1`), or
/// prepares one, has none of its own; `CREATE TABLE ... AS` does.
pub fn find(sql: &str, driver: &Driver) -> Vec<Param> {
    let chars: Vec<char> = sql.chars().collect();
    let tokens: Vec<(Range<usize>, Tok)> = lex(&chars, driver)
        .into_iter()
        .filter(|(_, tok)| *tok != Tok::Comment)
        .collect();
    let word = |at: usize| -> String {
        tokens
            .iter()
            .filter(|(_, tok)| *tok == Tok::Word)
            .nth(at)
            .map(|(range, _)| {
                chars[range.clone()]
                    .iter()
                    .flat_map(|c| c.to_uppercase())
                    .collect()
            })
            .unwrap_or_default()
    };
    match word(0).as_str() {
        "PREPARE" | "ALTER" | "DO" | "DECLARE" | "DELIMITER" => return Vec::new(),
        "CREATE"
            if word(1) != "TABLE"
                && !(matches!(word(1).as_str(), "TEMP" | "TEMPORARY") && word(2) == "TABLE") =>
        {
            return Vec::new()
        }
        _ => {}
    }
    let sqlite = *driver == Driver::Sqlite;
    let mut out: Vec<Param> = Vec::new();
    let mut last = 0;
    let mut brackets: Vec<char> = Vec::new();
    let mut at = 0;
    while at < tokens.len() {
        let (range, tok) = &tokens[at];
        let start = range.start;
        at += 1;
        if *tok != Tok::Other {
            continue;
        }
        let c = chars[start];
        match c {
            '(' | '[' | '{' if range.len() == 1 => brackets.push(c),
            ')' | ']' | '}' => {
                brackets.pop();
            }
            _ => {}
        }
        if range.len() != 1 || !matches!(c, '?' | ':' | '$' | '@') {
            continue;
        }
        let before = start.checked_sub(1).map(|at| chars[at]);
        // What follows without a gap: a name, or digits.
        let next = tokens
            .get(at)
            .filter(|(next, _)| next.start == start + 1)
            .map(|(next, tok)| (next.clone(), *tok));
        let name = next.clone().filter(|(_, tok)| *tok == Tok::Word);
        let number = next
            .clone()
            .filter(|(next, _)| chars[next.clone()].iter().all(char::is_ascii_digit));
        // Part of a word before it (`a$1`), or the second of `::`.
        let joined = before.is_some_and(|c| c.is_alphanumeric() || c == '_');
        let ends_a_value = before.is_some_and(|c| matches!(c, ')' | ']' | '"' | '\'' | '`' | ':'));
        let slice = brackets.last() == Some(&'[');
        let found = match (driver, c) {
            (Driver::Sqlite | Driver::Duckdb, '?') => Some(number),
            (Driver::Mysql | Driver::Mariadb, '?') => Some(None),
            (Driver::Sqlite, ':' | '@' | '$') => name.or(number).map(Some),
            (Driver::Duckdb, '$') if !joined => name.or(number).map(Some),
            (Driver::Postgresql, '$') if !joined => number.map(Some),
            (Driver::Postgresql, ':') if !joined && !ends_a_value && !slice => name.map(Some),
            (Driver::Mysql | Driver::Mariadb, ':') if !joined && !ends_a_value => name.map(Some),
            _ => None,
        };
        let Some(tail) = found else {
            continue;
        };
        let end = tail.as_ref().map_or(range.end, |(next, _)| next.end);
        if tail.is_some() {
            at += 1;
        }
        let place = start..end;
        let name: String = chars[place.clone()].iter().collect();
        if let Some(known) = out.iter_mut().find(|p| p.named() && p.name == name) {
            known.places.push(place);
            continue;
        }
        // SQLite's names are variables like any other: `$1` is one. The
        // others' `$1` and `?1` say their number.
        let own = name.trim_start_matches(['?', '$']).parse::<usize>().ok();
        let index = match own {
            Some(own) if own > 0 && !(sqlite && c != '?') => own,
            _ => last + 1,
        };
        last = last.max(index);
        out.push(Param {
            name,
            index,
            places: vec![place],
        });
    }
    out
}

/// The value a typed text stands for. `null`, `true` and `false` in any
/// case, and a number written plainly, are those; a text in single quotes
/// is what is between them; nothing at all is `NULL` (the field's
/// placeholder says so); anything else is the text as typed. So a value is
/// never read as SQL, and `'42'` or `''` ask for a text. A number that
/// another spelling would change (`007`, `+1`) is a text.
pub fn parse(text: &str) -> Value {
    let trimmed = text.trim();
    match trimmed.to_ascii_lowercase().as_str() {
        "" | "null" => return Value::Null,
        "true" => return Value::Bool(true),
        "false" => return Value::Bool(false),
        _ => {}
    }
    if let Some(inside) = trimmed
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
    {
        return Value::Text(inside.replace("''", "'"));
    }
    if let Ok(whole) = trimmed.parse::<i64>() {
        if whole.to_string() == trimmed {
            return Value::Int(whole);
        }
    }
    if plain_number(trimmed) {
        return Value::Number(trimmed.to_string());
    }
    Value::Text(text.to_string())
}

/// `12.50`, `-0.5`, `1e6`, and an integer wider than 64 bits; no leading
/// zero or `+`.
fn plain_number(text: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    let text = text.strip_prefix('-').unwrap_or(text);
    let (mantissa, exponent) = match text.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, Some(exponent)),
        None => (text, None),
    };
    let (whole, fraction) = match mantissa.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (mantissa, None),
    };
    digits(whole)
        && (whole == "0" || !whole.starts_with('0'))
        && fraction.is_none_or(digits)
        && exponent.is_none_or(|e| digits(e.strip_prefix(['+', '-']).unwrap_or(e)))
}

/// A statement ready to be sent.
#[derive(Clone, Default, PartialEq)]
pub struct Filled {
    pub sql: String,
    /// The values the driver binds, by the number each is bound under;
    /// empty where they are in the text.
    pub bind: Vec<(usize, Value)>,
    /// Where each literal is in `sql`, and the marker it stands for in the
    /// statement as written.
    replaced: Vec<(Range<usize>, Range<usize>)>,
}

impl Filled {
    /// A place in the text sent as one in the statement as written: a place
    /// inside a value is its marker's.
    pub fn original(&self, at: usize) -> usize {
        let mut shift = 0isize;
        for (new, old) in &self.replaced {
            if at < new.start {
                break;
            }
            if at < new.end {
                return old.start;
            }
            shift = old.end as isize - new.end as isize;
        }
        at.saturating_add_signed(shift)
    }
}

/// The statement with a value for each of its parameters, in [`find`]'s
/// order; one with no value is `NULL`.
pub fn fill(sql: &str, driver: &Driver, values: &[Value]) -> Filled {
    let params = find(sql, driver);
    let value = |at: usize| values.get(at).cloned().unwrap_or(Value::Null);
    if values.is_empty() || matches!(driver, Driver::Sqlite | Driver::Duckdb) {
        let bind = params.iter().enumerate();
        return Filled {
            sql: sql.to_string(),
            bind: match values.is_empty() {
                true => Vec::new(),
                false => bind.map(|(at, param)| (param.index, value(at))).collect(),
            },
            replaced: Vec::new(),
        };
    }
    let mut places: Vec<(Range<usize>, usize)> = params
        .iter()
        .enumerate()
        .flat_map(|(at, param)| param.places.iter().map(move |place| (place.clone(), at)))
        .collect();
    places.sort_by_key(|(place, _)| place.start);
    let chars: Vec<char> = sql.chars().collect();
    let mut out: Vec<char> = Vec::with_capacity(chars.len());
    let mut replaced = Vec::new();
    let mut from = 0;
    for (place, at) in places {
        out.extend(&chars[from..place.start]);
        let start = out.len();
        // Apart from what it touches (`limit:n`), and a minus in brackets:
        // `a-$1` with -5 would otherwise open a comment.
        let text = literal(&value(at), driver);
        match text.starts_with('-') {
            true => out.extend(format!(" ({text}) ").chars()),
            false => out.extend(format!(" {text} ").chars()),
        }
        replaced.push((start..out.len(), place.clone()));
        from = place.end;
    }
    out.extend(&chars[from..]);
    Filled {
        sql: out.into_iter().collect(),
        bind: Vec::new(),
        replaced,
    }
}

/// How many chars of the statement a parameter's row shows before it.
const CONTEXT_CHARS: usize = 40;

/// What stands before a parameter's first place, for the row that asks for
/// it: `where status = `, on one line, cut at its start.
pub fn context(sql: &str, param: &Param) -> String {
    let Some(place) = param.places.first() else {
        return String::new();
    };
    let before: String = sql.chars().take(place.start).collect();
    let line = before.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = line.chars().count();
    if count <= CONTEXT_CHARS {
        return line;
    }
    let cut: String = line.chars().skip(count - CONTEXT_CHARS).collect();
    // From a whole word on.
    let cut = cut.split_once(' ').map_or(cut.as_str(), |(_, rest)| rest);
    format!("…{cut}")
}

/// A value to ask for before a run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub name: String,
    /// What stands before it ([`context`]).
    pub context: String,
    /// What it is remembered by: a name alone; a number or a `?` with what
    /// stands before it.
    pub key: String,
    /// Which parameter of which statement it fills.
    uses: Vec<(usize, usize)>,
}

/// The values a run of `statements` asks for. A name is one value in the
/// whole run; a number or a `?` counts within its own statement.
pub fn slots(statements: &[&str], driver: &Driver) -> Vec<Slot> {
    let mut out: Vec<Slot> = Vec::new();
    for (statement, sql) in statements.iter().enumerate() {
        for (at, param) in find(sql, driver).into_iter().enumerate() {
            let shared = param
                .name
                .chars()
                .nth(1)
                .is_some_and(|c| !c.is_ascii_digit());
            let known = out
                .iter_mut()
                .find(|slot| shared && slot.name == param.name);
            if let Some(slot) = known {
                slot.uses.push((statement, at));
                continue;
            }
            let context = context(sql, &param);
            out.push(Slot {
                key: match shared {
                    true => param.name.clone(),
                    false => format!("{} {context}", param.name),
                },
                name: param.name,
                context,
                uses: vec![(statement, at)],
            });
        }
    }
    out
}

/// Each statement's values in [`find`]'s order, from the texts typed for
/// `slots`.
pub fn values(slots: &[Slot], typed: &[String], statements: usize) -> Vec<Vec<Value>> {
    let mut out = vec![Vec::new(); statements];
    for (slot, text) in slots.iter().zip(typed) {
        for (statement, at) in &slot.uses {
            let Some(values) = out.get_mut(*statement) else {
                continue;
            };
            if values.len() <= *at {
                values.resize(at + 1, Value::Null);
            }
            values[*at] = parse(text);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(sql: &str, driver: &Driver) -> Vec<(String, usize, usize)> {
        find(sql, driver)
            .into_iter()
            .map(|p| (p.name, p.index, p.places.len()))
            .collect()
    }

    fn list(found: &[(&str, usize, usize)]) -> Vec<(String, usize, usize)> {
        found
            .iter()
            .map(|(name, index, places)| (name.to_string(), *index, *places))
            .collect()
    }

    #[test]
    fn each_dialect_s_markers_are_found() {
        for (driver, sql, found) in [
            (
                Driver::Sqlite,
                "select ? , :a, ?5, @b, $c, ?, :a",
                &[
                    ("?", 1, 1),
                    (":a", 2, 2),
                    ("?5", 5, 1),
                    ("@b", 6, 1),
                    ("$c", 7, 1),
                    ("?", 8, 1),
                ][..],
            ),
            (
                Driver::Sqlite,
                "select $1, ?1",
                &[("$1", 1, 1), ("?1", 1, 1)],
            ),
            (Driver::Duckdb, "select ?, ?", &[("?", 1, 1), ("?", 2, 1)]),
            (
                Driver::Duckdb,
                "select $2, $1, $2",
                &[("$2", 2, 2), ("$1", 1, 1)],
            ),
            (
                Driver::Duckdb,
                "select $d, l[1:$n]",
                &[("$d", 1, 1), ("$n", 2, 1)],
            ),
            (
                Driver::Postgresql,
                "select $1 + $2 + $1",
                &[("$1", 1, 2), ("$2", 2, 1)],
            ),
            (
                Driver::Postgresql,
                "where id = :id and b=:b",
                &[(":id", 1, 1), (":b", 2, 1)],
            ),
            (Driver::Postgresql, "select :a::int", &[(":a", 1, 1)]),
            (
                Driver::Mysql,
                "where a = ? and b = :b",
                &[("?", 1, 1), (":b", 2, 1)],
            ),
            (Driver::Mariadb, "limit ?", &[("?", 1, 1)]),
            (
                Driver::Postgresql,
                "create table t as select $1",
                &[("$1", 1, 1)],
            ),
        ] {
            assert_eq!(names(sql, &driver), list(found), "{driver:?} {sql}");
        }
    }

    #[test]
    fn what_only_looks_like_one_is_not() {
        for (driver, sql) in [
            // PostgreSQL's operators, casts, slices, names and quotes.
            (
                Driver::Postgresql,
                "select j ? 'a', j ?| array['b'], j ?& x",
            ),
            (Driver::Postgresql, "select '1'::int, a::text, x:: int"),
            (
                Driver::Postgresql,
                "select a[1:n], a[:n], a[lo:hi], a[f(1):n]",
            ),
            (
                Driver::Postgresql,
                "select a$1, '$1 :x', \":x\", $$ $1 :x $$, $q$:x$q$",
            ),
            (
                Driver::Postgresql,
                "select 1 -- :x $1\n/* :x /* $1 */ :y */",
            ),
            (
                Driver::Postgresql,
                "select E'it\\'s :x', json_object('a':b)",
            ),
            (
                Driver::Postgresql,
                "create function f(int) returns int begin atomic select $1; end",
            ),
            (Driver::Postgresql, "prepare p as select $1"),
            (Driver::Duckdb, "select a: 1, l[1:n], {'a':b}, x::int, a$1"),
            (Driver::Duckdb, "select '?', \"?\", $$?$$"),
            (
                Driver::Mysql,
                "select @a := 1, @b:=2, '? :x', `?`, \"it\\\"s ?\"",
            ),
            (Driver::Mysql, "select 1 # ? :x\n -- ?"),
            (
                Driver::Mysql,
                "create procedure p() begin l:loop leave l; end loop; end",
            ),
            (
                Driver::Sqlite,
                "select '?', \"?\", `?`, [?], j -> '$.a' -- ?",
            ),
            (Driver::Other("x".into()), "select ?, :a, $1"),
        ] {
            assert_eq!(names(sql, &driver), [], "{driver:?} {sql}");
        }
        // A bracket of another kind inside a slice's is no slice.
        assert_eq!(
            names("select a[f(:n)]", &Driver::Postgresql),
            list(&[(":n", 1, 1)])
        );
        // Half-typed text never panics.
        let sql = "select ':a', :b, $1, ?2, a[1:n] -- x";
        for end in 0..=sql.len() {
            for driver in [
                Driver::Sqlite,
                Driver::Duckdb,
                Driver::Postgresql,
                Driver::Mysql,
            ] {
                find(&sql[..end], &driver);
            }
        }
    }

    #[test]
    fn a_typed_text_is_a_value_never_sql() {
        for (text, value) in [
            ("", Value::Null),
            (" NULL ", Value::Null),
            ("True", Value::Bool(true)),
            ("42", Value::Int(42)),
            ("-7", Value::Int(-7)),
            ("12.50", Value::Number("12.50".into())),
            ("1e6", Value::Number("1e6".into())),
            (
                "123456789012345678901",
                Value::Number("123456789012345678901".into()),
            ),
            ("007", Value::Text("007".into())),
            ("+1", Value::Text("+1".into())),
            ("1.", Value::Text("1.".into())),
            ("-", Value::Text("-".into())),
            ("paid", Value::Text("paid".into())),
            (" a b ", Value::Text(" a b ".into())),
            ("'42'", Value::Text("42".into())),
            ("''", Value::Text(String::new())),
            ("'it''s'", Value::Text("it's".into())),
            ("'", Value::Text("'".into())),
            ("1; drop table t", Value::Text("1; drop table t".into())),
        ] {
            assert_eq!(parse(text), value, "{text}");
        }
    }

    #[test]
    fn literals_stand_apart_and_places_are_mapped_back() {
        let pg = Driver::Postgresql;
        let sql = "select a-$1 from t where b = :b limit $2x";
        let filled = fill(
            sql,
            &pg,
            &[Value::Int(-5), Value::Text("it's".into()), Value::Null],
        );
        assert_eq!(
            filled.sql,
            "select a- (-5)  from t where b =  'it''s'  limit $2x"
        );
        assert!(filled.bind.is_empty());
        let at = |needle: &str, text: &str| text.find(needle).unwrap();
        for needle in ["select", "from", "where", "limit"] {
            assert_eq!(filled.original(at(needle, &filled.sql)), at(needle, sql));
        }
        // Inside a value: its marker.
        assert_eq!(filled.original(at("it", &filled.sql)), at(":b", sql));
        // Without values nothing is touched.
        assert_eq!(fill(sql, &pg, &[]).sql, sql);
    }

    #[test]
    fn sqlite_and_duckdb_bind_by_number() {
        let filled = fill(
            "select ?2, :a",
            &Driver::Sqlite,
            &[Value::Int(1), Value::Int(2)],
        );
        assert_eq!(filled.sql, "select ?2, :a");
        assert_eq!(filled.bind, [(2, Value::Int(1)), (3, Value::Int(2))]);
    }

    #[test]
    fn a_row_says_where_the_value_goes() {
        let sql = "select *\nfrom orders\nwhere customer_id = ? and status = ?";
        let params = find(sql, &Driver::Sqlite);
        assert_eq!(
            context(sql, &params[0]),
            "select * from orders where customer_id ="
        );
        assert_eq!(
            context(sql, &params[1]),
            "…where customer_id = ? and status ="
        );
    }

    #[test]
    fn a_run_asks_a_name_once_and_a_mark_each_time() {
        let run = [
            "delete from a where id = :id",
            "select 1",
            "insert into b values (:id, ?, ?)",
        ];
        let slots = slots(&run, &Driver::Sqlite);
        let shown: Vec<(&str, &str)> = slots
            .iter()
            .map(|slot| (slot.name.as_str(), slot.context.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                (":id", "delete from a where id ="),
                ("?", "insert into b values (:id,"),
                ("?", "insert into b values (:id, ?,"),
            ]
        );
        assert_eq!(slots[0].key, ":id");
        assert_ne!(slots[1].key, slots[2].key);
        let typed = ["7", "x", ""].map(str::to_string);
        assert_eq!(
            values(&slots, &typed, run.len()),
            [
                vec![Value::Int(7)],
                vec![],
                vec![Value::Int(7), Value::Text("x".into()), Value::Null],
            ]
        );
        assert!(super::slots(&["select 1"], &Driver::Sqlite).is_empty());
    }
}
