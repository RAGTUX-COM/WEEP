//! Inlay hints in a `.sql` file (the databases pack, revisit step 10): the
//! names of the columns a value, a select item or a `*` stands for, drawn
//! inside the line by the editor and never part of the text.
//!
//! - [`Kind::InsertValue`]: in `INSERT ... VALUES (...)`, before each value
//!   the target column it goes into, from the column list or, where the list
//!   is left out, from the table's columns in the catalog.
//! - [`Kind::InsertSelect`]: in `INSERT ... SELECT`, the same before each
//!   select item.
//! - [`Kind::Star`]: after `*` and `t.*` in a select list, the columns it
//!   stands for.
//! - [`Kind::SetOperation`]: in a `UNION`, `INTERSECT` or `EXCEPT`, before
//!   each item of a later branch the name the first branch gives its
//!   column.
//! - [`Kind::Join`]: before a `JOIN`'s table, how many rows of each side a
//!   row of the other meets (`1 ↔ 0..n`), from the keys, foreign keys and
//!   `NOT NULL`s of the columns its `ON` or `USING` equates (revisit step
//!   10's fifth kind, 2026-12-22).
//!
//! Read from [`crate::script`]'s lexer and [`crate::complete`]'s scope
//! (aliases, CTEs, subqueries), as the inspections are, and as silent as
//! they are: a hint shows only where the column it names is certain. A
//! table whose columns were not read, a table function, a `*` beside
//! `USING` or `NATURAL` (which merge columns), DuckDB's `* EXCLUDE` and
//! `BY NAME`, more values than columns: no hint. Only the catalog handed
//! in is read; nothing connects or queries.

use crate::catalog::{Catalog, Schema, Table, TableKind};
use crate::complete::{
    self, ends_operand, is_name, Ident, Lex, Resolved, Source, Stmt, Token, CLAUSES, SET_OPERATORS,
};
use crate::connections::Driver;
use crate::script;
use std::ops::Range;

/// What a hint says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    InsertValue,
    InsertSelect,
    Star,
    SetOperation,
    Join(JoinType),
}

/// A join's type, each with its own switch (the extension has one for each
/// of the four). `NATURAL` and `CROSS` joins get no hint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum JoinType {
    Inner,
    Left,
    Right,
    Full,
}

/// Which kinds are wanted (one setting each in the app).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kinds {
    pub insert_values: bool,
    pub insert_select: bool,
    pub star: bool,
    pub set_operations: bool,
    pub inner_join: bool,
    pub left_join: bool,
    pub right_join: bool,
    pub full_join: bool,
}

impl Kinds {
    pub const ALL: Kinds = Kinds {
        insert_values: true,
        insert_select: true,
        star: true,
        set_operations: true,
        inner_join: true,
        left_join: true,
        right_join: true,
        full_join: true,
    };

    pub const NONE: Kinds = Kinds {
        insert_values: false,
        insert_select: false,
        star: false,
        set_operations: false,
        inner_join: false,
        left_join: false,
        right_join: false,
        full_join: false,
    };

    pub fn any(&self) -> bool {
        self.insert_values
            || self.insert_select
            || self.star
            || self.set_operations
            || self.inner_join
            || self.left_join
            || self.right_join
            || self.full_join
    }

    fn wants(&self, kind: Kind) -> bool {
        match kind {
            Kind::InsertValue => self.insert_values,
            Kind::InsertSelect => self.insert_select,
            Kind::Star => self.star,
            Kind::SetOperation => self.set_operations,
            Kind::Join(JoinType::Inner) => self.inner_join,
            Kind::Join(JoinType::Left) => self.left_join,
            Kind::Join(JoinType::Right) => self.right_join,
            Kind::Join(JoinType::Full) => self.full_join,
        }
    }
}

/// The text a hint goes with: a caret at its offset stays beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Side {
    /// The text before it (`*`).
    Previous,
    /// The text after it (a value, a select item).
    Next,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hint {
    /// A char offset of the text.
    pub offset: usize,
    pub label: String,
    pub side: Side,
    pub kind: Kind,
}

/// The hints of a whole text, sorted by offset (at one offset those of the
/// text before first). With no catalog, only what the text itself says: an
/// `INSERT`'s column list, a CTE's columns.
pub fn hints(text: &str, driver: &Driver, catalog: Option<&Catalog>, kinds: Kinds) -> Vec<Hint> {
    let mut out = Vec::new();
    if !kinds.any() {
        return out;
    }
    let chars: Vec<char> = text.chars().collect();
    let all = complete::tokens(&chars, driver);
    for st in script::split(text, driver) {
        let ts: Vec<Token> = all
            .iter()
            .filter(|t| {
                t.lex != Lex::Comment
                    && t.range.start >= st.range.start
                    && t.range.end <= st.range.end
            })
            .cloned()
            .collect();
        if ts.is_empty() {
            continue;
        }
        let stmt = Stmt::new(ts, driver);
        statement(&stmt, catalog, &mut out);
    }
    out.retain(|h| kinds.wants(h.kind));
    out.sort_by_key(|h| (h.offset, h.side));
    out.dedup();
    out
}

fn statement(stmt: &Stmt, catalog: Option<&Catalog>, out: &mut Vec<Hint>) {
    // Every query level: the statement's and each bracket that starts one.
    let mut groups = vec![None];
    groups.extend(
        (0..stmt.ts.len())
            .filter(|i| stmt.ts[*i].is("(") && stmt.is_query(Some(*i)))
            .map(Some),
    );
    for group in groups {
        let lv = stmt.level(group);
        let segs = segments(stmt, &lv);
        for seg in &segs {
            if let Some(branch) = select_in(stmt, &lv, seg.clone()) {
                stars(stmt, &branch, catalog, out);
            }
        }
        set_operation(stmt, &lv, &segs, catalog, out);
        for seg in &segs {
            joins(stmt, &lv, seg.clone(), catalog, out);
        }
    }
    for i in 0..stmt.ts.len() {
        if is_insert_into(stmt, i) {
            insert(stmt, i, catalog, out);
        }
    }
}

// ---- a level's parts ------------------------------------------------------------

/// A level's parts between set operators, as ranges of `lv`.
fn segments(stmt: &Stmt, lv: &[usize]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    for (k, i) in lv.iter().enumerate() {
        let t = &stmt.ts[*i];
        if t.lex == Lex::Word && SET_OPERATORS.contains(&t.up.as_str()) {
            out.push(start..k);
            start = k + 1;
        }
    }
    out.push(start..lv.len());
    out
}

/// One `SELECT` and its items.
struct Select {
    /// The level it is on, and its part of it.
    lv: Vec<usize>,
    seg: Range<usize>,
    /// Its `SELECT` word.
    word: usize,
    /// Each item's tokens; an empty one where nothing is typed yet.
    items: Vec<Vec<usize>>,
}

