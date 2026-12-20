//! The catalog object a name in a statement stands for (Reveal in the
//! Database tool, the revisit's step 9): the table, view, column, routine
//! or schema the name at the caret names, read through [`crate::complete`]'s
//! scope, so an alias, a CTE, a qualified name and a column of a table in
//! scope are told apart as completion tells them. Only the catalog it is
//! handed is read (the cache's or the last read); nothing connects.

use crate::catalog::{Catalog, Schema};
use crate::complete::{
    is_name, lookup, search_order, statement_at, tokens, Context, Cte, Ident, InScope, Resolved,
    Stmt,
};
use crate::connections::Driver;

/// What a name was found to be, by the catalog's own names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Named {
    /// By [`Schema::key`].
    Schema { schema: String },
    /// A table or a view.
    Table { schema: String, table: String },
    Column {
        schema: String,
        table: String,
        column: String,
    },
    /// By its place in the schema's `routines`.
    Routine { schema: String, index: usize },
}

/// What the name at char `caret` of `text` stands for. `None`: there is
/// no name at the caret. `Err`: there is one, and the words saying why it
/// cannot be shown.
pub fn named_at(text: &str, caret: usize, cx: Context) -> Option<Result<Named, String>> {
    let driver = cx.driver;
    let chars: Vec<char> = text.chars().collect();
    let caret = caret.min(chars.len());
    let all = tokens(&chars, driver);
    let ts = statement_at(text, caret, driver, &all)?;
    let st = Stmt::new(ts, driver);
    // The name the caret is in, else the one it ends.
    let at = st
        .ts
        .iter()
        .position(|t| t.range.start <= caret && caret < t.range.end && is_name(t))
        .or_else(|| {
            st.ts
                .iter()
                .position(|t| t.range.end == caret && is_name(t))
        })?;
    let word = st.ts[at].ident.clone()?;
    let Some(catalog) = cx.catalog else {
        return Some(Err(format!(
            "Nothing is known of the database yet: connect to read what {} is",
            word.name
        )));
    };
    // The dotted name round it, up to the caret's part.
    let mut first = at;
    while first >= 2 && st.ts[first - 1].is(".") && is_name(&st.ts[first - 2]) {
        first -= 2;
    }
    let prefix: Vec<Ident> = (first..=at)
        .step_by(2)
        .filter_map(|i| st.ts[i].ident.clone())
        .collect();
    let more =
        st.ts.get(at + 1).is_some_and(|t| t.is(".")) && st.ts.get(at + 2).is_some_and(is_name);
    let called = st.ts.get(at + 1).is_some_and(|t| t.is("("));
    let pos = st.ts[at].range.end;
    let scope = st.scope(pos, Some(catalog));
    let ctes = st.ctes_at(pos);
    Some(resolve(
        &Reading {
            catalog,
            driver,
            scope: &scope,
            ctes: &ctes,
        },
        at,
        &prefix,
        more,
        called,
    ))
}

struct Reading<'a, 'c> {
    catalog: &'c Catalog,
    driver: &'a Driver,
    scope: &'a [InScope<'c>],
    ctes: &'a [Cte],
}

fn unknown(name: &str) -> String {
    format!("The catalog knows no table, view, column or routine named {name}")
}

fn cte(name: &str) -> String {
    format!("{name} is this statement's own (a CTE or a subquery), not the database's")
}

fn table(resolved: &Resolved, name: &str) -> Result<Named, String> {
    match resolved {
        Resolved::Table(schema, table) => Ok(Named::Table {
            schema: schema.key(),
            table: table.name.clone(),
        }),
        Resolved::Columns(..) => Err(cte(name)),
        Resolved::Unknown | Resolved::Missing => Err(unknown(name)),
    }
}

fn column(resolved: &Resolved, column: &Ident, driver: &Driver) -> Option<Named> {
    let Resolved::Table(schema, table) = resolved else {
        return None;
    };
    let found = table
        .columns
        .iter()
        .find(|c| column.names(&c.name, driver))?;
    Some(Named::Column {
        schema: schema.key(),
        table: table.name.clone(),
        column: found.name.clone(),
    })
}

impl Reading<'_, '_> {
    fn schemas(&self, parts: &[Ident]) -> Vec<&Schema> {
        self.catalog
            .schemas
            .iter()
            .filter(|s| match parts {
                [schema] => schema.names(&s.name, self.driver),
                [database, schema] => {
                    schema.names(&s.name, self.driver)
                        && s.database
                            .as_deref()
                            .is_some_and(|d| database.names(d, self.driver))
                }
                _ => false,
            })
            .collect()
    }

    fn routine(&self, schemas: &[&Schema], name: &Ident) -> Option<Named> {
        schemas.iter().filter(|s| s.loaded).find_map(|s| {
            let index = s
                .routines
                .iter()
                .position(|r| name.names(&r.name, self.driver))?;
            Some(Named::Routine {
                schema: s.key(),
                index,
            })
        })
    }

