//! A server reached through an SSH tunnel: the system's OpenSSH client run
//! as `ssh -N -L 127.0.0.1:<local>:<host>:<port> <ssh host>`, one a session,
//! ended with it.
//!
//! The system's `ssh` rather than an SSH library: it costs no crate, and it
//! is the user's own client, with their `~/.ssh/config` (aliases,
//! `ProxyJump`, `IdentityFile`, certificates), their agent (OpenSSH's,
//! 1Password's, gpg-agent's, Windows' own service), their known hosts in
//! every form OpenSSH writes them (hashed, `@cert-authority`), FIDO keys and
//! what OpenSSH learns next; it is on macOS and Windows 10 and 11 as it is
//! on Linux. A Rust client would be some thirty crates of cryptography and
//! would know none of the user's configuration.
//!
//! - **Host keys** are OpenSSH's to check: the tunnel runs with
//!   `StrictHostKeyChecking=yes`, so an unknown or changed host is refused,
//!   never trusted silently. An unknown one ends the connect with
//!   [`ErrorKind::HostUnknown`] and the key's fingerprint as the client saw
//!   it; the user is asked, and [`trust`] adds that key (read again with
//!   `ssh-keyscan` and compared with the fingerprint shown) to the user's
//!   known hosts file, as `ssh` itself does on "yes". A changed key is
//!   refused with the words to remove the old one.
//! - **Secrets**: a key's passphrase or the user's password is asked of
//!   WEEP's own executable as `SSH_ASKPASS` ([`askpass_main`]), which hands
//!   over the secret the session was given (from the keyring, in the
//!   environment of the `ssh` child alone) and otherwise says what was asked:
//!   the connect then ends with [`ErrorKind::SshSecret`], and the app asks
//!   the user. A yes-or-no question is answered no.
//! - **Readiness**: the tunnel is up when `ssh -v` says its forwarding
//!   listens (or it enters its session); a free local port is picked where
//!   `localPort` is unset. A tunnel that ends is a connection lost
//!   ([`Tunnel::lost`]), and `ServerAliveInterval` ends a tunnel whose
//!   network is gone.

use crate::connections::{Ssh, SshAuth};
use crate::value::{Error, ErrorKind};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Set in the environment of the `ssh` child: the executable it runs as
/// `SSH_ASKPASS` is to answer as WEEP's askpass ([`askpass_main`]).
pub const ASKPASS: &str = "WEEP_ASKPASS";
/// The secret the askpass hands over, where the session has one.
const SECRET: &str = "WEEP_SSH_SECRET";
/// How the askpass says on its standard error (`ssh`'s, which the tunnel
/// reads) what it was asked.
const ASKED: &str = "weep-askpass: ";

/// How long a tunnel may take to come up: `ssh`'s own connect gives up
/// after `ConnectTimeout` (10 s), a slow login takes the rest.
const UP_TIMEOUT: Duration = Duration::from_secs(30);

static PROGRAM: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();
static SSH: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();

/// The OpenSSH client to run; unset, `ssh` on `PATH`. The tests set a
/// wrapper that names a scratch configuration (`-F`), as OpenSSH reads the
/// user's files from the account's home, whatever `HOME` says.
pub fn set_program(program: PathBuf) {
    if let Ok(mut slot) = SSH.get_or_init(Default::default).lock() {
        *slot = Some(program);
    }
}

fn ssh_program() -> PathBuf {
    SSH.get_or_init(Default::default)
        .lock()
        .ok()
        .and_then(|slot| slot.clone())
        .unwrap_or_else(|| PathBuf::from("ssh"))
}

/// A program of the same OpenSSH as the `ssh` WEEP runs (`ssh-keyscan`):
/// beside it where it names a folder holding one, else by its name. On
/// Windows also beside the `ssh.exe` `PATH` gives: a machine may have
/// several OpenSSH installs (Windows' own, a newer Win32-OpenSSH, Git's),
/// and the 9.5 `ssh-keyscan.exe` of Windows' own refuses a 10.0 server's
/// key exchange.
fn companion(name: &str) -> PathBuf {
    let ssh = ssh_program();
    // Only Windows adds to the list, below.
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut folders: Vec<PathBuf> = ssh
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .into_iter()
        .collect();
    #[cfg(windows)]
    if folders.is_empty() {
        folders.extend(on_path(&ssh).and_then(|file| file.parent().map(Path::to_path_buf)));
    }
    for folder in folders {
        for file in [folder.join(name), folder.join(format!("{name}.exe"))] {
            if file.is_file() {
                return file;
            }
        }
    }
    PathBuf::from(name)
}

