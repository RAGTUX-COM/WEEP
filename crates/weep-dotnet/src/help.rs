//! Package help in a project file, behind the common manifest help
//! (`weep_crates::Helper`), as `package.json`'s and `go.mod`'s: beside a
//! `<PackageReference>`'s version the newest one, a warning with its
//! update for an outdated, a deprecated or an unlisted version and for an
//! id nuget.org does not have, the version a restore resolved where it is
//! another, and completion of ids and versions.
//!
//! npm's rules: nothing is asked unless the user's own
//! `weep.nuget.registryLookups` is on (the app passes `Network::On` only
//! then), only nuget.org is asked, and never for a project that restores
//! from anywhere else: a `NuGet.Config` in or above its folder (or the
//! user's own) naming another source, or `RestoreSources` in the project
//! file. Such a project's ids could be private, and nuget.org's answer for
//! them would be about some other package. With the network off the kept
//! answers and the global packages folder still complete versions.

use crate::msbuild::{context, Context, File};
use crate::nuget::{self, Feed, Version};
use crate::registry::{Config, Package, Registry};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use weep_crates::complete::Item;
use weep_crates::survey::{Annotation, Finding, Severity, Survey};
use weep_crates::{Completion, Edit, Help, Helper, Network, Plan};

pub const HELP: Help = Help {
    build_tool: std::borrow::Cow::Borrowed("dotnet"),
    lock_file: "packages.lock.json",
    cache: "nuget",
    lookups_key: "weep.nuget.registryLookups",
    triggers: &['"', '.', '-'],
    opener: weep_crates::Opener::Native(open),
};

fn open(cache: &Path) -> Arc<dyn Helper> {
    Arc::new(NugetHelp::new(
        Registry::new(Config::new(cache)),
        weep_run::dotnet::sdks::packages_folder(),
        nuget::user_config(),
    ))
}

/// The most ids and versions a completion lists.
const LIMIT: usize = 50;

pub struct NugetHelp {
    registry: Registry,
    /// The global packages folder.
    packages: Option<PathBuf>,
    /// The user's own `NuGet.Config`.
    user_config: Option<PathBuf>,
}

/// What a lookup of an id gave.
#[derive(Clone)]
enum Lookup {
    Info(Arc<Package>),
    Missing,
    Unknown,
}

impl NugetHelp {
    pub fn new(
        registry: Registry,
        packages: Option<PathBuf>,
        user_config: Option<PathBuf>,
    ) -> NugetHelp {
        NugetHelp {
            registry,
            packages,
            user_config,
        }
    }

    /// Where the project of `manifest` restores from; a project file
    /// naming its own sources is refused too.
    fn feed(&self, manifest: Option<&Path>, file: &File) -> Feed {
        if ["RestoreSources", "RestoreAdditionalProjectSources"]
            .iter()
            .any(|p| file.property(p).is_some())
        {
            return Feed::Refused("the project file names its own package sources".into());
        }
        match manifest.and_then(Path::parent) {
            Some(dir) => nuget::feed(dir, self.user_config.as_deref()),
            // No place known: nothing can be ruled out.
            None => Feed::Refused("the file's folder is not known".into()),
        }
    }

    fn lookup(&self, id: &str, network: Network) -> Lookup {
        match self.registry.package(id, network) {
            Ok(Some(package)) => Lookup::Info(package),
            Ok(None) if nuget::valid_id(id) => Lookup::Missing,
            _ => Lookup::Unknown,
        }
    }

