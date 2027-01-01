//! Git's pull settings affect the merge/rebase decision, not a standalone
//! merge or rebase. Read them together with the branch configuration.

use anyhow::{bail, ensure, Context, Result};

#[derive(PartialEq, Eq, Debug)]
pub(super) struct Policy {
    rebase: Option<Rebase>,
    ff: Option<&'static str>,
    squash: bool,
    autostash: Option<bool>,
}

#[derive(PartialEq, Eq, Debug)]
enum Rebase {
    Off,
    On,
    Merges,
}

fn boolean(value: &str) -> Result<bool> {
    match value.to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => Ok(true),
        "" | "false" | "no" | "off" | "0" => Ok(false),
        _ => bail!("Invalid Git boolean '{value}'"),
    }
}

pub(super) fn read<'a>(config: &'a str, branch: &str) -> Result<(&'a str, &'a str, Policy)> {
    let own = format!("branch.{branch}.");
    let mut remote = None;
    let mut upstream = None;
    let mut branch_rebase = None;
    let mut pull_rebase = None;
    let mut ff = None;
    let mut squash = false;
    let mut autostash = None;
    let mut rebase_stash = None;
    let mut merge_stash = None;
    let mut recurse = false;
    for field in config.split_terminator('\0') {
        let (key, value) = field.split_once('\n').unwrap_or((field, "true"));
        if let Some(local) = key.strip_prefix(&own) {
            match local {
                "remote" => remote = Some(value),
                "merge" => {
                    ensure!(upstream.is_none(), "Use Git to pull multiple upstreams");
                    upstream = Some(value);
                }
                "rebase" => branch_rebase = Some(value),
                _ => {}
            }
            continue;
        }
        match key {
            "pull.rebase" => pull_rebase = Some(value),
            "pull.ff" => {
                ff = Some(match value {
                    "only" => "--ff-only",
                    _ if boolean(value)? => "--ff",
                    _ => "--no-ff",
                })
            }
            "pull.squash" => squash = boolean(value)?,
            "pull.autostash" => autostash = Some(boolean(value)?),
            "rebase.autostash" => rebase_stash = Some(boolean(value)?),
            "merge.autostash" => merge_stash = Some(boolean(value)?),
            "submodule.recurse" => recurse = boolean(value)?,
            _ => {}
        }
    }
    let upstream =
        upstream.with_context(|| format!("Set an upstream for '{branch}' before pulling."))?;
    let remote = remote.unwrap_or("origin");
    ensure!(
        !remote.is_empty() && !remote.contains(['\n', '\r']),
        "Invalid remote name"
    );
    ensure!(!recurse, "Use Git to pull recursively with submodules.");
    let rebase = match branch_rebase.or(pull_rebase) {
        None => None,
        Some("merges" | "m") => Some(Rebase::Merges),
        Some("interactive" | "i") => bail!("Run the interactive rebase in a terminal."),
        Some(v) if boolean(v)? => Some(Rebase::On),
        _ => Some(Rebase::Off),
    };
    if matches!(rebase, Some(Rebase::On | Rebase::Merges)) {
        ensure!(!squash, "Cannot combine pull.squash with pull.rebase");
        autostash = autostash.or(rebase_stash);
    } else {
        autostash = autostash.or(merge_stash);
    }
    Ok((
        remote,
        upstream,
        Policy {
            rebase,
            ff,
            squash,
            autostash,
        },
    ))
}

impl Policy {
    pub(super) fn command(&self, diverged: bool) -> Result<Vec<&str>> {
        let ff_only = self.ff == Some("--ff-only")
            || (self.ff.is_none() && self.rebase.is_none() && !self.squash);
        ensure!(
            !diverged || !ff_only,
            "Cannot fast-forward. Choose merge or rebase in Git first."
        );
        let rebase = matches!(self.rebase, Some(Rebase::On | Rebase::Merges));
        let mut args = if diverged && rebase {
            let mut args = vec!["rebase"];
            if self.rebase == Some(Rebase::Merges) {
                args.push("--rebase-merges");
            }
            args
        } else {
            let mut args = vec!["merge", "--no-edit", "--no-overwrite-ignore"];
            if rebase || ff_only {
                args.push("--ff-only");
            } else if let Some(flag) = self.ff {
                args.push(flag);
            }
            if self.squash {
                args.push("--squash");
            }
            args
        };
        // Pin the effective choice, including the default. A fast-forward
        // uses merge even when the pull policy is rebase.
        args.push(if self.autostash.unwrap_or(false) {
            "--autostash"
        } else {
            "--no-autostash"
        });
        Ok(args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn policy(settings: &str) -> Policy {
        read(
            &format!("branch.main.merge\nrefs/heads/main\0{settings}"),
            "main",
        )
        .unwrap()
        .2
    }

    #[test]
    fn fast_forward_is_the_default_and_only_takes_precedence_over_rebase() {
        assert!(policy("").command(true).is_err());
        assert!(policy("pull.ff\nonly\0pull.rebase\ntrue")
            .command(true)
            .is_err());
        assert!(policy("pull.ff\nfalse")
            .command(false)
            .unwrap()
            .contains(&"--no-ff"));
        let p=policy("branch.main.rebase\nmerges\0pull.rebase\nfalse\0rebase.autostash\ntrue\0pull.autostash\nfalse");
        assert_eq!(
            p.command(true).unwrap(),
            ["rebase", "--rebase-merges", "--no-autostash"]
        );
        assert!(p.command(false).unwrap().contains(&"--ff-only"));
    }

    #[test]
    fn matching_a_branch_is_case_sensitive_and_not_a_prefix() {
        let p =
            policy("pull.rebase\nfalse\0branch.Main.rebase\ntrue\0branch.main.pull.rebase\ntrue");
        assert_eq!(
            p.command(true).unwrap(),
            [
                "merge",
                "--no-edit",
                "--no-overwrite-ignore",
                "--no-autostash"
            ]
        );
    }
}