/// The file `PATH` gives for a bare program name, `.exe` added.
#[cfg(windows)]
fn on_path(program: &Path) -> Option<PathBuf> {
    let name = program.file_name()?;
    let mut exe = name.to_os_string();
    exe.push(".exe");
    std::env::split_paths(&std::env::var_os("PATH")?)
        .flat_map(|folder| [folder.join(&exe), folder.join(name)])
        .find(|file| file.is_file())
}

/// A child that is no window's: on Windows `CREATE_NO_WINDOW`, so a console
/// program started from WEEP (a windowed program) flashes no console up.
fn no_window(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The program `ssh` runs to ask for a passphrase or a password: WEEP's own
/// executable unless set (the tests set a script).
pub fn set_askpass(program: PathBuf) {
    if let Ok(mut slot) = PROGRAM.get_or_init(Default::default).lock() {
        *slot = Some(program);
    }
}

fn askpass_program() -> Option<PathBuf> {
    let set = PROGRAM
        .get_or_init(Default::default)
        .lock()
        .ok()
        .and_then(|slot| slot.clone());
    set.or_else(|| std::env::current_exe().ok())
}

/// Whether a prompt of `ssh`'s is a yes-or-no question (a host to trust),
/// not a secret.
fn is_question(prompt: &str) -> bool {
    let lower = prompt.to_lowercase();
    lower.contains("(yes/no") || lower.contains("continue connecting")
}

/// What the askpass prints for `prompt` and its exit code: the secret, or
/// nothing and 1 where there is none (`ssh` then takes the question as
/// unanswered); `no` to a question.
pub fn answer(prompt: &str, secret: Option<&str>) -> (Option<String>, i32) {
    if is_question(prompt) {
        return (Some("no".to_string()), 0);
    }
    match secret {
        Some(secret) => (Some(secret.to_string()), 0),
        None => (None, 1),
    }
}

/// WEEP's executable as `ssh`'s askpass: where the environment says so, it
/// answers the prompt in its first argument and returns the exit code; the
/// caller's `main` exits with it before anything else. `None` otherwise.
pub fn askpass_main() -> Option<i32> {
    if std::env::var_os(ASKPASS).is_none_or(|value| value != "1") {
        return None;
    }
    let prompt = std::env::args().nth(1).unwrap_or_default();
    let secret = std::env::var(SECRET).ok();
    eprintln!("{ASKED}{}", one_line(&prompt));
    let (out, code) = answer(&prompt, secret.as_deref());
    if let Some(out) = out {
        println!("{out}");
    }
    Some(code)
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `host` as `-L`'s forward target: an IPv6 address in brackets.
fn forward_host(host: &str) -> String {
    let host = host.trim_matches(['[', ']']);
    if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_string()
    }
}

/// A port free on the loopback now.
fn free_port() -> Result<u16, Error> {
    std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .map(|address| address.port())
        .map_err(|e| Error::new(format!("no local port for the SSH tunnel: {e}")))
}

/// The options that say where and as whom: `-p`, `-l`, the key.
fn where_args(ssh: &Ssh) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(port) = ssh.port {
        args.extend(["-p".to_string(), port.to_string()]);
    }
    if let Some(user) = ssh.user.as_deref().filter(|user| !user.is_empty()) {
        args.extend(["-l".to_string(), user.to_string()]);
    }
    match ssh.auth {
        SshAuth::Agent => {}
        SshAuth::Key => {
            if let Some(key) = ssh.key.as_deref().filter(|key| !key.is_empty()) {
                args.extend([
                    "-i".to_string(),
                    key.to_string(),
                    "-o".to_string(),
                    "IdentitiesOnly=yes".to_string(),
                ]);
            }
        }
        SshAuth::Password => args.extend([
            "-o".to_string(),
            "PreferredAuthentications=keyboard-interactive,password".to_string(),
            "-o".to_string(),
            "PubkeyAuthentication=no".to_string(),
        ]),
    }
    args
}

