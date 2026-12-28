//! WEEP's own `weep.jig` rows (jig's rung 2; the type and its fields are
//! `weep_jig::rows`'): a jigfile's recipe run by `jig` from `PATH`.

use crate::config::{expand_variables, RunConfig};
use serde_json::Value;
use std::path::Path;
use weep_jig::rows::Fields;

pub use weep_jig::rows::{is_row, Ask, TYPE};

/// The key that answers a recipe's question in advance.
const YES: &str = "yes";

/// A row's fields, Fleet's variables expanded by `x`.
pub(crate) fn fields(config: &RunConfig, x: &dyn Fn(&str) -> String) -> Fields {
    let text = |key: &str| config.rest.get(key).and_then(Value::as_str).map(x);
    Fields {
        file: text("file"),
        recipe: text("recipe"),
        args: config.args.iter().map(|a| x(a)).collect(),
        yes: config.rest.get(YES).and_then(Value::as_bool) == Some(true),
        working_dir: config.working_dir.as_deref().map(x),
    }
}

fn fields_in(config: &RunConfig, root: &Path) -> Fields {
    let home = crate::config::user_home();
    fields(config, &|text| {
        expand_variables(text, root, home.as_deref())
    })
}

/// What a start of the row asks first (`weep_jig::rows::Fields::asks`):
/// its recipe's arguments, then whether to run it. `None` for a row of
/// another type. Reads the jigfile; starts nothing.
pub fn asks(config: &RunConfig, root: &Path) -> Option<Ask> {
    is_row(&config.kind)
        .then(|| fields_in(config, root).asks(root))
        .flatten()
}

/// The row with the arguments typed at the prompt, split as a shell's
/// words are; `None` for none.
pub fn with_arguments(config: &RunConfig, typed: &str) -> Option<RunConfig> {
    let args = crate::node::split_words(typed);
    (!args.is_empty()).then(|| RunConfig {
        args,
        ..config.clone()
    })
}

/// The row with its recipe's question answered: for the one start it was
/// asked at, never kept.
pub fn confirmed(config: &RunConfig) -> RunConfig {
    let mut config = config.clone();
    config.rest.insert(YES.into(), true.into());
    config
}

/// The rows offered beside `existing` (`weep_jig::rows::offered_rows`).
pub fn offered_rows(root: &Path, files: &[&str], existing: &[RunConfig]) -> Vec<RunConfig> {
    let existing: Vec<(String, Fields)> = existing
        .iter()
        .map(|c| {
            let fields = if is_row(&c.kind) {
                fields_in(c, root)
            } else {
                Fields::default()
            };
            (c.name.clone(), fields)
        })
        .collect();
    weep_jig::rows::offered_rows(root, files, &existing)
        .into_iter()
        .filter_map(|row| serde_json::from_value(row).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(value: Value) -> RunConfig {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_row_is_a_jig_command_line_in_its_jigfiles_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir(root.join("sub")).unwrap();
        std::fs::write(root.join("sub/jigfile"), "b(x):\n    echo\nw:\n").unwrap();
        let config = row(json!({
            "type": "weep.jig", "name": "b", "file": "sub/jigfile", "recipe": "b",
            "args": ["$PROJECT_DIR$/a b", "--n"], "environment": {"K": "v"},
        }));
        let command = config.command(root, None).unwrap();
        let shown = root.display().to_string();
        assert_eq!(command.program, "jig");
        assert_eq!(command.args, ["b", &format!("{shown}/a b"), "--n"]);
        assert_eq!(command.cwd, root.join("sub"));
        assert_eq!(command.env, [("K".to_string(), "v".to_string())]);
        // Another folder: the file is named, whole.
        let config = row(json!({
            "type": "weep.jig", "name": "b", "file": "sub/jigfile", "recipe": "b",
            "workingDir": "$PROJECT_DIR$",
        }));
        let command = config.command(root, None).unwrap();
        let file = root.join("sub").join("jigfile").display().to_string();
        assert_eq!(command.args, ["--file", &file, "b"]);
        assert_eq!(command.cwd, root);

        // Its arguments asked for, then typed.
        assert!(matches!(asks(&config, root), Some(Ask::Arguments { .. })));
        assert_eq!(with_arguments(&config, "  "), None);
        let typed = with_arguments(&config, "'a b' c").unwrap();
        assert_eq!(typed.args, ["a b", "c"]);
        assert_eq!(asks(&typed, root), None);
        // The answer goes before the recipe, as jig wants it.
        let command = confirmed(&typed).command(root, None).unwrap();
        assert_eq!(command.args, ["--yes", "--file", &file, "b", "a b", "c"]);
        let other = row(json!({"type": "command", "name": "c", "program": "jig"}));
        assert_eq!(asks(&other, root), None);
        // One without a recipe says what it needs.
        let bare = row(json!({"type": "weep.jig", "name": "x"}));
        assert!(bare.command(root, None).unwrap_err().contains("\"recipe\""));
        // Offered: what run.json does not run yet.
        let files = ["sub/jigfile"];
        let names = |existing: &[RunConfig]| -> Vec<String> {
            offered_rows(root, &files, existing)
                .into_iter()
                .map(|c| c.name)
                .collect()
        };
        assert_eq!(names(&[]), ["jig b (sub)", "jig w (sub)"]);
        assert_eq!(names(&[typed]), ["jig w (sub)"]);
    }
}
