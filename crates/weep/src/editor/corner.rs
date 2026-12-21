//! `weep.editor.corner` "ide": the editor's top right in the JetBrains IDEs'
//! form, as a live probe of RustRover 2026.3 showed it
//! (`rust-rover-probe/reports/live-corner.md`; behaviour only, the sizes and
//! colours are Fleet's tokens and WEEP's estimates, the icons WEEP's own or
//! the expui set). In place of Fleet's one status badge: a counter for each
//! kind of problem the file has, worst first, the kinds at nought left out,
//! then a button to the previous and the next problem. A click on the
//! counters shows the Problems tool; the pointer on them says the counts in
//! words. With nothing to count, the badge's check alone.
//!
//! What is counted and said is plain data here, tested; the drawing is in
//! `render_problems` (`editor.rs`).

use crate::document::{Problem, Severity};
use gpui::App;

/// Whether the editor's corner is the IDEs' form (`weep.editor.corner`).
pub(crate) fn is_ide(cx: &App) -> bool {
    cx.global::<crate::settings::AppSettings>()
        .settings
        .weep_editor_corner()
        == "ide"
}

/// A kind of problem the corner counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Problem(Severity),
    /// The spellchecker's misspelt words (`spellchecker.*`).
    Typo,
}

impl Kind {
    /// The kind's word, singular and plural.
    fn words(self) -> (&'static str, &'static str) {
        match self {
            Kind::Problem(Severity::Error) => ("error", "errors"),
            Kind::Problem(Severity::Warning) => ("warning", "warnings"),
            Kind::Problem(Severity::Weak) => ("weak warning", "weak warnings"),
            Kind::Problem(Severity::Info) => ("info", "infos"),
            Kind::Typo => ("typo", "typos"),
        }
    }
}

/// The counters in the order they show, worst first, each kind at nought
/// left out.
pub(crate) fn counters(problems: &[Problem], typos: usize) -> Vec<(Kind, usize)> {
    let severities = [
        Severity::Error,
        Severity::Warning,
        Severity::Weak,
        Severity::Info,
    ];
    severities
        .into_iter()
        .map(|s| {
            let n = problems.iter().filter(|p| p.severity == s).count();
            (Kind::Problem(s), n)
        })
        .chain(std::iter::once((Kind::Typo, typos)))
        .filter(|(_, n)| *n > 0)
        .collect()
}

/// The counters in words, for the pointer on them: "2 errors, 1 typo";
/// with none, "No problems found" (the badge's own words).
pub(crate) fn summary(counters: &[(Kind, usize)]) -> String {
    if counters.is_empty() {
        return "No problems found".into();
    }
    counters
        .iter()
        .map(|(kind, n)| {
            let (one, many) = kind.words();
            format!("{n} {}", if *n == 1 { one } else { many })
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problem(severity: Severity) -> Problem {
        Problem {
            range: 0..1,
            message: "x".into(),
            severity,
            unused: false,
            deprecated: false,
            diagnostic: None,
        }
    }

    #[test]
    fn counters_are_worst_first_and_skip_nought() {
        let problems = [
            problem(Severity::Warning),
            problem(Severity::Error),
            problem(Severity::Warning),
            problem(Severity::Info),
        ];
        assert_eq!(
            counters(&problems, 3),
            vec![
                (Kind::Problem(Severity::Error), 1),
                (Kind::Problem(Severity::Warning), 2),
                (Kind::Problem(Severity::Info), 1),
                (Kind::Typo, 3),
            ]
        );
        assert!(counters(&[], 0).is_empty());
        assert_eq!(counters(&[], 1), vec![(Kind::Typo, 1)]);
    }

    #[test]
    fn summary_says_each_count_in_words() {
        let problems = [problem(Severity::Error), problem(Severity::Weak)];
        assert_eq!(
            summary(&counters(&problems, 2)),
            "1 error, 1 weak warning, 2 typos"
        );
        assert_eq!(summary(&[]), "No problems found");
    }
}
