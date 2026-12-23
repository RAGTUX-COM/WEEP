//! An MSBuild file as written: a small tolerant reader of its XML with the
//! chars of every attribute value and element text, and the facts the
//! tools take from it without evaluating anything (decision 6: "read
//! from files first"): the SDKs, the properties written in it, the
//! package and project references.
//!
//! Nothing is evaluated: a condition is not read (the first value
//! written counts), a property is not expanded (`$(Version)` stays as
//! written and is taken as no version), an import is not followed. What a
//! project gets from `Directory.Build.props` is read by whoever asks
//! ([`crate::project`]) as one more file.
//!
//! Positions are char offsets, as the editor's.

use std::ops::Range;

/// A piece of text with where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Word {
    pub text: String,
    pub range: Range<usize>,
}

/// An attribute of a start tag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attr {
    pub name: String,
    /// Its value between the quotes, entities unread.
    pub value: Word,
    /// Whether its closing quote is there.
    pub closed: bool,
}

/// A start tag, with what it holds where that is text alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Element {
    pub name: String,
    pub attrs: Vec<Attr>,
    /// The element it is in (an index into the same list).
    pub parent: Option<usize>,
    /// Its text, where the start tag is followed by text and its own end
    /// tag (`<Version>1.2</Version>`), or by text to the file's end.
    pub text: Option<Word>,
    /// The start tag's chars, `<` to `>` (to the text's end unfinished).
    pub tag: Range<usize>,
}

impl Element {
    /// An attribute's value, by its name whatever the case (MSBuild's
    /// names are case-insensitive).
    pub fn attr(&self, name: &str) -> Option<&Attr> {
        self.attrs
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case(name))
    }

    pub fn is(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name)
    }
}

/// The start tags of a document, in order; comments, processing
/// instructions and CDATA passed over. A document cut anywhere (being
/// typed) gives what it has.
pub fn elements(text: &str) -> Vec<Element> {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let starts = |at: usize, word: &str| {
        word.chars()
            .enumerate()
            .all(|(i, c)| chars.get(at + i) == Some(&c))
    };
    let find = |from: usize, word: &str| (from..n).find(|i| starts(*i, word));
    let mut out: Vec<Element> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    let mut at = 0;
    while at < n {
        if chars[at] != '<' {
            at += 1;
            continue;
        }
        if starts(at, "<!--") {
            at = find(at + 4, "-->").map_or(n, |e| e + 3);
            continue;
        }
        if starts(at, "<![CDATA[") {
            at = find(at + 9, "]]>").map_or(n, |e| e + 3);
            continue;
        }
        if starts(at, "<?") || starts(at, "<!") {
            at = find(at + 2, ">").map_or(n, |e| e + 1);
            continue;
        }
        if starts(at, "</") {
            let end = find(at + 2, ">").unwrap_or(n);
            let name: String = chars[at + 2..end].iter().collect();
            let name = name.trim();
            // The nearest open element of that name ends; a stray end tag
            // ends nothing.
            if let Some(depth) = open.iter().rposition(|ix| out[*ix].name == name) {
                open.truncate(depth);
            }
            at = (end + 1).min(n);
            continue;
        }
        // A start tag.
        let tag_start = at;
        let mut i = at + 1;
        let name_start = i;
        while i < n && !chars[i].is_whitespace() && !matches!(chars[i], '>' | '/' | '<') {
            i += 1;
        }
        let name: String = chars[name_start..i].iter().collect();
        if name.is_empty() {
            at += 1;
            continue;
        }
        let mut attrs = Vec::new();
        let mut empty = false;
        let mut finished = false;
        while i < n {
            let c = chars[i];
            if c.is_whitespace() {
                i += 1;
            } else if c == '>' {
                i += 1;
                finished = true;
                break;
            } else if c == '/' {
                empty = true;
                i += 1;
            } else if c == '<' {
                // The next tag begins inside this one: this one is unfinished.
                break;
            } else {
                let key_start = i;
                while i < n
                    && !chars[i].is_whitespace()
                    && !matches!(chars[i], '=' | '>' | '/' | '<')
                {
                    i += 1;
                }
                let key: String = chars[key_start..i].iter().collect();
                while i < n && chars[i].is_whitespace() {
                    i += 1;
                }
                if i < n && chars[i] == '=' {
                    i += 1;
                    while i < n && chars[i].is_whitespace() {
                        i += 1;
                    }
                    if i < n && matches!(chars[i], '"' | '\'') {
                        let quote = chars[i];
                        let value_start = i + 1;
                        let mut j = value_start;
                        // An unclosed value ends with its line.
                        while j < n && chars[j] != quote && chars[j] != '\n' {
                            j += 1;
                        }
                        let closed = j < n && chars[j] == quote;
                        attrs.push(Attr {
                            name: key,
                            value: Word {
                                text: chars[value_start..j].iter().collect(),
                                range: value_start..j,
                            },
                            closed,
                        });
                        i = if closed { j + 1 } else { j };
                        if !closed {
                            break;
                        }
                    }
                }
            }
        }
        let ix = out.len();
        let mut element = Element {
            name,
            attrs,
            parent: open.last().copied(),
            text: None,
            tag: tag_start..i,
        };
        if finished && !empty {
            // Text up to the next tag, kept where that tag is its own end.
            let next = (i..n).find(|j| chars[*j] == '<').unwrap_or(n);
            let own_end = next == n
                || (starts(next, "</") && {
                    let end = find(next + 2, ">").unwrap_or(n);
                    chars[next + 2..end].iter().collect::<String>().trim() == element.name
                });
            if own_end {
                let raw: String = chars[i..next].iter().collect();
                let lead = raw.len() - raw.trim_start().len();
                let lead = raw[..lead].chars().count();
                let trimmed = raw.trim();
                let start = i + lead;
                element.text = Some(Word {
                    text: trimmed.to_string(),
                    range: start..start + trimmed.chars().count(),
                });
            }
            open.push(ix);
        }
        out.push(element);
        at = i.max(tag_start + 1);
    }
    out
}

