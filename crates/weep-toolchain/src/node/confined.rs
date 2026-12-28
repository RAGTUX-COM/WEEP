//! A Node.js server kept to its workspace's files (the YAML pack,
//! `docs/yaml.md`): the `node.confined` environment. yaml-language-server
//! reads the schema a file names itself (`# yaml-language-server:
//! $schema=/etc/passwd`, `../../x`, `file:` addresses, a link in the
//! repository that leads out of it) and quotes what it read in its errors
//! and hovers, and it has no setting against it.
//!
//! `NODE_OPTIONS` has Node.js run [`GUARD`] before the server: from then on
//! `fs.promises.readFile`, the one call the server reads such a file with,
//! reads only what is in the folders and files of [`READS`] and in the
//! server's own package (its messages' translations). The path is compared
//! as written first, so a `\\host\share` path is refused before anything
//! touches the network, and then with its links resolved. What Node.js
//! loads as modules goes another way and is not touched.
//!
//! A guard for this server's one door, not a sandbox: it does not hold a
//! hostile program. The script is in the option itself (a `data:` module),
//! so no file is written; a Node.js too old for `--import` (before 18.18)
//! refuses the option and the server does not start.

use base64::Engine;
use std::path::PathBuf;

/// The variable naming what may be read, a JSON list of absolute paths.
pub const READS: &str = "WEEP_READS";

const GUARD: &str = r#"import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
const roots = JSON.parse(process.env.WEEP_READS || "[]");
try {
  const own = path.dirname(path.dirname(fs.realpathSync(process.argv[1])));
  if (fs.existsSync(path.join(own, "package.json"))) roots.push(own);
} catch {}
const flat = p => process.platform === "win32" ? p.toLowerCase() : p;
const under = (p, r) => {
  const a = flat(path.resolve(p)), b = flat(path.resolve(r));
  return a === b || a.startsWith(b.endsWith(path.sep) ? b : b + path.sep);
};
const { readFile, realpath } = fs.promises;
const deny = () => {
  throw Object.assign(new Error("EACCES: outside the workspace"), { code: "EACCES" });
};
fs.promises.readFile = async function (file, ...rest) {
  const name = file instanceof URL && file.protocol === "file:" ? fileURLToPath(file) : file;
  if (typeof name !== "string" || !roots.some(r => under(name, r))) deny();
  const at = await realpath(name);
  const real = await Promise.all(roots.map(r => realpath(r).catch(() => r)));
  if (!real.some(r => under(at, r))) deny();
  return readFile.call(this, at, ...rest);
};
"#;

/// The environment of a Node.js process that reads files with
/// `fs.promises.readFile` in `reads` alone. The user's own `NODE_OPTIONS`
/// stay before it.
pub fn environment(reads: &[PathBuf]) -> Vec<(String, Option<String>)> {
    with(reads, std::env::var("NODE_OPTIONS").ok())
}

fn with(reads: &[PathBuf], options: Option<String>) -> Vec<(String, Option<String>)> {
    let reads: Vec<String> = reads.iter().map(|p| p.display().to_string()).collect();
    let script = base64::engine::general_purpose::STANDARD.encode(GUARD);
    let guard = format!("--import=data:text/javascript;base64,{script}");
    let options = match options.filter(|o| !o.trim().is_empty()) {
        Some(own) => format!("{own} {guard}"),
        None => guard,
    };
    vec![
        ("NODE_OPTIONS".into(), Some(options)),
        (READS.into(), Some(serde_json::json!(reads).to_string())),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_users_options_stay_and_the_folders_are_named() {
        let env = with(&["/w/a b".into()], Some("--max-old-space-size=99".into()));
        let options = env[0].1.as_deref().unwrap();
        assert!(options.starts_with("--max-old-space-size=99 --import=data:"));
        // One word: `NODE_OPTIONS` splits at blanks.
        assert_eq!(options.split(' ').count(), 2);
        assert_eq!(env[1].1.as_deref(), Some(r#"["/w/a b"]"#));
        assert!(with(&[], None)[0]
            .1
            .as_deref()
            .unwrap()
            .starts_with("--import"));
    }

    /// Against the machine's Node.js; passes without one.
    #[cfg(unix)]
    #[test]
    fn node_reads_in_the_folder_alone() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("a workspace");
        std::fs::create_dir(&root).unwrap();
        let secret = dir.path().join("secret");
        std::fs::write(&secret, "secret").unwrap();
        std::fs::write(root.join("in"), "inside").unwrap();
        std::os::unix::fs::symlink(&secret, root.join("link")).unwrap();
        // A folder whose name starts as the workspace's.
        let beside = dir.path().join("a workspace 2");
        std::fs::write(&beside, "secret").unwrap();
        let script = "const fs = require('fs').promises; (async () => { \
            for (const f of process.argv.slice(1)) \
              console.log(await fs.readFile(f, 'utf8').catch(e => e.code)); })()";
        let mut node = std::process::Command::new("node");
        node.args(["-e", script, "--"])
            .args([root.join("in"), root.join("link"), secret, beside])
            .arg(root.join("../secret"));
        for (name, value) in with(&[root], None) {
            node.env(name, value.unwrap());
        }
        let Ok(out) = node.output() else {
            eprintln!("skipped: no node on PATH");
            return;
        };
        let said = String::from_utf8_lossy(&out.stdout);
        assert_eq!(
            said.lines().collect::<Vec<_>>(),
            ["inside", "EACCES", "EACCES", "EACCES", "EACCES"],
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
