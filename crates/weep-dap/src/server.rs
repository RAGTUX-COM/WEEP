//! An adapter that is a server (web pack, `docs/web/debug.md`): it speaks
//! the protocol on a socket it listens on, not on its pipes, and takes one
//! connection per debug session, so a client can open a session per child
//! process (`startDebugging`, `tree.rs`). vscode-js-debug's
//! `dapDebugServer.js` is the first: started with `[port|socket path]
//! [host]`, it prints `Debug server listening at <address>` on its stdout.
//!
//! Where the address is ([`Listen`]): a Unix socket in a folder of its own
//! that only the user can enter (so no other user of the machine can drive
//! the debugger; under `/tmp` when the usual folders' paths are too long
//! for a socket's name); on Windows a named pipe with an unguessable name,
//! which other users can only read, its server checked to be the adapter's
//! own ([`pipe`]); only with `WEEP_DAP_TCP` (or where no socket's folder
//! could be made) a TCP port the system picks on 127.0.0.1, which any
//! local user could connect to.
//!
//! The server and everything it starts (the debuggees, their children, a
//! browser) run in a process group of their own on Unix, in a Job Object
//! on Windows (`weep_toolchain::job`), killed as a whole when the
//! [`Server`] is dropped. On Unix a watchdog (a `sh` reading a pipe this
//! process holds) kills the group when WEEP itself is gone, however it
//! went: the server would otherwise listen on, and a debuggee stopped at a
//! breakpoint would stay stopped for good. On Windows the job stands for
//! it: the kernel closes the job's handle when WEEP ends, which kills it.

pub(crate) mod pipe;

use crate::transport::Wake;
use crate::AdapterCommand;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

/// How long a server may take to say where it listens (estimate: node
/// starts js-debug in a fraction of a second; a cold disk takes longer).
const ANNOUNCE_TIMEOUT: Duration = Duration::from_secs(20);

/// How long a connection waits for a free instance of a busy named pipe
/// (estimate: Node keeps a few instances listening and makes the next as
/// one is taken).
#[cfg(windows)]
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// The longest path a Unix socket's name can have, short of the smallest
/// platform limit (104 bytes on macOS, 108 on Linux).
#[cfg_attr(windows, allow(dead_code))]
const SOCKET_PATH_LIMIT: usize = 100;

/// The temporary folder, when its path is too long for the sockets
/// js-debug makes there (`node-cdp.<pid>-<8 hex>-<n>.sock`, its programs'
/// way to it): a program would run undebugged. The server is then given a
/// short one ([`Server::start`]), and the debuggees this one again
/// (`js.rs`).
pub(crate) fn long_temp() -> Option<PathBuf> {
    long_temp_of(std::env::temp_dir())
}

fn long_temp_of(temp: PathBuf) -> Option<PathBuf> {
    const NAME: usize = "/node-cdp.4194304-01234567-99.sock".len();
    (cfg!(unix) && temp.as_os_str().len() + NAME > SOCKET_PATH_LIMIT).then_some(temp)
}

/// Where a server is told to listen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Listen {
    /// A Unix socket, in a folder only the user can enter.
    Socket(PathBuf),
    /// A Windows named pipe.
    Pipe(String),
    /// A TCP port the system picks on 127.0.0.1.
    Tcp,
}

impl Listen {
    /// Where to listen: TCP when it is asked for (`WEEP_DAP_TCP`); else a
    /// named pipe on Windows, a socket in a fresh private folder elsewhere,
    /// and TCP only where no such folder could be made. `folder` makes the
    /// folder and `pipe` names the pipe, each only when it is the answer.
    pub fn choose(
        windows: bool,
        tcp: bool,
        folder: impl FnOnce() -> Option<PathBuf>,
        pipe: impl FnOnce() -> String,
    ) -> Listen {
        match (tcp, windows) {
            (true, _) => Listen::Tcp,
            (false, true) => Listen::Pipe(pipe()),
            (false, false) => folder()
                .map(|f| Listen::Socket(f.join("dap")))
                .unwrap_or(Listen::Tcp),
        }
    }

