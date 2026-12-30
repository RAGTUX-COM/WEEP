//! A pack's `languages.toml` (`docs/plugins.md`, "The pack format"): the
//! rows of this crate in TOML, with the same fields under the same names.
//! A row leaves out what it does not set, and the field then has the value
//! `Language`'s rung 0 or [`Server::BLANK`] gives it. A key the format does
//! not know refuses the whole file.
//!
//! The rows are read into owned values, then leaked to `'static`: the
//! table is put together once a run (`weep_pack` at start, or the bundled
//! table on its first read), and every lookup hands out `&'static` rows,
//! as it did when the rows were Rust's own statics. A test or
//! `weep --check-pack` that reads a pack again leaks it again, a few
//! kilobytes.

use serde::{Deserialize, Serialize};

use crate::formatters::{Cli, Formatter, Mode, Param, Runs, Source};
use crate::{
    AtRule, Bundles, Documents, ImportPaths, Install, Language, Marker, OpenProjects, Package,
    Program, ProjectSaid, Reworded, Roots, Rows, Section, SemanticKey, Server, Subcommand, Text,
    Then, ToldOf, TsPlugin, Tsdk,
};

/// The rows of a `languages.toml`, or what is wrong with it (the TOML
/// reader's message, with its line and column).
pub fn parse_rows(text: &str) -> Result<Rows, String> {
    let file: File = toml::from_str(text).map_err(|e| e.to_string())?;
    Ok(Rows {
        languages: file.languages.into_iter().map(LanguageDoc::leak).collect(),
        servers: file.servers.into_iter().map(ServerDoc::leak).collect(),
        formatters: file
            .formatters
            .into_iter()
            .map(FormatterDoc::leak)
            .collect(),
    })
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default, rename = "language", skip_serializing_if = "Vec::is_empty")]
    languages: Vec<LanguageDoc>,
    #[serde(default, rename = "server", skip_serializing_if = "Vec::is_empty")]
    servers: Vec<ServerDoc>,
    #[serde(default, rename = "formatter", skip_serializing_if = "Vec::is_empty")]
    formatters: Vec<FormatterDoc>,
}

fn yes() -> bool {
    true
}

fn is_true(b: &bool) -> bool {
    *b
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct LanguageDoc {
    id: String,
    name: String,
    #[serde(default)]
    extensions: Vec<String>,
    #[serde(default)]
    file_names: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    interpreters: Vec<String>,
    grammar: Option<String>,
    line_comment: Option<String>,
    block_comment: Option<[String; 2]>,
    #[serde(default = "yes")]
    auto_pairs: bool,
    #[serde(default)]
    servers: Vec<String>,
    toolchain: Option<String>,
    checker: Option<String>,
    adapter: Option<String>,
    #[serde(default)]
    test_runners: Vec<TestRunnerDoc>,
    build_tool: Option<String>,
    #[serde(default)]
    manifests: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    manifests_beside: Vec<String>,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    manifest_alone: bool,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    syntax_errors: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    more_build_tools: Vec<BuildToolDoc>,
    #[serde(default)]
    run_types: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    test_names: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    output_links: Vec<String>,
}

/// One of [`Language::more_build_tools`]: a build tool and its manifests.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct BuildToolDoc {
    name: String,
    #[serde(default)]
    manifests: Vec<String>,
}

