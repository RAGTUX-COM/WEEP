//! The shell pack (`docs/shell.md`): which files are whose, the grammars'
//! trees, the highlight queries on Fleet's keys, folds, functions as
//! symbols and Enter.

use std::path::Path;
use weep_syntax::indent::next_indent;
use weep_syntax::{Highlighter, Language, SyntaxTree};

const BASH: &str = r##"#!/usr/bin/env bash
# Builds it.
set -euo pipefail
readonly NAME="weep $1"
files=(a.sh 'b c')

build() {
  local out=${2:-dist}
  if [[ -n "$out" && $# -gt 1 ]]; then
    mkdir -p "$out"
  elif true; then
    echo $'tab\t' 2>&1 | tee log
  else
    exit 3
  fi
  helper() { :; }
}

function deploy {
  for f in "${files[@]}"; do
    cp "$f" "$(dirname "$NAME")"
  done
  case $1 in
    start|begin)
      build x
      ;;
    *) echo no ;;
  esac
  while read -r line; do echo "$line"; done <<EOF
text $NAME
EOF
}
"##;

const FISH: &str = r##"#!/usr/bin/env fish
# Greets.
source ~/a.fish
function greet -d 'Says hello'
    set -l who "you $argv[1] $(whoami x)"
    if test -n "$who"; and not false
        echo 42 1.5 --color=auto
    else if true
        a | b >f 2>&1
    else
        return 1
    end
    switch $who
        case root 'x*'
            begin; echo a; end
    end
end
for f in *.txt
    { echo $f; }
end
"##;

const POWERSHELL: &str = r##"#requires -Version 5
using namespace System.IO
<# .SYNOPSIS
 Builds. #>
function Get-Thing {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$Name, [int]$Count = 42)
    process {
        $env:X = "a $Name $($x.Y + 7) `n"
        if ($Count -gt 1kb -and -not $false) { ls -Path $Name | % { $_ } }
        ELSE { return $NULL }
        $table = @{
            a = 1
            b = @(1, 2)
        }
        Write-Host [Math]::Max(1, 2.5)
        $text = @"
hi $Name
"@
    }
}
enum Colour {
    Red
}
class Point : Base {
    hidden static [string]$Label
    [int] Go() {
        return 1
    }
}
git status
"##;

fn paint(language: Language, text: &str, needle: &str) -> Vec<&'static str> {
    let at = text.find(needle).unwrap_or_else(|| panic!("{needle}"));
    Highlighter::new()
        .highlight(language, text.as_bytes())
        .iter()
        .filter(|s| s.range.start <= at && at < s.range.end)
        .map(|s| s.attribute)
        .collect()
}

fn clean(language: Language, text: &str) -> SyntaxTree {
    let tree = SyntaxTree::parse(language, text).unwrap();
    let root = tree.tree().root_node();
    assert!(!root.has_error(), "{language:?}: {}", root.to_sexp());
    tree
}

#[test]
fn scripts_by_name_and_fence() {
    for (path, language) in [
        ("install.sh", Language::Bash),
        ("a/.bashrc", Language::Bash),
        ("config.fish", Language::Fish),
        ("Build.ps1", Language::PowerShell),
    ] {
        assert_eq!(
            Language::from_path(Path::new(path)),
            Some(language),
            "{path}"
        );
        assert_eq!(language.line_comment(), Some("# "));
        assert!(!language.reports_syntax_errors());
    }
    for (fence, language) in [
        ("sh", Language::Bash),
        ("shell", Language::Bash),
        ("zsh", Language::Bash),
        ("fish", Language::Fish),
        ("pwsh", Language::PowerShell),
    ] {
        assert_eq!(Language::from_fence(fence), Some(language), "{fence}");
    }
}

#[test]
fn bash_takes_fleets_keys() {
    clean(Language::Bash, BASH);
    for (needle, key) in [
        ("#!/usr", "comment"),
        ("# Builds", "comment"),
        ("set -euo", "identifier.function.call"),
        ("readonly", "identifier.function.call"),
        ("NAME=", "identifier.variable"),
        ("\"weep", "string"),
        ("'b c'", "string"),
        ("build()", "identifier.function.declaration"),
        ("local", "identifier.function.call"),
        ("[[ -n", "keyword"),
        ("exit", "identifier.function.call"),
        ("3\n", "number"),
        ("2>&1", "number"),
        ("${2", "keyword"),
        ("$(dirname", "keyword"),
        ("dirname", "identifier.function.call"),
        (";;", "keyword"),
        ("if [[", "keyword"),
        ("then", "keyword"),
        ("mkdir", "identifier.function.call"),
        ("$'tab", "string"),
        ("deploy", "identifier.function.declaration"),
        ("case", "keyword"),
        ("esac", "keyword"),
        ("text $NAME", "string"),
        ("$NAME\nEOF", "string"),
    ] {
        assert_eq!(paint(Language::Bash, BASH, needle), [key], "{needle}");
    }
    // An argument and an option are plain, and so is `source`.
    assert!(paint(Language::Bash, BASH, "pipefail").is_empty());
    assert!(paint(Language::Bash, BASH, "-euo").is_empty());
    assert!(paint(Language::Bash, ". ./a.sh\n", ". ").is_empty());
    assert_eq!(paint(Language::Bash, "test -f a\n", "test"), ["keyword"]);
    // The `$` of an expansion alone, after a blank in a string as well.
    let text = "N=\"a ${N:-x} $(date)\" 0x1F\necho 0x1F\n[[ $a =~ ^x+$ ]]\n";
    let at = |needle: &str| paint(Language::Bash, text, needle);
    assert_eq!(at("$(date"), ["keyword"]);
    assert_eq!(at("(date"), ["identifier"]);
    assert_eq!(at("date"), ["identifier.function.call"]);
    assert_eq!(at("0x1F\n["), ["number"]);
    assert!(at("^x+").is_empty());
    // A variable inside a string is painted as one.
    assert_eq!(
        paint(Language::Bash, BASH, "out\" &&").last(),
        Some(&"identifier.variable")
    );
}

