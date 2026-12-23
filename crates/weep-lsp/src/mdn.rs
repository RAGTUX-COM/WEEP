//! MDN's text for the documentation card (the owner's request of
//! 2026-12-21): the HTML server documents an element in a sentence and
//! links its page on developer.mozilla.org; where WEEP carries that page's
//! opening paragraphs (`data/mdn/html-elements.json`, built by
//! `tools/mdn/make_html_docs.py`), the card shows those, with the
//! attribution their licence asks for (CC BY-SA 2.5: by Mozilla
//! Contributors, the licence, the page). Keyed by the address in the
//! server's own answer, so nothing here names a file type, and a server
//! that links no such page is left as it answered. Nothing is fetched.

use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;

const DATA: &str = include_str!("../data/mdn/html-elements.json");
const SITE: &str = "https://developer.mozilla.org";
const LICENCE: &str = "https://creativecommons.org/licenses/by-sa/2.5/";
/// The pages' folder, as the server's link and MDN's slug spell it.
const ELEMENTS: &str = "/Web/HTML/Reference/Elements/";

/// Each page's slug and text, by its last part in lower case.
fn pages() -> &'static HashMap<String, (String, String)> {
    static PAGES: OnceLock<HashMap<String, (String, String)>> = OnceLock::new();
    PAGES.get_or_init(|| {
        let data: Value = serde_json::from_str(DATA).unwrap_or_default();
        let Some(elements) = data["elements"].as_object() else {
            return HashMap::new();
        };
        elements
            .iter()
            .filter_map(|(name, page)| {
                let slug = page["slug"].as_str()?.to_string();
                let text = page["text"].as_str()?.to_string();
                Some((name.to_lowercase(), (slug, text)))
            })
            .collect()
    })
}

/// The page a server's answer links, as its key in [`pages`].
fn linked_page(markdown: &str) -> Option<String> {
    let at = markdown.find("developer.mozilla.org/")?;
    let rest = &markdown[at..];
    let rest = &rest[rest.find(ELEMENTS)? + ELEMENTS.len()..];
    let end = rest.find([')', '#', '?', ' ', '\n']).unwrap_or(rest.len());
    let name = rest[..end].trim_end_matches('/');
    (!name.is_empty() && !name.contains('/')).then(|| name.to_lowercase())
}

/// A server's documentation of an element as the card's Markdown with
/// MDN's own paragraphs: the server's line on where it is available kept
/// first, then the text, a rule, who wrote it under which licence, and the
/// page, named for `name` (the tag hovered) when there is one. None when
/// the answer links no page WEEP has the text of.
pub fn element_card(markdown: &str, name: Option<&str>) -> Option<String> {
    let key = linked_page(markdown)?;
    let (slug, text) = pages().get(&key)?;
    let page = format!("{SITE}/en-US/docs/{slug}");
    let mut card = String::new();
    // "Widely available across major browsers (Baseline since 2015)".
    if let Some(available) = markdown.lines().find(|l| l.contains("Baseline")) {
        card.push_str(available.trim());
        card.push_str("\n\n");
    }
    let last = slug.rsplit('/').next().unwrap_or(slug);
    let name = name
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or(last);
    card.push_str(text);
    card.push_str("\n\n---\n\n");
    card.push_str(&format!(
        "By [Mozilla Contributors]({page}), [CC BY-SA 2.5]({LICENCE})\n\n"
    ));
    card.push_str(&format!("[`{name}` on developer.mozilla.org]({page})"));
    Some(card)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The HTML server's hover of `h1` (vscode-langservers-extracted 1.116).
    const H1: &str = "The h1 element represents a section heading.\n\n\
        ![Baseline icon](data:image/svg+xml;base64,PHN2Zz4=) _Widely available across major \
        browsers (Baseline since 2015)_\n\n\
        [MDN Reference](https://developer.mozilla.org/docs/Web/HTML/Reference/Elements/Heading_Elements)";

    #[test]
    fn every_page_has_its_text_and_absolute_links() {
        let pages = pages();
        assert!(pages.len() > 100, "{}", pages.len());
        for (name, (slug, text)) in pages {
            assert!(slug.starts_with("Web/HTML/Reference/Elements/"), "{name}");
            assert!(!text.is_empty() && !text.contains("{{"), "{name}");
            assert!(!text.contains("](/") && !text.contains("](#"), "{name}");
        }
    }

    #[test]
    fn an_elements_card_is_mdns_text_with_its_attribution() {
        let card = element_card(H1, Some("h1")).unwrap();
        let blocks: Vec<&str> = card.split("\n\n").collect();
        assert!(blocks[0].ends_with("(Baseline since 2015)_"), "{card}");
        assert!(
            blocks[1].contains("six levels of section headings"),
            "{card}"
        );
        assert_eq!(blocks[2], "---");
        assert_eq!(
            blocks[3],
            "By [Mozilla Contributors](https://developer.mozilla.org/en-US/docs/Web/HTML/Reference/Elements/Heading_Elements), [CC BY-SA 2.5](https://creativecommons.org/licenses/by-sa/2.5/)"
        );
        assert_eq!(
            blocks[4],
            "[`h1` on developer.mozilla.org](https://developer.mozilla.org/en-US/docs/Web/HTML/Reference/Elements/Heading_Elements)"
        );
        // Named for its page with no tag at hand.
        assert!(element_card(H1, None)
            .unwrap()
            .contains("[`Heading_Elements` on"));
    }

    #[test]
    fn an_answer_that_links_no_known_page_is_left_alone() {
        assert_eq!(element_card("fn main()", None), None);
        let other = "x\n\n[MDN Reference](https://developer.mozilla.org/docs/Web/CSS/color)";
        assert_eq!(element_card(other, None), None);
        let unknown = H1.replace("Heading_Elements", "no-such-element");
        assert_eq!(element_card(&unknown, None), None);
    }
}