/// Which element a package is written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageKind {
    /// `<PackageReference>`: a project uses it.
    Reference,
    /// `<PackageVersion>`: `Directory.Packages.props` gives its version.
    Version,
    /// `<GlobalPackageReference>`: every project of the folder uses it.
    Global,
}

/// A package as a file names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    pub kind: PackageKind,
    /// `Include`'s value (or `Update`'s).
    pub name: Word,
    /// Its `Version` (or `VersionOverride`) attribute or child element,
    /// where one is written.
    pub version: Option<Word>,
    /// Whether the version's quote or end tag is there.
    pub version_closed: bool,
    /// The element's start tag.
    pub tag: Range<usize>,
}

/// What an MSBuild file says in so many words.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct File {
    /// The `Sdk` attribute's names and each `<Sdk Name>`, versions cut.
    pub sdks: Vec<String>,
    /// The elements inside a `PropertyGroup` that hold text, first to
    /// last.
    pub properties: Vec<(String, String)>,
    pub packages: Vec<Package>,
    /// Each `<ProjectReference Include>`.
    pub project_references: Vec<Word>,
}

const PACKAGE_ELEMENTS: [(&str, PackageKind); 3] = [
    ("PackageReference", PackageKind::Reference),
    ("PackageVersion", PackageKind::Version),
    ("GlobalPackageReference", PackageKind::Global),
];

/// The kind of package element `element` is.
pub fn package_kind(element: &Element) -> Option<PackageKind> {
    PACKAGE_ELEMENTS
        .iter()
        .find(|(name, _)| element.is(name))
        .map(|(_, kind)| *kind)
}

