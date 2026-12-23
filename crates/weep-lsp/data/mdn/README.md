# MDN's text

`html-elements.json` holds the opening paragraphs of MDN's reference page for each HTML
element, taken from <https://github.com/mdn/content> at the commit its `source` names by
`tools/mdn/make_html_docs.py` (macros written out, links made absolute, nothing else changed).

The text is by Mozilla Contributors and is licensed under
[CC BY-SA 2.5](https://creativecommons.org/licenses/by-sa/2.5/). It is not under WEEP's own
licence: whoever passes this file on, alone or inside WEEP, passes it on under CC BY-SA 2.5,
with this attribution. WEEP shows the attribution, the licence and a link to the page under
every text it shows from here (`crates/weep-lsp/src/mdn.rs`).
