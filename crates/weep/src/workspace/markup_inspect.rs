//! HTML's obsolete attributes as problems (`align` on a `<p>`), after the
//! JetBrains IDEs' "Obsolete attribute" inspection: WEEP's own, since the
//! HTML server says nothing of them. What is obsolete is
//! `weep_syntax::obsolete`'s to say, from the HTML Standard's list.
//!
//! As the SQL inspections go (`sql_complete.rs`): `document_for` hands
//! each new document here, an HTML or Markdown file's is inspected now
//! and half a second after its last edit, off the main thread on a copy
//! of its syntax tree, and the findings are the document's diagnostics of
//! the source [`SOURCE`]. `weep.html.obsoleteAttributes` gives their
//! severity or turns them off; a change of it inspects every file again.

use super::*;
use crate::document::{DocumentEvent, Problem, Severity};
use gpui::{Subscription, WeakEntity};
use weep_syntax::obsolete::{self, Obsolete};
use weep_syntax::Language;

/// The document's diagnostic source the inspection writes.
pub(super) const SOURCE: &str = "weep-html-inspections";
/// How long after the last edit a file is inspected again.
const INSPECT_DELAY: Duration = Duration::from_millis(500);

/// The documents watched for the inspection.
#[derive(Default)]
pub(super) struct MarkupState {
    docs: Vec<(WeakEntity<Document>, Subscription)>,
    settings: Option<Subscription>,
    /// The severity last read from the settings (`None`: off).
    level: Option<Severity>,
}

/// `weep.html.obsoleteAttributes` as a severity, `None` for `off`.
pub(super) fn level(value: &str) -> Option<Severity> {
    match value {
        "off" => None,
        "weakWarning" => Some(Severity::Weak),
        _ => Some(Severity::Warning),
    }
}

/// Whether a file of `language` may hold HTML the inspection reads.
fn inspected(language: Option<Language>) -> bool {
    matches!(language, Some(Language::Html | Language::Markdown))
}

/// What a finding says.
pub(super) fn message(found: &Obsolete) -> String {
    format!(
        "Obsolete attribute: {} on <{}>",
        found.attribute, found.element
    )
}

impl Workspace {
    /// A document was made: an HTML or Markdown file's is inspected now
    /// and after edits.
    pub(super) fn markup_document_opened(
        &mut self,
        doc: &Entity<Document>,
        cx: &mut Context<Self>,
    ) {
        if !inspected(doc.read(cx).language) {
            return;
        }
        if self.markup.settings.is_none() {
            let read = |cx: &App| level(Self::settings(cx).weep_html_obsolete_attributes());
            self.markup.level = read(cx);
            // The severity changed, or the inspection went on or off:
            // every file again.
            let sub = cx.observe_global::<AppSettings>(move |this, cx| {
                let now = read(cx);
                if this.markup.level == now {
                    return;
                }
                this.markup.level = now;
                let docs: Vec<Entity<Document>> = this
                    .markup
                    .docs
                    .iter()
                    .filter_map(|(d, _)| d.upgrade())
                    .collect();
                for doc in docs {
                    this.markup_inspect(&doc, Duration::ZERO, cx);
                }
            });
            self.markup.settings = Some(sub);
        }
        let events = cx.subscribe(doc, |this, doc, event: &DocumentEvent, cx| {
            if matches!(event, DocumentEvent::Changed) {
                this.markup_inspect(&doc, INSPECT_DELAY, cx);
            }
        });
        self.markup.docs.retain(|(d, _)| d.upgrade().is_some());
        self.markup.docs.push((doc.downgrade(), events));
        self.markup_inspect(doc, Duration::ZERO, cx);
    }

    /// Inspects a file after `delay`, unless it was edited meanwhile (that
    /// edit's own turn comes after it).
    fn markup_inspect(&mut self, doc: &Entity<Document>, delay: Duration, cx: &mut Context<Self>) {
        let version = doc.read(cx).buffer.version();
        let doc = doc.clone();
        cx.spawn(async move |this, cx| {
            if !delay.is_zero() {
                cx.background_executor().timer(delay).await;
            }
            // The tree of this very text, copied for the other thread.
            let Ok(Some((severity, read))) = this.update(cx, |this, cx| {
                let level = this.markup.level;
                doc.update(cx, |d, cx| {
                    if d.buffer.version() != version {
                        return None;
                    }
                    let Some(severity) = level.filter(|_| inspected(d.language)) else {
                        if d.has_diagnostics_from(SOURCE) {
                            d.set_diagnostics_from(SOURCE, version, Vec::new(), cx);
                        }
                        return None;
                    };
                    let tree = d.syntax().and_then(|t| t.fork())?;
                    Some((severity, (tree, d.buffer.text())))
                })
            }) else {
                return;
            };
            let found = cx
                .background_spawn(async move {
                    let (tree, text) = read;
                    obsolete::obsolete_attributes(&tree, &text)
                })
                .await;
            let _ = this.update(cx, |_, cx| {
                doc.update(cx, |d, cx| {
                    if d.buffer.version() != version {
                        return;
                    }
                    if found.is_empty() && !d.has_diagnostics_from(SOURCE) {
                        return;
                    }
                    let problems = found
                        .iter()
                        .map(|f| Problem {
                            range: d.buffer.byte_to_char(f.range.start)
                                ..d.buffer.byte_to_char(f.range.end),
                            message: message(f),
                            severity,
                            unused: false,
                            deprecated: false,
                            diagnostic: None,
                        })
                        .collect();
                    d.set_diagnostics_from(SOURCE, version, problems, cx);
                })
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_gives_the_severity() {
        assert_eq!(level("warning"), Some(Severity::Warning));
        assert_eq!(level("weakWarning"), Some(Severity::Weak));
        assert_eq!(level("off"), None);
        assert!(inspected(Some(Language::Html)));
        assert!(inspected(Some(Language::Markdown)));
        assert!(!inspected(Some(Language::Rust)));
        assert!(!inspected(None));
    }

    #[test]
    fn a_finding_names_the_attribute_and_its_element() {
        let found = Obsolete {
            range: 3..8,
            attribute: "align".into(),
            element: "p".into(),
        };
        assert_eq!(message(&found), "Obsolete attribute: align on <p>");
    }
}
