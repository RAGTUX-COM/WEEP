//! What a pack's rows claim, against the table so far (`docs/plugins.md`,
//! "Ids"): a language id, an extension or a file name, a server, a
//! formatter, a run.json type, a test runner or a build tool that is
//! already taken refuses the pack, and the reason names who has it. A
//! pack from outside keeps its settings keys under `<id>.`.

use weep_lang::formatters::Runs;
use weep_lang::Rows;

/// Rows with who brought them: "WEEP's own rows", "the bundled pack jig",
/// "the pack zig".
pub struct Owned {
    pub owner: String,
    pub rows: Rows,
}

/// Whether `name` is `<id>:<name>`, a part of the pack `id`'s own: the
/// form the seams' registries take a pack's runners and build tools in
/// (`weep_plugin::seams`), so a pack never takes or shadows a native one.
pub fn own_part(id: &str, name: &str) -> bool {
    name.split_once(':')
        .is_some_and(|(pack, part)| pack == id && crate::valid_id(part))
}

/// What the pack `id`'s rows name that its component does not have, once
/// the component is loaded (`weep --check-pack`, the app's load): a test
/// runner `<id>:<name>` whose `<name>` is not one of the component's
/// `dialects`, a build tool `<id>:<name>` with no `build-tool` export.
pub fn code_problems(
    id: &str,
    rows: &Rows,
    dialects: &[String],
    has_build_tool: bool,
) -> Vec<String> {
    let mut out = Vec::new();
    let own = |name: &str| {
        name.strip_prefix(id)
            .and_then(|n| n.strip_prefix(':'))
            .map(str::to_string)
    };
    for l in &rows.languages {
        for (_, runner) in l.test_runners {
            if let Some(name) = own(runner) {
                if !dialects.contains(&name) {
                    out.push(format!(
                        "the test runner `{runner}` is not one the component reads ({})",
                        if dialects.is_empty() {
                            "it reads none".to_string()
                        } else {
                            dialects.join(", ")
                        }
                    ));
                }
            }
        }
        for (tool, _) in l.build_tools().filter(|(t, _)| own(t).is_some()) {
            if !has_build_tool {
                let said =
                    format!("the build tool `{tool}` is named but the component exports none");
                if !out.contains(&said) {
                    out.push(said);
                }
            }
        }
    }
    out
}

/// The reasons `rows`, of the pack `id`, cannot join `table`. `bundled`:
/// the pack is WEEP's own, whose keys stay as they were (Fleet's where
/// Fleet has one, `weep.` for WEEP's). `grammars`: the names of the
/// pack's own grammars (`grammars/<name>/`), which its rows may name.
pub fn problems(
    id: &str,
    rows: &Rows,
    table: &[Owned],
    bundled: bool,
    grammars: &[String],
) -> Vec<String> {
    let mut out = Vec::new();
    let taken = |what: &str, name: &str, of: &dyn Fn(&Rows) -> bool| -> Option<String> {
        table
            .iter()
            .find(|o| of(&o.rows))
            .map(|o| format!("{what} `{name}` is taken by {}", o.owner))
    };
    let mut seen: Vec<(&str, &str)> = Vec::new();
    let mut once = |what: &'static str, name: &'static str, out: &mut Vec<String>| {
        if seen.contains(&(what, name)) {
            out.push(format!("{what} `{name}` is claimed twice in the pack"));
        }
        seen.push((what, name));
    };
    // A test runner may stand on several of the pack's languages (the web
    // pack's four script rows share theirs): it is claimed once.
    let mut runners: Vec<&str> = Vec::new();
    let mut tools: Vec<&str> = Vec::new();
    for l in &rows.languages {
        once("the language", l.id, &mut out);
        out.extend(taken("the language", l.id, &|r| {
            r.languages.iter().any(|x| x.id == l.id)
        }));
        for e in l.extensions {
            once("the extension", e, &mut out);
            if *e != e.to_ascii_lowercase() {
                out.push(format!(
                    "the extension `{e}` is not lower case (extensions are matched without regard to case)"
                ));
            }
            out.extend(taken("the extension", e, &|r| {
                r.languages.iter().any(|x| x.extensions.contains(e))
            }));
        }
        for n in l.file_names {
            once("the file name", n, &mut out);
            out.extend(taken("the file name", n, &|r| {
                r.languages.iter().any(|x| x.file_names.contains(n))
            }));
        }
        for i in l.interpreters {
            once("the interpreter", i, &mut out);
            out.extend(taken("the interpreter", i, &|r| {
                r.languages.iter().any(|x| x.interpreters.contains(i))
            }));
        }
        for t in l.run_types {
            once("the run.json type", t, &mut out);
            out.extend(taken("the run.json type", t, &|r| {
                r.languages.iter().any(|x| x.run_types.contains(t))
            }));
        }
        for (_, runner) in l.test_runners {
            if runners.contains(runner) {
                continue;
            }
            runners.push(runner);
            if !bundled && !own_part(id, runner) {
                out.push(format!(
                    "the test runner `{runner}` is not named `{id}:<name>`"
                ));
            }
            out.extend(taken("the test runner", runner, &|r| {
                r.languages
                    .iter()
                    .any(|x| x.test_runners.iter().any(|(_, n)| n == runner))
            }));
        }
        // A build tool may stand on several of the pack's languages too (the
        // JVM pack's Gradle and Maven on Java's and Kotlin's rows): claimed
        // once.
        for (tool, _) in l.build_tools() {
            if tools.contains(&tool) {
                continue;
            }
            tools.push(tool);
            if !bundled && !own_part(id, tool) {
                out.push(format!(
                    "the build tool `{tool}` is not named `{id}:<name>`"
                ));
            }
            out.extend(taken("the build tool", tool, &|r| {
                r.languages
                    .iter()
                    .any(|x| x.build_tools().any(|(t, _)| t == tool))
            }));
        }
        for s in l.servers {
            let known = rows.servers.iter().any(|x| x.id == *s)
                || table
                    .iter()
                    .any(|o| o.rows.servers.iter().any(|x| x.id == *s));
            if !known {
                out.push(format!("the language `{}` names no server `{s}`", l.id));
            }
        }
        if let Some(g) = l.grammar {
            if !bundled_grammar(g) && !grammars.iter().any(|own| own == g) {
                out.push(format!(
                    "the language `{}` names the grammar `{g}`, which neither WEEP nor the pack has (a pack's is a folder `grammars/{g}/`)",
                    l.id
                ));
            }
        }
    }
    for s in &rows.servers {
        once("the server", s.id, &mut out);
        out.extend(taken("the server", s.id, &|r| {
            r.servers.iter().any(|x| x.id == s.id)
        }));
        if s.programs.is_empty() {
            out.push(format!("the server `{}` names no program", s.id));
        }
        if !rows.languages.iter().any(|l| l.servers.contains(&s.id)) {
            out.push(format!(
                "no language of the pack names the server `{}`",
                s.id
            ));
        }
    }
    for f in &rows.formatters {
        once("the formatter", f.id, &mut out);
        out.extend(taken("the formatter", f.id, &|r| {
            r.formatters.iter().any(|x| x.id == f.id)
        }));
        if let Runs::Server { server, .. } = f.runs {
            let known = rows.servers.iter().any(|x| x.id == server)
                || table
                    .iter()
                    .any(|o| o.rows.servers.iter().any(|x| x.id == server));
            if !known {
                out.push(format!(
                    "the formatter `{}` names no server `{server}`",
                    f.id
                ));
            }
        }
    }
    if !bundled {
        out.extend(keys_outside(id, rows));
    }
    out
}