#[test]
fn fish_takes_the_shells_keys() {
    clean(Language::Fish, FISH);
    for (needle, key) in [
        ("#!/usr", "comment"),
        ("# Greets", "comment"),
        ("function", "keyword"),
        ("greet", "identifier.function.declaration"),
        ("'Says", "string"),
        ("set -l", "identifier.function.call"),
        ("\"you", "string"),
        ("argv", "identifier.variable"),
        ("whoami", "identifier.function.call"),
        ("test", "keyword"),
        ("and not", "keyword"),
        ("not false", "keyword"),
        ("42", "number"),
        ("return", "identifier.function.call"),
        ("case", "keyword"),
        ("end\n", "keyword"),
    ] {
        assert_eq!(paint(Language::Fish, FISH, needle), [key], "{needle}");
    }
    for plain in ["source", "-d", "1.5", "--color", "root"] {
        assert!(paint(Language::Fish, FISH, plain).is_empty(), "{plain}");
    }
}

#[test]
fn powershell_takes_fleets_keys() {
    clean(Language::PowerShell, POWERSHELL);
    for (needle, key) in [
        ("#requires", "comment"),
        ("5\nusing", "comment"),
        ("using", "keyword"),
        ("<# .SYN", "comment"),
        ("function", "identifier.type"),
        ("Get-Thing", "markup.bold"),
        ("CmdletBinding", "identifier.function.call"),
        ("param(", "keyword"),
        ("$true", "identifier.constant"),
        ("string]$Name", "identifier.type"),
        ("$Name,", "identifier.variable"),
        ("42", "identifier.constant"),
        ("process", "keyword"),
        ("$env:X", "identifier.variable"),
        // A string is one colour, what it expands too.
        ("\"a $", "string"),
        ("$Name $(", "string"),
        ("x.Y", "string"),
        ("7) `n", "string"),
        ("hi $Name", "string"),
        ("$Name\n\"@", "string"),
        ("-gt", "keyword"),
        ("1kb", "keyword"),
        ("-not", "keyword"),
        ("-Path", "keyword"),
        ("% {", "keyword"),
        // The words are read in any case.
        ("ELSE", "keyword"),
        ("$NULL", "identifier.constant"),
        ("@{", "keyword"),
        ("@(1", "keyword"),
        ("Write-Host", "identifier.function.call"),
        ("class", "identifier.type"),
        ("Point", "markup.bold"),
        ("hidden", "identifier.type"),
        ("static", "identifier.type"),
    ] {
        assert_eq!(
            paint(Language::PowerShell, POWERSHELL, needle),
            [key],
            "{needle}"
        );
    }
    let text = "foreach ($i in 1..30) { -3 }\nswitch ($a) { Default { $b ? 1 : 2 } }\n[List[int]]$l\nclass P : B { }\n";
    for (needle, key) in [
        ("1..", "identifier.constant"),
        ("..", "keyword"),
        ("30", "identifier.constant"),
        ("-3", "identifier.constant"),
        ("Default", "keyword"),
        ("? 1", "keyword"),
        ("List", "identifier.type"),
        ("[int", "identifier"),
        ("int]", "identifier.type"),
        ("B {", "identifier"),
    ] {
        assert_eq!(paint(Language::PowerShell, text, needle), [key], "{needle}");
    }
    for plain in [
        "ls -Path",
        "Path $",
        "git",
        "enum",
        "Colour",
        "{\n            a",
    ] {
        let got = paint(Language::PowerShell, POWERSHELL, plain);
        assert!(got.is_empty(), "{plain}: {got:?}");
    }
}