/// The `SELECT` of the part `lv[seg]`: its own first one, or, where the
/// part is only a query in brackets (`(SELECT ...) UNION ...`), that
/// query's first part's.
fn select_in(stmt: &Stmt, lv: &[usize], seg: Range<usize>) -> Option<Select> {
    let at = (seg.start..seg.end).find(|k| stmt.ts[lv[*k]].is("SELECT"));
    let Some(at) = at else {
        let first = *lv.get(seg.start)?;
        if seg.len() == 2 && stmt.ts[first].is("(") && stmt.is_query(Some(first)) {
            let inner = stmt.level(Some(first));
            let first_seg = segments(stmt, &inner).into_iter().next()?;
            return select_in(stmt, &inner, first_seg);
        }
        return None;
    };
    let mut j = at + 1;
    while lv
        .get(j)
        .filter(|_| j < seg.end)
        .is_some_and(|i| stmt.ts[*i].is("DISTINCT") || stmt.ts[*i].is("ALL"))
    {
        j += 1;
        if lv.get(j).is_some_and(|i| stmt.ts[*i].is("ON")) {
            j += 3;
        }
    }
    let end = (j..seg.end)
        .find(|k| {
            let t = &stmt.ts[lv[*k]];
            t.lex == Lex::Word && CLAUSES.contains(&t.up.as_str()) && t.up != "ON"
        })
        .unwrap_or(seg.end);
    let mut items: Vec<Vec<usize>> = vec![Vec::new()];
    for &i in &lv[j.min(end)..end] {
        if stmt.ts[i].is(",") {
            items.push(Vec::new());
        } else {
            items.last_mut().expect("one").push(i);
        }
    }
    Some(Select {
        word: lv[at],
        lv: lv.to_vec(),
        seg,
        items,
    })
}

/// Whether an item is `*`, `t.*` or `s.t.*`; with its qualifier.
fn star_item<'s>(stmt: &'s Stmt, item: &[usize]) -> Option<Option<&'s Ident>> {
    let t = |k: usize| &stmt.ts[item[k]];
    match item.len() {
        1 if t(0).is("*") => Some(None),
        3 if t(1).is(".") && t(2).is("*") => stmt.ident(item[0]).map(Some),
        5 if t(1).is(".") && t(3).is(".") && t(4).is("*") => stmt.ident(item[2]).map(Some),
        _ => None,
    }
}

/// Whether an item holds a `*` of its own level (`*`, `t.*`, DuckDB's
/// `* EXCLUDE (...)`, `COLUMNS(*)` is in brackets and does not count).
fn has_star(stmt: &Stmt, item: &[usize]) -> bool {
    item.iter()
        .enumerate()
        .any(|(k, i)| stmt.ts[*i].is("*") && (k == 0 || stmt.ts[item[k - 1]].is(".")))
}

/// The name the database gives an item's column, where it is certain:
/// its alias, or the column it is.
fn item_name(stmt: &Stmt, item: &[usize]) -> Option<String> {
    let n = item.len();
    let last = &stmt.ts[*item.last()?];
    let ident = last.ident.as_ref().filter(|_| is_name(last))?;
    let before = (n >= 2).then(|| &stmt.ts[item[n - 2]]);
    let named = n == 1 || before.is_some_and(|b| b.is(".") || b.is("AS") || ends_operand(b));
    named.then(|| ident.folded(stmt.driver))
}

/// The columns a `*` item of `select` stands for, where every one is
/// certain.
fn star_columns(
    stmt: &Stmt,
    select: &Select,
    qualifier: Option<&Ident>,
    catalog: Option<&Catalog>,
) -> Option<Vec<String>> {
    let lv = &select.lv;
    let seg = select.seg.clone();
    // `USING` and `NATURAL` give a joined column once.
    let merged = lv[seg.clone()].iter().any(|i| {
        let t = &stmt.ts[*i];
        t.is("USING") || t.is("NATURAL")
    });
    if merged && qualifier.is_none() {
        return None;
    }
    let sources: Vec<Source> = stmt
        .sources_in(lv, seg)
        .into_iter()
        .filter(|s| !s.into)
        .collect();
    let ctes = stmt.ctes_at(stmt.ts[select.word].range.end);
    let mut names = Vec::new();
    let mut matched = false;
    for source in &sources {
        if let Some(q) = qualifier {
            if !source
                .called()
                .is_some_and(|c| complete::name_eq(c, q, stmt.driver))
            {
                continue;
            }
        }
        matched = true;
        names.extend(certain_columns(&stmt.resolve(source, &ctes, catalog, 0))?);
    }
    (matched && !names.is_empty()).then_some(names)
}

/// A source's columns where they are all known and there are some (a
/// view that no longer compiles was read without them; a virtual table
/// has hidden columns the catalog may list).
fn certain_columns(resolved: &Resolved) -> Option<Vec<String>> {
    match resolved {
        Resolved::Table(_, table)
            if !table.columns.is_empty() && table.kind != TableKind::Virtual =>
        {
            Some(table.columns.iter().map(|c| c.name.clone()).collect())
        }
        Resolved::Columns(names, true) if !names.is_empty() => Some(names.clone()),
        _ => None,
    }
}

// ---- `*` --------------------------------------------------------------------------

fn stars(stmt: &Stmt, select: &Select, catalog: Option<&Catalog>, out: &mut Vec<Hint>) {
    for item in &select.items {
        let Some(qualifier) = star_item(stmt, item) else {
            continue;
        };
        // DuckDB's `* EXCLUDE`, `* REPLACE`, `* RENAME` follow it.
        if let Some(columns) = star_columns(stmt, select, qualifier, catalog) {
            out.push(Hint {
                offset: stmt.ts[*item.last().expect("a star")].range.end,
                label: columns.join(", "),
                side: Side::Previous,
                kind: Kind::Star,
            });
        }
    }
}

// ---- set operations ---------------------------------------------------------------

/// The names a branch's columns get, by position (none for an expression
/// without an alias); none at all where a `*` in it is not certain.
fn branch_names(
    stmt: &Stmt,
    select: &Select,
    catalog: Option<&Catalog>,
) -> Option<Vec<Option<String>>> {
    let mut names = Vec::new();
    for item in select.items.iter().filter(|i| !i.is_empty()) {
        if has_star(stmt, item) {
            let qualifier = star_item(stmt, item)?;
            let columns = star_columns(stmt, select, qualifier, catalog)?;
            names.extend(columns.into_iter().map(Some));
        } else {
            names.push(item_name(stmt, item));
        }
    }
    Some(names)
}