impl File {
    pub fn parse(text: &str) -> File {
        let all = elements(text);
        let mut out = File::default();
        for (ix, e) in all.iter().enumerate() {
            let parent = e.parent.map(|p| &all[p]);
            if e.is("Project") && e.parent.is_none() {
                if let Some(sdk) = e.attr("Sdk") {
                    for name in sdk.value.text.split(';') {
                        let name = name.split('/').next().unwrap_or("").trim();
                        if !name.is_empty() {
                            out.sdks.push(name.to_string());
                        }
                    }
                }
            } else if e.is("Sdk") {
                if let Some(name) = e.attr("Name") {
                    out.sdks.push(name.value.text.trim().to_string());
                }
            } else if let Some(kind) = package_kind(e) {
                let Some(name) = e.attr("Include").or_else(|| e.attr("Update")) else {
                    continue;
                };
                let written = e
                    .attr("Version")
                    .or_else(|| e.attr("VersionOverride"))
                    .map(|a| (a.value.clone(), a.closed))
                    .or_else(|| {
                        all.iter()
                            .find(|c| c.parent == Some(ix) && c.is("Version"))
                            .and_then(|c| c.text.clone())
                            .map(|w| (w, true))
                    });
                out.packages.push(Package {
                    kind,
                    name: name.value.clone(),
                    version: written.as_ref().map(|(w, _)| w.clone()),
                    version_closed: written.is_some_and(|(_, closed)| closed),
                    tag: e.tag.clone(),
                });
            } else if e.is("ProjectReference") {
                if let Some(path) = e.attr("Include") {
                    out.project_references.push(path.value.clone());
                }
            } else if parent.is_some_and(|p| p.is("PropertyGroup")) {
                if let Some(text) = &e.text {
                    out.properties.push((e.name.clone(), text.text.clone()));
                }
            }
        }
        out
    }

    /// A property's first written value, by its name whatever the case.
    pub fn property(&self, name: &str) -> Option<&str> {
        self.properties
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// The target frameworks written: `TargetFramework`'s one, else
    /// `TargetFrameworks`' list.
    pub fn frameworks(&self) -> Vec<String> {
        let one = self.property("TargetFramework").into_iter();
        let many = self
            .property("TargetFrameworks")
            .into_iter()
            .flat_map(|list| list.split(';'));
        one.chain(many)
            .map(str::trim)
            .filter(|f| !f.is_empty() && !f.contains("$("))
            .map(str::to_string)
            .collect()
    }
}

/// What the caret is in, for completion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Context {
    /// A package's name: what is typed before the caret, and the chars
    /// the choice replaces.
    Name {
        typed: String,
        replace: Range<usize>,
    },
    /// A package's version.
    Version {
        package: String,
        typed: String,
        replace: Range<usize>,
    },
}