    fn survey_in(&self, manifest: Option<&Path>, text: &str, network: Network) -> Survey {
        let file = File::parse(text);
        let mut out = Survey::default();
        if file.packages.is_empty() {
            return out;
        }
        let feed = self.feed(manifest, &file);
        let resolved = manifest
            .and_then(Path::parent)
            .map(nuget::resolved)
            .unwrap_or_default();
        let mut seen: HashMap<String, Lookup> = HashMap::new();
        for p in &file.packages {
            let id = p.name.text.trim();
            let Some(word) = p.version.as_ref().filter(|_| p.version_closed) else {
                continue;
            };
            let Some(version) = nuget::pinned(&word.text) else {
                continue;
            };
            let warn = |range: std::ops::Range<usize>, message: String| Finding {
                range,
                message,
                severity: Severity::Warning,
                fix: None,
            };
            let mut label: Vec<String> = Vec::new();
            if let Some(used) = resolved
                .get(&id.to_ascii_lowercase())
                .filter(|used| Version::parse(used).is_some_and(|u| u.cmp(&version).is_ne()))
            {
                label.push(format!("resolved: {used}"));
            }
            match &feed {
                Feed::Refused(why) => {
                    if network == Network::On {
                        label.push(format!("not looked up: {why}"));
                    }
                }
                Feed::Public => {
                    let found = seen
                        .entry(id.to_ascii_lowercase())
                        .or_insert_with(|| self.lookup(id, network))
                        .clone();
                    match found {
                        Lookup::Info(package) => {
                            let all = nuget::sorted(package.versions.iter().map(String::as_str));
                            let newest = nuget::newest(&all, Some(&version));
                            // `[1.2.3]` stays in brackets.
                            let spelled = |to: &Version| {
                                if word.text.trim().starts_with('[') {
                                    format!("[{to}]")
                                } else {
                                    to.to_string()
                                }
                            };
                            let update = |to: &Version| {
                                (
                                    format!("Update version to {to}"),
                                    Edit {
                                        range: word.range.clone(),
                                        text: spelled(to),
                                    },
                                )
                            };
                            let newer = newest.as_ref().filter(|n| *n > &version);
                            if let Some(n) = newer {
                                label.push(format!("latest: {n}"));
                                let mut f = warn(
                                    word.range.clone(),
                                    format!("A newer version of `{id}` is available: {n}"),
                                );
                                f.fix = Some(update(n));
                                out.findings.push(f);
                            }
                            if !all.iter().any(|v| v.cmp(&version).is_eq()) {
                                out.findings.push(warn(
                                    word.range.clone(),
                                    format!("nuget.org has no version {version} of `{id}`"),
                                ));
                            } else if let Some(d) = package.deprecation(&version.to_string()) {
                                let mut why = d.reasons.join(", ");
                                if let Some(m) = d.message.as_deref().filter(|m| !m.is_empty()) {
                                    why = if why.is_empty() {
                                        m.to_string()
                                    } else {
                                        format!("{why}: {m}")
                                    };
                                }
                                if let Some(other) = &d.alternate {
                                    why.push_str(&format!(" (use `{other}`)"));
                                }
                                out.findings.push(warn(
                                    p.name.range.clone(),
                                    format!("{version} of `{id}` is deprecated: {}", why.trim()),
                                ));
                            } else if package.is_unlisted(&version.to_string()) {
                                let mut f = warn(
                                    word.range.clone(),
                                    format!("{version} of `{id}` is unlisted on nuget.org"),
                                );
                                f.fix = newest.as_ref().filter(|n| **n != version).map(update);
                                out.findings.push(f);
                            }
                        }
                        Lookup::Missing => out.findings.push(warn(
                            p.name.range.clone(),
                            format!("No package `{id}` on nuget.org"),
                        )),
                        Lookup::Unknown => {}
                    }
                }
            }
            if !label.is_empty() {
                out.hints.push(Annotation {
                    offset: word.range.end,
                    label: label.join(", "),
                });
            }
        }
        out.findings.sort_by_key(|f| (f.range.start, f.range.end));
        out
    }

