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

/// The file no host name is found in: the null device.
const NO_HOSTS: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

/// The option that keeps a JVM off the network.
pub fn offline_option() -> String {
    format!("-Djdk.net.hosts.file={NO_HOSTS}")
}

/// `JAVA_TOOL_OPTIONS` as it is, with or without [`offline_option`]: the
/// user's own options are kept, and an option of ours left there by a
/// WEEP above this one is not said twice (or is taken away).
fn tool_options(current: Option<&str>, offline: bool) -> Option<String> {
    let ours = offline_option();
    let mut options: Vec<&str> = current
        .unwrap_or_default()
        .split_whitespace()
        .filter(|option| *option != ours)
        .collect();
    if offline {
        options.push(&ours);
    }
    (!options.is_empty()).then(|| options.join(" "))
}

/// The variables of a JVM kept off the network: no host name resolves in
/// it or in the JVMs it starts.
pub fn environment() -> Vec<(String, Option<String>)> {
    let current = std::env::var("JAVA_TOOL_OPTIONS").ok();
    vec![(
        "JAVA_TOOL_OPTIONS".into(),
        tool_options(current.as_deref(), true),
    )]
}

/// The variables of a JVM the user let onto the network
/// (`weep.jvm.network`): the user's own options and nothing of ours.
pub fn online_environment() -> Vec<(String, Option<String>)> {
    let current = std::env::var("JAVA_TOOL_OPTIONS").ok();
    vec![(
        "JAVA_TOOL_OPTIONS".into(),
        tool_options(current.as_deref(), false),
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
        assert_eq!(tool_options(None, true), Some(ours.clone()));
        assert_eq!(
            tool_options(Some("-Xmx2g"), true),
            Some(format!("-Xmx2g {ours}"))
        );
        assert_eq!(
            tool_options(Some(&format!("{ours} -Xmx2g")), true),
            Some(format!("-Xmx2g {ours}"))
        );
        // Let onto the network: ours is gone, the user's stay.
        assert_eq!(tool_options(Some(&ours), false), None);
        assert_eq!(
            tool_options(Some(&format!("-Xmx2g {ours}")), false),
            Some("-Xmx2g".into())
        );
        let named = crate::environment_of("jvm");
        assert_eq!(named.len(), 1);
        assert_eq!(named[0].0, "JAVA_TOOL_OPTIONS");
        assert!(named[0].1.as_deref().unwrap().contains(&ours));
        let online = crate::environment_of("jvm.online");
        assert!(!online[0].1.as_deref().unwrap_or_default().contains(&ours));
    }
}
