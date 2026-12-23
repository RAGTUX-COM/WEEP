//! The environment of every JVM WEEP starts for a language server (the
//! Java and Kotlin pack, `docs/java.md`, "What makes the tools show" and
//! "The network").
//!
//! A language server on the JVM reaches the network by itself: Eclipse
//! JDT LS 1.58 asks `services.gradle.org` for the list of Gradle's
//! versions at every start, in a folder with no build file and with its
//! Gradle import switched off, and its Gradle and Maven imports download a
//! distribution, plugins and dependencies; JetBrains' Kotlin server
//! fetches a table of its regions' addresses. No setting of either stops
//! the first request. What does is the JDK's own switch
//! `jdk.net.hosts.file` (JDK 9 and later): with it naming an empty file no
//! host name resolves, so no request leaves, while addresses and
//! `localhost` still do (a Gradle daemon is spoken to over the loopback).
//! It is handed to every JVM below the server too (a Gradle daemon the
//! server starts inherits the variable) through `JAVA_TOOL_OPTIONS`,
//! which every JVM reads at its start whatever started it.
//!
//! Checked with `strace` against JDT LS 1.58.0 on JDK 21 and against the
//! Kotlin server 271.4960.0 on its own JDK 25 (`docs/java.md`, "Rung 1"):
//! no connection but the loopback's with it, the requests above without.
//!
//! The network is the user's to open ([`online_environment`]): the key
//! `weep.jvm.network` of the user's own settings
//! (`weep_lang::Server::network_key`).
//!
//! **Its Gradle daemons are its own** ([`set_daemon_registry`]; the join,
//! `docs/java.md`, "The network"): a daemon a server's import starts has
//! the switch for its whole life, and Gradle hands a later build to any
//! idle daemon of the same Java and JVM arguments, whoever asks: seen
//! with Gradle 8.14.4, a `gradle` run without the variable was served by
//! the daemon a guarded client had started, and resolved no host. So a
//! guarded JVM is also told Gradle's `org.gradle.daemon.registry.base`
//! (a system property every Gradle client reads, the Tooling API's in a
//! server too): a folder of WEEP's cache where its daemons are listed. A
//! user's run looks in Gradle's own registry and never finds them, and a
//! server's import never borrows a daemon of the user's that has no
//! guard. The dependency cache stays the one Gradle user home's.

use std::path::{Path, PathBuf};
use std::sync::RwLock;

/// The file no host name is found in: the null device.
const NO_HOSTS: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

/// The system property that names where a Gradle client lists its daemons.
const REGISTRY: &str = "-Dorg.gradle.daemon.registry.base=";

static DAEMONS: RwLock<Option<PathBuf>> = RwLock::new(None);

/// Names the folder the guarded JVMs' Gradle daemons are listed in (the
/// app, once it knows WEEP's cache folder: `gradle-daemons` there). Until
/// it is named the guard is the hosts file alone.
pub fn set_daemon_registry(dir: &Path) {
    *DAEMONS.write().unwrap_or_else(|e| e.into_inner()) = Some(dir.to_path_buf());
}

/// The folder [`set_daemon_registry`] named.
pub fn daemon_registry() -> Option<PathBuf> {
    DAEMONS.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The option that keeps a JVM off the network.
pub fn offline_option() -> String {
    format!("-Djdk.net.hosts.file={NO_HOSTS}")
}

/// The option that gives a guarded JVM's Gradle clients a daemon registry
/// of their own in `dir`; none for a folder whose name a variable's words
/// cannot carry (white space or a quote in it).
///
/// On Windows, where a user name (and so `%LOCALAPPDATA%`) often has a
/// space, a folder with white space or `'` is said as one double-quoted
/// word: the JVM reads `JAVA_TOOL_OPTIONS`' quotes (seen on Windows 11
/// with JDK 21: `"-D…=C:\Users\a b\…"` read whole, and Gradle 8.14.4 then
/// listing its daemon in that folder). A Windows path holds no `"`. The
/// quoted form is a word of `JAVA_TOOL_OPTIONS`, not a program argument.
pub fn registry_option(dir: &Path) -> Option<String> {
    let dir = dir.to_str()?;
    if dir.is_empty() {
        return None;
    }
    let plain = !dir.contains(|c: char| c.is_whitespace() || c == '"' || c == '\'');
    if plain {
        return Some(format!("{REGISTRY}{dir}"));
    }
    (cfg!(windows) && !dir.contains('"')).then(|| format!("\"{REGISTRY}{dir}\""))
}

/// `JAVA_TOOL_OPTIONS`' words as the JVM splits them: at white space
/// outside quotes, each word as written (its quotes kept).
fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut quote: Option<char> = None;
    for c in text.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c.is_whitespace() => {
                if !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
                continue;
            }
            _ => {}
        }
        word.push(c);
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// A word as the JVM reads it: its quotes taken away.
fn unquoted(word: &str) -> String {
    let mut out = String::new();
    let mut quote: Option<char> = None;
    for c in word.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            None if c == '"' || c == '\'' => quote = Some(c),
            _ => out.push(c),
        }
    }
    out
}

