//! A project's or a solution's packages that are vulnerable, deprecated
//! or outdated (the C# and F# pack's rung 6, `docs/csharp.md`, "Rung 6:
//! F# Interactive, EF, packages, the fix's preview"), from the SDK's own
//! `dotnet list <target> package --vulnerable | --deprecated | --outdated
//! --format json --no-restore`.
//!
//! These ask the package sources (nuget.org's vulnerability and
//! deprecation data, each source's versions), so they run only on the
//! user's act and only while `weep.nuget.registryLookups` is on in the
//! user's own settings (decision 8): the app checks the key, this module
//! runs nothing by itself. `--no-restore` keeps the command from
//! restoring; a project not restored is said in the command's own words
//! ("No assets file was found ... Run restore"), as a problem of the
//! report. The three flags exclude each other, so a check is three runs.
//!
//! - [`Check`]: one of the three, its flags (`--include-transitive` for
//!   vulnerabilities: a vulnerable package is one whoever brought it).
//! - [`parse`]: the JSON (`version` 1, seen on SDK 10.0.404) as
//!   [`Finding`]s and [`Problem`]s.
//! - [`rows`]: the findings of the three runs as one row per project and
//!   package, worst first.
//! - [`reference_line`]: the line of a package's reference in a project
//!   file (or of its `PackageVersion` in `Directory.Packages.props`), which
//!   a row opens.
//! - [`run`]: one check as a process, off the main thread.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Stdio;

/// One of the three checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Check {
    Vulnerable,
    Deprecated,
    Outdated,
}

impl Check {
    pub const ALL: [Check; 3] = [Check::Vulnerable, Check::Deprecated, Check::Outdated];

    /// `dotnet list package`'s flags for it.
    pub fn flags(self) -> &'static [&'static str] {
        match self {
            Check::Vulnerable => &["--vulnerable", "--include-transitive"],
            Check::Deprecated => &["--deprecated"],
            Check::Outdated => &["--outdated"],
        }
    }
}

/// The arguments of `dotnet` for `check` of `target` (a project or a
/// solution file).
pub fn args(target: &Path, check: Check) -> Vec<String> {
    let mut args = vec![
        "list".to_string(),
        target.display().to_string(),
        "package".to_string(),
    ];
    args.extend(check.flags().iter().map(|f| f.to_string()));
    args.extend(["--format", "json", "--no-restore"].map(String::from));
    args
}

/// What a check found of one package in one project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A known vulnerability: its severity ("Low" to "Critical") and its
    /// advisory's address.
    Vulnerable { severity: String, advisory: String },
    /// Deprecated: the reasons ("Legacy", "CriticalBugs", "Other") and the
    /// package its author names instead.
    Deprecated {
        reasons: Vec<String>,
        alternative: Option<String>,
    },
    /// A newer version, or the sources' words when none was found ("Not
    /// found at the sources").
    Outdated { latest: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub project: PathBuf,
    pub framework: String,
    pub id: String,
    pub requested: Option<String>,
    pub resolved: Option<String>,
    /// Brought by another package, not referenced by the project.
    pub transitive: bool,
    pub kind: Kind,
}

/// A problem the command says (a project not restored, a source that did
/// not answer).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub project: Option<PathBuf>,
    pub error: bool,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub findings: Vec<Finding>,
    pub problems: Vec<Problem>,
    /// The sources asked.
    pub sources: Vec<String>,
}

