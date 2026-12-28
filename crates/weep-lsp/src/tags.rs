//! What a server offers as the name of a tag (`<My`). Vue's server lists
//! the elements, the components and the script's own names, and with them
//! every export the TypeScript server could import (`watchEffect`,
//! `vModelDynamic`), each marked in the item's data
//! ([`weep_lang::Server::tag_imports`] says where). Of the marked ones only
//! those that can name a component stay: a name in capitals first or with a
//! hyphen, as a component is written in a template, and not one the list
//! has already (a component imported before is offered once more to import).

use lsp_types::CompletionItem;

/// Whether the text before the caret ends in a tag's name being written:
/// `<`, `</` or either with a part of a name.
pub fn names_tag(before: &str) -> bool {
    let name = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ':');
    let rest = before.trim_end_matches(name);
    rest.ends_with('<') || rest.ends_with("</")
}

/// `items` of a server that marks its imports at `mark`, for a tag's name.
pub fn fitting(items: Vec<CompletionItem>, mark: &str) -> Vec<CompletionItem> {
    let imports = |item: &CompletionItem| {
        let marked = item.data.as_ref().zip(pointer_in_data(mark));
        marked.is_some_and(|(data, at)| data.pointer(at).is_some_and(|v| !v.is_null()))
    };
    let there: std::collections::HashSet<String> = items
        .iter()
        .filter(|i| !imports(i))
        .map(|i| i.label.clone())
        .collect();
    items
        .into_iter()
        .filter(|i| !imports(i) || (names_component(&i.label) && !there.contains(&i.label)))
        .collect()
}

/// The pointer into an item as one into its `data`, the only part a
/// server marks.
fn pointer_in_data(mark: &str) -> Option<&str> {
    mark.strip_prefix("/data").filter(|m| m.starts_with('/'))
}

fn names_component(name: &str) -> bool {
    name.contains('-') || name.chars().next().is_some_and(char::is_uppercase)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_tags_name_is_what_follows_the_angle_bracket() {
        for before in ["<", "  <My", "</", "<p></my-but", "<svg:a", "<A.B"] {
            assert!(names_tag(before), "{before}");
        }
        for before in ["", "My", "<p ", "<p :a", "{{ a", "< a", "<p>co", "/a"] {
            assert!(!names_tag(before), "{before}");
        }
    }

    #[test]
    fn only_components_not_there_yet_are_offered_to_import() {
        let item = |label: &str, import: bool| -> CompletionItem {
            let mut data = json!({"original": {"data": {}}});
            if import {
                data["original"]["data"]["mark"] = json!({"fileName": "a.vue"});
            }
            serde_json::from_value(json!({"label": label, "data": data})).unwrap()
        };
        let plain = |label: &str| CompletionItem::new_simple(label.into(), String::new());
        let items = vec![
            plain("summary"),
            item("MyButton", false),
            item("count", false),
            item("MyButton", true),
            item("RouterLink", true),
            item("router-link", true),
            item("watchEffect", true),
        ];
        let labels = |items: Vec<CompletionItem>| -> Vec<String> {
            items.into_iter().map(|i| i.label).collect()
        };
        let kept = labels(fitting(items.clone(), "/data/original/data/mark"));
        assert_eq!(
            kept,
            ["summary", "MyButton", "count", "RouterLink", "router-link"]
        );
        // A mark no item has leaves the list as it came.
        assert_eq!(labels(fitting(items.clone(), "/data/other")).len(), 7);
        assert_eq!(labels(fitting(items, "/label")).len(), 7);
    }
}