    /// The arguments that follow the adapter's own: js-debug's
    /// `[port|socket path] [host]`, where anything not a number is a path
    /// (a named pipe's name on Windows).
    pub fn args(&self) -> Vec<OsString> {
        match self {
            Listen::Socket(path) => vec![path.into()],
            Listen::Pipe(name) => vec![name.into()],
            Listen::Tcp => vec!["0".into(), "127.0.0.1".into()],
        }
    }

    /// Where to connect once the server has said where it listens: the
    /// socket or pipe WEEP chose, never another the server's words name;
    /// for TCP the port it announced.
    pub fn reached_at(&self, announced: Address) -> Address {
        match self {
            Listen::Socket(path) => Address::Path(path.clone()),
            Listen::Pipe(name) => Address::Path(PathBuf::from(name)),
            Listen::Tcp => announced,
        }
    }

    fn folder(&self) -> Option<PathBuf> {
        match self {
            Listen::Socket(path) => path.parent().map(PathBuf::from),
            _ => None,
        }
    }
}

/// Where a server listens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Address {
    /// A Unix socket's path.
    Path(PathBuf),
    Tcp(String, u16),
}

/// The address out of a line a server prints when it is ready: what
/// follows `listening at ` (js-debug's `Debug server listening at
/// 127.0.0.1:8123`, or a socket's path).
pub fn announced(line: &str) -> Option<Address> {
    // Delve's `DAP server listening at: 127.0.0.1:40123` has a colon.
    let at = line.split_once("listening at")?.1;
    let at = at.strip_prefix(':').unwrap_or(at);
    if !at.starts_with(' ') {
        return None;
    }
    let at = at.trim();
    if at.is_empty() {
        return None;
    }
    if at.starts_with('/') || at.starts_with('\\') {
        return Some(Address::Path(PathBuf::from(at)));
    }
    let (host, port) = at.rsplit_once(':')?;
    let port = port.parse().ok()?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    Some(Address::Tcp(host.to_string(), port))
}

/// Both halves of one connection, and the handle that closes it.
pub(crate) struct Stream {
    pub reader: Box<dyn Read + Send>,
    pub writer: Box<dyn Write + Send>,
    pub closer: Closer,
}

/// Shuts a connection down from either side, so its reader thread ends.
pub(crate) enum Closer {
    Tcp(std::net::TcpStream),
    #[cfg(unix)]
    Unix(std::os::unix::net::UnixStream),
    #[cfg(windows)]
    Pipe(std::sync::Arc<pipe::Pipe>),
}

impl Closer {
    pub fn close(&self) {
        match self {
            Closer::Tcp(s) => {
                let _ = s.shutdown(std::net::Shutdown::Both);
            }
            #[cfg(unix)]
            Closer::Unix(s) => {
                let _ = s.shutdown(std::net::Shutdown::Both);
            }
            #[cfg(windows)]
            Closer::Pipe(p) => p.close(),
        }
    }
}

/// A running server adapter.
pub(crate) struct Server {
    child: Child,
    address: Address,
    /// The folder made for the socket, removed with the server.
    folder: Option<PathBuf>,
    /// The watchdog and the pipe it reads: closed (by a drop, or by this
    /// process ending) it kills the server's process group.
    watchdog: Option<Child>,
    /// The job the server and all it starts run in (Windows): killed on
    /// drop, and by the kernel when WEEP ends.
    #[cfg(windows)]
    job: Option<weep_toolchain::job::Job>,
}