fn set_operation(
    stmt: &Stmt,
    lv: &[usize],
    segs: &[Range<usize>],
    catalog: Option<&Catalog>,
    out: &mut Vec<Hint>,
) {
    if segs.len() < 2 {
        return;
    }
    // DuckDB's `UNION BY NAME`, the standard's `CORRESPONDING`: by name,
    // not by position.
    let by_name = segs[1..].iter().any(|seg| {
        lv[seg.start..seg.end.min(seg.start + 2)].iter().any(|i| {
            let t = &stmt.ts[*i];
            t.is("BY") || t.is("CORRESPONDING")
        })
    });
    if by_name {
        return;
    }
    let Some(first) = select_in(stmt, lv, segs[0].clone()) else {
        return;
    };
    let Some(names) = branch_names(stmt, &first, catalog) else {
        return;
    };
    for seg in &segs[1..] {
        let Some(branch) = select_in(stmt, lv, seg.clone()) else {
            continue;
        };
        let items: Vec<&Vec<usize>> = branch.items.iter().filter(|i| !i.is_empty()).collect();
        if items.len() > names.len() || items.iter().any(|i| has_star(stmt, i)) {
            continue;
        }
        for (item, name) in items.into_iter().zip(&names) {
            let Some(name) = name else { continue };
            push_name(stmt, item, name, Kind::SetOperation, out);
        }
    }
}

/// A column's name before an item, unless the item already says it.
fn push_name(stmt: &Stmt, item: &[usize], name: &str, kind: Kind, out: &mut Vec<Hint>) {
    let own = item_name(stmt, item);
    if own.is_some_and(|own| own.to_lowercase() == name.to_lowercase()) {
        return;
    }
    out.push(Hint {
        offset: stmt.ts[item[0]].range.start,
        label: format!("{name}:"),
        side: Side::Next,
        kind,
    });
}

// ---- joins ------------------------------------------------------------------------

/// The words that end a join's `ON` condition on its level.
const CONDITION_ENDS: &[&str] = &[
    "JOIN",
    "LEFT",
    "RIGHT",
    "FULL",
    "INNER",
    "CROSS",
    "NATURAL",
    "OUTER",
    "WHERE",
    "GROUP",
    "ORDER",
    "HAVING",
    "LIMIT",
    "OFFSET",
    "FETCH",
    "WINDOW",
    "QUALIFY",
    "FOR",
    "RETURNING",
    "SET",
    "ON",
    "USING",
    "STRAIGHT_JOIN",
    "ASOF",
    "POSITIONAL",
    "ANTI",
    "SEMI",
    "LATERAL",
];

/// The type of the join whose `JOIN` is `lv[k]`; none for `NATURAL`,
/// `CROSS` and the joins only some engines have (DuckDB's `ASOF`,
/// `POSITIONAL`, `SEMI`, `ANTI`).
fn join_type(stmt: &Stmt, lv: &[usize], k: usize) -> Option<JoinType> {
    let word = |k: usize| -> Option<&str> {
        let t = &stmt.ts[lv[k]];
        (t.lex == Lex::Word).then_some(t.up.as_str())
    };
    let mut ty = JoinType::Inner;
    let mut j = k;
    while j > 0 {
        j -= 1;
        match word(j) {
            Some("OUTER") => {}
            Some("INNER") => ty = JoinType::Inner,
            Some("LEFT") => ty = JoinType::Left,
            Some("RIGHT") => ty = JoinType::Right,
            Some("FULL") => ty = JoinType::Full,
            Some("NATURAL" | "CROSS" | "ASOF" | "POSITIONAL" | "SEMI" | "ANTI" | "GLOBAL") => {
                return None
            }
            _ => break,
        }
    }
    Some(ty)
}

/// A side's column of an equality: `q.c`, with the source `q` names.
fn operand<'s>(stmt: &Stmt, toks: &[usize], sources: &'s [Source]) -> Option<(&'s Source, Ident)> {
    let [q, dot, c] = toks else { return None };
    if !stmt.ts[*dot].is(".") {
        return None;
    }
    let (q, c) = (stmt.ident(*q)?, stmt.ident(*c)?);
    let mut named = sources.iter().filter(|s| {
        s.called()
            .is_some_and(|called| complete::name_eq(called, q, stmt.driver))
    });
    let source = named.next()?;
    named.next().is_none().then(|| (source, c.clone()))
}

/// The catalog's name of `table`'s column `c`.
fn column_of(table: &Table, c: &Ident, driver: &Driver) -> Option<String> {
    let mut found = table
        .columns
        .iter()
        .filter(|col| c.names(&col.name, driver));
    let col = found.next()?;
    found.next().is_none().then(|| col.name.clone())
}

/// Whether `columns` hold all of a key's or a unique index's (one with no
/// `WHERE`): then at most one row of `table` has given values in them.
fn unique_in(table: &Table, columns: &[String]) -> bool {
    let covers = |key: &[String]| !key.is_empty() && key.iter().all(|k| columns.contains(k));
    table.keys.iter().any(|k| covers(&k.columns))
        || table.indexes.iter().any(|i| {
            i.unique
                && !i
                    .source
                    .as_deref()
                    .is_some_and(|s| s.to_uppercase().contains(" WHERE "))
                && covers(&i.columns)
        })
}

/// How many rows of `to` a row of `from` meets when `pairs` (`from`'s
/// column, `to`'s column) are equal: `1` where a foreign key of `from`'s
/// is exactly those pairs into `to` and its columns are `NOT NULL`,
/// `0..1` where `to`'s columns hold a key, else `0..n`.
fn meets(
    from: (&Schema, &Table),
    to: (&Schema, &Table),
    pairs: &[(String, String)],
) -> &'static str {
    let to_columns: Vec<String> = pairs.iter().map(|(_, t)| t.clone()).collect();
    if !unique_in(to.1, &to_columns) {
        return "0..n";
    }
    let mut want: Vec<&(String, String)> = pairs.iter().collect();
    want.sort();
    want.dedup();
    let exact = key_pairs_from(from, to).into_iter().any(|fk| {
        let mut fk: Vec<&(String, String)> = fk.iter().collect();
        fk.sort();
        fk.dedup();
        fk == want
    });
    let not_null = pairs
        .iter()
        .all(|(f, _)| from.1.columns.iter().any(|c| c.name == *f && c.not_null));
    if exact && not_null {
        "1"
    } else {
        "0..1"
    }
}

/// The pairs (`a`'s column, `b`'s column) of each foreign key of `a`'s
/// into `b`. A key with no schema refers to a table of its own table's
/// schema; one with no columns named, to the primary key.
fn key_pairs_from(a: (&Schema, &Table), b: (&Schema, &Table)) -> Vec<Vec<(String, String)>> {
    let mut out = Vec::new();
    for fk in &a.1.foreign_keys {
        if fk.table != b.1.name || *fk.schema.as_ref().unwrap_or(&a.0.name) != b.0.name {
            continue;
        }
        let to = if fk.to.is_empty() {
            b.1.primary_key()
                .map(|k| k.columns.clone())
                .unwrap_or_default()
        } else {
            fk.to.clone()
        };
        if to.len() == fk.columns.len() {
            out.push(fk.columns.iter().cloned().zip(to).collect());
        }
    }
    out
}