#[test]
fn fish_and_powershell_have_symbols_and_folds() {
    let folds = |language, text: &str| -> Vec<(usize, usize)> {
        let folds: Vec<_> = clean(language, text)
            .folds(text)
            .iter()
            .map(|f| (f.start_row, f.end_row))
            .collect();
        let mut heads: Vec<usize> = folds.iter().map(|f| f.0).collect();
        heads.dedup();
        assert_eq!(heads.len(), folds.len(), "one fold a row: {folds:?}");
        folds
    };
    let row = |text: &str, needle: &str| {
        let at = text.find(needle).unwrap_or_else(|| panic!("{needle}"));
        text[..at].matches('\n').count()
    };
    let got = folds(Language::Fish, FISH);
    for (from, to) in [
        ("function", "end\nfor"),
        ("if test", "end\n    switch"),
        ("switch", "end\nend"),
        ("for f", "end\n\0"),
    ] {
        let to = match to.strip_suffix('\0') {
            Some(_) => FISH.lines().count() - 1,
            None => row(FISH, to),
        };
        let want = (row(FISH, from), to);
        assert!(got.contains(&want), "{want:?} in {got:?}");
    }
    let got = folds(Language::PowerShell, POWERSHELL);
    for (from, to) in [
        ("<#", " Builds"),
        ("function", "}\nenum"),
        ("process", "    }\n}\nenum"),
        ("$table", "        }\n        Write"),
        ("$text", "\"@"),
        ("enum", "}\nclass"),
        ("class", "}\ngit"),
    ] {
        let want = (row(POWERSHELL, from), row(POWERSHELL, to));
        assert!(got.contains(&want), "{want:?} in {got:?}");
    }

    let names = |language, text: &str| -> Vec<(String, usize)> {
        let symbols = clean(language, text).symbols(text);
        symbols.into_iter().map(|s| (s.name, s.depth)).collect()
    };
    let of = |n: &str, d| (n.to_string(), d);
    assert_eq!(names(Language::Fish, FISH), [of("greet", 0)]);
    assert_eq!(
        names(Language::PowerShell, POWERSHELL),
        [
            of("Get-Thing", 0),
            of("Colour", 0),
            of("Red", 1),
            of("Point", 0),
            of("$Label", 1),
            of("Go", 1),
        ]
    );
}

#[test]
fn enter_in_fish_and_powershell() {
    for (line, after) in [
        ("function f", "    "),
        ("  if test -f a; and true", "      "),
        ("else if false", "    "),
        ("else", "    "),
        ("case 'a;b'", "    "),
        ("cat x | while read -l y # each", "    "),
        ("not begin", "    "),
        ("if true; echo a; end", ""),
        ("end", ""),
        ("echo if", ""),
        ("echo a # if", ""),
    ] {
        let indent = &line[..line.len() - line.trim_start().len()];
        assert_eq!(
            next_indent(Language::Fish, line, indent, "    "),
            after,
            "{line}"
        );
    }
    // (PowerShell's blocks are braces, the indenter's own.)
    assert_eq!(next_indent(Language::PowerShell, "ls", "", "    "), "");
}

#[test]
fn functions_are_symbols_and_bodies_fold() {
    let tree = clean(Language::Bash, BASH);
    let names: Vec<(String, usize)> = tree
        .symbols(BASH)
        .into_iter()
        .map(|s| (s.name, s.depth))
        .collect();
    let of = |n: &str, d| (n.to_string(), d);
    assert_eq!(names, [of("build", 0), of("helper", 1), of("deploy", 0)]);
    let folds: Vec<(usize, usize)> = tree
        .folds(BASH)
        .iter()
        .map(|f| (f.start_row, f.end_row))
        .collect();
    let row = |needle: &str| BASH[..BASH.find(needle).unwrap()].matches('\n').count();
    for (from, to) in [
        (row("build() {"), row("function deploy") - 2),
        (row("for f"), row("  done\n")),
        (row("case $1"), row("esac")),
        (row("start|"), row("      ;;")),
    ] {
        assert!(folds.contains(&(from, to)), "{from}..{to} in {folds:?}");
    }
    let mut heads: Vec<usize> = folds.iter().map(|f| f.0).collect();
    heads.dedup();
    assert_eq!(heads.len(), folds.len(), "one fold a row: {folds:?}");
}

#[test]
fn enter_after_a_line_that_opens_a_body() {
    for (line, after) in [
        ("if true; then", "    "),
        ("  for f in *; do # each", "      "),
        ("else", "    "),
        ("case $1 in", "    "),
        ("  start|begin)", "      "),
        ("  *)", "      "),
        ("    ;;", ""),
        ("echo then done", ""),
        ("echo 'x; do'", ""),
        ("echo # do", ""),
        ("x=$(ls)", ""),
        ("  c d)", "  "),
        ("main()", ""),
        ("for x in", ""),
    ] {
        let indent = &line[..line.len() - line.trim_start().len()];
        assert_eq!(
            next_indent(Language::Bash, line, indent, "    "),
            after,
            "{line}"
        );
    }
}