impl Server {
    /// Starts `adapter` with the address to listen on after its own
    /// arguments, and waits for it to say it listens. Its stderr goes to
    /// `stderr` a line at a time. `tcp` asks for a TCP port even where a
    /// Unix socket would do.
    pub fn start(
        adapter: &AdapterCommand,
        cwd: Option<&std::path::Path>,
        stderr: Sender<String>,
        wake: Wake,
        tcp: bool,
    ) -> Result<Server, String> {
        let listen = Listen::choose(cfg!(windows), tcp, socket_folder, || {
            static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            pipe::name(std::process::id(), n, pipe::secret())
        });
        let folder = listen.folder();
        let args = listen.args();
        let env: Vec<(String, String)> = match long_temp() {
            Some(_) => {
                let short = folder.clone().unwrap_or_else(|| PathBuf::from("/tmp"));
                vec![("TMPDIR".into(), short.display().to_string())]
            }
            None => Vec::new(),
        };
        Server::start_listening(adapter, cwd, stderr, wake, &listen, args, folder, &env)
    }

    /// [`Server::start`] with the place to listen already chosen: `args`
    /// follow the adapter's own (how this adapter is told `listen`),
    /// `folder` is removed with the server, `env` is set on its process.
    /// Delve's `dlv dap` (`go.rs`) is started this way: one session, on a
    /// socket in a folder of its own that also takes the program it builds.
    #[allow(clippy::too_many_arguments)]
    pub fn start_listening(
        adapter: &AdapterCommand,
        cwd: Option<&std::path::Path>,
        stderr: Sender<String>,
        wake: Wake,
        listen: &Listen,
        listen_args: Vec<OsString>,
        folder: Option<PathBuf>,
        env: &[(String, String)],
    ) -> Result<Server, String> {
        let mut args: Vec<OsString> = adapter.args.iter().map(|a| a.into()).collect();
        args.extend(listen_args);
        let cwd = cwd.filter(|c| c.is_dir());
        let mut cmd = match cwd {
            // Under the workspace's toolchain (its `bin` first on `PATH`),
            // which the debuggees inherit: a server run by node runs on
            // the workspace's node.
            Some(dir) => {
                let program = match crate::js::is_node(&adapter.program.to_string_lossy()) {
                    true => crate::js::node(dir).unwrap_or_else(|| adapter.program.clone()),
                    false => adapter.program.clone(),
                };
                let mut cmd = weep_toolchain::command(&program, &args, dir);
                cmd.current_dir(dir);
                cmd
            }
            None => {
                let mut cmd = Command::new(&adapter.program);
                cmd.args(&args);
                cmd
            }
        };
        cmd.envs(env.iter().map(|(k, v)| (k, v)));
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            // A group of its own: what the server starts is killed with it.
            cmd.process_group(0);
        }
        // On Windows started inside a job of its own, before it runs.
        #[cfg(windows)]
        let spawned = weep_toolchain::job::Job::spawn(&mut cmd, crate::client::CREATE_NO_WINDOW);
        #[cfg(not(windows))]
        let spawned = cmd.spawn();
        let spawned = spawned.map_err(|e| {
            remove_folder(&folder);
            // estimate: the words. An installed release is found without
            // a node (`adapters.rs`): its absence shows here.
            let node = match crate::js::is_node(&adapter.program.to_string_lossy()) {
                true => format!(
                    "; {} runs on Node.js: install it, or choose a Node.js toolchain",
                    adapter.name
                ),
                false => String::new(),
            };
            format!("cannot start {}: {e}{node}", adapter.program.display())
        })?;
        #[cfg(windows)]
        let (mut child, job) = spawned;
        #[cfg(not(windows))]
        let mut child = spawned;
        let watchdog = watchdog(child.id(), folder.as_deref());
        let stdout = child.stdout.take();
        let err = child.stderr.take();
        let mut server = Server {
            child,
            address: Address::Tcp(String::new(), 0),
            folder,
            watchdog,
            #[cfg(windows)]
            job,
        };
        if let Some(err) = err {
            crate::transport::spawn_stderr(Box::new(err), stderr, wake);
        }
        let Some(stdout) = stdout else {
            return Err(format!("{}: no stdout", adapter.name));
        };
        // The announcement, then whatever else it prints, read to the end
        // so the pipe never fills.
        let (tx, rx) = channel::<Address>();
        std::thread::spawn(move || {
            let mut tx = Some(tx);
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if let Some(address) = announced(&line) {
                    if let Some(tx) = tx.take() {
                        let _ = tx.send(address);
                    }
                }
            }
        });
        let announced = wait_for(&rx, &mut server.child, &adapter.name)?;
        server.address = listen.reached_at(announced);
        Ok(server)
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// The folder removed with the server, when it has one.
    pub fn folder(&self) -> Option<&std::path::Path> {
        self.folder.as_deref()
    }

    #[cfg(test)]
    pub fn address(&self) -> &Address {
        &self.address
    }

    /// A server that is only `child` (in a process group of its own), for
    /// tests that speak for the adapter themselves.
    #[cfg(all(test, unix))]
    pub fn stand_in(child: Child) -> Server {
        Server {
            child,
            address: Address::Tcp(String::new(), 0),
            folder: None,
            watchdog: None,
            #[cfg(windows)]
            job: None,
        }
    }

    /// One more connection: a session of its own.
    pub fn connect(&self) -> Result<Stream, String> {
        match &self.address {
            Address::Tcp(host, port) => tcp(host, *port),
            #[cfg(unix)]
            Address::Path(path) => {
                let stream = std::os::unix::net::UnixStream::connect(path)
                    .map_err(|e| format!("cannot connect to {}: {e}", path.display()))?;
                let clone =
                    |s: &std::os::unix::net::UnixStream| s.try_clone().map_err(|e| e.to_string());
                Ok(Stream {
                    reader: Box::new(clone(&stream)?),
                    writer: Box::new(clone(&stream)?),
                    closer: Closer::Unix(stream),
                })
            }
            #[cfg(windows)]
            Address::Path(name) => {
                let cannot = |e: &dyn std::fmt::Display| {
                    format!("cannot connect to {}: {e}", name.display())
                };
                let deadline = Instant::now() + CONNECT_TIMEOUT;
                let pipe = pipe::connect(name.as_os_str(), deadline).map_err(|e| cannot(&e))?;
                // Only to the adapter WEEP started: a pipe of that name
                // made by anyone else is refused before a word is sent.
                let peer = pipe.server_pid().map_err(|e| cannot(&e))?;
                let in_job = self.job.as_ref().map(|job| job.holds(peer));
                if !pipe::peer_is_ours(peer, self.child.id(), in_job) {
                    return Err(cannot(&format!(
                        "the pipe's server (process {peer}) is not the adapter WEEP started"
                    )));
                }
                let (reader, writer) = pipe.halves().map_err(|e| cannot(&e))?;
                Ok(Stream {
                    reader: Box::new(reader),
                    writer: Box::new(writer),
                    closer: Closer::Pipe(pipe),
                })
            }
            #[cfg(not(any(unix, windows)))]
            Address::Path(path) => Err(format!(
                "cannot connect to {}: no Unix sockets here",
                path.display()
            )),
        }
    }

    /// Kills the server and its whole process group.
    pub fn kill(&mut self) {
        if let Some(mut watchdog) = self.watchdog.take() {
            // First, so it does not fire on a group id used again.
            let _ = watchdog.kill();
            let _ = watchdog.wait();
        }
        kill_group(self.child.id());
        #[cfg(windows)]
        if let Some(job) = self.job.take() {
            job.kill();
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        remove_folder(&self.folder.take());
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.kill();
    }
}