    fn complete_in(
        &self,
        manifest: Option<&Path>,
        text: &str,
        caret: usize,
        network: Network,
        search: bool,
    ) -> Completion {
        let Some(ctx) = context(text, caret) else {
            return Completion::default();
        };
        let file = File::parse(text);
        let network = match self.feed(manifest, &file) {
            Feed::Public => network,
            Feed::Refused(_) => Network::Off,
        };
        let public = network == Network::On;
        match ctx {
            Context::Name { typed, replace } => {
                let prefix = typed.trim();
                let mut ids: Vec<String> = Vec::new();
                if prefix.len() >= 2 && public && search {
                    ids = self
                        .registry
                        .search(prefix, 20, network)
                        .unwrap_or_default();
                }
                // What a restore already brought here, in the folder's
                // lower case, after the feed's own spelling.
                if let Some(packages) = self.packages.as_deref().filter(|_| !prefix.is_empty()) {
                    for id in nuget::cached_ids(packages, prefix, LIMIT) {
                        if !ids.iter().any(|known| known.eq_ignore_ascii_case(&id)) {
                            ids.push(id);
                        }
                    }
                }
                ids.truncate(LIMIT);
                Completion {
                    typed,
                    items: ids
                        .into_iter()
                        .map(|id| Item {
                            label: id.clone(),
                            insert: id,
                            detail: None,
                            replace: replace.clone(),
                            then_versions: false,
                        })
                        .collect(),
                }
            }
            Context::Version {
                package,
                typed,
                replace,
            } => {
                let mut versions: Vec<String> = match self.registry.package(&package, network) {
                    Ok(Some(found)) => found
                        .versions
                        .iter()
                        .filter(|v| !found.is_unlisted(v))
                        .cloned()
                        .collect(),
                    _ => Vec::new(),
                };
                let from_feed = !versions.is_empty();
                if let Some(packages) = self.packages.as_deref().filter(|_| !from_feed) {
                    versions = nuget::cached_versions(packages, &package);
                }
                let inner = typed.trim().trim_start_matches('[');
                let mut all = nuget::sorted(versions.iter().map(String::as_str));
                all.reverse();
                let newest_release = all.iter().find(|v| v.is_release()).cloned();
                let items = all
                    .into_iter()
                    // Prereleases once one is being typed, or where there
                    // is nothing else.
                    .filter(|v| v.is_release() || inner.contains('-') || newest_release.is_none())
                    .filter(|v| v.to_string().starts_with(inner))
                    .take(LIMIT)
                    .map(|v| Item {
                        label: v.to_string(),
                        insert: v.to_string(),
                        detail: if !from_feed {
                            Some("restored here".into())
                        } else if Some(&v) == newest_release.as_ref() {
                            Some("latest".into())
                        } else {
                            None
                        },
                        replace: replace.clone(),
                        then_versions: false,
                    })
                    .collect();
                Completion { typed, items }
            }
        }
    }
}

impl Helper for NugetHelp {
    fn survey(&self, text: &str, _lock: Option<&str>, _network: Network) -> Survey {
        // Where the file is says where it restores from: without it
        // nothing is asked.
        self.survey_in(None, text, Network::Off)
    }

    fn plan(&self, text: &str, caret: usize) -> Option<Plan> {
        Some(match context(text, caret)? {
            Context::Name { typed, .. } => Plan {
                incomplete: true,
                searches: typed.trim().len() >= 2,
            },
            Context::Version { .. } => Plan {
                incomplete: false,
                searches: false,
            },
        })
    }

    fn complete(&self, text: &str, caret: usize, _network: Network, search: bool) -> Completion {
        self.complete_in(None, text, caret, Network::Off, search)
    }

    fn survey_at(
        &self,
        manifest: &Path,
        _root: &Path,
        text: &str,
        _lock: Option<&str>,
        network: Network,
    ) -> Survey {
        self.survey_in(Some(manifest), text, network)
    }

    fn complete_at(
        &self,
        manifest: &Path,
        _root: &Path,
        text: &str,
        caret: usize,
        network: Network,
        search: bool,
    ) -> Completion {
        self.complete_in(Some(manifest), text, caret, network, search)
    }