/// `JAVA_TOOL_OPTIONS` as it is, with or without the guard's options
/// ([`offline_option`], and [`registry_option`] of `registry`): the user's
/// own options are kept, and an option of ours left there by a WEEP above
/// this one is not said twice (or is taken away).
fn tool_options(current: Option<&str>, offline: bool, registry: Option<&Path>) -> Option<String> {
    let ours = offline_option();
    let mut options: Vec<String> = words(current.unwrap_or_default())
        .into_iter()
        .filter(|option| {
            let read = unquoted(option);
            read != ours && !read.starts_with(REGISTRY)
        })
        .collect();
    if offline {
        options.push(ours);
        options.extend(registry.and_then(registry_option));
    }
    (!options.is_empty()).then(|| options.join(" "))
}

/// The variables of a JVM kept off the network: no host name resolves in
/// it or in the JVMs it starts, and its Gradle daemons are not the user's.
pub fn environment() -> Vec<(String, Option<String>)> {
    let current = std::env::var("JAVA_TOOL_OPTIONS").ok();
    vec![(
        "JAVA_TOOL_OPTIONS".into(),
        tool_options(current.as_deref(), true, daemon_registry().as_deref()),
    )]
}

/// The variables of a JVM the user let onto the network
/// (`weep.jvm.network`): the user's own options and nothing of ours.
pub fn online_environment() -> Vec<(String, Option<String>)> {
    let current = std::env::var("JAVA_TOOL_OPTIONS").ok();
    vec![(
        "JAVA_TOOL_OPTIONS".into(),
        tool_options(current.as_deref(), false, None),
    )]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jvm_resolves_no_host_name_until_the_user_lets_it() {
        let ours = offline_option();
        assert!(ours.starts_with("-Djdk.net.hosts.file="));
        // The user's own options are kept, ours said once.
        assert_eq!(tool_options(None, true, None), Some(ours.clone()));
        assert_eq!(
            tool_options(Some("-Xmx2g"), true, None),
            Some(format!("-Xmx2g {ours}"))
        );
        assert_eq!(
            tool_options(Some(&format!("{ours} -Xmx2g")), true, None),
            Some(format!("-Xmx2g {ours}"))
        );
        // Let onto the network: ours is gone, the user's stay.
        assert_eq!(tool_options(Some(&ours), false, None), None);
        assert_eq!(
            tool_options(Some(&format!("-Xmx2g {ours}")), false, None),
            Some("-Xmx2g".into())
        );
        // Its Gradle daemons listed in a folder of their own, said once;
        // gone with the guard; a folder a variable cannot carry left out.
        let dir = Path::new("/cache/weep/gradle-daemons");
        let registry = registry_option(dir).unwrap();
        assert_eq!(
            registry,
            "-Dorg.gradle.daemon.registry.base=/cache/weep/gradle-daemons"
        );
        let both = tool_options(Some("-Xmx2g"), true, Some(dir)).unwrap();
        assert_eq!(both, format!("-Xmx2g {ours} {registry}"));
        assert_eq!(tool_options(Some(&both), true, Some(dir)).unwrap(), both);
        assert_eq!(
            tool_options(Some(&both), false, None),
            Some("-Xmx2g".into())
        );
        #[cfg(not(windows))]
        assert_eq!(registry_option(Path::new("/Users/a b/cache")), None);
        // Windows: a folder with a space (a user name with one) is said as
        // one quoted word, which the JVM reads whole; said once.
        #[cfg(windows)]
        {
            let spaced = Path::new(r"C:\Users\a b\AppData\Local\weep\gradle-daemons");
            let quoted = registry_option(spaced).unwrap();
            assert_eq!(
                quoted,
                r#""-Dorg.gradle.daemon.registry.base=C:\Users\a b\AppData\Local\weep\gradle-daemons""#
            );
            let both = tool_options(Some("-Xmx2g"), true, Some(spaced)).unwrap();
            assert_eq!(both, format!("-Xmx2g {ours} {quoted}"));
            assert_eq!(tool_options(Some(&both), true, Some(spaced)).unwrap(), both);
            assert_eq!(
                tool_options(Some(&both), false, None),
                Some("-Xmx2g".into())
            );
            let o = Path::new(r"C:\Users\o'brien\AppData\Local\weep\gradle-daemons");
            assert!(registry_option(o).unwrap().starts_with('"'));
        }
        // A user's own quoted option is one word, kept as written.
        assert_eq!(
            tool_options(Some(r#""-Dx=a  b" -Xmx2g"#), true, None),
            Some(format!(r#""-Dx=a  b" -Xmx2g {ours}"#))
        );
        let named = crate::environment_of("jvm");
        assert_eq!(named.len(), 1);
        assert_eq!(named[0].0, "JAVA_TOOL_OPTIONS");
        assert!(named[0].1.as_deref().unwrap().contains(&ours));
        let online = crate::environment_of("jvm.online");
        assert!(!online[0].1.as_deref().unwrap_or_default().contains(&ours));
    }
}