/// The settings keys of a pack from outside that are not under `<id>.`.
fn keys_outside(id: &str, rows: &Rows) -> Vec<String> {
    let mut keys: Vec<(&str, &str)> = Vec::new();
    for s in &rows.servers {
        if !s.settings.is_empty() {
            keys.push((s.id, s.settings));
        }
        for m in s.more_sections {
            keys.push((s.id, m.settings));
        }
        keys.extend(s.program_key.map(|k| (s.id, k)));
        keys.extend(s.arguments_key.map(|k| (s.id, k)));
        keys.extend(s.network_key.map(|k| (s.id, k)));
    }
    for f in &rows.formatters {
        keys.push((f.id, f.mode_key));
        keys.extend(f.glob_key.map(|k| (f.id, k)));
        keys.extend(f.params_key.map(|k| (f.id, k)));
        keys.extend(f.binary_key.map(|k| (f.id, k)));
    }
    keys.into_iter()
        .filter(|(_, key)| *key != id && !key.starts_with(&format!("{id}.")))
        .map(|(row, key)| format!("`{row}`'s settings key `{key}` is not under `{id}.`"))
        .collect()
}

/// Whether WEEP has the grammar `name` compiled in: every bundled grammar
/// has a bundled row naming it (`weep-syntax`'s test holds the two alike),
/// so the bundled rows' grammars are the list, whichever packs are on.
fn bundled_grammar(name: &str) -> bool {
    use std::sync::OnceLock;
    static NAMES: OnceLock<Vec<&'static str>> = OnceLock::new();
    NAMES
        .get_or_init(|| {
            Rows::bundled(|_| false)
                .languages
                .iter()
                .filter_map(|l| l.grammar)
                .collect()
        })
        .contains(&name)
}

/// The first part of every settings key the bundled rows use: a pack from
/// outside may not take one as its id, nor `weep` (WEEP's own keys) or
/// `fleet`.
pub fn reserved_ids() -> Vec<String> {
    let mut out = vec!["weep".to_string(), "fleet".to_string()];
    let rows = Rows::bundled(|_| false);
    let mut keys: Vec<&str> = Vec::new();
    for s in &rows.servers {
        keys.push(s.settings);
        keys.extend(s.more_sections.iter().map(|m| m.settings));
        keys.extend(s.program_key);
        keys.extend(s.arguments_key);
        keys.extend(s.network_key);
    }
    for f in &rows.formatters {
        keys.push(f.mode_key);
        keys.extend(f.glob_key);
        keys.extend(f.params_key);
        keys.extend(f.binary_key);
    }
    for key in keys {
        let first = key.split('.').next().unwrap_or("");
        if !first.is_empty() && !out.iter().any(|o| o == first) {
            out.push(first.to_string());
        }
    }
    out
}