/// A connection to `host:port` over TCP: a server's session, or one an
/// adapter names for a child session of its own (debugpy's, `tree.rs`).
pub(crate) fn tcp(host: &str, port: u16) -> Result<Stream, String> {
    let stream = std::net::TcpStream::connect((host, port))
        .map_err(|e| format!("cannot connect to {host}:{port}: {e}"))?;
    let _ = stream.set_nodelay(true);
    let clone = |s: &std::net::TcpStream| s.try_clone().map_err(|e| e.to_string());
    Ok(Stream {
        reader: Box::new(clone(&stream)?),
        writer: Box::new(clone(&stream)?),
        closer: Closer::Tcp(stream),
    })
}

fn wait_for(rx: &Receiver<Address>, child: &mut Child, name: &str) -> Result<Address, String> {
    let deadline = Instant::now() + ANNOUNCE_TIMEOUT;
    loop {
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(address) => return Ok(address),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                let _ = child.wait();
                return Err(format!("{name} ended before it listened"));
            }
        }
        if Instant::now() > deadline {
            return Err(format!("{name} did not say where it listens"));
        }
    }
}

fn remove_folder(folder: &Option<PathBuf>) {
    if let Some(folder) = folder {
        let _ = std::fs::remove_dir_all(folder);
    }
}