/// `dotnet list package --format json`'s output for `check`.
pub fn parse(json: &str, check: Check) -> Result<Report, String> {
    let value: Value = serde_json::from_str(json.trim())
        .map_err(|e| format!("dotnet list package's output is not JSON: {e}"))?;
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_string);
    let mut report = Report {
        sources: value
            .get("sources")
            .and_then(Value::as_array)
            .map(|s| {
                s.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default(),
        ..Report::default()
    };
    for p in value
        .get("problems")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        report.problems.push(Problem {
            project: text(p, "project").map(PathBuf::from),
            error: text(p, "level").as_deref() == Some("error"),
            text: text(p, "text").unwrap_or_default(),
        });
    }
    for project in value
        .get("projects")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(path) = text(project, "path") else {
            continue;
        };
        for fw in project
            .get("frameworks")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let framework = text(fw, "framework").unwrap_or_default();
            for (key, transitive) in [("topLevelPackages", false), ("transitivePackages", true)] {
                for pkg in fw.get(key).and_then(Value::as_array).into_iter().flatten() {
                    let Some(id) = text(pkg, "id") else {
                        continue;
                    };
                    let finding = |kind: Kind| Finding {
                        project: PathBuf::from(&path),
                        framework: framework.clone(),
                        id: id.clone(),
                        requested: text(pkg, "requestedVersion"),
                        resolved: text(pkg, "resolvedVersion"),
                        transitive,
                        kind,
                    };
                    match check {
                        Check::Vulnerable => {
                            for v in pkg
                                .get("vulnerabilities")
                                .and_then(Value::as_array)
                                .into_iter()
                                .flatten()
                            {
                                report.findings.push(finding(Kind::Vulnerable {
                                    severity: text(v, "severity").unwrap_or_default(),
                                    advisory: text(v, "advisoryurl").unwrap_or_default(),
                                }));
                            }
                        }
                        Check::Deprecated => {
                            let reasons: Vec<String> = pkg
                                .get("deprecationReasons")
                                .and_then(Value::as_array)
                                .map(|r| {
                                    r.iter()
                                        .filter_map(|v| v.as_str().map(String::from))
                                        .collect()
                                })
                                .unwrap_or_default();
                            let alternative = pkg.get("alternativePackage").and_then(|a| {
                                let id = text(a, "id")?;
                                Some(match text(a, "versionRange") {
                                    Some(range) if range != ">= 0.0.0" => format!("{id} {range}"),
                                    _ => id,
                                })
                            });
                            report.findings.push(finding(Kind::Deprecated {
                                reasons,
                                alternative,
                            }));
                        }
                        Check::Outdated => {
                            if let Some(latest) = text(pkg, "latestVersion") {
                                report.findings.push(finding(Kind::Outdated { latest }));
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(report)
}

/// The rank of a vulnerability's severity, worst highest.
pub fn severity_rank(severity: &str) -> u8 {
    match severity.to_ascii_lowercase().as_str() {
        "critical" => 4,
        "high" => 3,
        "moderate" | "medium" => 2,
        "low" => 1,
        _ => 0,
    }
}

/// One package in one project, all three checks' findings together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub project: PathBuf,
    pub id: String,
    /// The version in use (the resolved one), else the one asked for.
    pub version: Option<String>,
    pub transitive: bool,
    /// The frameworks it was found for, in order.
    pub frameworks: Vec<String>,
    /// Each advisory once: (severity, address).
    pub vulnerabilities: Vec<(String, String)>,
    pub deprecated: Option<(Vec<String>, Option<String>)>,
    pub latest: Option<String>,
}

impl Row {
    /// Vulnerable first (the worst severity first), then deprecated, then
    /// outdated alone.
    fn rank(&self) -> (u8, u8) {
        let worst = self
            .vulnerabilities
            .iter()
            .map(|(s, _)| severity_rank(s) + 1)
            .max()
            .unwrap_or(0);
        (worst, u8::from(self.deprecated.is_some()))
    }

    /// Whether it is a problem (the Problems tool's): vulnerable or
    /// deprecated. An outdated package alone is not.
    pub fn is_problem(&self) -> bool {
        !self.vulnerabilities.is_empty() || self.deprecated.is_some()
    }

    /// Its problem's words (estimates), as NuGet's own audit says a
    /// vulnerable package, with WEEP's words for the rest.
    pub fn problem_text(&self) -> Option<String> {
        let version = self.version.as_deref().unwrap_or("?");
        if let Some((severity, advisory)) = self
            .vulnerabilities
            .iter()
            .max_by_key(|(s, _)| severity_rank(s))
        {
            let more = match self.vulnerabilities.len() {
                1 => String::new(),
                n => format!(" ({n} advisories)"),
            };
            let via = if self.transitive {
                ", brought by another package"
            } else {
                ""
            };
            return Some(format!(
                "Package '{}' {version} has a known {} severity vulnerability{more}{via}, {advisory}",
                self.id,
                severity.to_ascii_lowercase()
            ));
        }
        let (reasons, alternative) = self.deprecated.as_ref()?;
        let mut text = format!("Package '{}' {version} is deprecated", self.id);
        if !reasons.is_empty() {
            text.push_str(&format!(" ({})", reasons.join(", ")));
        }
        if let Some(alt) = alternative {
            text.push_str(&format!("; use {alt} instead"));
        }
        Some(text)
    }
}

/// The findings of the checks as rows, one per project and package, worst
/// first, then by project and id.
pub fn rows(findings: &[Finding]) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for f in findings {
        let at = rows
            .iter()
            .position(|r| r.project == f.project && r.id.eq_ignore_ascii_case(&f.id));
        let row = match at {
            Some(at) => &mut rows[at],
            None => {
                rows.push(Row {
                    project: f.project.clone(),
                    id: f.id.clone(),
                    version: f.resolved.clone().or_else(|| f.requested.clone()),
                    transitive: f.transitive,
                    frameworks: Vec::new(),
                    vulnerabilities: Vec::new(),
                    deprecated: None,
                    latest: None,
                });
                rows.last_mut().unwrap()
            }
        };
        // Referenced in any framework: not transitive.
        row.transitive &= f.transitive;
        if !f.framework.is_empty() && !row.frameworks.contains(&f.framework) {
            row.frameworks.push(f.framework.clone());
        }
        match &f.kind {
            Kind::Vulnerable { severity, advisory } => {
                let v = (severity.clone(), advisory.clone());
                if !row.vulnerabilities.contains(&v) {
                    row.vulnerabilities.push(v);
                }
            }
            Kind::Deprecated {
                reasons,
                alternative,
            } => row.deprecated = Some((reasons.clone(), alternative.clone())),
            Kind::Outdated { latest } => row.latest = Some(latest.clone()),
        }
    }
    rows.sort_by(|a, b| {
        b.rank()
            .cmp(&a.rank())
            .then_with(|| a.project.cmp(&b.project))
            .then_with(|| a.id.to_ascii_lowercase().cmp(&b.id.to_ascii_lowercase()))
    });
    rows
}

/// The line (0-based) of package `id`'s reference in a project file's or
/// `Directory.Packages.props`' text: a `<PackageReference>` or
/// `<PackageVersion>` whose `Include` (or `Update`) is `id`, its case
/// ignored. `None`: not there (a transitive package, a reference an
/// import makes).
pub fn reference_line(text: &str, id: &str) -> Option<usize> {
    for tag in ["<PackageReference", "<PackageVersion"] {
        let mut from = 0;
        while let Some(at) = text[from..].find(tag) {
            let start = from + at;
            let rest = &text[start + tag.len()..];
            let end = rest.find('>').unwrap_or(rest.len());
            let attrs = &rest[..end];
            for name in ["Include=", "Update="] {
                if let Some(i) = attrs.find(name) {
                    let value = attrs[i + name.len()..].trim_start();
                    let quote = value.chars().next().filter(|c| *c == '"' || *c == '\'');
                    if let Some(q) = quote {
                        let value = &value[1..];
                        let value = &value[..value.find(q).unwrap_or(value.len())];
                        if value.trim().eq_ignore_ascii_case(id) {
                            return Some(text[..start].matches('\n').count());
                        }
                    }
                }
            }
            from = start + tag.len();
        }
    }
    None
}

/// Where a row opens: the project file's reference line; else, with
/// central package management, the `PackageVersion` line in the nearest
/// `Directory.Packages.props` above the project; else the project file's
/// first line.
pub fn place(project: &Path, id: &str) -> (PathBuf, usize) {
    if let Some(line) = std::fs::read_to_string(project)
        .ok()
        .and_then(|t| reference_line(&t, id))
    {
        return (project.to_path_buf(), line);
    }
    for dir in project.ancestors().skip(1) {
        let props = dir.join("Directory.Packages.props");
        if let Ok(text) = std::fs::read_to_string(&props) {
            if let Some(line) = reference_line(&text, id) {
                return (props, line);
            }
            break;
        }
    }
    (project.to_path_buf(), 0)
}

/// Runs `check` of `target` with `dotnet` (the program the toolchain
/// resolved) under `env`, in the target's folder; its report, or why
/// there is none. Blocks: call it off the main thread.
pub fn run(
    dotnet: &Path,
    target: &Path,
    check: Check,
    env: &[(String, String)],
) -> Result<Report, String> {
    let dir = target.parent().unwrap_or(Path::new("."));
    let mut command = std::process::Command::new(dotnet);
    command
        .args(args(target, check))
        .current_dir(dir)
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null());
    weep_toolchain::no_window(&mut command);
    let out = command
        .output()
        .map_err(|e| format!("could not start {}: {e}", dotnet.display()))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    // A report with its problems comes on the standard output even when
    // the command fails (a project not restored, exit 1).
    match parse(&stdout, check) {
        Ok(report) => Ok(report),
        Err(_) => {
            let mut text = String::from_utf8_lossy(&out.stderr).into_owned();
            text.push_str(&stdout);
            Err(format!(
                "dotnet list package failed ({}): {}",
                out.status
                    .code()
                    .map_or("no exit code".to_string(), |c| format!("exit code {c}")),
                text.trim()
            ))
        }
    }
}

#[cfg(test)]
mod tests;