/// One of [`Language::test_runners`]: the run.json type and its runner.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct TestRunnerDoc {
    run_type: String,
    runner: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ProgramDoc {
    name: String,
    #[serde(default)]
    args: Vec<String>,
    plugins_at: Option<String>,
    open_projects: Option<OpenProjectsDoc>,
    subcommand: Option<SubcommandDoc>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SubcommandDoc {
    name: String,
    #[serde(default)]
    args: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct OpenProjectsDoc {
    solutions: Vec<String>,
    solution_method: String,
    projects: Vec<String>,
    projects_method: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ProjectSaidDoc {
    method: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    content: String,
    kind_at: String,
    kind: String,
    path_at: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    empty_at: String,
    lacks: String,
    says: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DocumentsDoc {
    scheme: String,
    request: String,
    uri_at: String,
    text: String,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum RootsDoc {
    #[default]
    Workspace,
    Marker,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum MarkerDoc {
    #[default]
    Always,
    RootMarker,
    Dependency {
        manifest: String,
        names: Vec<String>,
    },
    Files(Vec<String>),
    Text(TextDoc),
    Any(Vec<MarkerDoc>),
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct TextDoc {
    files: Vec<String>,
    #[serde(default)]
    at_rules: Vec<AtRuleDoc>,
    #[serde(default)]
    imports: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct AtRuleDoc {
    name: String,
    then: ThenDoc,
    #[serde(default)]
    not_in: Vec<String>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum ThenDoc {
    Block,
    BlockOrParens,
    Quoted,
    Word,
    Names,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SectionDoc {
    settings: String,
    section: String,
    #[serde(default)]
    defaults: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct InstallDoc {
    line: String,
    into_folder: Option<PackageDoc>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PackageDoc {
    manager: String,
    packages: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct TsPluginDoc {
    name: String,
    #[serde(default)]
    languages: Vec<String>,
    config_namespace: Option<String>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum TsdkDoc {
    #[default]
    None,
    Arg(String),
    InitOption(String),
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ToldOfDoc {
    languages: Vec<String>,
    method: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RewordedDoc {
    starts: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    ends: String,
    says: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ServerDoc {
    id: String,
    name: String,
    #[serde(default)]
    programs: Vec<ProgramDoc>,
    #[serde(default)]
    root_markers: Vec<String>,
    #[serde(default)]
    roots: RootsDoc,
    #[serde(default)]
    marker: MarkerDoc,
    #[serde(default)]
    settings: String,
    #[serde(default)]
    section: String,
    #[serde(default)]
    more_sections: Vec<SectionDoc>,
    #[serde(default)]
    defaults: String,
    #[serde(default)]
    init_from_settings: bool,
    #[serde(default)]
    init_options: String,
    init_settings_at: Option<String>,
    toolchain: Option<String>,
    environment: Option<String>,
    #[serde(default)]
    rust_analyzer: bool,
    install: Option<InstallDoc>,
    #[serde(default)]
    push_settings: bool,
    #[serde(default)]
    optional: bool,
    ts_plugin: Option<TsPluginDoc>,
    #[serde(default)]
    type_server_relay: bool,
    #[serde(default)]
    tsdk: TsdkDoc,
    told_of: Option<ToldOfDoc>,
    #[serde(default)]
    watched_files: bool,
    #[serde(default)]
    settings_in_change: bool,
    program_key: Option<String>,
    arguments_key: Option<String>,
    network_key: Option<String>,
    #[serde(default)]
    colours_again: Vec<String>,
    tag_imports: Option<String>,
    #[serde(default)]
    messages: Vec<RewordedDoc>,
    #[serde(default)]
    logged: Vec<RewordedDoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    project_said: Option<ProjectSaidDoc>,
    #[serde(default)]
    documents: Vec<DocumentsDoc>,
    state_folder_arg: Option<String>,
    #[serde(default)]
    semantic_keys: Vec<SemanticKeyDoc>,
    import_paths: Option<ImportPathsDoc>,
    #[serde(default)]
    restart_on_settings: bool,
    #[serde(default)]
    program_folders: Vec<String>,
    bundles: Option<BundlesDoc>,
    #[serde(default)]
    after_initialized: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct BundlesDoc {
    at: String,
    names: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ImportPathsDoc {
    key: String,
    common_key: Option<String>,
    #[serde(default)]
    common: Vec<String>,
    #[serde(default)]
    keep: Vec<String>,
    into: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SemanticKeyDoc {
    kind: String,
    modifier: Option<String>,
    key: Option<String>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum ModeDoc {
    Auto,
    Disabled,
    Enabled,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum RunsDoc {
    Cli(CliDoc),
    Server { server: String, kind: String },
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CliDoc {
    package: String,
    program: String,
    #[serde(default)]
    args: Vec<String>,
    range: Option<[String; 2]>,
    #[serde(default)]
    text_exits: Vec<i32>,
    unconfigured_exit: Option<i32>,
    #[serde(default)]
    empty_is_unchanged: bool,
    #[serde(default)]
    source: SourceDoc,
    #[serde(default)]
    configs: Vec<String>,
    environment: Option<String>,
}

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum SourceDoc {
    #[default]
    Npm,
    DotnetTool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ParamDoc {
    flag: String,
    setting: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct FormatterDoc {
    id: String,
    name: String,
    mode_key: String,
    mode_default: ModeDoc,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    mode_switch: bool,
    glob_key: Option<String>,
    glob_default: String,
    binary_key: Option<String>,
    params_key: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    params: Vec<ParamDoc>,
    runs: RunsDoc,
    #[serde(default)]
    reformats: bool,
    install: Option<InstallDoc>,
}

// From the owned rows to `'static` ones (the module's comment says why).

fn text(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn opt(s: Option<String>) -> Option<&'static str> {
    s.map(text)
}

fn texts(v: Vec<String>) -> &'static [&'static str] {
    Vec::leak(v.into_iter().map(text).collect())
}

fn all<T, U>(v: Vec<T>, f: impl Fn(T) -> U) -> &'static [U] {
    Vec::leak(v.into_iter().map(f).collect())
}

fn pair([a, b]: [String; 2]) -> (&'static str, &'static str) {
    (text(a), text(b))
}

impl LanguageDoc {
    fn leak(self) -> Language {
        Language {
            id: text(self.id),
            name: text(self.name),
            extensions: texts(self.extensions),
            file_names: texts(self.file_names),
            interpreters: texts(self.interpreters),
            grammar: opt(self.grammar),
            line_comment: opt(self.line_comment),
            block_comment: self.block_comment.map(pair),
            auto_pairs: self.auto_pairs,
            servers: texts(self.servers),
            toolchain: opt(self.toolchain),
            checker: opt(self.checker),
            adapter: opt(self.adapter),
            test_runners: all(self.test_runners, |t| (text(t.run_type), text(t.runner))),
            build_tool: opt(self.build_tool),
            manifests: texts(self.manifests),
            manifests_beside: texts(self.manifests_beside),
            manifest_alone: self.manifest_alone,
            syntax_errors: self.syntax_errors,
            more_build_tools: all(self.more_build_tools, |b| {
                (text(b.name), texts(b.manifests))
            }),
            run_types: texts(self.run_types),
            test_names: texts(self.test_names),
            output_links: texts(self.output_links),
        }
    }
}

impl MarkerDoc {
    fn leak(self) -> Marker {
        match self {
            MarkerDoc::Always => Marker::Always,
            MarkerDoc::RootMarker => Marker::RootMarker,
            MarkerDoc::Dependency { manifest, names } => Marker::Dependency {
                manifest: text(manifest),
                names: texts(names),
            },
            MarkerDoc::Files(patterns) => Marker::Files(texts(patterns)),
            MarkerDoc::Text(t) => Marker::Text(Text {
                files: texts(t.files),
                at_rules: all(t.at_rules, |r| AtRule {
                    name: text(r.name),
                    then: match r.then {
                        ThenDoc::Block => Then::Block,
                        ThenDoc::BlockOrParens => Then::BlockOrParens,
                        ThenDoc::Quoted => Then::Quoted,
                        ThenDoc::Word => Then::Word,
                        ThenDoc::Names => Then::Names,
                    },
                    not_in: texts(r.not_in),
                }),
                imports: texts(t.imports),
            }),
            MarkerDoc::Any(markers) => Marker::Any(all(markers, MarkerDoc::leak)),
        }
    }
}

impl InstallDoc {
    fn leak(self) -> Install {
        Install {
            line: text(self.line),
            into_folder: self.into_folder.map(|p| Package {
                manager: text(p.manager),
                packages: texts(p.packages),
            }),
        }
    }
}

impl ServerDoc {
    fn leak(self) -> Server {
        Server {
            id: text(self.id),
            name: text(self.name),
            programs: all(self.programs, |p| Program {
                name: text(p.name),
                args: texts(p.args),
                plugins_at: opt(p.plugins_at),
                open_projects: p.open_projects.map(|o| OpenProjects {
                    solutions: texts(o.solutions),
                    solution_method: text(o.solution_method),
                    projects: texts(o.projects),
                    projects_method: text(o.projects_method),
                }),
                subcommand: p.subcommand.map(|c| Subcommand {
                    name: text(c.name),
                    args: texts(c.args),
                }),
            }),
            root_markers: texts(self.root_markers),
            roots: match self.roots {
                RootsDoc::Workspace => Roots::Workspace,
                RootsDoc::Marker => Roots::Marker,
            },
            marker: self.marker.leak(),
            settings: text(self.settings),
            section: text(self.section),
            more_sections: all(self.more_sections, |s| Section {
                settings: text(s.settings),
                section: text(s.section),
                defaults: text(s.defaults),
            }),
            defaults: text(self.defaults),
            init_from_settings: self.init_from_settings,
            init_options: text(self.init_options),
            init_settings_at: opt(self.init_settings_at),
            toolchain: opt(self.toolchain),
            environment: opt(self.environment),
            rust_analyzer: self.rust_analyzer,
            install: self.install.map(InstallDoc::leak),
            push_settings: self.push_settings,
            optional: self.optional,
            ts_plugin: self.ts_plugin.map(|p| TsPlugin {
                name: text(p.name),
                languages: texts(p.languages),
                config_namespace: opt(p.config_namespace),
            }),
            type_server_relay: self.type_server_relay,
            tsdk: match self.tsdk {
                TsdkDoc::None => Tsdk::None,
                TsdkDoc::Arg(a) => Tsdk::Arg(text(a)),
                TsdkDoc::InitOption(path) => Tsdk::InitOption(text(path)),
            },
            told_of: self.told_of.map(|t| ToldOf {
                languages: texts(t.languages),
                method: text(t.method),
            }),
            watched_files: self.watched_files,
            settings_in_change: self.settings_in_change,
            program_key: opt(self.program_key),
            arguments_key: opt(self.arguments_key),
            network_key: opt(self.network_key),
            colours_again: texts(self.colours_again),
            tag_imports: opt(self.tag_imports),
            messages: all(self.messages, RewordedDoc::leak),
            logged: all(self.logged, RewordedDoc::leak),
            project_said: self.project_said.map(|p| ProjectSaid {
                method: text(p.method),
                content: text(p.content),
                kind_at: text(p.kind_at),
                kind: text(p.kind),
                path_at: text(p.path_at),
                empty_at: text(p.empty_at),
                lacks: text(p.lacks),
                says: text(p.says),
            }),
            documents: all(self.documents, |d| Documents {
                scheme: text(d.scheme),
                request: text(d.request),
                uri_at: text(d.uri_at),
                text: text(d.text),
            }),
            state_folder_arg: opt(self.state_folder_arg),
            semantic_keys: all(self.semantic_keys, |k| SemanticKey {
                kind: text(k.kind),
                modifier: opt(k.modifier),
                key: opt(k.key),
            }),
            import_paths: self.import_paths.map(|i| ImportPaths {
                key: text(i.key),
                common_key: opt(i.common_key),
                common: texts(i.common),
                keep: texts(i.keep),
                into: texts(i.into),
            }),
            restart_on_settings: self.restart_on_settings,
            program_folders: texts(self.program_folders),
            after_initialized: texts(self.after_initialized),
            bundles: self.bundles.map(|b| Bundles {
                at: text(b.at),
                names: texts(b.names),
            }),
        }
    }
}

impl RewordedDoc {
    fn leak(self) -> Reworded {
        Reworded {
            starts: text(self.starts),
            ends: text(self.ends),
            says: opt(self.says),
        }
    }
}

impl FormatterDoc {
    fn leak(self) -> Formatter {
        Formatter {
            id: text(self.id),
            name: text(self.name),
            mode_key: text(self.mode_key),
            mode_default: match self.mode_default {
                ModeDoc::Auto => Mode::Auto,
                ModeDoc::Disabled => Mode::Disabled,
                ModeDoc::Enabled => Mode::Enabled,
            },
            mode_switch: self.mode_switch,
            glob_key: opt(self.glob_key),
            glob_default: text(self.glob_default),
            binary_key: opt(self.binary_key),
            params_key: opt(self.params_key),
            params: Vec::leak(
                self.params
                    .into_iter()
                    .map(|p| Param {
                        flag: text(p.flag),
                        setting: text(p.setting),
                    })
                    .collect(),
            ),
            runs: match self.runs {
                RunsDoc::Cli(c) => Runs::Cli(Cli {
                    package: text(c.package),
                    program: text(c.program),
                    args: texts(c.args),
                    range: c.range.map(pair),
                    text_exits: Vec::leak(c.text_exits),
                    unconfigured_exit: c.unconfigured_exit,
                    empty_is_unchanged: c.empty_is_unchanged,
                    source: match c.source {
                        SourceDoc::Npm => Source::Npm,
                        SourceDoc::DotnetTool => Source::DotnetTool,
                    },
                    configs: texts(c.configs),
                    environment: opt(c.environment),
                }),
                RunsDoc::Server { server, kind } => Runs::Server {
                    server: text(server),
                    kind: text(kind),
                },
            },
            reformats: self.reformats,
            install: self.install.map(InstallDoc::leak),
        }
    }
}

/// The way back, from a row to its TOML: what proves that every row WEEP
/// has can be written in the format (decision 3: a row only Rust can
/// write is a hole in the format).
#[cfg(test)]
pub(crate) fn to_toml(rows: &Rows) -> String {
    let s = |s: &str| s.to_string();
    let v = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let o = |o: Option<&str>| o.map(str::to_string);
    let install = |i: &Install| InstallDoc {
        line: s(i.line),
        into_folder: i.into_folder.as_ref().map(|p| PackageDoc {
            manager: s(p.manager),
            packages: v(p.packages),
        }),
    };
    let reworded = |m: &Reworded| RewordedDoc {
        starts: s(m.starts),
        ends: s(m.ends),
        says: o(m.says),
    };
    fn marker(m: &Marker) -> MarkerDoc {
        let v = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        match m {
            Marker::Always => MarkerDoc::Always,
            Marker::RootMarker => MarkerDoc::RootMarker,
            Marker::Dependency { manifest, names } => MarkerDoc::Dependency {
                manifest: manifest.to_string(),
                names: v(names),
            },
            Marker::Files(p) => MarkerDoc::Files(v(p)),
            Marker::Text(t) => MarkerDoc::Text(TextDoc {
                files: v(t.files),
                at_rules: t
                    .at_rules
                    .iter()
                    .map(|r| AtRuleDoc {
                        name: r.name.to_string(),
                        then: match r.then {
                            Then::Block => ThenDoc::Block,
                            Then::BlockOrParens => ThenDoc::BlockOrParens,
                            Then::Quoted => ThenDoc::Quoted,
                            Then::Word => ThenDoc::Word,
                            Then::Names => ThenDoc::Names,
                        },
                        not_in: v(r.not_in),
                    })
                    .collect(),
                imports: v(t.imports),
            }),
            Marker::Any(ms) => MarkerDoc::Any(ms.iter().map(marker).collect()),
        }
    }
    let file = File {
        languages: rows
            .languages
            .iter()
            .map(|l| LanguageDoc {
                id: s(l.id),
                name: s(l.name),
                extensions: v(l.extensions),
                file_names: v(l.file_names),
                interpreters: v(l.interpreters),
                grammar: o(l.grammar),
                line_comment: o(l.line_comment),
                block_comment: l.block_comment.map(|(a, b)| [s(a), s(b)]),
                auto_pairs: l.auto_pairs,
                servers: v(l.servers),
                toolchain: o(l.toolchain),
                checker: o(l.checker),
                adapter: o(l.adapter),
                test_runners: l
                    .test_runners
                    .iter()
                    .map(|(t, r)| TestRunnerDoc {
                        run_type: s(t),
                        runner: s(r),
                    })
                    .collect(),
                build_tool: o(l.build_tool),
                manifests: v(l.manifests),
                manifests_beside: v(l.manifests_beside),
                manifest_alone: l.manifest_alone,
                syntax_errors: l.syntax_errors,
                more_build_tools: l
                    .more_build_tools
                    .iter()
                    .map(|(name, manifests)| BuildToolDoc {
                        name: s(name),
                        manifests: v(manifests),
                    })
                    .collect(),
                run_types: v(l.run_types),
                test_names: v(l.test_names),
                output_links: v(l.output_links),
            })
            .collect(),
        servers: rows
            .servers
            .iter()
            .map(|r| ServerDoc {
                id: s(r.id),
                name: s(r.name),
                programs: r
                    .programs
                    .iter()
                    .map(|p| ProgramDoc {
                        name: s(p.name),
                        args: v(p.args),
                        plugins_at: o(p.plugins_at),
                        open_projects: p.open_projects.as_ref().map(|x| OpenProjectsDoc {
                            solutions: v(x.solutions),
                            solution_method: s(x.solution_method),
                            projects: v(x.projects),
                            projects_method: s(x.projects_method),
                        }),
                        subcommand: p.subcommand.as_ref().map(|c| SubcommandDoc {
                            name: s(c.name),
                            args: v(c.args),
                        }),
                    })
                    .collect(),
                root_markers: v(r.root_markers),
                roots: match r.roots {
                    Roots::Workspace => RootsDoc::Workspace,
                    Roots::Marker => RootsDoc::Marker,
                },
                marker: marker(&r.marker),
                settings: s(r.settings),
                section: s(r.section),
                more_sections: r
                    .more_sections
                    .iter()
                    .map(|x| SectionDoc {
                        settings: s(x.settings),
                        section: s(x.section),
                        defaults: s(x.defaults),
                    })
                    .collect(),
                defaults: s(r.defaults),
                init_from_settings: r.init_from_settings,
                init_options: s(r.init_options),
                init_settings_at: o(r.init_settings_at),
                toolchain: o(r.toolchain),
                environment: o(r.environment),
                rust_analyzer: r.rust_analyzer,
                install: r.install.as_ref().map(install),
                push_settings: r.push_settings,
                optional: r.optional,
                ts_plugin: r.ts_plugin.as_ref().map(|p| TsPluginDoc {
                    name: s(p.name),
                    languages: v(p.languages),
                    config_namespace: o(p.config_namespace),
                }),
                type_server_relay: r.type_server_relay,
                tsdk: match r.tsdk {
                    Tsdk::None => TsdkDoc::None,
                    Tsdk::Arg(a) => TsdkDoc::Arg(s(a)),
                    Tsdk::InitOption(p) => TsdkDoc::InitOption(s(p)),
                },
                told_of: r.told_of.as_ref().map(|t| ToldOfDoc {
                    languages: v(t.languages),
                    method: s(t.method),
                }),
                watched_files: r.watched_files,
                settings_in_change: r.settings_in_change,
                program_key: o(r.program_key),
                arguments_key: o(r.arguments_key),
                network_key: o(r.network_key),
                colours_again: v(r.colours_again),
                tag_imports: o(r.tag_imports),
                messages: r.messages.iter().map(reworded).collect(),
                logged: r.logged.iter().map(reworded).collect(),
                project_said: r.project_said.as_ref().map(|p| ProjectSaidDoc {
                    method: s(p.method),
                    content: s(p.content),
                    kind_at: s(p.kind_at),
                    kind: s(p.kind),
                    path_at: s(p.path_at),
                    empty_at: s(p.empty_at),
                    lacks: s(p.lacks),
                    says: s(p.says),
                }),
                documents: r
                    .documents
                    .iter()
                    .map(|d| DocumentsDoc {
                        scheme: s(d.scheme),
                        request: s(d.request),
                        uri_at: s(d.uri_at),
                        text: s(d.text),
                    })
                    .collect(),
                state_folder_arg: o(r.state_folder_arg),
                semantic_keys: r
                    .semantic_keys
                    .iter()
                    .map(|k| SemanticKeyDoc {
                        kind: s(k.kind),
                        modifier: o(k.modifier),
                        key: o(k.key),
                    })
                    .collect(),
                import_paths: r.import_paths.as_ref().map(|i| ImportPathsDoc {
                    key: s(i.key),
                    common_key: o(i.common_key),
                    common: v(i.common),
                    keep: v(i.keep),
                    into: v(i.into),
                }),
                restart_on_settings: r.restart_on_settings,
                program_folders: v(r.program_folders),
                after_initialized: v(r.after_initialized),
                bundles: r.bundles.as_ref().map(|b| BundlesDoc {
                    at: s(b.at),
                    names: v(b.names),
                }),
            })
            .collect(),
        formatters: rows
            .formatters
            .iter()
            .map(|f| FormatterDoc {
                id: s(f.id),
                name: s(f.name),
                mode_key: s(f.mode_key),
                mode_default: match f.mode_default {
                    Mode::Auto => ModeDoc::Auto,
                    Mode::Disabled => ModeDoc::Disabled,
                    Mode::Enabled => ModeDoc::Enabled,
                },
                mode_switch: f.mode_switch,
                glob_key: o(f.glob_key),
                glob_default: s(f.glob_default),
                binary_key: o(f.binary_key),
                params_key: o(f.params_key),
                params: f
                    .params
                    .iter()
                    .map(|p| ParamDoc {
                        flag: s(p.flag),
                        setting: s(p.setting),
                    })
                    .collect(),
                runs: match &f.runs {
                    Runs::Cli(c) => RunsDoc::Cli(CliDoc {
                        package: s(c.package),
                        program: s(c.program),
                        args: v(c.args),
                        range: c.range.map(|(a, b)| [s(a), s(b)]),
                        text_exits: c.text_exits.to_vec(),
                        unconfigured_exit: c.unconfigured_exit,
                        empty_is_unchanged: c.empty_is_unchanged,
                        source: match c.source {
                            Source::Npm => SourceDoc::Npm,
                            Source::DotnetTool => SourceDoc::DotnetTool,
                        },
                        configs: v(c.configs),
                        environment: o(c.environment),
                    }),
                    Runs::Server { server, kind } => RunsDoc::Server {
                        server: s(server),
                        kind: s(kind),
                    },
                },
                reformats: f.reformats,
                install: f.install.as_ref().map(install),
            })
            .collect(),
    };
    toml::to_string(&file).expect("every row can be written")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bundled packs are read, and their rows are the ones the Rust
    /// rows were before they moved (compared field by field with them in
    /// the commit that moved them, then the Rust rows were deleted): the
    /// key fields of each.
    #[test]
    fn the_bundled_packs_are_read() {
        let ids: Vec<&str> = crate::bundled_packs().iter().map(|p| p.id).collect();
        assert_eq!(
            ids,
            [
                "rust",
                "c-cpp",
                "toml",
                "jig",
                "web",
                "json",
                "markdown",
                "sql",
                "web-frameworks",
                "python",
                "dotnet",
                "go",
                "jvm",
                "http",
                "yaml",
                "docker",
                "shell"
            ]
        );
        for pack in crate::bundled_packs() {
            let rows = parse_rows(pack.languages).unwrap();
            assert!(!rows.languages.is_empty(), "{}", pack.id);
        }
        let jig = crate::language("jig").unwrap();
        assert_eq!(jig.extensions, ["jig"]);
        assert_eq!(jig.file_names, ["jigfile", "Jigfile", ".jigfile"]);
        assert_eq!((jig.grammar, jig.line_comment), (Some("jig"), Some("# ")));
        assert_eq!(jig.servers, ["jig"]);
        let server = crate::server("jig").unwrap();
        assert_eq!(server.programs, [Program::new("jig", &["--lsp"])]);
        assert_eq!(server.roots, Roots::Workspace);
        assert!(server.optional && server.install.is_none());
        for id in ["c", "cpp"] {
            let row = crate::language(id).unwrap();
            assert_eq!(row.grammar, Some(id));
            assert_eq!(row.block_comment, Some(("/*", "*/")));
            assert_eq!(
                (row.servers, row.adapter),
                (&["clangd"][..], Some("lldb-dap"))
            );
        }
        assert_eq!(crate::language("cpp").unwrap().extensions.len(), 18);
        let clangd = crate::server("clangd").unwrap();
        assert_eq!(clangd.roots, Roots::Marker);
        assert_eq!(clangd.root_markers.len(), 4);
        assert_eq!(clangd.arguments_key, Some("lsp.clangd.arguments"));
        // Rust's row stands on every rung, its server with Fleet's keys.
        let rust = crate::language("rust").unwrap();
        assert_eq!((rust.extensions, rust.grammar), (&["rs"][..], Some("rust")));
        assert_eq!(rust.servers, ["rust-analyzer"]);
        assert_eq!(
            (rust.toolchain, rust.checker, rust.adapter),
            (Some("rust"), Some("flycheck"), Some("lldb-dap"))
        );
        assert_eq!(rust.test_runners, [("cargo", "libtest")]);
        assert_eq!(
            (rust.build_tool, rust.manifests, rust.run_types),
            (Some("cargo"), &["Cargo.toml"][..], &["cargo"][..])
        );
        let ra = crate::server("rust-analyzer").unwrap();
        assert_eq!(ra.programs, [Program::new("rust-analyzer", &[])]);
        assert_eq!(ra.root_markers, ["Cargo.toml", "rust-project.json"]);
        assert_eq!(
            (ra.settings, ra.section),
            ("rust-analyzer", "rust-analyzer")
        );
        assert!(ra.init_from_settings && ra.rust_analyzer);
        assert_eq!(ra.toolchain, Some("rust"));
        assert_eq!(
            ra.install.as_ref().map(|i| i.line),
            Some("rustup component add rust-analyzer")
        );
        // The text languages: grammars and comment marks, no tool.
        let toml = crate::language("toml").unwrap();
        assert_eq!(
            (toml.grammar, toml.line_comment),
            (Some("toml"), Some("# "))
        );
        let md = crate::language("markdown").unwrap();
        assert_eq!(md.extensions, ["md", "markdown"]);
        assert_eq!(md.block_comment, Some(("<!--", "-->")));
        let sql = crate::language("sql").unwrap();
        assert_eq!(sql.extensions, ["sql", "ddl"]);
        assert_eq!(sql.line_comment, Some("-- "));
        for id in ["toml", "markdown", "sql", "csv", "tsv"] {
            let row = crate::language(id).unwrap();
            assert!(row.toolchain.is_none(), "{id}");
            // Markdown alone has a server: Harper's proofreading.
            let servers: &[&str] = if id == "markdown" {
                &["harper-ls"]
            } else {
                &[]
            };
            assert_eq!(row.servers, servers, "{id}");
        }
        assert_eq!(crate::language("csv").unwrap().grammar, None);
        // The order the table had: the packs' rows where theirs stood.
        let order: Vec<&str> = crate::LANGUAGES.iter().map(|l| l.id).collect();
        assert_eq!(
            order[..7],
            ["rust", "c", "cpp", "cmake", "toml", "jig", "typescript"]
        );
        assert_eq!(
            order[14..20],
            ["json", "jsonc", "markdown", "sql", "csv", "tsv"]
        );
        let order: Vec<&str> = crate::SERVERS.iter().take(4).map(|s| s.id).collect();
        assert_eq!(order, ["rust-analyzer", "clangd", "jig", "typescript"]);
    }

    /// The web rows' packs (`docs/plugins.md`, "The web rows"): compared
    /// field by field with the Rust rows in the commit that moved them,
    /// then the Rust rows were deleted; the key fields of each, and where
    /// each pack's rows stand in the table.
    #[test]
    fn the_web_packs_are_read() {
        let ids = |p: &str| -> (Vec<&str>, Vec<&str>, Vec<&str>) {
            let pack = crate::bundled_packs().iter().find(|b| b.id == p).unwrap();
            let rows = parse_rows(pack.languages).unwrap();
            (
                rows.languages.iter().map(|l| l.id).collect(),
                rows.servers.iter().map(|s| s.id).collect(),
                rows.formatters.iter().map(|f| f.id).collect(),
            )
        };
        let scripts = [
            "typescript",
            "typescriptreact",
            "javascript",
            "javascriptreact",
        ];
        let (languages, servers, formatters) = ids("web");
        assert_eq!(languages[..4], scripts);
        assert_eq!(languages[4..], ["html", "css", "scss", "less"]);
        assert_eq!(servers, ["typescript", "eslint", "html", "css", "tailwind"]);
        assert_eq!(formatters, ["stylelint", "eslint", "prettier"]);
        assert_eq!(ids("json"), (vec!["json", "jsonc"], vec!["json"], vec![]));
        assert_eq!(
            ids("web-frameworks"),
            (
                vec!["vue", "svelte", "astro"],
                vec!["vue", "svelte", "astro"],
                vec![]
            )
        );
        for id in scripts {
            let row = crate::language(id).unwrap();
            assert_eq!(row.servers, ["typescript", "eslint", "tailwind"], "{id}");
            assert_eq!(
                (row.toolchain, row.adapter),
                (Some("node"), Some("js-debug"))
            );
            assert_eq!(row.test_runners.len(), 4, "{id}");
        }
        let js = crate::language("javascript").unwrap();
        assert_eq!(
            (js.build_tool, js.manifests),
            (Some("npm"), &["package.json"][..])
        );
        assert_eq!(js.run_types.len(), 8);
        assert_eq!(crate::language("jsonc").unwrap().file_names.len(), 8);
        let tailwind = crate::server("tailwind").unwrap();
        let Marker::Any(markers) = &tailwind.marker else {
            panic!("{:?}", tailwind.marker);
        };
        assert_eq!(markers.len(), 3);
        assert_eq!(crate::server("eslint").unwrap().marker, Marker::RootMarker);
        let vue = crate::server("vue").unwrap();
        assert!(vue.type_server_relay && vue.tsdk == Tsdk::Arg("--tsdk="));
        assert_eq!(vue.more_sections.len(), 6);
        assert_eq!(crate::server("astro").unwrap().messages.len(), 2);
        assert!(crate::server("json").unwrap().push_settings);
        // The JSON server's install folder is ESLint's, with the web pack
        // off too: the bundled table is asked first.
        let without_web = Rows::bundled(|id| id == "web");
        let json = without_web.servers.iter().find(|s| s.id == "json").unwrap();
        assert_eq!(json.install_folder(), "eslint");
        assert!(crate::formatters::formatter("prettier").unwrap().reformats);
        // Their place: the web pack after jig, then JSON, Markdown and the
        // databases', then the components.
        let order: Vec<&str> = crate::LANGUAGES.iter().map(|l| l.id).collect();
        assert_eq!(
            order[6..],
            [
                "typescript",
                "typescriptreact",
                "javascript",
                "javascriptreact",
                "html",
                "css",
                "scss",
                "less",
                "json",
                "jsonc",
                "markdown",
                "sql",
                "csv",
                "tsv",
                "vue",
                "svelte",
                "astro",
                "python",
                "csharp",
                "fsharp",
                "razor",
                "msbuild",
                "go",
                "go.mod",
                "go.work",
                "go.sum",
                "java",
                "kotlin",
                "kotlinscript",
                "groovy",
                "java-properties",
                "http",
                "yaml",
                "dockerfile",
                "dockercompose",
                "shellscript",
                "fish",
                "powershell",
            ]
        );
        let order: Vec<&str> = crate::SERVERS.iter().map(|s| s.id).collect();
        assert_eq!(
            order[3..],
            [
                "typescript",
                "eslint",
                "html",
                "css",
                "tailwind",
                "json",
                "harper-ls",
                "vue",
                "svelte",
                "astro",
                "pyright",
                "ruff",
                "fsautocomplete",
                "roslyn",
                "gopls",
                "jdtls",
                "kotlin-lsp",
                "yaml",
                "dockerfile-language-server",
                "bash",
            ]
        );
    }

    /// Without the packs a user disabled, their rows are gone and the
    /// rest keep their order.
    #[test]
    fn a_disabled_bundled_pack_leaves_no_row() {
        let rows = Rows::bundled(|id| id == "c-cpp");
        assert!(!rows.languages.iter().any(|l| l.id == "c" || l.id == "cpp"));
        assert!(!rows.servers.iter().any(|s| s.id == "clangd"));
        assert_eq!(rows.languages[1].id, "toml");
        assert_eq!(Rows::bundled(|_| false).languages, crate::LANGUAGES[..]);
    }

    /// Each bundled pack disabled alone takes out its own rows and no
    /// other: the rest of the table is the whole table without them, in
    /// its order, every field as it was. Rust's off leaves a table with
    /// no row asking for rust-analyzer, cargo, libtest or flycheck, and
    /// `Cargo.toml` still TOML.
    #[test]
    fn each_bundled_pack_disabled_takes_out_its_rows_alone() {
        let all = Rows::bundled(|_| false);
        for pack in crate::bundled_packs() {
            let own = parse_rows(pack.languages).unwrap();
            let without = Rows::bundled(|id| id == pack.id);
            let rest = |of: &[Language]| -> Vec<Language> {
                of.iter()
                    .filter(|l| !own.languages.iter().any(|o| o.id == l.id))
                    .cloned()
                    .collect()
            };
            assert_eq!(without.languages, rest(&all.languages), "{}", pack.id);
            let servers: Vec<Server> = all
                .servers
                .iter()
                .filter(|s| !own.servers.iter().any(|o| o.id == s.id))
                .cloned()
                .collect();
            assert_eq!(without.servers, servers, "{}", pack.id);
            let formatters: Vec<Formatter> = all
                .formatters
                .iter()
                .filter(|f| !own.formatters.iter().any(|o| o.id == f.id))
                .cloned()
                .collect();
            assert_eq!(without.formatters, formatters, "{}", pack.id);
            // What is left names only rows that are left; but for the
            // frameworks' rows without the web pack's servers and Docker's
            // without YAML's, which `weep_pack::load` refuses then
            // (`docs/plugins.md`, "The web rows"): this crate only leaves
            // the rows out.
            if ["web", "yaml"].contains(&pack.id) {
                continue;
            }
            for l in &without.languages {
                for s in l.servers {
                    assert!(without.servers.iter().any(|x| x.id == *s), "{}", pack.id);
                }
            }
        }
        let no_rust = Rows::bundled(|id| id == "rust");
        assert!(no_rust
            .languages
            .iter()
            .all(|l| l.build_tool != Some("cargo")
                && l.checker.is_none()
                && !l.run_types.contains(&"cargo")
                && !l.manifests.contains(&"Cargo.toml")));
        assert!(!no_rust.servers.iter().any(|s| s.rust_analyzer));
        let toml = no_rust.languages.iter().find(|l| l.id == "toml").unwrap();
        assert!(toml.extensions.contains(&"toml"));
        let no_sql = Rows::bundled(|id| id == "sql");
        assert!(!no_sql
            .languages
            .iter()
            .any(|l| ["sql", "csv", "tsv"].contains(&l.id)));
    }

    /// Decision 3: every row of the table, Rust's included, can be written
    /// in the format and read back the same.
    #[test]
    fn every_row_can_be_written_and_read_back() {
        let all = Rows {
            languages: crate::LANGUAGES.iter().cloned().collect(),
            servers: crate::SERVERS.iter().cloned().collect(),
            formatters: crate::formatters::FORMATTERS.iter().cloned().collect(),
        };
        let text = to_toml(&all);
        let back = parse_rows(&text).unwrap();
        assert_eq!(back, all);
    }

    #[test]
    fn an_unknown_key_refuses_the_file() {
        let err =
            parse_rows("[[language]]\nid = \"x\"\nname = \"X\"\nicon = \"x.svg\"\n").unwrap_err();
        assert!(err.contains("icon"), "{err}");
        let err = parse_rows("[[langauge]]\nid = \"x\"\n").unwrap_err();
        assert!(err.contains("langauge"), "{err}");
        let err =
            parse_rows("[[server]]\nid = \"x\"\nname = \"X\"\nroots = \"folder\"\n").unwrap_err();
        assert!(err.contains("folder"), "{err}");
    }

    #[test]
    fn a_row_leaves_out_what_it_does_not_set() {
        let rows = parse_rows("[[language]]\nid = \"x\"\nname = \"X\"\n").unwrap();
        let x = &rows.languages[0];
        assert!(x.auto_pairs, "rung 0 pairs brackets");
        assert_eq!(
            (x.grammar, x.line_comment, x.block_comment),
            (None, None, None)
        );
        let rows = parse_rows("[[server]]\nid = \"s\"\nname = \"S\"\n").unwrap();
        assert_eq!(
            rows.servers[0],
            Server {
                id: "s",
                name: "S",
                ..Server::BLANK
            }
        );
    }
}