    /// The source in scope a name calls a table by (its alias, or its own
    /// name), the caret's own level first.
    fn source(&self, name: &Ident) -> Option<&InScope<'_>> {
        self.scope.iter().find(|s| {
            s.source
                .called()
                .is_some_and(|c| crate::complete::name_eq(c, name, self.driver))
        })
    }

    fn is_cte(&self, name: &Ident) -> bool {
        self.ctes
            .iter()
            .any(|c| crate::complete::name_eq(&c.name, name, self.driver))
    }
}

fn resolve(
    r: &Reading,
    at: usize,
    prefix: &[Ident],
    more: bool,
    called: bool,
) -> Result<Named, String> {
    let last = prefix.last().expect("the caret's name");
    let n = prefix.len();
    let shown: Vec<&str> = prefix.iter().map(|p| p.name.as_str()).collect();
    let shown = shown.join(".");

    // A table's name in `FROM`, `JOIN`, `INTO`, `UPDATE`: as the scope
    // resolved it.
    let source = r
        .scope
        .iter()
        .find(|s| s.source.name_tokens.contains(&at) && !s.source.function);
    if let Some(source) = source {
        let parts = &source.source.parts;
        if n == parts.len() {
            return table(&source.resolved, &shown);
        }
        // Its schema (or DuckDB's database and schema).
        if let Some(schema) = r.schemas(prefix).first() {
            return Ok(Named::Schema {
                schema: schema.key(),
            });
        }
        return Err(unknown(&shown));
    }

    if n == 1 {
        if more {
            // `alias.column` or `table.column` with the caret on the first.
            if let Some(source) = r.source(last) {
                return table(&source.resolved, &shown);
            }
            if r.is_cte(last) {
                return Err(cte(&shown));
            }
            if let Some(schema) = r.schemas(prefix).first() {
                return Ok(Named::Schema {
                    schema: schema.key(),
                });
            }
            // DuckDB's `database.schema`: the database alone is no row.
            return Err(unknown(&shown));
        }
        if called {
            let order = search_order(r.catalog);
            return r.routine(&order, last).ok_or_else(|| unknown(&shown));
        }
        // A column of a table in scope, the caret's own level first.
        let mut own: Vec<&InScope> = r.scope.iter().filter(|s| s.own).collect();
        own.extend(r.scope.iter().filter(|s| !s.own));
        if let Some(found) = own.iter().find_map(|s| column(&s.resolved, last, r.driver)) {
            return Ok(found);
        }
        // An alias where it is given.
        if let Some(source) = r.scope.iter().find(|s| {
            s.source
                .alias
                .as_ref()
                .is_some_and(|a| crate::complete::name_eq(a, last, r.driver))
        }) {
            return table(&source.resolved, &shown);
        }
        if r.is_cte(last) {
            return Err(cte(&shown));
        }
        if let found @ Resolved::Table(..) = lookup(r.catalog, prefix, r.driver) {
            return table(&found, &shown);
        }
        if let Some(schema) = r.schemas(prefix).first() {
            return Ok(Named::Schema {
                schema: schema.key(),
            });
        }
        let order = search_order(r.catalog);
        return r.routine(&order, last).ok_or_else(|| unknown(&shown));
    }

    let qualifier = &prefix[..n - 1];
    if !more && !called {
        // `alias.column`, `table.column`, `schema.table.column`.
        if let [alias] = qualifier {
            if let Some(source) = r.source(alias) {
                return match column(&source.resolved, last, r.driver) {
                    Some(found) => Ok(found),
                    None if matches!(source.resolved, Resolved::Columns(..)) => Err(cte(&shown)),
                    None => Err(unknown(&shown)),
                };
            }
        }
        if let found @ Resolved::Table(..) = lookup(r.catalog, qualifier, r.driver) {
            if let Some(found) = column(&found, last, r.driver) {
                return Ok(found);
            }
        }
    }
    if called {
        let schemas = r.schemas(qualifier);
        return r.routine(&schemas, last).ok_or_else(|| unknown(&shown));
    }
    if let found @ Resolved::Table(..) = lookup(r.catalog, prefix, r.driver) {
        return table(&found, &shown);
    }
    if more {
        if let Some(schema) = r.schemas(prefix).first() {
            return Ok(Named::Schema {
                schema: schema.key(),
            });
        }
    }
    Err(unknown(&shown))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{Column, Routine, Table, TableKind};

    fn table(name: &str, columns: &[&str]) -> Table {
        Table {
            name: name.to_string(),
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
        Catalog {
            schemas: vec![
                Schema {
                    name: "public".to_string(),
                    current: true,
                    loaded: true,
                    tables: vec![
                        table("users", &["id", "name"]),
                        table("orders", &["id", "user_id", "total"]),
                        Table {
                            kind: TableKind::View,
                            ..table("big_orders", &["id"])
                        },
                    ],
                    routines: vec![Routine {
                        name: "total_of".to_string(),
                        ..Routine::default()
                    }],
                    ..Schema::default()
                },
                Schema {
                    name: "audit".to_string(),
                    loaded: true,
                    tables: vec![table("log", &["at", "what"])],
                    ..Schema::default()
                },
            ],
        }
    }

    /// The name at the `|` of `text`.
    fn at(text: &str) -> Option<Result<Named, String>> {
        let caret = text.find('|').expect("a caret");
        let text = text.replace('|', "");
        let catalog = shop();
        let cx = Context {
            driver: &Driver::Postgresql,
            catalog: Some(&catalog),
        };
        named_at(&text, caret, cx)
    }

    fn t(schema: &str, table: &str) -> Option<Result<Named, String>> {
        Some(Ok(Named::Table {
            schema: schema.to_string(),
            table: table.to_string(),
        }))
    }

    fn c(schema: &str, table: &str, column: &str) -> Option<Result<Named, String>> {
        Some(Ok(Named::Column {
            schema: schema.to_string(),
            table: table.to_string(),
            column: column.to_string(),
        }))
    }

    #[test]
    fn a_table_s_name_is_the_table() {
        assert_eq!(at("SELECT * FROM us|ers"), t("public", "users"));
        assert_eq!(at("SELECT * FROM users|"), t("public", "users"));
        assert_eq!(at("SELECT * FROM audit.l|og"), t("audit", "log"));
        assert_eq!(
            at("SELECT * FROM au|dit.log"),
            Some(Ok(Named::Schema {
                schema: "audit".to_string()
            }))
        );
        assert_eq!(at("SELECT * FROM big_or|ders"), t("public", "big_orders"));
        assert_eq!(at("INSERT INTO ord|ers VALUES (1)"), t("public", "orders"));
        // Folded as PostgreSQL folds it.
        assert_eq!(at("SELECT * FROM USE|RS"), t("public", "users"));
        assert!(matches!(at("SELECT * FROM \"USE|RS\""), Some(Err(_))));
    }

    #[test]
    fn an_alias_stands_for_its_table_and_a_column_for_its_own() {
        let q = "SELECT u.name, o.total FROM users u JOIN orders o ON o.user_id = u.id";
        let with =
            |marked: &str| at(&q.replacen(&marked.replace('#', ""), &marked.replace('#', "|"), 1));
        assert_eq!(with("u#.name"), t("public", "users"));
        assert_eq!(with("u.na#me"), c("public", "users", "name"));
        assert_eq!(with("o.to#tal"), c("public", "orders", "total"));
        assert_eq!(with("users u#"), t("public", "users"));
        assert_eq!(with("o.user_#id"), c("public", "orders", "user_id"));
        // Unqualified: the table in scope that has it.
        assert_eq!(
            at("SELECT tot|al FROM orders WHERE id > 1"),
            c("public", "orders", "total")
        );
        assert_eq!(
            at("SELECT public.users.na|me FROM public.users"),
            c("public", "users", "name")
        );
    }

    #[test]
    fn a_cte_is_the_statement_s_own() {
        let found = at("WITH recent AS (SELECT * FROM orders) SELECT * FROM rec|ent");
        assert!(
            matches!(&found, Some(Err(e)) if e.contains("CTE")),
            "{found:?}"
        );
        // Its body's tables are still the database's.
        assert_eq!(
            at("WITH recent AS (SELECT * FROM ord|ers) SELECT * FROM recent"),
            t("public", "orders")
        );
    }

    #[test]
    fn a_routine_is_found_by_its_call() {
        assert_eq!(
            at("SELECT total_o|f(1)"),
            Some(Ok(Named::Routine {
                schema: "public".to_string(),
                index: 0
            }))
        );
        assert_eq!(
            at("SELECT public.total_o|f(1)"),
            Some(Ok(Named::Routine {
                schema: "public".to_string(),
                index: 0
            }))
        );
    }

    #[test]
    fn mysql_names_are_in_backticks_and_its_strings_name_nothing() {
        let catalog = shop();
        let my = |text: &str| {
            let caret = text.find('|').expect("a caret");
            let text = text.replace('|', "");
            let cx = Context {
                driver: &Driver::Mysql,
                catalog: Some(&catalog),
            };
            named_at(&text, caret, cx)
        };
        assert_eq!(my("SELECT * FROM `us|ers`"), t("public", "users"));
        assert_eq!(my("SELECT * FROM `audit`.`l|og`"), t("audit", "log"));
        assert_eq!(
            my("SELECT `u`.`na|me` FROM users u"),
            c("public", "users", "name")
        );
        assert_eq!(my("SELECT \"us|ers\""), None);
        assert_eq!(my("SELECT 1 # us|ers"), None);
    }

    #[test]
    fn nothing_or_an_unknown_name_says_so() {
        assert_eq!(at("SELECT 1 |"), None);
        assert_eq!(at("SELECT 'us|ers'"), None);
        assert_eq!(at("SEL|ECT 1"), None);
        assert!(matches!(at("SELECT * FROM nothi|ng"), Some(Err(_))));
        let text = "SELECT * FROM users";
        let cx = Context {
            driver: &Driver::Sqlite,
            catalog: None,
        };
        assert!(matches!(named_at(text, 16, cx), Some(Err(e)) if e.contains("connect")));
    }
}