/// What the caret (a char offset) is in: the `Include` or `Update` of a
/// package element, or its `Version`, `VersionOverride` or `<Version>`.
pub fn context(text: &str, caret: usize) -> Option<Context> {
    let all = elements(text);
    let chars: Vec<char> = text.chars().collect();
    let typed = |range: &Range<usize>| chars[range.start..caret.min(range.end)].iter().collect();
    let inside = |range: &Range<usize>| range.start <= caret && caret <= range.end;
    for (ix, e) in all.iter().enumerate() {
        if package_kind(e).is_some() {
            let name = e.attr("Include").or_else(|| e.attr("Update"));
            for a in &e.attrs {
                if !inside(&a.value.range) {
                    continue;
                }
                if a.name.eq_ignore_ascii_case("Include") || a.name.eq_ignore_ascii_case("Update") {
                    return Some(Context::Name {
                        typed: typed(&a.value.range),
                        replace: a.value.range.clone(),
                    });
                }
                if a.name.eq_ignore_ascii_case("Version")
                    || a.name.eq_ignore_ascii_case("VersionOverride")
                {
                    return Some(Context::Version {
                        package: name?.value.text.trim().to_string(),
                        typed: typed(&a.value.range),
                        replace: a.value.range.clone(),
                    });
                }
            }
            let child = all
                .iter()
                .find(|c| c.parent == Some(ix) && c.is("Version"))
                .and_then(|c| c.text.as_ref());
            if let Some(word) = child.filter(|w| inside(&w.range)) {
                return Some(Context::Version {
                    package: name?.value.text.trim().to_string(),
                    typed: typed(&word.range),
                    replace: word.range.clone(),
                });
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROJECT: &str = r#"<Project Sdk="Microsoft.NET.Sdk; Example.Sdk/1.2">
  <!-- <PackageReference Include="Commented" Version="1.0.0" /> -->
  <PropertyGroup>
    <OutputType>Exe</OutputType>
    <TargetFrameworks>net8.0;net10.0</TargetFrameworks>
    <IsPackable>false</IsPackable>
  </PropertyGroup>
  <ItemGroup>
    <PackageReference Include="xunit" Version="2.9.3" />
    <PackageReference Include="Löwe.Paket" Version='1.0.0-beta.2'>
      <PrivateAssets>all</PrivateAssets>
    </PackageReference>
    <PackageReference Include="Child.Version">
      <Version> 3.1.4 </Version>
    </PackageReference>
    <PackageReference Include="Central" />
    <packagereference include="lower" version="$(LowerVersion)" />
    <ProjectReference Include="..\Lib\Lib.csproj" />
  </ItemGroup>
</Project>
"#;

    fn at(text: &str, range: &Range<usize>) -> String {
        text.chars()
            .skip(range.start)
            .take(range.end - range.start)
            .collect()
    }

    #[test]
    fn a_project_files_facts_with_their_places() {
        let file = File::parse(PROJECT);
        assert_eq!(file.sdks, ["Microsoft.NET.Sdk", "Example.Sdk"]);
        assert_eq!(file.property("outputtype"), Some("Exe"));
        assert_eq!(file.property("IsPackable"), Some("false"));
        assert_eq!(file.frameworks(), ["net8.0", "net10.0"]);
        let rows: Vec<(&str, Option<&str>)> = file
            .packages
            .iter()
            .map(|p| {
                (
                    p.name.text.as_str(),
                    p.version.as_ref().map(|v| v.text.as_str()),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("xunit", Some("2.9.3")),
                ("Löwe.Paket", Some("1.0.0-beta.2")),
                ("Child.Version", Some("3.1.4")),
                ("Central", None),
                ("lower", Some("$(LowerVersion)")),
            ]
        );
        // Every range is the text it names, past a non-ASCII char too.
        for p in &file.packages {
            assert_eq!(at(PROJECT, &p.name.range), p.name.text);
            if let Some(v) = &p.version {
                assert_eq!(at(PROJECT, &v.range), v.text);
            }
        }
        assert_eq!(file.project_references.len(), 1);
        assert_eq!(file.project_references[0].text, "..\\Lib\\Lib.csproj");
        assert_eq!(File::parse(""), File::default());
        assert_eq!(File::parse("no xml < here"), File::default());
    }

    #[test]
    fn a_file_being_typed_gives_what_it_has() {
        let text = "<Project>\n  <ItemGroup>\n    <PackageReference Include=\"New";
        let file = File::parse(text);
        assert_eq!(file.packages.len(), 1);
        assert_eq!(file.packages[0].name.text, "New");
        let n = text.chars().count();
        assert_eq!(
            context(text, n),
            Some(Context::Name {
                typed: "New".into(),
                replace: n - 3..n
            })
        );
        let text = "<Project>\n<PackageReference Include=\"xunit\" Version=\"2.\n</Project>";
        let file = File::parse(text);
        assert!(!file.packages[0].version_closed);
        let caret = text.find("2.").unwrap() + 2;
        assert_eq!(
            context(text, caret),
            Some(Context::Version {
                package: "xunit".into(),
                typed: "2.".into(),
                replace: caret - 2..caret
            })
        );
    }

    #[test]
    fn the_caret_in_a_name_or_a_version() {
        let caret = |needle: &str, plus: usize| {
            PROJECT[..PROJECT.find(needle).unwrap()].chars().count() + plus
        };
        assert_eq!(
            context(PROJECT, caret("xunit\"", 2)),
            Some(Context::Name {
                typed: "xu".into(),
                replace: caret("xunit\"", 0)..caret("xunit\"", 5)
            })
        );
        assert_eq!(
            context(PROJECT, caret("2.9.3", 5)),
            Some(Context::Version {
                package: "xunit".into(),
                typed: "2.9.3".into(),
                replace: caret("2.9.3", 0)..caret("2.9.3", 5)
            })
        );
        assert_eq!(
            context(PROJECT, caret("3.1.4", 1)),
            Some(Context::Version {
                package: "Child.Version".into(),
                typed: "3".into(),
                replace: caret("3.1.4", 0)..caret("3.1.4", 5)
            })
        );
        // A property, a project reference, a comment: nothing.
        assert_eq!(context(PROJECT, caret("Exe", 1)), None);
        assert_eq!(context(PROJECT, caret("..\\Lib", 3)), None);
        assert_eq!(context(PROJECT, caret("Commented", 3)), None);
    }
}