/// After each `JOIN` of the part `lv[seg]` whose condition only equates
/// columns of the joined table with columns of one table before it: how
/// many rows of that table a row of the joined one meets, and how many of
/// the joined one a row of that table meets (`1`, `0..1`, `0..n`). Silent
/// for anything else: a subquery, a CTE, a table function, a table whose
/// columns were not read, an `OR`, a constant, a function, brackets.
fn joins(
    stmt: &Stmt,
    lv: &[usize],
    seg: Range<usize>,
    catalog: Option<&Catalog>,
    out: &mut Vec<Hint>,
) {
    let Some(catalog) = catalog else { return };
    let sources: Vec<Source> = stmt
        .sources_in(lv, seg.clone())
        .into_iter()
        .filter(|s| !s.into)
        .collect();
    if sources.len() < 2 {
        return;
    }
    let ctes = stmt.ctes_at(stmt.ts[lv[seg.start]].range.start);
    let table_of = |s: &Source| match stmt.resolve(s, &ctes, Some(catalog), 0) {
        Resolved::Table(schema, table) if !table.columns.is_empty() => Some((schema, table)),
        _ => None,
    };
    for k in seg.clone() {
        if !stmt.ts[lv[k]].is("JOIN") {
            continue;
        }
        let Some(ty) = join_type(stmt, lv, k) else {
            continue;
        };
        let Some(joined) = sources.iter().find(|s| s.at > lv[k]) else {
            continue;
        };
        if sources.iter().any(|s| s.at > lv[k] && s.at < joined.at) {
            continue;
        }
        let Some(right) = table_of(joined) else {
            continue;
        };
        // The condition: what follows the joined table up to the next join
        // or clause.
        let Some(start) = (k + 1..seg.end).find(|j| {
            let t = &stmt.ts[lv[*j]];
            t.is("ON") || t.is("USING") || t.is(",") || t.is("JOIN")
        }) else {
            continue;
        };
        let before: Vec<&Source> = sources.iter().filter(|s| s.at < joined.at).collect();
        // (the earlier table, its column, the joined table's column)
        let mut pairs: Vec<(usize, String, String)> = Vec::new();
        if stmt.ts[lv[start]].is("USING") {
            let Some(&open) = lv.get(start + 1).filter(|i| stmt.ts[**i].is("(")) else {
                continue;
            };
            let names: Vec<Ident> = split_items(stmt, open)
                .into_iter()
                .filter_map(|item| match item.as_slice() {
                    [i] => stmt.ident(*i).cloned(),
                    _ => None,
                })
                .collect();
            let all = stmt.level(Some(open)).len();
            if names.is_empty() || names.len() * 2 - 1 != all {
                continue;
            }
            let mut found = None;
            let mut many = false;
            for (b, s) in before.iter().enumerate() {
                let Some(t) = table_of(s) else {
                    // An earlier side whose columns are not known could be
                    // the one `USING` means.
                    many = true;
                    continue;
                };
                if names
                    .iter()
                    .all(|n| column_of(t.1, n, stmt.driver).is_some())
                {
                    many |= found.is_some();
                    found = Some(b);
                }
            }
            let (Some(b), false) = (found, many) else {
                continue;
            };
            let left = table_of(before[b]).expect("a table");
            let mut ok = true;
            for n in &names {
                match (
                    column_of(left.1, n, stmt.driver),
                    column_of(right.1, n, stmt.driver),
                ) {
                    (Some(l), Some(r)) => pairs.push((b, l, r)),
                    _ => ok = false,
                }
            }
            if !ok {
                continue;
            }
        } else if stmt.ts[lv[start]].is("ON") {
            let end = (start + 1..seg.end)
                .find(|j| {
                    let t = &stmt.ts[lv[*j]];
                    t.is(",")
                        || t.is(";")
                        || (t.lex == Lex::Word && CONDITION_ENDS.contains(&t.up.as_str()))
                })
                .unwrap_or(seg.end);
            let cond: Vec<usize> = lv[start + 1..end].to_vec();
            let mut ok = !cond.is_empty();
            for part in cond.split(|i| stmt.ts[*i].is("AND")) {
                let Some(eq) = part.iter().position(|i| stmt.ts[*i].is("=")) else {
                    ok = false;
                    break;
                };
                let (Some(a), Some(b)) = (
                    operand(stmt, &part[..eq], &sources),
                    operand(stmt, &part[eq + 1..], &sources),
                ) else {
                    ok = false;
                    break;
                };
                let (mine, theirs) = if a.0.at == joined.at {
                    (a, b)
                } else if b.0.at == joined.at {
                    (b, a)
                } else {
                    ok = false;
                    break;
                };
                let Some(b) = before.iter().position(|s| s.at == theirs.0.at) else {
                    ok = false;
                    break;
                };
                let Some(left) = table_of(before[b]) else {
                    ok = false;
                    break;
                };
                match (
                    column_of(left.1, &theirs.1, stmt.driver),
                    column_of(right.1, &mine.1, stmt.driver),
                ) {
                    (Some(l), Some(r)) => pairs.push((b, l, r)),
                    _ => {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok || pairs.iter().any(|p| p.0 != pairs[0].0) {
                continue;
            }
        } else {
            continue;
        }
        let Some(left) = pairs.first().and_then(|p| table_of(before[p.0])) else {
            continue;
        };
        let lr: Vec<(String, String)> = pairs.iter().map(|p| (p.1.clone(), p.2.clone())).collect();
        let rl: Vec<(String, String)> = pairs.iter().map(|p| (p.2.clone(), p.1.clone())).collect();
        // How many of the earlier table's rows a joined row meets, then the
        // other way round: the association's two ends, as UML writes them.
        let label = format!("{} ↔ {}", meets(right, left, &rl), meets(left, right, &lr));
        // Before the joined table, with it: `JOIN 1 ↔ 0..n orders`.
        out.push(Hint {
            offset: stmt.ts[joined.at].range.start,
            label,
            side: Side::Next,
            kind: Kind::Join(ty),
        });
    }
}

// ---- INSERT -----------------------------------------------------------------------

/// Whether token `i` is an `INSERT`'s `INTO` (`INSERT INTO`, SQLite's
/// `INSERT OR REPLACE INTO`, `REPLACE INTO`).
fn is_insert_into(stmt: &Stmt, i: usize) -> bool {
    stmt.ts[i].is("INTO")
        && i.checked_sub(1).is_some_and(|p| {
            let t = &stmt.ts[p];
            t.lex == Lex::Word
                && matches!(
                    t.up.as_str(),
                    "INSERT" | "REPLACE" | "IGNORE" | "ABORT" | "FAIL" | "ROLLBACK"
                )
        })
}

/// The target's columns, in the order its values are given.
fn insert(stmt: &Stmt, into: usize, catalog: Option<&Catalog>, out: &mut Vec<Hint>) {
    let lv = stmt.level(stmt.parent_of(into));
    let Some(k) = lv.iter().position(|i| *i == into) else {
        return;
    };
    let tok = |j: usize| lv.get(j).map(|i| &stmt.ts[*i]);
    // The table's name.
    let mut j = k + 1;
    let first = j;
    let mut parts = Vec::new();
    while let Some(ident) = lv.get(j).and_then(|i| stmt.ident(*i)) {
        parts.push(ident.clone());
        j += 1;
        if tok(j).is_some_and(|t| t.is(".")) {
            j += 1;
        } else {
            break;
        }
    }
    if parts.is_empty() || stmt.ts[lv[j - 1]].is(".") {
        return;
    }
    let name_tokens = lv[first]..lv[j - 1] + 1;
    // PostgreSQL's `INSERT INTO t AS x`.
    if tok(j).is_some_and(|t| t.is("AS")) {
        j += 2;
    }
    let mut columns: Option<Vec<String>> = None;
    if let Some(&open) = lv.get(j).filter(|i| stmt.ts[**i].is("(")) {
        if stmt.is_query(Some(open)) {
            // `INSERT INTO t (SELECT ...)`: left alone.
            return;
        }
        let mut names = Vec::new();
        for item in split_items(stmt, open) {
            match item.as_slice() {
                [i] if stmt.ident(*i).is_some() => {
                    names.push(stmt.ident(*i).expect("a name").name.clone())
                }
                // Typing the next one.
                [] => {}
                // PostgreSQL's `a.b`, `a[1]`: a field, not a column.
                _ => return,
            }
        }
        columns = Some(names);
        j += 2;
    }
    // PostgreSQL's `OVERRIDING SYSTEM VALUE`; DuckDB's `BY NAME` matches by
    // name.
    if tok(j).is_some_and(|t| t.is("OVERRIDING")) {
        j += 3;
    }
    let Some(next) = tok(j) else { return };
    if !(next.is("VALUES") || next.is("SELECT")) {
        return;
    }
    let columns = match columns {
        Some(columns) => columns,
        None => {
            let source = Source {
                parts,
                alias: None,
                derived: None,
                function: false,
                at: lv[first],
                name_tokens,
                into: true,
            };
            let ctes = stmt.ctes_at(stmt.ts[into].range.start);
            match stmt.resolve(&source, &ctes, catalog, 0) {
                // A generated column takes no value, as each database
                // counts it its own way: left alone.
                Resolved::Table(_, table)
                    if table.kind != TableKind::Virtual
                        && !table.columns.is_empty()
                        && !table.columns.iter().any(|c| c.generated) =>
                {
                    table.columns.iter().map(|c| c.name.clone()).collect()
                }
                _ => return,
            }
        }
    };
    if columns.is_empty() {
        return;
    }
    if next.is("VALUES") {
        let mut j = j + 1;
        while let Some(&open) = lv.get(j).filter(|i| stmt.ts[**i].is("(")) {
            let items = split_items(stmt, open);
            let given = items.iter().filter(|i| !i.is_empty()).count();
            if given <= columns.len() {
                for (item, name) in items.iter().zip(&columns) {
                    if let Some(&start) = item.first() {
                        out.push(Hint {
                            offset: stmt.ts[start].range.start,
                            label: format!("{name}:"),
                            side: Side::Next,
                            kind: Kind::InsertValue,
                        });
                    }
                }
            }
            j += 2;
            if tok(j).is_some_and(|t| t.is(",")) {
                j += 1;
            } else {
                break;
            }
        }
    } else {
        let seg = stmt.segment(&lv, next.range.start + 1);
        let Some(select) = select_in(stmt, &lv, seg) else {
            return;
        };
        let items: Vec<&Vec<usize>> = select.items.iter().filter(|i| !i.is_empty()).collect();
        if items.len() > columns.len() || items.iter().any(|i| has_star(stmt, i)) {
            return;
        }
        for (item, name) in items.into_iter().zip(&columns) {
            push_name(stmt, item, name, Kind::InsertSelect, out);
        }
    }
}

/// A bracket's items, split at its own commas; each as its tokens (an
/// empty one where nothing is typed yet).
fn split_items(stmt: &Stmt, open: usize) -> Vec<Vec<usize>> {
    let mut items: Vec<Vec<usize>> = vec![Vec::new()];
    for i in stmt.level(Some(open)) {
        if stmt.ts[i].is(",") {
            items.push(Vec::new());
        } else {
            items.last_mut().expect("one").push(i);
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{Column, Schema, Table};

    fn table(name: &str, columns: &[&str]) -> Table {
        Table {
            name: name.into(),
            columns: columns
                .iter()
                .map(|c| Column {
                    name: c.to_string(),
                    ..Column::default()
                })
                .collect(),
            ..Table::default()
        }
    }

    fn shop() -> Catalog {
        let mut generated = table("totals", &["id", "net", "gross"]);
        generated.columns[2].generated = true;
        let mut fts = table("notes_fts", &["body"]);
        fts.kind = TableKind::Virtual;
        Catalog {
            schemas: vec![
                Schema {
                    name: "main".into(),
                    current: true,
                    loaded: true,
                    tables: vec![
                        table("customers", &["id", "name", "email"]),
                        table("orders", &["id", "customer_id", "total"]),
                        table("broken_view", &[]),
                        generated,
                        fts,
                    ],
                    ..Schema::default()
                },
                Schema {
                    name: "archive".into(),
                    loaded: true,
                    tables: vec![table("old_orders", &["id", "total"])],
                    ..Schema::default()
                },
            ],
        }
    }

    const SQLITE: Driver = Driver::Sqlite;
    const PG: Driver = Driver::Postgresql;
    const DUCK: Driver = Driver::Duckdb;

    /// Each hint as `label@the text after it` (`*`: `the text before@label`),
    /// in order.
    fn shown(text: &str, driver: &Driver, catalog: Option<&Catalog>) -> Vec<String> {
        let columns = Kinds {
            inner_join: false,
            left_join: false,
            right_join: false,
            full_join: false,
            ..Kinds::ALL
        };
        hints(text, driver, catalog, columns)
            .into_iter()
            .map(|h| {
                let before: String = text.chars().take(h.offset).collect();
                let after: String = text.chars().skip(h.offset).collect();
                match h.side {
                    Side::Next => {
                        let word: String = after
                            .chars()
                            .take_while(|c| !matches!(c, ',' | ')' | ' '))
                            .collect();
                        format!("{}{word}", h.label)
                    }
                    Side::Previous => {
                        let word: String = before
                            .chars()
                            .rev()
                            .take_while(|c| *c != ' ')
                            .collect::<Vec<_>>()
                            .into_iter()
                            .rev()
                            .collect();
                        format!("{word}[{}]", h.label)
                    }
                }
            })
            .collect()
    }

    #[test]
    fn insert_values_from_the_column_list() {
        let text = "insert into orders (total, id) values (9.5, 1), (2, 'x'||'y')";
        // No catalog is needed where the statement names its columns.
        for cat in [None, Some(&shop())] {
            assert_eq!(
                shown(text, &SQLITE, cat),
                ["total:9.5", "id:1", "total:2", "id:'x'||'y'"]
            );
        }
        // The hint goes with the value after it.
        let h = hints(text, &SQLITE, None, Kinds::ALL);
        assert!(h
            .iter()
            .all(|h| h.side == Side::Next && h.kind == Kind::InsertValue));
        assert_eq!(h[0].offset, text.find("9.5").unwrap());
    }

    #[test]
    fn mysql_s_backticks_and_replace_get_hints() {
        let cat = shop();
        let my = Driver::Mysql;
        assert_eq!(
            shown(
                "insert into `orders` (`total`, id) values (9.5, 1)",
                &my,
                None
            ),
            ["total:9.5", "id:1"]
        );
        assert_eq!(
            shown(
                "REPLACE INTO customers VALUES (1, 'it\\'s', NULL)",
                &my,
                Some(&cat)
            ),
            ["id:1", "name:'it\\'s'", "email:NULL"]
        );
    }

    #[test]
    fn insert_values_from_the_catalog_when_the_list_is_left_out() {
        let cat = shop();
        assert_eq!(
            shown(
                "INSERT INTO customers VALUES (1, 'Ann', NULL)",
                &SQLITE,
                Some(&cat)
            ),
            ["id:1", "name:'Ann'", "email:NULL"]
        );
        // Qualified, SQLite's `OR REPLACE`, `REPLACE INTO`.
        assert_eq!(
            shown(
                "insert or replace into archive.old_orders values (1, 2)",
                &SQLITE,
                Some(&cat)
            ),
            ["id:1", "total:2"]
        );
        assert_eq!(
            shown("replace into old_orders values (1, 2)", &SQLITE, Some(&cat)),
            ["id:1", "total:2"]
        );
        // Not without a catalog, nor for an unknown table, a view without
        // its columns, a generated column or a virtual table.
        for text in [
            "insert into customers values (1, 'a', 'b')",
            "insert into nowhere values (1)",
            "insert into broken_view values (1)",
            "insert into totals values (1, 2)",
            "insert into notes_fts values ('x')",
        ] {
            let cat = (text != "insert into customers values (1, 'a', 'b')").then_some(&cat);
            assert!(shown(text, &SQLITE, cat).is_empty(), "{text}");
        }
    }

    #[test]
    fn insert_values_only_where_the_count_fits() {
        let cat = shop();
        // Fewer values (being typed): the ones there are.
        assert_eq!(
            shown("insert into customers values (1, ", &SQLITE, Some(&cat)),
            ["id:1"]
        );
        // More values than columns: none in that row.
        assert_eq!(
            shown(
                "insert into orders (id) values (1, 2), (3)",
                &SQLITE,
                Some(&cat)
            ),
            ["id:3"]
        );
        // A column list of fields is PostgreSQL's `a.b`: none.
        assert!(shown("insert into t (a.b, c) values (1, 2)", &PG, None).is_empty());
    }

    #[test]
    fn insert_values_in_every_dialect_s_quoting() {
        let cat = shop();
        assert_eq!(
            shown(
                "insert into `orders` ([id], \"total\") values (1, $$x$$)",
                &SQLITE,
                None
            ),
            ["id:1", "total:$$x$$"]
        );
        assert_eq!(
            shown(
                "insert into orders (id, total) values (E'it\\'s', $t$a,b$t$) on conflict (id) do nothing",
                &PG,
                None
            ),
            ["id:E'it\\'s'", "total:$t$a"]
        );
        // PostgreSQL folds unquoted names: `ORDERS` is `orders`.
        assert_eq!(
            shown("insert into ORDERS values (1, 2, 3)", &PG, Some(&cat)),
            ["id:1", "customer_id:2", "total:3"]
        );
        // But a quoted `"ORDERS"` is another table.
        assert!(shown("insert into \"ORDERS\" values (1, 2, 3)", &PG, Some(&cat)).is_empty());
        // DuckDB's `BY NAME` matches by name.
        assert!(shown(
            "insert into orders by name select 1 as id",
            &DUCK,
            Some(&cat)
        )
        .is_empty());
        // A comment between values changes nothing.
        assert_eq!(
            shown(
                "insert into orders (id, total) values (1 /* a, b */, 2)",
                &DUCK,
                None
            ),
            ["id:1", "total:2"]
        );
    }

    #[test]
    fn insert_select_names_the_target_s_columns() {
        let cat = shop();
        assert_eq!(
            shown(
                "insert into archive.old_orders select o.id, sum(o.total) from orders o group by 1",
                &SQLITE,
                Some(&cat)
            ),
            // `o.id` is already `id`.
            ["total:sum(o.total"]
        );
        assert_eq!(
            shown("insert into orders (total, id) select 1, 2", &SQLITE, None),
            ["total:1", "id:2"]
        );
        // A `*` there: not by position.
        assert!(shown(
            "insert into orders select * from orders",
            &SQLITE,
            Some(&cat)
        )
        .iter()
        .all(|h| !h.contains(':')));
    }

    #[test]
    fn a_star_stands_for_its_sources_columns() {
        let cat = shop();
        assert_eq!(
            shown("select * from customers", &SQLITE, Some(&cat)),
            ["*[id, name, email]"]
        );
        assert_eq!(
            shown(
                "select o.*, c.name from orders o join customers c on c.id = o.customer_id",
                &SQLITE,
                Some(&cat)
            ),
            ["o.*[id, customer_id, total]"]
        );
        assert_eq!(
            shown(
                "select * from orders o, archive.old_orders",
                &SQLITE,
                Some(&cat)
            ),
            ["*[id, customer_id, total, id, total]"]
        );
        assert_eq!(
            shown(
                "select archive.old_orders.* from archive.old_orders",
                &SQLITE,
                Some(&cat)
            ),
            ["archive.old_orders.*[id, total]"]
        );
        let h = hints("select * from customers", &SQLITE, Some(&cat), Kinds::ALL);
        assert_eq!((h[0].offset, h[0].side), (8, Side::Previous));
    }

    #[test]
    fn a_star_through_ctes_and_subqueries() {
        let cat = shop();
        assert_eq!(
            shown(
                "with big(n, t) as (select id, total from orders) select * from big",
                &SQLITE,
                None
            ),
            ["*[n, t]"]
        );
        assert_eq!(
            shown(
                "with b as (select id, total as amount from orders) select b.* from b",
                &PG,
                Some(&cat)
            ),
            ["b.*[id, amount]"]
        );
        assert_eq!(
            shown(
                "select * from (select c.*, 1 as one from customers c) x",
                &DUCK,
                Some(&cat)
            ),
            ["*[id, name, email, one]", "c.*[id, name, email]"]
        );
        // A subquery with an unnamed expression: not all known.
        assert_eq!(
            shown(
                "select * from (select id, total * 2 from orders) x",
                &SQLITE,
                Some(&cat)
            ),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_star_is_silent_unless_sure() {
        let cat = shop();
        for text in [
            // Merged join columns.
            "select * from orders join customers using (id)",
            "select * from orders natural join customers",
            // Unknown or unread.
            "select * from nowhere",
            "select * from broken_view",
            "select * from read_csv('x.csv')",
            "select * from notes_fts",
            // No source yet, or one of them unknown.
            "select * ",
            "select * from orders, nowhere",
            // A qualifier no source is called.
            "select x.* from orders",
            // `count(*)` is no select item's star.
            "select count(*) from orders",
            // DuckDB's `* EXCLUDE`.
            "select * exclude (id) from orders",
        ] {
            assert!(
                shown(text, &DUCK, Some(&cat)).is_empty(),
                "{text}: {:?}",
                shown(text, &DUCK, Some(&cat))
            );
        }
        // `t.*` beside `USING` is still certain.
        assert_eq!(
            shown(
                "select o.* from orders o join customers c using (id)",
                &SQLITE,
                Some(&cat)
            ),
            ["o.*[id, customer_id, total]"]
        );
        // Without a catalog: nothing of a table.
        assert!(shown("select * from orders", &SQLITE, None).is_empty());
    }

    #[test]
    fn later_branches_get_the_first_branch_s_names() {
        let cat = shop();
        assert_eq!(
            shown(
                "select id, name as who from customers union all select id, email from customers",
                &SQLITE,
                Some(&cat)
            ),
            // `id` says it already.
            ["who:email"]
        );
        assert_eq!(
            shown(
                "select 1 as a, 2 b union select 3, 4 intersect select x, y from t except select p, 5",
                &PG,
                None
            ),
            ["a:3", "b:4", "a:x", "b:y", "a:p", "b:5"]
        );
        // The first branch's `*`, expanded.
        assert_eq!(
            shown(
                "select * from orders union select 1, 2, 3",
                &SQLITE,
                Some(&cat)
            ),
            [
                "*[id, customer_id, total]",
                "id:1",
                "customer_id:2",
                "total:3"
            ]
        );
        // A first branch in brackets.
        assert_eq!(
            shown("(select id from orders) union (select 7)", &PG, Some(&cat)),
            ["id:7"]
        );
        // In a subquery and a CTE's body.
        assert_eq!(
            shown(
                "with u as (select id from orders union select 2) select * from (select total from orders union select 3) s",
                &DUCK,
                Some(&cat)
            ),
            ["id:2", "*[total]", "total:3"]
        );
        // An expression without an alias has no name to give.
        assert_eq!(
            shown(
                "select count(*), max(id) m from orders union select 1, 2",
                &SQLITE,
                Some(&cat)
            ),
            ["m:2"]
        );
    }

    #[test]
    fn set_operations_are_silent_unless_sure() {
        let cat = shop();
        for text in [
            // The first branch's `*` unknown.
            "select * from nowhere union select 1",
            // DuckDB's by name.
            "select id from orders union by name select 1 as id",
            "select id from orders union all by name select 1 as id",
            // More items than the first branch has.
            "select id from orders union select 1, 2",
            // A later branch's `*`.
            "select id from orders union select * from orders",
        ] {
            let h = shown(text, &DUCK, Some(&cat));
            assert!(h.iter().all(|h| !h.contains(':')), "{text}: {h:?}");
        }
    }

    #[test]
    fn each_kind_has_its_switch() {
        let cat = shop();
        let text =
            "insert into orders values (1, 2, 3); select * from orders union select 1, 2, 3; \
                    insert into orders (id) select 4";
        let kinds_of = |kinds: Kinds| -> Vec<Kind> {
            let mut k: Vec<Kind> = hints(text, &SQLITE, Some(&cat), kinds)
                .into_iter()
                .map(|h| h.kind)
                .collect();
            k.dedup();
            k
        };
        assert_eq!(
            kinds_of(Kinds::ALL),
            [
                Kind::InsertValue,
                Kind::Star,
                Kind::SetOperation,
                Kind::InsertSelect
            ]
        );
        let none = Kinds::NONE;
        assert!(kinds_of(none).is_empty());
        assert_eq!(kinds_of(Kinds { star: true, ..none }), [Kind::Star]);
    }

    /// customers (id) ← orders (customer_id NOT NULL) ← lines (order_id,
    /// nullable), people (id, partner_id unique and nullable → people),
    /// badges (code unique index), tags (no key).
    fn keyed() -> Catalog {
        use crate::catalog::{ForeignKey, Index, Key};
        let pk = |c: &str| Key {
            name: None,
            primary: true,
            columns: vec![c.into()],
        };
        let fk = |cols: &[&str], table: &str, to: &[&str]| ForeignKey {
            columns: cols.iter().map(|c| c.to_string()).collect(),
            table: table.into(),
            to: to.iter().map(|c| c.to_string()).collect(),
            ..ForeignKey::default()
        };
        let mut customers = table("customers", &["id", "name", "region"]);
        customers.keys = vec![pk("id")];
        let mut orders = table("orders", &["id", "customer_id", "total"]);
        orders.columns[1].not_null = true;
        orders.keys = vec![pk("id")];
        orders.foreign_keys = vec![fk(&["customer_id"], "customers", &["id"])];
        let mut lines = table("lines", &["order_id", "n", "sku"]);
        lines.keys = vec![Key {
            name: None,
            primary: true,
            columns: vec!["order_id".into(), "n".into()],
        }];
        // SQLite: a key that names no columns is to the primary key.
        lines.foreign_keys = vec![fk(&["order_id"], "orders", &[])];
        let mut people = table("people", &["id", "partner_id"]);
        people.keys = vec![
            pk("id"),
            Key {
                name: None,
                primary: false,
                columns: vec!["partner_id".into()],
            },
        ];
        people.foreign_keys = vec![fk(&["partner_id"], "people", &["id"])];
        let mut badges = table("badges", &["code", "region"]);
        badges.indexes = vec![
            Index {
                name: "badges_code".into(),
                unique: true,
                columns: vec!["code".into()],
                source: Some("CREATE UNIQUE INDEX badges_code ON badges (code)".into()),
            },
            Index {
                name: "badges_region".into(),
                unique: true,
                columns: vec!["region".into()],
                source: Some("CREATE UNIQUE INDEX r ON badges (region) WHERE code > 0".into()),
            },
        ];
        let tags = table("tags", &["sku", "label"]);
        Catalog {
            schemas: vec![Schema {
                name: "main".into(),
                current: true,
                loaded: true,
                tables: vec![customers, orders, lines, people, badges, tags],
                ..Schema::default()
            }],
        }
    }

    fn joined(text: &str, driver: &Driver) -> Vec<String> {
        hints(text, driver, Some(&keyed()), Kinds::ALL)
            .into_iter()
            .filter(|h| matches!(h.kind, Kind::Join(_)))
            .map(|h| {
                let before: String = text.chars().take(h.offset).collect();
                let word: String = before.split_whitespace().last().unwrap_or("").into();
                format!("{word}[{}]", h.label)
            })
            .collect()
    }

    #[test]
    fn a_join_s_cardinality_from_its_keys() {
        // One customer to each order (the key is NOT NULL), any number of
        // orders to a customer; either way round.
        assert_eq!(
            joined(
                "select * from customers c join orders o on o.customer_id = c.id",
                &SQLITE
            ),
            ["join[1 ↔ 0..n]"]
        );
        assert_eq!(
            joined(
                "select * from orders o left join customers c on c.id = o.customer_id",
                &SQLITE
            ),
            ["join[0..n ↔ 1]"]
        );
        // A nullable key: at most one; a key to the primary key by default;
        // several joins, each to the table its condition names.
        assert_eq!(
            joined(
                "select * from customers c inner join orders o on c.id = o.customer_id \
                 right outer join lines l on l.order_id = o.id",
                &SQLITE
            ),
            ["join[1 ↔ 0..n]", "join[0..1 ↔ 0..n]"]
        );
        // A self-join through a unique, nullable key: one to one at most.
        assert_eq!(
            joined(
                "select * from people a full join people b on b.partner_id = a.id",
                &SQLITE
            ),
            ["join[0..1 ↔ 0..1]"]
        );
        // No foreign key: a unique index's side at most one, a plain column
        // any number; a partial unique index is no key.
        assert_eq!(
            joined(
                "select * from tags t join badges b on b.code = t.label; \
                 select * from customers c join badges b on b.region = c.region; \
                 select * from tags t join lines l on l.sku = t.sku",
                &SQLITE
            ),
            [
                "join[0..n ↔ 0..1]",
                "join[0..n ↔ 0..n]",
                "join[0..n ↔ 0..n]"
            ]
        );
        // `USING`: the one earlier table with the columns.
        assert_eq!(
            joined("select * from tags join lines using (sku)", &PG),
            ["join[0..n ↔ 0..n]"]
        );
        // MySQL's backticks, PostgreSQL's case folding.
        assert_eq!(
            joined(
                "select * from `customers` c join orders o on o.`customer_id` = c.ID",
                &Driver::Mysql
            ),
            ["join[1 ↔ 0..n]"]
        );
        assert_eq!(
            joined(
                "SELECT * FROM Customers C JOIN Orders O ON O.Customer_Id = C.Id",
                &PG
            ),
            ["JOIN[1 ↔ 0..n]"]
        );
    }

    #[test]
    fn a_join_is_silent_unless_sure() {
        for text in [
            // More than equalities of the two tables' columns.
            "select * from customers c join orders o on o.customer_id = c.id or o.id = 1",
            "select * from customers c join orders o on o.customer_id = c.id and o.total > 1",
            "select * from customers c join orders o on (o.customer_id = c.id)",
            "select * from customers c join orders o on o.customer_id = 1",
            "select * from customers c join orders o on customer_id = c.id",
            // Natural, cross, a subquery, an unknown table or column.
            "select * from customers natural join orders",
            "select * from customers cross join orders",
            "select * from customers c join (select * from orders) o on o.customer_id = c.id",
            "select * from customers c join nowhere o on o.customer_id = c.id",
            "select * from customers c join orders o on o.nothing = c.id",
            // Equalities with two earlier tables.
            "select * from customers c, tags t join lines l on l.order_id = c.id and l.sku = t.sku",
            // `USING` a column two earlier tables have.
            "select * from tags, lines join badges using (sku)",
        ] {
            assert!(joined(text, &SQLITE).is_empty(), "{text}");
        }
        // Nothing without a catalog.
        assert!(hints(
            "select * from customers c join orders o on o.customer_id = c.id",
            &SQLITE,
            None,
            Kinds::ALL
        )
        .is_empty());
    }

    #[test]
    fn each_join_type_has_its_switch() {
        let text = "select * from customers c join orders o on o.customer_id = c.id \
                    left join lines l on l.order_id = o.id \
                    right join lines m on m.order_id = o.id \
                    full join lines n on n.order_id = o.id";
        let types = |kinds: Kinds| -> Vec<Kind> {
            hints(text, &SQLITE, Some(&keyed()), kinds)
                .into_iter()
                .map(|h| h.kind)
                .filter(|k| *k != Kind::Star)
                .collect()
        };
        assert_eq!(
            types(Kinds::ALL),
            [
                Kind::Join(JoinType::Inner),
                Kind::Join(JoinType::Left),
                Kind::Join(JoinType::Right),
                Kind::Join(JoinType::Full)
            ]
        );
        assert_eq!(
            types(Kinds {
                left_join: true,
                ..Kinds::NONE
            }),
            [Kind::Join(JoinType::Left)]
        );
    }

    #[test]
    fn half_typed_text_never_panics() {
        let cat = shop();
        let text = "with a(x) as (select * from orders o join customers c on o.customer_id = c.id \
                    where \"x' and [y or `z) select a.* , (select 1 from \"Big Table\" b) \
                    from a, archive.old_orders x union (select * from customers) except select 1,2,3; \
                    insert into orders (id, total) values (1, 2), ((select 1), $$q$$) returning *; \
                    insert or replace into customers select * from customers union select 1, 2, 3; \
                    insert into archive.old_orders as t overriding system value values (";
        for driver in [
            Driver::Sqlite,
            Driver::Postgresql,
            Driver::Duckdb,
            Driver::Mysql,
        ] {
            let joins =
                "select * from customers c left outer join orders o on o.customer_id = c.id \
                         and c.id = o.id join lines using (order_id, n) full join people p on";
            for (text, cat) in [(text, &cat), (joins, &keyed())] {
                for end in 0..=text.chars().count() {
                    let cut: String = text.chars().take(end).collect();
                    for h in hints(&cut, &driver, Some(cat), Kinds::ALL) {
                        assert!(h.offset <= end);
                    }
                }
            }
        }
    }
}
