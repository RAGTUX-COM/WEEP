//! The scratch servers of the encryption and tunnel tests (`secure.rs`),
//! shared with weep-mcp's tests (`crates/weep-mcp/tests/handshake.rs`
//! includes this file by its path): a CA and certificates made with
//! `openssl`, PostgreSQL clusters, MariaDB or MySQL servers, an `sshd` with
//! its own host key, authorized keys and an `ssh-agent`, everything in a
//! folder the caller gives.
#![allow(dead_code)]

mod stop;

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use weep_db::{
    Auth, Credentials, Driver, Options, Outcome, ServerTarget, Session, Ssh, SshAuth, Ssl, SslMode,
    Target, Value,
};

pub const PASSWORD: &str = "s3cret pass'word";

/// A program's file names in a folder: on Windows with `.exe`.
fn names(program: &str) -> Vec<String> {
    if cfg!(windows) {
        vec![format!("{program}.exe"), program.to_string()]
    } else {
        vec![program.to_string()]
    }
}

pub fn on_path(program: &str) -> bool {
    find(program).is_some()
}

fn find(program: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .flat_map(|dir| names(program).into_iter().map(move |name| dir.join(name)))
            .find(|file| file.is_file())
    })
}

pub fn which(program: &str) -> PathBuf {
    find(program).unwrap_or_else(|| panic!("{program} is on PATH"))
}

/// A path as OpenSSH's configuration files take it: on Windows with `/`,
/// since a backslash there escapes the next character.
pub fn conf_path(path: &Path) -> String {
    let text = path.display().to_string();
    if cfg!(windows) {
        text.replace('\\', "/")
    } else {
        text
    }
}

pub fn missing(programs: &[&str]) -> Option<String> {
    let absent: Vec<&str> = programs.iter().copied().filter(|p| !on_path(p)).collect();
    (!absent.is_empty()).then(|| absent.join(", "))
}

