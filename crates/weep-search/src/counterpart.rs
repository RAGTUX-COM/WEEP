//! The test-to-tested jump by name (`weep/goto-test`, the C# and F# pack's
//! rung 6; a common tool, no language named): a language's row says how
//! a test is named from what it tests (`test_names`, each with `{}` for
//! the tested name: `{}Tests`, `{}Test`), and the jump goes from a name to
//! its tests or, where the name is a test's, to what it tests. The files
//! are found by their names in the workspace's index, as the types they
//! hold are named in C# and F# by convention (`FooTests.cs` holds
//! `FooTests`); no server is asked, so it works without Smart Mode.

/// Which way a name goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Counterpart {
    /// `name` is a test's: the names it tests (`FooTests` gives `Foo`).
    Tested(Vec<String>),
    /// `name` is no test's: the names of its tests (`Foo` gives
    /// `FooTests`, `FooTest`).
    Tests(Vec<String>),
}

impl Counterpart {
    /// The names looked for.
    pub fn names(&self) -> &[String] {
        match self {
            Counterpart::Tested(names) | Counterpart::Tests(names) => names,
        }
    }
}

/// The names `name` is paired with by `patterns` (a row's `test_names`; a
/// pattern without `{}` is passed over). `None` without a pattern.
pub fn counterpart(name: &str, patterns: &[&str]) -> Option<Counterpart> {
    let parts: Vec<(&str, &str)> = patterns.iter().filter_map(|p| p.split_once("{}")).collect();
    if parts.is_empty() || name.is_empty() {
        return None;
    }
    let mut tested: Vec<String> = Vec::new();
    for (before, after) in &parts {
        let middle = name
            .strip_prefix(before)
            .and_then(|rest| rest.strip_suffix(after));
        if let Some(middle) = middle.filter(|m| !m.is_empty()) {
            if !tested.iter().any(|t| t == middle) {
                tested.push(middle.to_string());
            }
        }
    }
    if !tested.is_empty() {
        return Some(Counterpart::Tested(tested));
    }
    let tests = parts
        .iter()
        .map(|(before, after)| format!("{before}{name}{after}"))
        .collect();
    Some(Counterpart::Tests(tests))
}

/// The files among `entries` (the index's relative paths, `/` between
/// parts) whose name without its extension is one of `names`, with one of
/// `extensions` (lower case, no dot), but `this` (the file the jump starts
/// from): in the order of `names`, then the nearest to `this` first (the
/// most leading folders shared), then by path.
pub fn files(entries: &[String], names: &[String], extensions: &[&str], this: &str) -> Vec<String> {
    let shared = |path: &str| {
        path.split('/')
            .zip(this.split('/'))
            .take_while(|(a, b)| a == b)
            .count()
    };
    let mut found: Vec<(usize, usize, &String)> = entries
        .iter()
        .filter(|path| path.as_str() != this)
        .filter_map(|path| {
            let file = path.rsplit('/').next().unwrap_or(path);
            let (stem, extension) = file.rsplit_once('.')?;
            if !extensions.contains(&extension.to_ascii_lowercase().as_str()) {
                return None;
            }
            let rank = names.iter().position(|n| n == stem)?;
            Some((rank, usize::MAX - shared(path), path))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, _, path)| path.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOTNET: &[&str] = &["{}Tests", "{}Test"];

    fn strings(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_name_goes_to_its_tests_and_a_tests_name_back() {
        assert_eq!(
            counterpart("Circle", DOTNET),
            Some(Counterpart::Tests(strings(&["CircleTests", "CircleTest"])))
        );
        assert_eq!(
            counterpart("CircleTests", DOTNET),
            Some(Counterpart::Tested(strings(&["Circle"])))
        );
        assert_eq!(
            counterpart("CircleTest", DOTNET),
            Some(Counterpart::Tested(strings(&["Circle"])))
        );
        // `Test` alone is no test of anything; case counts.
        assert_eq!(
            counterpart("Test", DOTNET),
            Some(Counterpart::Tests(strings(&["TestTests", "TestTest"])))
        );
        assert_eq!(
            counterpart("Contest", DOTNET).map(|c| c.names().to_vec()),
            Some(strings(&["ContestTests", "ContestTest"]))
        );
        // A prefix, as other languages name their tests.
        assert_eq!(
            counterpart("test_shapes", &["test_{}"]),
            Some(Counterpart::Tested(strings(&["shapes"])))
        );
        assert_eq!(counterpart("Circle", &[]), None);
        assert_eq!(counterpart("Circle", &["Tests"]), None);
        assert_eq!(counterpart("", DOTNET), None);
    }

    #[test]
    fn the_files_by_name_nearest_first() {
        let entries = strings(&[
            "src/Shapes/Circle.cs",
            "src/Shapes/Square.cs",
            "tests/Shapes.Tests/CircleTests.cs",
            "tests/Shapes.Tests/CircleTest.fs",
            "tests/Other/CircleTests.cs",
            "src/Shapes/CircleTests.txt",
            "docs/CircleTests.md",
        ]);
        let ext = ["cs", "fs"];
        let tests = strings(&["CircleTests", "CircleTest"]);
        assert_eq!(
            files(&entries, &tests, &ext, "src/Shapes/Circle.cs"),
            [
                "tests/Other/CircleTests.cs",
                "tests/Shapes.Tests/CircleTests.cs",
                "tests/Shapes.Tests/CircleTest.fs",
            ]
        );
        // Back: the nearest first.
        let entries2 = strings(&["a/Circle.cs", "tests/x/Circle.cs", "tests/x/CircleTests.cs"]);
        assert_eq!(
            files(
                &entries2,
                &strings(&["Circle"]),
                &ext,
                "tests/x/CircleTests.cs"
            ),
            ["tests/x/Circle.cs", "a/Circle.cs"]
        );
        // The file the jump starts from is not its own counterpart.
        assert!(files(&entries2, &strings(&["Circle"]), &ext, "a/Circle.cs")
            .iter()
            .all(|p| p != "a/Circle.cs"));
        // An extension in another case.
        let upper = strings(&["A/Circle.CS"]);
        assert_eq!(
            files(&upper, &strings(&["Circle"]), &ext, "x"),
            ["A/Circle.CS"]
        );
    }
}