/// A fresh folder only the user can enter, for the socket: under the
/// user's runtime folder (`XDG_RUNTIME_DIR`), else the temporary one,
/// else (where those paths are too long for a socket's name) `/tmp`.
/// `None` where there are no Unix sockets or no folder could be made:
/// only then does the server listen on TCP.
#[cfg(unix)]
pub(crate) fn socket_folder() -> Option<PathBuf> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_dir());
    let bases = runtime
        .into_iter()
        .chain([std::env::temp_dir(), PathBuf::from("/tmp")]);
    bases.into_iter().find_map(|base| socket_folder_in(&base))
}

/// [`socket_folder`] under one base folder: made with mode 0700 by a
/// `create` that fails on a folder already there (as `mkdtemp` does), so
/// nobody else made it first and nobody else can enter it.
#[cfg(unix)]
fn socket_folder_in(base: &std::path::Path) -> Option<PathBuf> {
    use std::os::unix::fs::DirBuilderExt;
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    for _ in 0..8 {
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let folder = base.join(format!("weep-dap-{}-{n}-{nanos:x}", std::process::id()));
        if folder.join("dap").as_os_str().len() > SOCKET_PATH_LIMIT {
            return None;
        }
        if std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&folder)
            .is_ok()
        {
            return Some(folder);
        }
    }
    None
}

#[cfg(not(unix))]
pub(crate) fn socket_folder() -> Option<PathBuf> {
    None
}

/// Kills the process group `pgid` when this process is gone: a shell that
/// reads a pipe only this process holds, in a group of its own (a
/// terminal's Ctrl+C ends WEEP, not it), and on the pipe's end kills and
/// removes `folder` (the socket's, which this process no longer can). No
/// `--` before the group: dash, Debian's `/bin/sh`, takes it for a number
/// and kills nothing. `rm` by `PATH`: NixOS has no `/bin/rm`.
#[cfg(unix)]
pub(crate) fn watchdog(pgid: u32, folder: Option<&std::path::Path>) -> Option<Child> {
    use std::os::unix::process::CommandExt;
    let mut cmd = Command::new("/bin/sh");
    cmd.args([
        "-c",
        "while read -r _; do :; done; kill -KILL \"-$0\" 2>/dev/null; \
         [ -z \"$1\" ] || rm -rf -- \"$1\"",
        &pgid.to_string(),
    ])
    .arg(folder.unwrap_or(std::path::Path::new("")))
    .stdin(Stdio::piped())
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .process_group(0);
    cmd.spawn().ok()
}

#[cfg(not(unix))]
pub(crate) fn watchdog(_pgid: u32, _folder: Option<&std::path::Path>) -> Option<Child> {
    None
}

#[cfg(unix)]
pub(crate) fn kill_group(pgid: u32) {
    if let Ok(group) = libc::pid_t::try_from(pgid) {
        if group > 1 {
            unsafe {
                libc::kill(-group, libc::SIGKILL);
            }
        }
    }
}