/// The `ssh` command for a tunnel from `local` to `to` through `ssh`.
fn command(ssh: &Ssh, local: u16, to: (&str, u16), secret: Option<&str>) -> Command {
    let mut command = Command::new(ssh_program());
    command
        .args(["-N", "-T", "-v"])
        .args([
            "-L",
            &format!("127.0.0.1:{local}:{}:{}", forward_host(to.0), to.1),
        ])
        .args([
            "-o",
            "ExitOnForwardFailure=yes",
            "-o",
            "StrictHostKeyChecking=yes",
            "-o",
            "ServerAliveInterval=15",
            "-o",
            "ServerAliveCountMax=3",
            "-o",
            "ConnectTimeout=10",
            "-o",
            "NumberOfPasswordPrompts=1",
            "-o",
            "PermitLocalCommand=no",
            // The tunnel is this process's own, not a master's.
            "-o",
            "ControlPath=none",
        ])
        .args(where_args(ssh))
        .arg("--")
        .arg(&ssh.host)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .env("SSH_ASKPASS_REQUIRE", "force")
        .env(ASKPASS, "1")
        .env_remove(SECRET);
    if let Some(program) = askpass_program() {
        command.env("SSH_ASKPASS", program);
    }
    if let Some(secret) = secret {
        command.env(SECRET, secret);
    }
    #[cfg(unix)]
    {
        // Out of the terminal's process group: a Ctrl+C there is not the
        // tunnel's.
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    no_window(&mut command);
    command
}

/// What `ssh` has said on its standard error.
#[derive(Default)]
struct Said {
    lines: Vec<String>,
    up: bool,
    ended: bool,
}

/// Whether a line of `ssh -v` says the tunnel is up.
fn says_up(line: &str) -> bool {
    line.contains("forwarding listening on") || line.contains("Entering interactive session")
}

/// A line that is not `-v`'s chatter.
fn is_words(line: &str) -> bool {
    !(line.starts_with("debug")
        || line.starts_with(ASKED)
        || line.starts_with("OpenSSH_")
        || line.starts_with("Authenticated to")
        || line.starts_with("Transferred:")
        || line.starts_with("Bytes per second")
        || line.trim().is_empty())
}

/// An open tunnel: `ssh` running, its local end at `127.0.0.1:port`.
pub struct Tunnel {
    child: Child,
    pub port: u16,
    /// The SSH host, as the connection names it.
    pub host: String,
    said: Arc<Mutex<Said>>,
    reader: Option<std::thread::JoinHandle<()>>,
    /// Windows: the Job Object `ssh` runs in, which ends it (and an askpass
    /// it started) when the tunnel is dropped and when WEEP ends however it
    /// ends.
    #[cfg(windows)]
    job: Option<weep_toolchain::job::Job>,
    /// Unix: the same for a WEEP that is killed ([`watchdog`]).
    #[cfg(unix)]
    watchdog: Option<Child>,
}

/// A shell that waits on a pipe only WEEP holds, and kills `ssh`'s process
/// group once WEEP is gone, killed or crashed: no destructor runs then
/// (weep-dap's debug adapters have the same).
#[cfg(unix)]
fn watchdog(group: u32) -> Option<Child> {
    use std::os::unix::process::CommandExt;
    Command::new("/bin/sh")
        .args([
            "-c",
            "while read -r _; do :; done; kill -KILL \"-$0\" 2>/dev/null",
            &group.to_string(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .ok()
}

/// Starts the tunnel's `ssh`: on Windows inside a Job Object of its own.
#[cfg(windows)]
fn spawn(command: &mut Command) -> std::io::Result<(Child, Option<weep_toolchain::job::Job>)> {
    weep_toolchain::job::Job::spawn(command, CREATE_NO_WINDOW)
}

#[cfg(not(windows))]
fn spawn(command: &mut Command) -> std::io::Result<(Child, ())> {
    command.spawn().map(|child| (child, ()))
}

impl Tunnel {
    /// Starts `ssh` and waits until its forwarding listens. `secret` is the
    /// passphrase or password to hand over where `ssh` asks for one.
    pub fn open(ssh: &Ssh, to: (&str, u16), secret: Option<&str>) -> Result<Tunnel, Error> {
        if ssh.host.trim().is_empty() {
            return Err(Error::new("the SSH tunnel names no host (`ssh.host`)"));
        }
        if ssh.auth == SshAuth::Key && ssh.key.as_deref().is_none_or(str::is_empty) {
            return Err(Error::new(
                "the SSH tunnel's key is to be named (`ssh.key`), or choose the agent",
            ));
        }
        // A port of WEEP's choosing may be taken between its pick and
        // `ssh`'s bind: once more with another.
        let tries = if ssh.local_port.is_some() { 1 } else { 2 };
        let mut last = None;
        for _ in 0..tries {
            let port = match ssh.local_port {
                Some(port) => port,
                None => free_port()?,
            };
            match Tunnel::start(ssh, port, to, secret) {
                Ok(tunnel) => return Ok(tunnel),
                Err((e, taken)) => {
                    last = Some(e);
                    if !taken {
                        break;
                    }
                }
            }
        }
        Err(last.unwrap_or_else(|| Error::new("the SSH tunnel did not open")))
    }

    /// One try; the error says whether the local port was taken.
    fn start(
        ssh: &Ssh,
        port: u16,
        to: (&str, u16),
        secret: Option<&str>,
    ) -> Result<Tunnel, (Error, bool)> {
        #[cfg_attr(not(windows), allow(unused_variables))]
        let (mut child, job) = spawn(&mut command(ssh, port, to, secret)).map_err(|e| {
            let words = if e.kind() == std::io::ErrorKind::NotFound {
                "no `ssh` was found on PATH: WEEP's SSH tunnels run the system's OpenSSH client \
                 (on Windows, the optional feature \"OpenSSH Client\")"
                    .to_string()
            } else {
                format!("`ssh` could not be started: {e}")
            };
            (Error::new(words), false)
        })?;
        let said = Arc::new(Mutex::new(Said::default()));
        let stderr = child.stderr.take();
        let shared = said.clone();
        let reader = std::thread::spawn(move || {
            if let Some(stderr) = stderr {
                for line in BufReader::new(stderr).lines() {
                    let Ok(line) = line else { break };
                    let Ok(mut said) = shared.lock() else { break };
                    if says_up(&line) {
                        said.up = true;
                    }
                    said.lines.push(line);
                    // Once up, only the last words are worth keeping.
                    if said.up && said.lines.len() > 400 {
                        said.lines.drain(..200);
                    }
                }
            }
            if let Ok(mut said) = shared.lock() {
                said.ended = true;
            }
        });
        #[cfg(unix)]
        let watchdog = watchdog(child.id());
        let mut tunnel = Tunnel {
            child,
            port,
            host: ssh.host.clone(),
            said,
            reader: Some(reader),
            #[cfg(windows)]
            job,
            #[cfg(unix)]
            watchdog,
        };
        let started = Instant::now();
        loop {
            if tunnel.said.lock().is_ok_and(|said| said.up) {
                return Ok(tunnel);
            }
            if let Ok(Some(_)) = tunnel.child.try_wait() {
                if let Some(reader) = tunnel.reader.take() {
                    let _ = reader.join();
                }
                let lines = tunnel
                    .said
                    .lock()
                    .map(|said| said.lines.clone())
                    .unwrap_or_default();
                return Err(failure(&lines, ssh, port, secret.is_some()));
            }
            if started.elapsed() > UP_TIMEOUT {
                return Err((
                    Error::new(format!(
                        "the SSH tunnel through `{}` did not open in {} s",
                        ssh.host,
                        UP_TIMEOUT.as_secs()
                    )),
                    false,
                ));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Whether `ssh` has ended, with its last words: the connection through
    /// it is then lost.
    pub fn lost(&mut self) -> Option<Error> {
        match self.child.try_wait() {
            Ok(None) => None,
            _ => {
                let last =
                    self.said.lock().ok().and_then(|said| {
                        said.lines.iter().rev().find(|line| is_words(line)).cloned()
                    });
                Some(Error::new(match last {
                    Some(line) => format!("the SSH tunnel through `{}` ended: {line}", self.host),
                    None => format!("the SSH tunnel through `{}` ended", self.host),
                }))
            }
        }
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        #[cfg(windows)]
        if let Some(job) = &self.job {
            job.kill();
        }
        #[cfg(unix)]
        if let Some(mut watchdog) = self.watchdog.take() {
            // First, so it does not fire on a group id used again.
            let _ = watchdog.kill();
            let _ = watchdog.wait();
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

/// The key `ssh -v` saw: its type and fingerprint (`ssh-ed25519
/// SHA256:...`).
fn seen_key(lines: &[String]) -> Option<String> {
    lines.iter().find_map(|line| {
        let rest = line.split_once("Server host key: ")?.1;
        Some(rest.trim().to_string())
    })
}

/// Why `ssh` ended before its tunnel was up, and whether the local port
/// was taken.
fn failure(lines: &[String], ssh: &Ssh, port: u16, secret_given: bool) -> (Error, bool) {
    let has = |words: &str| lines.iter().any(|line| line.contains(words));
    let host = &ssh.host;
    if has("Address already in use") || has("cannot listen to port") {
        return (
            Error::new(format!(
                "the SSH tunnel's local port {port} is taken: choose another (`ssh.localPort`) \
                 or leave it unset"
            )),
            true,
        );
    }
    if has("REMOTE HOST IDENTIFICATION HAS CHANGED") || has("Host key for") && has("has changed") {
        return (
            Error::new(format!(
                "the SSH host `{host}` shows another key than the one in your known hosts: \
                 someone may be in between, or the host was rebuilt. If you know it was, remove \
                 the old key (`ssh-keygen -R {host}`) and connect again"
            )),
            false,
        );
    }
    if has("Host key verification failed") {
        if let Some(seen) = seen_key(lines) {
            let (kind, fingerprint) = seen.split_once(' ').unwrap_or(("", &seen));
            return (
                Error {
                    message: format!(
                        "the SSH host `{host}` is not in your known hosts. Its {} key's \
                         fingerprint is {fingerprint}",
                        key_name(kind)
                    ),
                    code: Some(seen.clone()),
                    kind: ErrorKind::HostUnknown,
                    ..Error::default()
                },
                false,
            );
        }
        return (
            Error::new(format!(
                "the SSH host `{host}` is not in your known hosts, and its key was not seen: \
                 connect once with `ssh {host}` in a terminal"
            )),
            false,
        );
    }
    let asked: Vec<&str> = lines
        .iter()
        .filter_map(|line| line.strip_prefix(ASKED))
        .filter(|prompt| !is_question(prompt))
        .collect();
    if let Some(prompt) = asked.last() {
        let prompt = prompt.trim().trim_end_matches(':').trim();
        return (
            Error {
                message: if secret_given {
                    format!("SSH did not take it: {prompt}")
                } else {
                    format!("SSH asks: {prompt}")
                },
                kind: ErrorKind::SshSecret,
                ..Error::default()
            },
            false,
        );
    }
    if has("Permission denied") {
        let how = match ssh.auth {
            SshAuth::Agent => "no key of the agent or of your SSH configuration was taken",
            SshAuth::Key => "the key was not taken",
            SshAuth::Password => "the password was not taken",
        };
        let line = lines
            .iter()
            .find(|line| line.contains("Permission denied"))
            .cloned()
            .unwrap_or_default();
        return (
            Error::new(format!("SSH to `{host}`: {how} ({line})")),
            false,
        );
    }
    let last = lines.iter().rev().find(|line| is_words(line));
    (
        Error::new(match last {
            Some(line) => format!("SSH to `{host}`: {line}"),
            None => format!("SSH to `{host}` ended before its tunnel was up"),
        }),
        false,
    )
}

/// A key type as a user reads it (`ssh-ed25519` is ED25519).
fn key_name(kind: &str) -> String {
    let kind = kind
        .strip_prefix("ssh-")
        .or_else(|| kind.strip_prefix("ecdsa-sha2-").map(|_| "ecdsa"))
        .or_else(|| kind.strip_prefix("rsa-sha2-").map(|_| "rsa"))
        .unwrap_or(kind);
    kind.to_uppercase()
}

/// `ssh-keyscan`'s word for a key type.
fn scan_type(kind: &str) -> &str {
    match kind {
        "ssh-ed25519" => "ed25519",
        "ssh-rsa" | "rsa-sha2-256" | "rsa-sha2-512" => "rsa",
        _ if kind.starts_with("ecdsa-sha2-") => "ecdsa",
        _ => kind,
    }
}

/// OpenSSH's SHA-256 fingerprint of a key's base64 blob.
pub fn fingerprint(blob: &str) -> Option<String> {
    use sha2::Digest;
    let bytes = base64_decode(blob)?;
    let hash = sha2::Sha256::digest(&bytes);
    Some(format!("SHA256:{}", base64_encode(&hash)))
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut bits = 0u32;
    let mut count = 0;
    for byte in text.trim().bytes().filter(|byte| *byte != b'=') {
        let value = ALPHABET.iter().position(|c| *c == byte)? as u32;
        bits = bits << 6 | value;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    Some(out)
}

/// Without padding, as OpenSSH writes a fingerprint.
fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let word = chunk.iter().enumerate().fold(0u32, |word, (at, byte)| {
            word | (*byte as u32) << (16 - 8 * at)
        });
        for at in 0..=chunk.len() {
            out.push(ALPHABET[(word >> (18 - 6 * at) & 63) as usize] as char);
        }
    }
    out
}

/// What `ssh -G` resolves for the tunnel's host: the user's configuration
/// applied (`hostname`, `port`, `hostkeyalias`, `userknownhostsfile`).
fn resolved(ssh: &Ssh) -> Result<std::collections::HashMap<String, String>, Error> {
    let output = no_window(&mut Command::new(ssh_program()))
        .arg("-G")
        .args(where_args(ssh))
        .arg("--")
        .arg(&ssh.host)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| Error::new(format!("`ssh -G` could not be run: {e}")))?;
    if !output.status.success() {
        return Err(Error::new(format!(
            "`ssh -G {}`: {}",
            ssh.host,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    let mut out = std::collections::HashMap::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        if let Some((key, value)) = line.split_once(' ') {
            out.entry(key.to_string())
                .or_insert_with(|| value.trim().to_string());
        }
    }
    Ok(out)
}

/// The home `ssh` takes `~` for. Win32-OpenSSH's is the user's profile
/// whatever `HOME` says (Git's shells set one of their own).
fn home() -> Option<PathBuf> {
    #[cfg(windows)]
    let order = ["USERPROFILE", "HOME"];
    #[cfg(not(windows))]
    let order = ["HOME", "USERPROFILE"];
    order
        .into_iter()
        .find_map(std::env::var_os)
        .map(PathBuf::from)
}

/// The first file of `ssh -G`'s `userknownhostsfile` line. Its files are
/// separated by spaces, unquoted; on Windows a profile's folder may hold
/// one (`C:\Users\Ann Lee/.ssh/known_hosts`), so a word there starts the
/// next file only when it starts a path (`C:`, `\`, `/`, `~`, `%d`).
fn first_file(value: &str) -> Option<String> {
    #[cfg(windows)]
    {
        let starts_path = |word: &str| {
            let bytes = word.as_bytes();
            word.starts_with(['\\', '/', '~'])
                || word.starts_with("%d")
                || bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
        };
        let mut words = value.split_whitespace();
        let mut first = words.next()?.to_string();
        for word in words.take_while(|word| !starts_path(word)) {
            first.push(' ');
            first.push_str(word);
        }
        Some(first)
    }
    #[cfg(not(windows))]
    value.split_whitespace().next().map(str::to_string)
}

/// The first of `UserKnownHostsFile`'s files, `~` and `%d` as the home.
fn known_hosts_file(value: Option<&str>) -> Option<PathBuf> {
    let first = value
        .and_then(first_file)
        .unwrap_or_else(|| "~/.ssh/known_hosts".to_string());
    let home = home()?;
    let text = first.replace("%d", &home.to_string_lossy());
    Some(match text.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => PathBuf::from(text),
    })
}

/// The user said yes to the host's key `seen` (an [`ErrorKind::HostUnknown`]
/// error's code: `ssh-ed25519 SHA256:...`): the key is read again from the
/// host with `ssh-keyscan`, and added to the user's known hosts file where
/// its fingerprint is the one shown, as `ssh` adds it on "yes". Anything
/// else is refused.
pub fn trust(ssh: &Ssh, seen: &str) -> Result<PathBuf, Error> {
    let (kind, shown) = seen
        .split_once(' ')
        .ok_or_else(|| Error::new("no host key to trust"))?;
    let config = resolved(ssh)?;
    let name = config
        .get("hostkeyalias")
        .filter(|alias| alias.as_str() != "none")
        .or_else(|| config.get("hostname"))
        .cloned()
        .unwrap_or_else(|| ssh.host.clone());
    let port: u16 = config
        .get("port")
        .and_then(|port| port.parse().ok())
        .unwrap_or(22);
    let real = config.get("hostname").cloned().unwrap_or(name.clone());
    let output = no_window(&mut Command::new(companion("ssh-keyscan")))
        .args(["-T", "10", "-p", &port.to_string(), "-t", scan_type(kind)])
        .arg("--")
        .arg(&real)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| Error::new(format!("`ssh-keyscan` could not be run: {e}")))?;
    let scanned = String::from_utf8_lossy(&output.stdout);
    // What it said where it read no key (an unsupported key exchange, say),
    // its `#` banner lines left out.
    let why = String::from_utf8_lossy(&output.stderr)
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| format!(" ({line})"))
        .unwrap_or_default();
    let found = scanned.lines().find_map(|line| {
        let mut fields = line.split_whitespace();
        let (_, kind, blob) = (fields.next()?, fields.next()?, fields.next()?);
        (fingerprint(blob)?.as_str() == shown).then(|| (kind.to_string(), blob.to_string()))
    });
    let Some((kind, blob)) = found else {
        return Err(Error::new(if scanned.trim().is_empty() {
            format!(
                "`ssh-keyscan` could not reach `{real}`{why} (behind a ProxyJump, say): add its \
                 key by connecting once with `ssh {}` in a terminal",
                ssh.host
            )
        } else {
            format!(
                "the key `{real}` shows now is not the one shown before ({shown}): it was not \
                 trusted"
            )
        }));
    };
    let entry = if port == 22 {
        name
    } else {
        format!("[{name}]:{port}")
    };
    let file = known_hosts_file(config.get("userknownhostsfile").map(String::as_str))
        .ok_or_else(|| Error::new("no home folder for the known hosts file"))?;
    append_known_host(&file, &format!("{entry} {kind} {blob}"))?;
    Ok(file)
}

fn append_known_host(file: &Path, line: &str) -> Result<(), Error> {
    use std::io::Write;
    let fail = |e: std::io::Error| Error::new(format!("`{}`: {e}", file.display()));
    if let Some(folder) = file.parent() {
        if !folder.exists() {
            std::fs::create_dir_all(folder).map_err(fail)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700));
            }
        }
    }
    let before = std::fs::read(file).unwrap_or_default();
    let mut out = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
        .map_err(fail)?;
    if !before.is_empty() && !before.ends_with(b"\n") {
        writeln!(out).map_err(fail)?;
    }
    writeln!(out, "{line}").map_err(fail)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tunnel(auth: SshAuth) -> Ssh {
        Ssh {
            host: "bastion".to_string(),
            port: Some(2222),
            user: Some("ann".to_string()),
            auth,
            key: Some("/k/id".to_string()),
            ..Ssh::default()
        }
    }

    #[test]
    fn the_askpass_hands_over_the_secret_and_answers_no_to_a_question() {
        assert_eq!(
            answer("Enter passphrase for key '/k/id': ", Some("pw")),
            (Some("pw".to_string()), 0)
        );
        assert_eq!(answer("ann@bastion's password: ", None), (None, 1));
        assert_eq!(
            answer(
                "Are you sure you want to continue connecting (yes/no/[fingerprint])? ",
                Some("pw")
            ),
            (Some("no".to_string()), 0)
        );
    }

    #[test]
    fn the_command_names_the_forward_the_user_and_the_key() {
        let command = command(&tunnel(SshAuth::Key), 15432, ("::1", 5432), None);
        let args: Vec<String> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        let joined = args.join(" ");
        assert!(joined.contains("-L 127.0.0.1:15432:[::1]:5432"), "{joined}");
        assert!(joined.contains("StrictHostKeyChecking=yes"), "{joined}");
        assert!(
            joined.contains("-p 2222 -l ann -i /k/id -o IdentitiesOnly=yes"),
            "{joined}"
        );
        assert!(joined.ends_with("-- bastion"), "{joined}");
        let password = command_args(&tunnel(SshAuth::Password));
        assert!(password.contains("PubkeyAuthentication=no") && !password.contains("-i "));
        let agent = command_args(&tunnel(SshAuth::Agent));
        assert!(
            !agent.contains("-i ") && !agent.contains("Pubkey"),
            "{agent}"
        );
    }

    fn command_args(ssh: &Ssh) -> String {
        command(ssh, 1, ("db", 5432), None)
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn ssh_s_words_are_read_into_the_errors_the_app_acts_on() {
        let lines = |text: &str| text.lines().map(str::to_string).collect::<Vec<_>>();
        let ssh = tunnel(SshAuth::Agent);
        let unknown = lines(
            "debug1: Server host key: ssh-ed25519 SHA256:abcDEF\n\
             No ED25519 host key is known for [127.0.0.1]:2222 and you have requested strict checking.\n\
             Host key verification failed.",
        );
        let (e, _) = failure(&unknown, &ssh, 1, false);
        assert_eq!(e.kind, ErrorKind::HostUnknown);
        assert_eq!(e.code.as_deref(), Some("ssh-ed25519 SHA256:abcDEF"));
        assert!(
            e.message
                .contains("ED25519 key's fingerprint is SHA256:abcDEF"),
            "{e}"
        );
        let changed = lines(
            "@    WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!     @\nHost key verification failed.",
        );
        let (e, _) = failure(&changed, &ssh, 1, false);
        assert_eq!(e.kind, ErrorKind::Other);
        assert!(e.message.contains("ssh-keygen -R bastion"), "{e}");
        let asked = lines(
            "weep-askpass: Enter passphrase for key '/k/id':\nann@bastion: Permission denied (publickey).",
        );
        let (e, _) = failure(&asked, &ssh, 1, false);
        assert_eq!(e.kind, ErrorKind::SshSecret);
        assert_eq!(e.message, "SSH asks: Enter passphrase for key '/k/id'");
        let (e, _) = failure(&asked, &ssh, 1, true);
        assert!(e.message.starts_with("SSH did not take it"), "{e}");
        let (e, taken) = failure(
            &lines("bind [127.0.0.1]:15432: Address already in use"),
            &ssh,
            15432,
            false,
        );
        assert!(taken && e.message.contains("15432"), "{e}");
        let (e, _) = failure(
            &lines("debug1: x\nssh: Could not resolve hostname nowhere: Name or service not known"),
            &ssh,
            1,
            false,
        );
        assert_eq!(
            e.message,
            "SSH to `bastion`: ssh: Could not resolve hostname nowhere: Name or service not known"
        );
    }

    #[test]
    fn fingerprints_are_openssh_s() {
        // An Ed25519 public key and the fingerprint `ssh-keygen -l` gives
        // it.
        let blob = "AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl";
        assert_eq!(
            fingerprint(blob).as_deref(),
            Some("SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU")
        );
        assert_eq!(base64_encode(b"ab"), "YWI");
        assert_eq!(base64_decode("YWI=").unwrap(), b"ab");
    }

    #[cfg(windows)]
    #[test]
    fn a_known_hosts_file_in_a_profile_with_a_space_is_read_whole() {
        let line = r"C:\Users\Ann Lee/.ssh/known_hosts C:\Users\Ann Lee/.ssh/known_hosts2";
        assert_eq!(
            known_hosts_file(Some(line)),
            Some(PathBuf::from(r"C:\Users\Ann Lee/.ssh/known_hosts"))
        );
        assert_eq!(
            first_file(r"C:\k ~/.ssh/k2 \\share\k3").as_deref(),
            Some(r"C:\k")
        );
        assert_eq!(first_file("").as_deref(), None);
        // `ssh -G` itself names the profile's file (`C:\Users\<name>/.ssh/known_hosts`).
        let home = home().unwrap();
        assert_eq!(
            known_hosts_file(None),
            Some(home.join(".ssh").join("known_hosts"))
        );
    }

    /// Windows: `ssh-keyscan.exe` is the one beside the `ssh.exe` PATH
    /// gives, and both are started with no console window.
    #[cfg(windows)]
    #[test]
    fn ssh_keyscan_is_the_one_beside_ssh() {
        let Some(ssh) = on_path(Path::new("ssh")) else {
            eprintln!("skipped: no ssh.exe on PATH");
            return;
        };
        let scan = companion("ssh-keyscan");
        eprintln!("ssh: {}, ssh-keyscan: {}", ssh.display(), scan.display());
        if ssh.with_file_name("ssh-keyscan.exe").is_file() {
            assert_eq!(scan, ssh.with_file_name("ssh-keyscan.exe"));
        }
        // The `ssh` a tunnel starts by its bare name is the one PATH gives.
        let version = |program: &Path| {
            let output = no_window(&mut Command::new(program))
                .arg("-V")
                .output()
                .unwrap();
            String::from_utf8_lossy(&output.stderr).trim().to_string()
        };
        let started = version(&ssh_program());
        assert!(started.contains("OpenSSH"), "{started}");
        assert_eq!(started, version(&ssh));
        eprintln!("ssh -V: {started}");
    }

    #[test]
    fn a_known_hosts_line_is_appended_on_a_line_of_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ssh").join("known_hosts");
        append_known_host(&file, "a ssh-ed25519 AAAA").unwrap();
        std::fs::write(&file, "a ssh-ed25519 AAAA").unwrap();
        append_known_host(&file, "[b]:2222 ssh-ed25519 BBBB").unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "a ssh-ed25519 AAAA\n[b]:2222 ssh-ed25519 BBBB\n"
        );
    }
}