pub fn run(command: &mut Command) -> String {
    let output = command.stdin(Stdio::null()).output().unwrap();
    assert!(
        output.status.success(),
        "{command:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

pub fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

#[cfg(unix)]
pub fn chmod(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

/// Elsewhere a mode means nothing (the servers these tests make run on
/// Unix alone; this keeps the tests compiling for Windows' check).
#[cfg(not(unix))]
pub fn chmod(_path: &Path, _mode: u32) {}

/// A scratch PKI: the CA the servers' and the client's certificates are
/// signed by, and another CA with a client certificate of its own.
pub struct Certs {
    pub ca: PathBuf,
    pub server: PathBuf,
    pub server_key: PathBuf,
    pub client: PathBuf,
    pub client_key: PathBuf,
    pub other_ca: PathBuf,
    pub other_client: PathBuf,
    pub other_client_key: PathBuf,
}

/// What OpenSSL does unasked and macOS' `openssl` (LibreSSL) does not: the
/// curve by its name, not its parameters, and a SHA-256 signature, not
/// SHA-1. rustls refuses a certificate of the other kind, rightly.
const NAMED_SHA256: [&str; 3] = ["-pkeyopt", "ec_param_enc:named_curve", "-sha256"];

/// Whether `key` holds P-256's number in its 32 bytes, as it must. LibreSSL
/// (macOS' `openssl`) leaves out a leading zero byte, in 3 keys of 1500, and
/// rustls refuses such a key: another is made then.
fn whole_key(key: &Path) -> bool {
    let out = Command::new("openssl")
        .args(["asn1parse", "-in"])
        .arg(key)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).contains("0201010420")
}

pub fn key_and_request(dir: &Path, name: &str, subject: &str) {
    let key = dir.join(format!("{name}.key"));
    let made = (0..10).any(|_| {
        make_key_and_request(dir, name, subject);
        whole_key(&key)
    });
    assert!(made, "no whole key in ten");
}

fn make_key_and_request(dir: &Path, name: &str, subject: &str) {
    run(Command::new("openssl")
        .args(["req", "-new", "-newkey", "ec", "-pkeyopt"])
        .args(["ec_paramgen_curve:prime256v1", "-nodes", "-subj", subject])
        .args(NAMED_SHA256)
        .arg("-keyout")
        .arg(dir.join(format!("{name}.key")))
        .arg("-out")
        .arg(dir.join(format!("{name}.csr"))));
}

pub fn authority(dir: &Path, name: &str) {
    // The extensions named here, not left to the system's configuration:
    // LibreSSL without them writes a version 1 certificate, which rustls
    // takes for no authority.
    let config = dir.join(format!("{name}.cnf"));
    std::fs::write(
        &config,
        "[req]\ndistinguished_name = name\n[name]\n[ca]\n\
         basicConstraints = critical, CA:TRUE\nsubjectKeyIdentifier = hash\n",
    )
    .unwrap();
    run(Command::new("openssl")
        .args(["req", "-x509", "-extensions", "ca", "-config"])
        .arg(&config)
        .args(["-newkey", "ec", "-pkeyopt"])
        .args(["ec_paramgen_curve:prime256v1", "-nodes", "-days", "2"])
        .args(NAMED_SHA256)
        .args(["-subj", &format!("/CN=WEEP test {name}")])
        .arg("-keyout")
        .arg(dir.join(format!("{name}.key")))
        .arg("-out")
        .arg(dir.join(format!("{name}.pem"))));
}

pub fn sign(dir: &Path, name: &str, ca: &str, extensions: &str) {
    let ext = dir.join(format!("{name}.ext"));
    std::fs::write(&ext, extensions).unwrap();
    run(Command::new("openssl")
        .args(["x509", "-req", "-sha256", "-days", "2", "-in"])
        .arg(dir.join(format!("{name}.csr")))
        .arg("-CA")
        .arg(dir.join(format!("{ca}.pem")))
        .arg("-CAkey")
        .arg(dir.join(format!("{ca}.key")))
        .arg("-set_serial")
        .arg(format!("{}", 1000 + name.len()))
        .arg("-extfile")
        .arg(&ext)
        .arg("-out")
        .arg(dir.join(format!("{name}.pem"))));
}

/// The server's certificate names `localhost` alone, so `127.0.0.1` is a
/// wrong host name for it.
pub fn certs(dir: &Path, client_cn: &str) -> Certs {
    authority(dir, "ca");
    authority(dir, "other-ca");
    key_and_request(dir, "server", "/CN=localhost");
    sign(
        dir,
        "server",
        "ca",
        "basicConstraints=CA:FALSE\nsubjectAltName=DNS:localhost\nextendedKeyUsage=serverAuth\n",
    );
    for (name, ca) in [("client", "ca"), ("other-client", "other-ca")] {
        key_and_request(dir, name, &format!("/CN={client_cn}"));
        sign(
            dir,
            name,
            ca,
            "basicConstraints=CA:FALSE\nextendedKeyUsage=clientAuth\n",
        );
    }
    for key in ["server.key", "client.key", "other-client.key"] {
        chmod(&dir.join(key), 0o600);
    }
    Certs {
        ca: dir.join("ca.pem"),
        server: dir.join("server.pem"),
        server_key: dir.join("server.key"),
        client: dir.join("client.pem"),
        client_key: dir.join("client.key"),
        other_ca: dir.join("other-ca.pem"),
        other_client: dir.join("other-client.pem"),
        other_client_key: dir.join("other-client.key"),
    }
}

pub fn path(file: &Path) -> Option<String> {
    Some(file.display().to_string())
}

pub fn ssl(mode: SslMode, ca: Option<&Path>, client: Option<(&Path, &Path)>) -> Option<Ssl> {
    Some(Ssl {
        mode,
        ca: ca.and_then(path),
        cert: client.and_then(|(cert, _)| path(cert)),
        key: client.and_then(|(_, key)| path(key)),
        ..Ssl::default()
    })
}

pub fn password() -> Credentials<'static> {
    Credentials {
        auth: Auth::Password,
        password: Some(PASSWORD),
        ..Credentials::default()
    }
}

pub fn one(session: &mut Session, sql: &str) -> String {
    match session.run(sql, 10) {
        Ok(Outcome::Rows(rows)) => match &rows.rows[0][0] {
            Value::Text(text) | Value::Other(text) | Value::Number(text) => text.clone(),
            Value::Int(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
            other => format!("{other:?}"),
        },
        other => panic!("{sql}: {other:?}"),
    }
}

pub struct Process(pub Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

// ---- PostgreSQL -------------------------------------------------------

pub struct Postgres {
    pub _child: Process,
    pub port: u16,
    pub dir: PathBuf,
}

impl Drop for Postgres {
    fn drop(&mut self) {
        stop::stop(&mut self._child.0);
    }
}

/// A scratch cluster; with `certs`, encrypting, where `weep` may connect
/// only encrypted, `clear` only in the clear and `certuser` only by its
/// client certificate.
pub fn postgres(dir: &Path, certs: Option<&Certs>) -> Postgres {
    let data = dir.join("data");
    let pwfile = dir.join("pw");
    std::fs::write(&pwfile, format!("{PASSWORD}\n")).unwrap();
    run(Command::new("initdb")
        .arg("-D")
        .arg(&data)
        .args(["-U", "weep", "--auth=scram-sha-256", "-E", "UTF8"])
        .args(["--no-sync", "--locale=C"])
        .arg(format!("--pwfile={}", pwfile.display())));
    // Windows: on the IPv6 loopback too, since Win32-OpenSSH's `sshd`
    // forwards a tunnel to `localhost` to `::1` alone (10.0p2).
    let mut settings = vec![
        if cfg!(windows) {
            "listen_addresses=127.0.0.1,::1".to_string()
        } else {
            "listen_addresses=127.0.0.1".to_string()
        },
        // Windows: no socket (WEEP's client has none there); the roles are
        // made over TCP below.
        if cfg!(windows) {
            "unix_socket_directories=".to_string()
        } else {
            format!("unix_socket_directories={}", dir.display())
        },
        "fsync=off".to_string(),
    ];
    if let Some(certs) = certs {
        let mut hba = "local all all trust\n\
             hostssl all certuser 127.0.0.1/32 cert\n\
             hostssl all weep 127.0.0.1/32 scram-sha-256\n\
             hostnossl all clear 127.0.0.1/32 scram-sha-256\n"
            .to_string();
        if cfg!(windows) {
            hba += "hostssl all certuser ::1/128 cert\n\
                    hostssl all weep ::1/128 scram-sha-256\n\
                    hostnossl all clear ::1/128 scram-sha-256\n";
        }
        std::fs::write(data.join("pg_hba.conf"), hba).unwrap();
        settings.extend([
            "ssl=on".to_string(),
            format!("ssl_cert_file={}", certs.server.display()),
            format!("ssl_key_file={}", certs.server_key.display()),
            format!("ssl_ca_file={}", certs.ca.display()),
        ]);
    } else {
        let hba = std::fs::read_to_string(data.join("pg_hba.conf")).unwrap();
        std::fs::write(
            data.join("pg_hba.conf"),
            format!("local all all trust\n{hba}"),
        )
        .unwrap();
    }
    let port = free_port();
    let mut command = Command::new("postgres");
    command.arg("-D").arg(&data).args(["-p", &port.to_string()]);
    for setting in settings {
        command.arg("-c").arg(setting);
    }
    let child = command
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let server = Postgres {
        _child: Process(child),
        port,
        dir: dir.to_path_buf(),
    };
    // Up, and the roles made, over the socket (Windows: over TCP as `weep`
    // with its password, which every pg_hba.conf here lets in).
    let started = Instant::now();
    let mut admin = loop {
        let socket = Target::Server(Box::new(ServerTarget {
            host: if cfg!(windows) {
                "127.0.0.1".to_string()
            } else {
                server.dir.display().to_string()
            },
            port,
            database: Some("postgres".to_string()),
            user: Some("weep".to_string()),
            ..ServerTarget::default()
        }));
        let none = if cfg!(windows) {
            password()
        } else {
            Credentials {
                auth: Auth::None,
                ..Credentials::default()
            }
        };
        match Session::open(&Driver::Postgresql, &socket, &Options::default(), &none) {
            Ok(session) => break session,
            Err(e) if started.elapsed() > Duration::from_secs(30) => panic!("no server: {e}"),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    };
    let quoted = PASSWORD.replace('\'', "''");
    for sql in [
        "CREATE ROLE certuser LOGIN".to_string(),
        format!("CREATE ROLE clear LOGIN PASSWORD '{quoted}'"),
    ] {
        admin.run(&sql, 10).unwrap();
    }
    server
}

pub fn pg_target(server: &Postgres, host: &str, user: &str, ssl: Option<Ssl>) -> Target {
    Target::Server(Box::new(ServerTarget {
        host: host.to_string(),
        port: server.port,
        database: Some("postgres".to_string()),
        user: Some(user.to_string()),
        ssl,
        ..ServerTarget::default()
    }))
}

pub fn pg(
    server: &Postgres,
    host: &str,
    user: &str,
    ssl: Option<Ssl>,
) -> Result<Session, weep_db::Error> {
    Session::open(
        &Driver::Postgresql,
        &pg_target(server, host, user, ssl),
        &Options::default(),
        &password(),
    )
}

pub fn encrypted(session: &mut Session) -> bool {
    one(
        session,
        "SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid()",
    ) == "true"
}

// ---- MySQL and MariaDB --------------------------------------------------

pub struct Mysql {
    pub _child: Process,
    pub port: u16,
    pub socket: PathBuf,
    pub mariadb: bool,
}

/// A scratch server; with `certs`, encrypting, where `weep` must connect
/// encrypted (`REQUIRE SSL`), `certuser` with a client certificate
/// (`REQUIRE X509`) and `clear` may connect either way. Without, a server
/// that takes no encrypted connection.
pub fn mysql(dir: &Path, certs: Option<&Certs>) -> Mysql {
    let mariadb = on_path("mariadb-install-db") && on_path("mariadbd");
    let data = dir.join("data");
    // A temporary folder of its own: a server starting clears the `#sql`
    // files out of the one it is given, another running server's too.
    let tmp = data.with_extension("tmp");
    std::fs::create_dir_all(&tmp).unwrap();
    if mariadb && cfg!(windows) {
        // Windows' `mariadb-install-db.exe` is another program, with its own
        // options; its `root` has no password from 127.0.0.1.
        run(Command::new("mariadb-install-db").arg(format!("--datadir={}", data.display())));
    } else if mariadb {
        run(Command::new("mariadb-install-db")
            .arg("--no-defaults")
            .arg(format!("--datadir={}", data.display()))
            .arg(format!("--tmpdir={}", tmp.display()))
            .args(["--auth-root-authentication-method=normal", "--skip-test-db"])
            .arg("--skip-name-resolve"));
    } else {
        run(Command::new("mysqld")
            .args(["--no-defaults", "--initialize-insecure"])
            .arg(format!("--datadir={}", data.display()))
            .arg(format!("--tmpdir={}", tmp.display())));
    }
    let port = free_port();
    let socket = dir.join("sock");
    let mut command = Command::new(if mariadb { "mariadbd" } else { "mysqld" });
    command
        .arg("--no-defaults")
        .arg(format!("--datadir={}", data.display()))
        .arg(format!("--tmpdir={}", tmp.display()))
        .arg(format!("--socket={}", socket.display()))
        .arg(format!("--pid-file={}", dir.join("pid").display()))
        .arg(format!("--port={port}"))
        .args([
            "--bind-address=127.0.0.1",
            "--innodb-flush-log-at-trx-commit=0",
        ]);
    if !mariadb {
        command.arg("--mysqlx=OFF");
    }
    match (certs, mariadb) {
        (Some(certs), _) => {
            command
                .arg(format!("--ssl-ca={}", certs.ca.display()))
                .arg(format!("--ssl-cert={}", certs.server.display()))
                .arg(format!("--ssl-key={}", certs.server_key.display()));
        }
        (None, true) => {
            command.arg("--skip-ssl");
        }
        (None, false) => {
            command.arg("--tls-version=");
        }
    }
    let child = command
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let server = Mysql {
        _child: Process(child),
        port,
        socket,
        mariadb,
    };
    let started = Instant::now();
    let mut root = loop {
        let none = Credentials {
            auth: Auth::None,
            ..Credentials::default()
        };
        match Session::open(&driver(&server), &root(&server), &Options::default(), &none) {
            Ok(session) => break session,
            Err(e) if started.elapsed() > Duration::from_secs(60) => panic!("no server: {e}"),
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    };
    let quoted = PASSWORD.replace('\'', "''");
    let required = if certs.is_some() { " REQUIRE SSL" } else { "" };
    let x509 = if certs.is_some() { " REQUIRE X509" } else { "" };
    for sql in [
        format!("CREATE USER 'weep'@'%' IDENTIFIED BY '{quoted}'{required}"),
        format!("CREATE USER 'certuser'@'%' IDENTIFIED BY '{quoted}'{x509}"),
        format!("CREATE USER 'clear'@'%' IDENTIFIED BY '{quoted}'"),
    ] {
        root.run(&sql, 10).unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
    server
}

/// `root` with no password: over the server's socket, on Windows (where
/// WEEP's client takes no named pipe) over TCP from 127.0.0.1.
pub fn root(server: &Mysql) -> Target {
    Target::Server(Box::new(if cfg!(windows) {
        ServerTarget {
            host: "127.0.0.1".to_string(),
            port: server.port,
            user: Some("root".to_string()),
            ..ServerTarget::default()
        }
    } else {
        ServerTarget {
            host: server.socket.display().to_string(),
            port: 3306,
            user: Some("root".to_string()),
            ..ServerTarget::default()
        }
    }))
}

pub fn driver(server: &Mysql) -> Driver {
    if server.mariadb {
        Driver::Mariadb
    } else {
        Driver::Mysql
    }
}

pub fn my(
    server: &Mysql,
    host: &str,
    user: &str,
    ssl: Option<Ssl>,
) -> Result<Session, weep_db::Error> {
    let target = Target::Server(Box::new(ServerTarget {
        host: host.to_string(),
        port: server.port,
        user: Some(user.to_string()),
        ssl,
        ..ServerTarget::default()
    }));
    Session::open(&driver(server), &target, &Options::default(), &password())
}

pub fn cipher(session: &mut Session) -> String {
    match session.run("SHOW SESSION STATUS LIKE 'Ssl_cipher'", 10) {
        Ok(Outcome::Rows(rows)) => match &rows.rows[0][1] {
            Value::Text(text) | Value::Other(text) => text.clone(),
            other => format!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

// ---- SSH ------------------------------------------------------------------

/// A scratch `sshd` and the client's configuration it is reached with.
/// `weep_db::ssh`'s program and askpass are the process's: one test at a
/// time has an `sshd` (its [`Sshd`] holds this while it lives).
static SSH: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub struct Sshd {
    pub _lock: std::sync::MutexGuard<'static, ()>,
    pub _child: Process,
    /// `None` on Windows (no agent of the test's own there).
    pub _agent: Option<Process>,
    pub port: u16,
    pub dir: PathBuf,
    pub host_key: PathBuf,
    /// WEEP's askpass (weep-db's example `askpass`) was found and set.
    pub askpass: bool,
}

pub fn keygen(file: &Path, passphrase: &str) {
    run(Command::new("ssh-keygen")
        .args([
            "-q",
            "-t",
            "ed25519",
            "-N",
            passphrase,
            "-C",
            "weep-test",
            "-f",
        ])
        .arg(file));
}

/// The example `askpass` where cargo's `build.build-dir` is a folder of its
/// own: a test then runs from `build/<package>/<hash>/out`, and the example
/// is in the `out` of another hash, the newest where several are.
fn askpass_in_build_dir(exe: &Path) -> Option<PathBuf> {
    let package = exe.parent()?.parent()?.parent()?;
    std::fs::read_dir(package)
        .ok()?
        .flatten()
        .map(|unit| {
            unit.path()
                .join("out")
                .join(format!("askpass{}", std::env::consts::EXE_SUFFIX))
        })
        .filter(|file| file.is_file())
        .max_by_key(|file| file.metadata().and_then(|m| m.modified()).ok())
}

pub fn sshd(dir: &Path) -> Sshd {
    let lock = SSH.lock().unwrap_or_else(|e| e.into_inner());
    let host_key = dir.join("host_key");
    keygen(&host_key, "");
    keygen(&dir.join("id_plain"), "");
    keygen(&dir.join("id_pass"), "open sesame");
    keygen(&dir.join("id_agent"), "");
    let authorized: String = ["id_plain", "id_pass", "id_agent"]
        .iter()
        .map(|key| std::fs::read_to_string(dir.join(format!("{key}.pub"))).unwrap())
        .collect();
    std::fs::write(dir.join("authorized_keys"), authorized).unwrap();
    chmod(&dir.join("authorized_keys"), 0o600);
    let port = free_port();
    let config = dir.join("sshd_config");
    std::fs::write(
        &config,
        format!(
            "Port {port}\nListenAddress 127.0.0.1\nHostKey {}\nAuthorizedKeysFile {}\n\
             PidFile {}\nStrictModes no\nPasswordAuthentication no\n\
             KbdInteractiveAuthentication no\nAllowTcpForwarding yes\nLogLevel VERBOSE\n",
            conf_path(&host_key),
            conf_path(&dir.join("authorized_keys")),
            conf_path(&dir.join("sshd.pid")),
        ),
    )
    .unwrap();
    // Since OpenSSH 9.8 an address that failed to log in a few times is
    // refused for some seconds, and the tests fail on purpose: by their
    // timing a later connection was reset. Off, where this sshd has it
    // (`-t` refuses a word it does not know).
    let plain = std::fs::read_to_string(&config).unwrap();
    std::fs::write(&config, format!("{plain}PerSourcePenalties no\n")).unwrap();
    let known = Command::new(which("sshd"))
        .args(["-t", "-f"])
        .arg(&config)
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !known {
        std::fs::write(&config, plain).unwrap();
    }
    let child = Command::new(which("sshd"))
        .args(["-D", "-e", "-f"])
        .arg(&config)
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(dir.join("sshd.log")).unwrap())
        .spawn()
        .unwrap();
    // An agent of the test's own, holding `id_agent`. Windows has none: its
    // `ssh-agent.exe` is the system's service alone (run by hand it wants
    // to write the machine's registry), and a key added there would stay
    // in the user's agent. There `agent-host` names `id_agent` as a key
    // file, so the alias, the unknown host and the tunnel's loss still run.
    let agent_socket = dir.join("agent.sock");
    let agent = if cfg!(windows) {
        None
    } else {
        let agent = Command::new("ssh-agent")
            .args(["-D", "-a"])
            .arg(&agent_socket)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let started = Instant::now();
        while !agent_socket.exists() && started.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(50));
        }
        run(Command::new("ssh-add")
            .arg(dir.join("id_agent"))
            .env("SSH_AUTH_SOCK", &agent_socket));
        Some(Process(agent))
    };
    // The client's configuration: this folder's known hosts; the alias
    // `agent-host` for the agent's key (named, `IdentitiesOnly`, so no key
    // of the account's own `~/.ssh` is offered), no agent for the rest.
    // `ssh` is a wrapper that names it.
    let agent_host = if cfg!(windows) {
        format!(
            "Host agent-host\n  HostName 127.0.0.1\n  IdentityFile {}\n",
            conf_path(&dir.join("id_agent"))
        )
    } else {
        format!(
            "Host agent-host\n  HostName 127.0.0.1\n  IdentityAgent {}\n  IdentityFile {}\n",
            agent_socket.display(),
            dir.join("id_agent.pub").display(),
        )
    };
    std::fs::write(
        dir.join("ssh_config"),
        format!(
            "{agent_host}\
             Host *\n  UserKnownHostsFile {}\n  GlobalKnownHostsFile {}\n  \
             IdentityAgent none\n  IdentitiesOnly yes\n  UpdateHostKeys no\n  CheckHostIP no\n",
            conf_path(&dir.join("known_hosts")),
            if cfg!(windows) {
                conf_path(&dir.join("no_global_known_hosts"))
            } else {
                "/dev/null".to_string()
            },
        ),
    )
    .unwrap();
    let wrapper = if cfg!(windows) {
        // A batch file: `ssh` is then `cmd.exe` running `ssh.exe`, both in
        // the tunnel's Job Object.
        let wrapper = dir.join("ssh.cmd");
        std::fs::write(
            &wrapper,
            format!(
                "@\"{}\" -F \"{}\" %*\r\n",
                which("ssh").display(),
                dir.join("ssh_config").display()
            ),
        )
        .unwrap();
        wrapper
    } else {
        let wrapper = dir.join("ssh");
        std::fs::write(
            &wrapper,
            format!(
                "#!/bin/sh\nexec {} -F {} \"$@\"\n",
                which("ssh").display(),
                dir.join("ssh_config").display()
            ),
        )
        .unwrap();
        chmod(&wrapper, 0o755);
        wrapper
    };
    weep_db::ssh::set_program(wrapper);
    // WEEP's askpass, built as this crate's example.
    let exe = std::env::current_exe().unwrap();
    // (Another crate's tests, which build no askpass, use the agent alone.)
    let askpass = exe
        .ancestors()
        .map(|folder| {
            folder
                .join("examples")
                .join(format!("askpass{}", std::env::consts::EXE_SUFFIX))
        })
        .find(|file| file.is_file())
        .or_else(|| askpass_in_build_dir(&exe));
    let found = askpass.is_some();
    if let Some(askpass) = askpass {
        weep_db::ssh::set_askpass(askpass);
    }
    let server = Sshd {
        _lock: lock,
        _child: Process(child),
        _agent: agent,
        port,
        dir: dir.to_path_buf(),
        host_key,
        askpass: found,
    };
    let started = Instant::now();
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "sshd did not start"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    server
}

pub fn tunnel(sshd: &Sshd, auth: SshAuth, key: Option<&str>) -> Ssh {
    Ssh {
        host: match auth {
            SshAuth::Agent => "agent-host",
            _ => "127.0.0.1",
        }
        .to_string(),
        port: Some(sshd.port),
        user: std::env::var("USER").ok(),
        auth,
        key: key.map(|key| sshd.dir.join(key).display().to_string()),
        ..Ssh::default()
    }
}

pub fn through(
    pg: &Postgres,
    ssh: Ssh,
    secret: Option<&str>,
    ssl: Option<Ssl>,
) -> Result<Session, weep_db::Error> {
    let Target::Server(mut target) = pg_target(pg, "localhost", "weep", ssl) else {
        unreachable!()
    };
    target.ssh = Some(ssh);
    Session::open(
        &Driver::Postgresql,
        &Target::Server(target),
        &Options::default(),
        &Credentials {
            ssh_secret: secret,
            ..password()
        },
    )
}