#[cfg(not(unix))]
pub(crate) fn kill_group(_pgid: u32) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_announcement_names_the_address() {
        assert_eq!(
            announced("Debug server listening at 127.0.0.1:8123"),
            Some(Address::Tcp("127.0.0.1".into(), 8123))
        );
        assert_eq!(
            announced("Debug server listening at ::1:40001\r"),
            Some(Address::Tcp("::1".into(), 40001))
        );
        assert_eq!(
            announced("Debug server listening at /run/user/1000/weep-dap-1-0-0/dap"),
            Some(Address::Path(PathBuf::from(
                "/run/user/1000/weep-dap-1-0-0/dap"
            )))
        );
        // Delve's, with a colon; on a Unix socket its path.
        assert_eq!(
            announced("DAP server listening at: 127.0.0.1:42323"),
            Some(Address::Tcp("127.0.0.1".into(), 42323))
        );
        assert_eq!(
            announced("DAP server listening at: /run/user/1000/weep-dap-1-0-0/dap"),
            Some(Address::Path(PathBuf::from(
                "/run/user/1000/weep-dap-1-0-0/dap"
            )))
        );
        assert_eq!(announced("listening at:127.0.0.1:1"), None);
        assert_eq!(announced("Debug server listening at "), None);
        assert_eq!(announced("something else"), None);
        assert_eq!(announced("listening at host:port"), None);
    }

    /// The real js-debug on a TCP port the system picks (what a platform
    /// without Unix sockets gets): it says where, takes a connection and
    /// answers `initialize`. Skipped without js-debug.
    #[test]
    fn a_server_is_reached_over_tcp_too() {
        let Some(adapter) = crate::find_adapter(crate::JS_DEBUG) else {
            eprintln!("skipped: no js-debug on this machine");
            return;
        };
        let (tx, _rx) = channel();
        let server = Server::start(&adapter, None, tx, std::sync::Arc::new(|| {}), true).unwrap();
        match server.address() {
            Address::Tcp(host, port) => assert!(host == "127.0.0.1" && *port != 0),
            other => panic!("{other:?}"),
        }
        let mut stream = server.connect().unwrap();
        let request =
            r#"{"seq":1,"type":"request","command":"initialize","arguments":{"adapterID":"x"}}"#;
        stream
            .writer
            .write_all(&crate::transport::frame(request))
            .unwrap();
        let mut reader = BufReader::new(stream.reader);
        let body = crate::transport::read_message(&mut reader)
            .unwrap()
            .unwrap();
        assert!(body.contains(r#""command":"initialize""#), "{body}");
        assert!(body.contains(r#""success":true"#), "{body}");
        stream.closer.close();
    }

    #[test]
    fn where_a_server_listens() {
        let folder = || Some(PathBuf::from("/run/user/1000/weep-dap-1-0-0"));
        let pipe = || pipe::name(1, 0, 0xab);
        let none = || -> Option<PathBuf> { panic!("no folder is made") };
        let unnamed = || -> String { panic!("no pipe is named") };
        // Windows: a named pipe, never TCP unless it is asked for.
        let on_windows = Listen::choose(true, false, none, pipe);
        assert_eq!(
            on_windows,
            Listen::Pipe(r"\\.\pipe\weep-dap-1-0-00000000000000ab".into())
        );
        assert_eq!(
            on_windows.args(),
            vec![OsString::from(r"\\.\pipe\weep-dap-1-0-00000000000000ab")]
        );
        assert_eq!(on_windows.folder(), None);
        assert_eq!(Listen::choose(true, true, none, unnamed), Listen::Tcp);
        // Elsewhere a socket in the private folder, TCP without one.
        let on_unix = Listen::choose(false, false, folder, unnamed);
        assert_eq!(
            on_unix,
            Listen::Socket(PathBuf::from("/run/user/1000/weep-dap-1-0-0/dap"))
        );
        assert_eq!(
            on_unix.folder(),
            Some(PathBuf::from("/run/user/1000/weep-dap-1-0-0"))
        );
        assert_eq!(Listen::choose(false, false, || None, unnamed), Listen::Tcp);
        assert_eq!(Listen::choose(false, true, none, unnamed), Listen::Tcp);
        assert_eq!(
            Listen::Tcp.args(),
            vec![OsString::from("0"), OsString::from("127.0.0.1")]
        );
        assert_eq!(Listen::Tcp.folder(), None);
    }

    #[test]
    fn a_server_is_reached_where_weep_chose() {
        let elsewhere = Address::Path(PathBuf::from("/tmp/other"));
        let pipe = Listen::Pipe(r"\\.\pipe\weep-dap-1-0-00000000000000ab".into());
        assert_eq!(
            pipe.reached_at(elsewhere.clone()),
            Address::Path(PathBuf::from(r"\\.\pipe\weep-dap-1-0-00000000000000ab"))
        );
        let socket = Listen::Socket(PathBuf::from("/run/user/1000/w/dap"));
        assert_eq!(
            socket.reached_at(elsewhere.clone()),
            Address::Path(PathBuf::from("/run/user/1000/w/dap"))
        );
        let port = Address::Tcp("127.0.0.1".into(), 8123);
        assert_eq!(Listen::Tcp.reached_at(port.clone()), port);
        // A pipe's name in the announcement is a path, not host:port.
        assert_eq!(
            announced(r"Debug server listening at \\.\pipe\weep-dap-1-0-00000000000000ab"),
            Some(Address::Path(PathBuf::from(
                r"\\.\pipe\weep-dap-1-0-00000000000000ab"
            )))
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_sockets_folder_is_the_users_alone() {
        use std::os::unix::fs::PermissionsExt;
        // `/tmp` stands where the usual folders' paths are too long.
        let folder = socket_folder().expect("a folder for the socket");
        let mode = std::fs::metadata(&folder).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        assert!(folder.join("dap").as_os_str().len() <= SOCKET_PATH_LIMIT);
        std::fs::remove_dir_all(folder).unwrap();
        // A base too long for a socket's name gives no folder there.
        let long = tempfile::tempdir().unwrap();
        let deep = long.path().join("x".repeat(SOCKET_PATH_LIMIT));
        std::fs::create_dir_all(&deep).unwrap();
        assert_eq!(socket_folder_in(&deep), None);
        let short = socket_folder_in(std::path::Path::new("/tmp")).unwrap();
        assert!(short.starts_with("/tmp"));
        std::fs::remove_dir_all(short).unwrap();
    }
    /// WEEP killed (its pipe to the watchdog ends): the group dies and the
    /// socket's folder goes with it.
    #[cfg(unix)]
    #[test]
    fn the_watchdog_kills_the_group_and_removes_the_folder() {
        use std::os::unix::process::CommandExt;
        let folder = socket_folder().expect("a folder for the socket");
        std::fs::write(folder.join("dap"), "").unwrap();
        let mut child = Command::new("sleep")
            .arg("60")
            .process_group(0)
            .spawn()
            .unwrap();
        let mut dog = watchdog(child.id(), Some(&folder)).expect("/bin/sh");
        std::thread::sleep(Duration::from_millis(100));
        assert!(child.try_wait().unwrap().is_none());
        assert!(folder.is_dir());
        drop(dog.stdin.take());
        dog.wait().unwrap();
        assert!(!child.wait().unwrap().success());
        assert!(!folder.exists());
    }

    #[test]
    fn a_long_temporary_folder_is_not_js_debugs() {
        let long = PathBuf::from("/").join("x".repeat(90));
        assert_eq!(long_temp_of(long.clone()), cfg!(unix).then_some(long));
        assert_eq!(long_temp_of(PathBuf::from("/tmp")), None);
        // macOS' own.
        let mac = "/var/folders/mk/xslmjxx967v6717fv1xy14540000gn/T/";
        assert_eq!(long_temp_of(PathBuf::from(mac)), None);
    }
}