    /// Versions are listed newest first, whatever the typed text sorts.
    fn filter_text(&self, label: &str, _typed: &str) -> String {
        label.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::tests::{feed, routes};
    use std::sync::atomic::Ordering;

    const PROJECT: &str = r#"<Project Sdk="Microsoft.NET.Sdk">
  <ItemGroup>
    <PackageReference Include="Example.Pkg" Version="1.1.0" />
    <PackageReference Include="Example.Plain" Version="[0.9.0]" />
    <PackageReference Include="Example.Gone" Version="1.0.0" />
    <PackageReference Include="Example.Central" />
    <PackageReference Include="Example.Range" Version="[1.0,2.0)" />
    <PackageReference Include="$(Name)" Version="1.0.0" />
  </ItemGroup>
</Project>
"#;

    struct World {
        _dir: tempfile::TempDir,
        root: PathBuf,
        manifest: PathBuf,
        help: NugetHelp,
        server: crate::registry::tests::Feed,
    }

    fn world() -> World {
        let server = feed(routes());
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        std::fs::create_dir_all(root.join("w/App")).unwrap();
        std::fs::create_dir_all(root.join("pk/example.pkg/1.0.0")).unwrap();
        std::fs::create_dir_all(root.join("pk/example.local/3.0.0")).unwrap();
        let help = NugetHelp::new(
            Registry::new(Config::at(&server.base, root.join("cache"))),
            Some(root.join("pk")),
            None,
        );
        World {
            manifest: root.join("w/App/App.csproj"),
            root,
            _dir: dir,
            help,
            server,
        }
    }

    fn at(text: &str, needle: &str, plus: usize) -> usize {
        text[..text.find(needle).unwrap()].chars().count() + plus
    }

    #[test]
    fn nothing_is_asked_with_the_lookups_off() {
        let w = world();
        let survey = w
            .help
            .survey_at(&w.manifest, &w.root, PROJECT, None, Network::Off);
        assert_eq!(survey, Survey::default());
        let caret = at(PROJECT, "1.1.0", 2);
        let done = w
            .help
            .complete_at(&w.manifest, &w.root, PROJECT, caret, Network::Off, true);
        // The packages folder still answers.
        let labels: Vec<&str> = done.items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["1.0.0"]);
        assert_eq!(done.items[0].detail.as_deref(), Some("restored here"));
        // The seam's calls without a place ask nothing either.
        w.help.survey(PROJECT, None, Network::On);
        w.help.complete(PROJECT, caret, Network::On, true);
        assert_eq!(w.server.requests.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_project_files_packages_looked_up() {
        let w = world();
        std::fs::create_dir_all(w.root.join("w/App/obj")).unwrap();
        std::fs::write(
            w.root.join("w/App/obj/project.assets.json"),
            r#"{"libraries": {"Example.Pkg/1.0.0": {"type": "package"}}}"#,
        )
        .unwrap();
        let survey = w
            .help
            .survey_at(&w.manifest, &w.root, PROJECT, None, Network::On);
        let messages: Vec<&str> = survey.findings.iter().map(|f| f.message.as_str()).collect();
        assert_eq!(
            messages,
            [
                "1.1.0 of `Example.Pkg` is deprecated: Legacy: Use the other. (use `Example.Other`)",
                "A newer version of `Example.Pkg` is available: 2.0.0",
                "No package `Example.Gone` on nuget.org",
            ]
        );
        let (title, edit) = survey.findings[1].fix.clone().unwrap();
        assert_eq!(title, "Update version to 2.0.0");
        assert_eq!(edit.text, "2.0.0");
        assert_eq!(edit.range, at(PROJECT, "1.1.0", 0)..at(PROJECT, "1.1.0", 5));
        let hints: Vec<(usize, &str)> = survey
            .hints
            .iter()
            .map(|h| (h.offset, h.label.as_str()))
            .collect();
        assert_eq!(
            hints,
            [(at(PROJECT, "1.1.0", 5), "resolved: 1.0.0, latest: 2.0.0")]
        );
        // A property's name and a package without a version were not sent.
        let seen = w.server.seen.lock().unwrap().join("");
        assert!(
            !seen.contains("Name") && !seen.to_lowercase().contains("central"),
            "{seen}"
        );
        assert!(!seen.to_lowercase().contains("example.range"), "{seen}");
    }

    /// Central package management: `Directory.Packages.props` holds the
    /// versions, and is helped in as a project file is.
    #[test]
    fn central_package_versions_are_looked_up_too() {
        let w = world();
        let props = w.root.join("w/Directory.Packages.props");
        let text = r#"<Project>
  <PropertyGroup><ManagePackageVersionsCentrally>true</ManagePackageVersionsCentrally></PropertyGroup>
  <ItemGroup><PackageVersion Include="Example.Pkg" Version="1.0.0" /></ItemGroup>
</Project>
"#;
        let survey = w.help.survey_at(&props, &w.root, text, None, Network::On);
        let messages: Vec<&str> = survey.findings.iter().map(|f| f.message.as_str()).collect();
        assert_eq!(
            messages,
            ["A newer version of `Example.Pkg` is available: 2.0.0"]
        );
        let caret = at(text, "1.0.0", 0);
        let done = w
            .help
            .complete_at(&props, &w.root, text, caret, Network::On, true);
        assert_eq!(done.items[0].label, "2.0.0");
    }

    #[test]
    fn a_project_of_another_source_is_never_looked_up() {
        let w = world();
        std::fs::write(
            w.root.join("w/nuget.config"),
            r#"<configuration><packageSources><add key="corp" value="https://pkgs.example.test/v3/index.json" /></packageSources></configuration>"#,
        )
        .unwrap();
        let survey = w
            .help
            .survey_at(&w.manifest, &w.root, PROJECT, None, Network::On);
        assert!(survey.findings.is_empty());
        assert_eq!(
            survey.hints[0].label,
            "not looked up: NuGet.Config names another package source (corp)"
        );
        let caret = at(PROJECT, "Example.Pkg", 7);
        let done = w
            .help
            .complete_at(&w.manifest, &w.root, PROJECT, caret, Network::On, true);
        // The packages folder's ids only.
        let labels: Vec<&str> = done.items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["example.local", "example.pkg"]);
        assert_eq!(w.server.requests.load(Ordering::SeqCst), 0);

        // The project file's own sources refuse it too.
        std::fs::remove_file(w.root.join("w/nuget.config")).unwrap();
        let own = PROJECT.replace(
            "<ItemGroup>",
            "<PropertyGroup><RestoreSources>https://pkgs.example.test/v3/index.json</RestoreSources></PropertyGroup>\n  <ItemGroup>",
        );
        let survey = w
            .help
            .survey_at(&w.manifest, &w.root, &own, None, Network::On);
        assert!(survey.hints[0].label.contains("its own package sources"));
        assert_eq!(w.server.requests.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn ids_and_versions_are_completed() {
        let w = world();
        let caret = at(PROJECT, "Example.Pkg", 4);
        assert_eq!(
            w.help.plan(PROJECT, caret),
            Some(Plan {
                incomplete: true,
                searches: true
            })
        );
        let done = w
            .help
            .complete_at(&w.manifest, &w.root, PROJECT, caret, Network::On, true);
        assert_eq!(done.typed, "Exam");
        let labels: Vec<&str> = done.items.iter().map(|i| i.label.as_str()).collect();
        // The feed's spelling first, then what only the folder has.
        assert_eq!(labels, ["Example.Pkg", "Example.Plain", "example.local"]);
        assert_eq!(
            done.items[0].replace,
            at(PROJECT, "Example.Pkg", 0)..at(PROJECT, "Example.Pkg", 11)
        );
        // Without the search's leave (typing fast) the feed is not asked.
        let before = w.server.requests.load(Ordering::SeqCst);
        w.help
            .complete_at(&w.manifest, &w.root, PROJECT, caret, Network::On, false);
        assert_eq!(w.server.requests.load(Ordering::SeqCst), before);

        let caret = at(PROJECT, "1.1.0", 0);
        assert_eq!(
            w.help.plan(PROJECT, caret),
            Some(Plan {
                incomplete: false,
                searches: false
            })
        );
        let done = w
            .help
            .complete_at(&w.manifest, &w.root, PROJECT, caret, Network::On, true);
        let rows: Vec<(&str, Option<&str>)> = done
            .items
            .iter()
            .map(|i| (i.label.as_str(), i.detail.as_deref()))
            .collect();
        // Newest first, the unlisted 1.1.0 and the prerelease left out.
        assert_eq!(rows, [("2.0.0", Some("latest")), ("1.0.0", None)]);
        let pre = PROJECT.replace("1.1.0", "2.0.0-");
        let caret = at(&pre, "2.0.0-", 6);
        let done = w
            .help
            .complete_at(&w.manifest, &w.root, &pre, caret, Network::On, true);
        let labels: Vec<&str> = done.items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["2.0.0-beta.1"]);
        assert_eq!(w.help.plan(PROJECT, at(PROJECT, "ItemGroup", 2)), None);
    }
}
