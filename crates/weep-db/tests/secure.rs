//! Encrypted connections and SSH tunnels against real servers, everything
//! scratch in a temporary folder: a CA, server and client certificates made
//! with `openssl`; PostgreSQL clusters (one that encrypts, one that does
//! not); a MariaDB or MySQL server with and without TLS; an `sshd` on a high
//! port with its own host key, authorized keys and an `ssh-agent`. Each part
//! is skipped, with a message, without its programs on `PATH`:
//!
//! ```text
//! cargo test -p weep-db --no-run
//! nix-shell -p postgresql openssl openssh --run 'target/debug/deps/secure-<hash>'
//! nix-shell -p mariadb openssl --run 'target/debug/deps/secure-<hash> mysql'
//! nix-shell -p mysql84 openssl --run 'target/debug/deps/secure-<hash> mysql'
//! ```
//!
//! The tunnels' `ssh` is a wrapper naming a scratch configuration (`-F`),
//! since OpenSSH reads `~/.ssh` from the account's home whatever `HOME`
//! says; the real one is never read or written. The servers are made by
//! `scratch/mod.rs`, which weep-mcp's tests share.

mod common;
mod scratch;

use scratch::*;
use std::process::Command;
use std::time::{Duration, Instant};
use weep_db::{
    Auth, Closed, Credentials, Driver, ErrorKind, Event, Open, Options, ServerTarget, Session, Ssh,
    SshAuth, Ssl, SslMode, Target, Worker,
};

#[test]
fn postgresql_encrypts_in_each_mode_and_says_what_is_wrong() {
    if let Some(absent) = missing(&["initdb", "postgres", "openssl"]) {
        eprintln!("skipped, PostgreSQL's encryption: no {absent} on PATH");
        return;
    }
    let holder = tempfile::tempdir().unwrap();
    let dir = holder.path();
    std::fs::create_dir(dir.join("pki")).unwrap();
    std::fs::create_dir(dir.join("tls")).unwrap();
    std::fs::create_dir(dir.join("clear")).unwrap();
    let certs = certs(&dir.join("pki"), "certuser");
    let server = postgres(&dir.join("tls"), Some(&certs));
    let ca = Some(certs.ca.as_path());
    let here = "127.0.0.1";

    // `disable`: pg_hba.conf lets `weep` in encrypted only; the refusal is
    // not taken for a wrong password.
    let e = pg(&server, here, "weep", ssl(SslMode::Disable, None, None))
        .err()
        .unwrap();
    assert!(e.message.contains("no encryption"), "{e}");
    assert_ne!(e.kind, ErrorKind::Auth, "{e}");
    // `allow`: in the clear, refused, then encrypted.
    let mut session = pg(&server, here, "weep", ssl(SslMode::Allow, None, None)).unwrap();
    assert!(encrypted(&mut session));
    // `prefer`, the default with no `ssl`: encrypted, TLS 1.3.
    let mut session = pg(&server, here, "weep", None).unwrap();
    assert!(encrypted(&mut session));
    let info = session.info().unwrap();
    assert_eq!(info.tls.as_deref(), Some("TLS 1.3"));
    assert_eq!(info.link().as_deref(), Some("TLS 1.3"));
    // `prefer` and `allow` for a user let in only in the clear.
    let mut clear = pg(&server, here, "clear", None).unwrap();
    assert!(!encrypted(&mut clear));
    assert_eq!(clear.info().unwrap().tls, None);
    let mut clear = pg(&server, here, "clear", ssl(SslMode::Allow, None, None)).unwrap();
    assert!(!encrypted(&mut clear));
    // `require`: the certificate unchecked.
    let mut session = pg(&server, here, "weep", ssl(SslMode::Require, None, None)).unwrap();
    assert!(encrypted(&mut session));
    // `verify-ca` by the CA file, whatever the name.
    let mut session = pg(&server, here, "weep", ssl(SslMode::VerifyCa, ca, None)).unwrap();
    assert!(encrypted(&mut session));
    // `require` with a CA is `verify-ca`: another CA is refused.
    let e = pg(
        &server,
        here,
        "weep",
        ssl(SslMode::Require, Some(&certs.other_ca), None),
    )
    .err()
    .unwrap();
    assert!(
        e.message
            .contains("not signed by the authority of the CA file"),
        "{e}"
    );
    // `verify-full`: the name too.
    let mut session = pg(
        &server,
        "localhost",
        "weep",
        ssl(SslMode::VerifyFull, ca, None),
    )
    .unwrap();
    assert!(encrypted(&mut session));
    let e = pg(&server, here, "weep", ssl(SslMode::VerifyFull, ca, None))
        .err()
        .unwrap();
    assert_eq!(
        e.message,
        "the server's certificate is not for `127.0.0.1` (it names localhost): connect by a \
         name it holds, or choose `verify-ca` to check its authority alone"
    );
    // A wrong CA.
    let e = pg(
        &server,
        "localhost",
        "weep",
        ssl(SslMode::VerifyFull, Some(&certs.other_ca), None),
    )
    .err()
    .unwrap();
    assert!(
        e.message.starts_with(&format!(
            "the server's certificate is not signed by the authority of the CA file `{}`: name \
             the CA that signed it",
            certs.other_ca.display()
        )),
        "{e}"
    );
    // No CA: the system's roots, which never signed a scratch CA.
    let e = pg(
        &server,
        "localhost",
        "weep",
        ssl(SslMode::VerifyFull, None, None),
    )
    .err()
    .unwrap();
    assert!(
        e.message
            .contains("not signed by an authority the system trusts")
            || e.message.contains("the system has no root certificates"),
        "{e}"
    );
    // The client's certificate: missing, right, of another authority.
    let e = pg(&server, here, "certuser", ssl(SslMode::Require, None, None))
        .err()
        .unwrap();
    assert!(e.message.contains("client certificate"), "{e}");
    assert!(e.message.contains("`ssl.cert`"), "{e}");
    assert_ne!(e.kind, ErrorKind::Auth, "{e}");
    let mut session = pg(
        &server,
        "localhost",
        "certuser",
        ssl(
            SslMode::VerifyFull,
            ca,
            Some((&certs.client, &certs.client_key)),
        ),
    )
    .unwrap();
    assert_eq!(one(&mut session, "SELECT current_user"), "certuser");
    let e = pg(
        &server,
        here,
        "certuser",
        ssl(
            SslMode::Require,
            None,
            Some((&certs.other_client, &certs.other_client_key)),
        ),
    )
    .err()
    .unwrap();
    assert!(e.message.contains("client certificate"), "{e}");
    // A key without its certificate, and a file that is not there.
    let e = pg(
        &server,
        here,
        "weep",
        Some(Ssl {
            key: path(&certs.client_key),
            ..Ssl::default()
        }),
    )
    .err()
    .unwrap();
    assert!(e.message.contains("`ssl.cert`"), "{e}");
    let e = pg(
        &server,
        here,
        "weep",
        ssl(SslMode::VerifyCa, Some(&dir.join("nowhere.pem")), None),
    )
    .err()
    .unwrap();
    assert!(e.message.starts_with("the CA file `"), "{e}");

    // A cancel goes over a connection encrypted as the session is.
    let mut session = pg(&server, here, "weep", ssl(SslMode::Require, None, None)).unwrap();
    let canceller = session.canceller();
    let stop = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        canceller.cancel();
    });
    let started = Instant::now();
    let e = session.run("SELECT pg_sleep(20)", 10).err().unwrap();
    stop.join().unwrap();
    assert_eq!(e.kind, ErrorKind::Cancelled, "{e}");
    assert!(started.elapsed() < Duration::from_secs(10));
    session.run("SELECT 1", 1).unwrap();

    // A worker says the encryption with its first event.
    let mut worker = Worker::spawn(
        Open {
            driver: Driver::Postgresql,
            target: pg_target(
                &server,
                "localhost",
                "weep",
                ssl(SslMode::VerifyFull, ca, None),
            ),
            options: Options::default(),
            auth: Auth::Password,
            password: Some(PASSWORD.to_string()),
            ssh_secret: None,
            home: None,
        },
        || {},
    );
    match worker.wait(Duration::from_secs(20)) {
        Some(Event::Opened(Ok((info, _)))) => assert_eq!(info.tls.as_deref(), Some("TLS 1.3")),
        other => panic!("{other:?}"),
    }

    // A server that does not encrypt.
    let plain = postgres(&dir.join("clear"), None);
    let mut session = pg(&plain, here, "weep", None).unwrap();
    assert!(!encrypted(&mut session));
    for mode in [SslMode::Disable, SslMode::Allow, SslMode::Prefer] {
        pg(&plain, here, "weep", ssl(mode, None, None)).unwrap();
    }
    for mode in [SslMode::Require, SslMode::VerifyCa, SslMode::VerifyFull] {
        let e = pg(&plain, here, "weep", ssl(mode, ca, None)).err().unwrap();
        assert!(
            e.message.contains("does not take encrypted connections"),
            "{mode:?}: {e}"
        );
    }
}

#[test]
fn mysql_encrypts_in_each_mode_and_says_what_is_wrong() {
    if missing(&["openssl"]).is_some()
        || !(on_path("mariadbd") && on_path("mariadb-install-db") || on_path("mysqld"))
    {
        eprintln!("skipped, MySQL's encryption: no openssl, mariadbd or mysqld on PATH");
        return;
    }
    let holder = tempfile::tempdir().unwrap();
    let dir = holder.path();
    for folder in ["pki", "tls", "clear"] {
        std::fs::create_dir(dir.join(folder)).unwrap();
    }
    let certs = certs(&dir.join("pki"), "certuser");
    let server = mysql(&dir.join("tls"), Some(&certs));
    let ca = Some(certs.ca.as_path());
    let here = "127.0.0.1";

    // DISABLED: an account made `REQUIRE SSL` refuses the clear.
    let e = my(&server, here, "weep", ssl(SslMode::Disable, None, None))
        .err()
        .unwrap();
    assert_eq!(e.code.as_deref(), Some("1045"), "{e}");
    // allow (libpq's, not MySQL's): the clear refused, then encrypted.
    let mut session = my(&server, here, "weep", ssl(SslMode::Allow, None, None)).unwrap();
    assert!(!cipher(&mut session).is_empty());
    // PREFERRED, the default.
    let mut session = my(&server, here, "weep", None).unwrap();
    assert!(!cipher(&mut session).is_empty());
    let tls = session.info().unwrap().tls.unwrap();
    assert!(tls.starts_with("TLS 1."), "{tls}");
    let mut session = my(&server, here, "clear", ssl(SslMode::Disable, None, None)).unwrap();
    assert_eq!(cipher(&mut session), "");
    assert_eq!(session.info().unwrap().tls, None);
    // REQUIRED, VERIFY_CA (whatever the name), VERIFY_IDENTITY.
    for (mode, host) in [
        (SslMode::Require, here),
        (SslMode::VerifyCa, here),
        (SslMode::VerifyCa, "localhost"),
        (SslMode::VerifyFull, "localhost"),
    ] {
        let mut session = my(&server, host, "weep", ssl(mode, ca, None))
            .unwrap_or_else(|e| panic!("{mode:?} {host}: {e}"));
        assert!(!cipher(&mut session).is_empty());
    }
    // The wrong name, the wrong CA.
    let e = my(&server, here, "weep", ssl(SslMode::VerifyFull, ca, None))
        .err()
        .unwrap();
    assert!(
        e.message
            .contains("is not for `127.0.0.1` (it names localhost)"),
        "{e}"
    );
    let e = my(
        &server,
        "localhost",
        "weep",
        ssl(SslMode::VerifyFull, Some(&certs.other_ca), None),
    )
    .err()
    .unwrap();
    assert!(
        e.message
            .contains("not signed by the authority of the CA file"),
        "{e}"
    );
    let e = my(
        &server,
        here,
        "weep",
        ssl(SslMode::VerifyCa, Some(&certs.other_ca), None),
    )
    .err()
    .unwrap();
    assert!(
        e.message
            .contains("not signed by the authority of the CA file"),
        "{e}"
    );
    // The client's certificate: missing, right, of another authority.
    let e = my(&server, here, "certuser", ssl(SslMode::Require, None, None))
        .err()
        .unwrap();
    assert!(e.message.contains("client certificate"), "{e}");
    let mut session = my(
        &server,
        "localhost",
        "certuser",
        ssl(
            SslMode::VerifyFull,
            ca,
            Some((&certs.client, &certs.client_key)),
        ),
    )
    .unwrap();
    assert!(!cipher(&mut session).is_empty());
    let e = my(
        &server,
        here,
        "certuser",
        ssl(
            SslMode::Require,
            None,
            Some((&certs.other_client, &certs.other_client_key)),
        ),
    )
    .err()
    .unwrap();
    assert!(e.message.contains("client certificate"), "{e}");

    // A cancel's connection is encrypted as the session's (`weep` takes
    // none in the clear): the wait ends at once. An interrupted `GET_LOCK`
    // gives NULL, not an error, as an interrupted `SLEEP` does.
    let mut session = my(&server, here, "weep", ssl(SslMode::Require, None, None)).unwrap();
    let canceller = session.canceller();
    let mut other = my(&server, here, "clear", ssl(SslMode::Disable, None, None)).unwrap();
    let _ = other.run("SELECT GET_LOCK('weep_lock', 10)", 10).unwrap();
    let stop = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        canceller.cancel();
    });
    let started = Instant::now();
    let result = session.run("SELECT GET_LOCK('weep_lock', 20)", 10);
    stop.join().unwrap();
    assert!(started.elapsed() < Duration::from_secs(10), "{result:?}");
    if let Err(e) = result {
        assert_eq!(e.kind, ErrorKind::Cancelled, "{e}");
    }

    // A server that takes no encrypted connection.
    let plain = mysql(&dir.join("clear"), None);
    let mut session = my(&plain, here, "weep", None).unwrap();
    assert_eq!(cipher(&mut session), "");
    my(&plain, here, "weep", ssl(SslMode::Disable, None, None)).unwrap();
    for mode in [SslMode::Require, SslMode::VerifyCa, SslMode::VerifyFull] {
        let e = my(&plain, "localhost", "weep", ssl(mode, ca, None))
            .err()
            .unwrap();
        assert!(
            e.message.contains("does not take encrypted connections"),
            "{mode:?}: {e}"
        );
    }
}

#[test]
fn an_ssh_tunnel_asks_about_an_unknown_host_takes_a_passphrase_and_is_lost_as_a_connection() {
    let needed = [
        "initdb",
        "postgres",
        "openssl",
        "ssh",
        "sshd",
        "ssh-keygen",
        "ssh-keyscan",
        "ssh-agent",
        "ssh-add",
    ];
    if let Some(absent) = missing(&needed) {
        eprintln!("skipped, SSH tunnels: no {absent} on PATH");
        return;
    }
    let holder = tempfile::tempdir().unwrap();
    let dir = holder.path();
    for folder in ["pki", "pg", "ssh"] {
        std::fs::create_dir(dir.join(folder)).unwrap();
    }
    let certs = certs(&dir.join("pki"), "certuser");
    let pg = postgres(&dir.join("pg"), Some(&certs));
    let sshd = sshd(&dir.join("ssh"));
    assert!(
        sshd.askpass,
        "no examples/askpass above the test: `cargo test -p weep-db --no-run` builds it"
    );
    let verify = || ssl(SslMode::VerifyFull, Some(&certs.ca), None);

    // An unknown host is asked about, with the key's fingerprint as OpenSSH
    // prints it, and never trusted by itself.
    let e = through(&pg, tunnel(&sshd, SshAuth::Agent, None), None, verify())
        .err()
        .unwrap();
    assert_eq!(e.kind, ErrorKind::HostUnknown, "{e}");
    let printed = run(Command::new("ssh-keygen")
        .arg("-lf")
        .arg(sshd.host_key.with_extension("pub")));
    let fingerprint = printed.split_whitespace().nth(1).unwrap().to_string();
    assert_eq!(
        e.code.as_deref(),
        Some(format!("ssh-ed25519 {fingerprint}").as_str())
    );
    assert!(e.message.contains(&fingerprint), "{e}");
    assert!(
        e.message
            .contains("`agent-host` is not in your known hosts"),
        "{e}"
    );
    assert!(!dir.join("ssh").join("known_hosts").exists());
    // A fingerprint not the host's is not trusted.
    let wrong = weep_db::ssh::trust(
        &tunnel(&sshd, SshAuth::Agent, None),
        "ssh-ed25519 SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
    )
    .err()
    .unwrap();
    assert!(
        wrong.message.contains("not the one shown before"),
        "{wrong}"
    );
    // Yes: the key goes into the known hosts, as `[host]:port`.
    let file = weep_db::ssh::trust(
        &tunnel(&sshd, SshAuth::Agent, None),
        e.code.as_deref().unwrap(),
    )
    .unwrap();
    assert_eq!(file, dir.join("ssh").join("known_hosts"));
    let known = std::fs::read_to_string(&file).unwrap();
    assert!(
        known.starts_with(&format!("[127.0.0.1]:{} ssh-ed25519 ", sshd.port)),
        "{known}"
    );

    // Through the agent, encrypted end to end and checked against the
    // database's own name.
    let mut session = through(&pg, tunnel(&sshd, SshAuth::Agent, None), None, verify()).unwrap();
    assert!(encrypted(&mut session));
    let info = session.info().unwrap();
    assert_eq!(info.tunnel.as_deref(), Some("agent-host"));
    assert_eq!(info.link().as_deref(), Some("TLS 1.3, SSH agent-host"));
    // The server sees the connection come from its own host's loopback
    // (Windows' `sshd` reaches `localhost` as `::1`).
    assert_eq!(
        one(&mut session, "SELECT host(inet_client_addr())"),
        if cfg!(windows) { "::1" } else { "127.0.0.1" }
    );
    drop(session);

    // A key file without a passphrase; one with: asked for, refused when
    // wrong, taken when right.
    through(
        &pg,
        tunnel(&sshd, SshAuth::Key, Some("id_plain")),
        None,
        None,
    )
    .unwrap();
    let with = || tunnel(&sshd, SshAuth::Key, Some("id_pass"));
    let e = through(&pg, with(), None, None).err().unwrap();
    assert_eq!(e.kind, ErrorKind::SshSecret, "{e}");
    assert!(
        e.message.starts_with("SSH asks: Enter passphrase for key"),
        "{e}"
    );
    let e = through(&pg, with(), Some("wrong"), None).err().unwrap();
    assert_eq!(e.kind, ErrorKind::SshSecret, "{e}");
    assert!(e.message.starts_with("SSH did not take it"), "{e}");
    let mut session = through(&pg, with(), Some("open sesame"), None).unwrap();
    assert_eq!(one(&mut session, "SELECT 1"), "1");
    drop(session);
    // A password the server does not take at all.
    let e = through(&pg, tunnel(&sshd, SshAuth::Password, None), None, None)
        .err()
        .unwrap();
    assert!(e.message.contains("Permission denied"), "{e}");

    // A changed host key is refused with the words to remove the old one.
    std::fs::write(
        &file,
        format!(
            "[127.0.0.1]:{} {}",
            sshd.port,
            std::fs::read_to_string(dir.join("ssh").join("id_plain.pub")).unwrap()
        ),
    )
    .unwrap();
    let e = through(&pg, tunnel(&sshd, SshAuth::Agent, None), None, None)
        .err()
        .unwrap();
    assert!(e.message.contains("ssh-keygen -R"), "{e}");
    std::fs::write(&file, known).unwrap();

    // A tunnel that ends is a connection lost, said as the tunnel's, and the
    // next request connects again.
    let local = free_port();
    let ssh = Ssh {
        local_port: Some(local),
        ..tunnel(&sshd, SshAuth::Agent, None)
    };
    let Target::Server(mut target) = pg_target(&pg, "localhost", "weep", verify()) else {
        unreachable!()
    };
    target.ssh = Some(ssh);
    let mut worker = Worker::spawn(
        Open {
            driver: Driver::Postgresql,
            target: Target::Server(target),
            options: Options::default(),
            auth: Auth::Password,
            password: Some(PASSWORD.to_string()),
            ssh_secret: None,
            home: None,
        },
        || {},
    );
    match worker.wait(Duration::from_secs(30)) {
        Some(Event::Opened(Ok((info, _)))) => {
            assert_eq!(info.link().as_deref(), Some("TLS 1.3, SSH agent-host"))
        }
        other => panic!("{other:?}"),
    }
    #[cfg(not(windows))]
    run(Command::new("pkill")
        .arg("-f")
        .arg(format!("127.0.0.1:{local}:localhost")));
    #[cfg(windows)]
    {
        let pids = tunnel_pids(local);
        assert!(!pids.is_empty(), "no ssh.exe forwards {local}");
        for pid in pids {
            run(Command::new("taskkill").args(["/F", "/PID", &pid.to_string()]));
        }
    }
    std::thread::sleep(Duration::from_millis(300));
    worker.run("SELECT 1", 10);
    let mut closed = None;
    let started = Instant::now();
    while closed.is_none() && started.elapsed() < Duration::from_secs(20) {
        if let Some(Event::Closed(why)) = worker.wait(Duration::from_secs(1)) {
            closed = Some(why);
        }
    }
    match closed {
        Some(Closed::Lost(e)) => assert!(e.message.contains("SSH tunnel"), "{e}"),
        other => panic!("{other:?}"),
    }

    // The tunnel's `ssh` is gone after the connection closes, and after the
    // process holding it is killed (Windows' Job Object, Unix' watchdog).
    {
        let local = free_port();
        let ssh = Ssh {
            local_port: Some(local),
            ..tunnel(&sshd, SshAuth::Agent, None)
        };
        let Target::Server(mut target) = pg_target(&pg, "localhost", "weep", verify()) else {
            unreachable!()
        };
        target.ssh = Some(ssh.clone());
        let mut session = Session::open(
            &Driver::Postgresql,
            &Target::Server(target),
            &Options::default(),
            &password(),
        )
        .unwrap();
        assert_eq!(one(&mut session, "SELECT 1"), "1");
        assert!(!tunnel_pids(local).is_empty());
        drop(session);
        assert!(gone(local), "ssh still forwards {local} after the close");

        let local = free_port();
        let mut holder = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "a_tunnel_held_for_a_parent",
                "--ignored",
                "--nocapture",
            ])
            .env(
                "WEEP_TEST_HOLD",
                format!(
                    "{}|{}|{}",
                    sshd.dir
                        .join(if cfg!(windows) { "ssh.cmd" } else { "ssh" })
                        .display(),
                    sshd.port,
                    local
                ),
            )
            .env("WEEP_TEST_HOLD_TO", pg.port.to_string())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mut out = std::io::BufReader::new(holder.stdout.take().unwrap());
        let mut line = String::new();
        while !line.contains("tunnel up") {
            line.clear();
            use std::io::BufRead;
            assert!(out.read_line(&mut line).unwrap() > 0, "the holder ended");
        }
        assert!(!tunnel_pids(local).is_empty());
        // Killed as Task Manager's End task or `kill -9` kills it: no
        // destructor runs.
        holder.kill().unwrap();
        let _ = holder.wait();
        assert!(gone(local), "ssh outlived the process holding it");
    }
}

/// Run by the test above as a child process: opens a tunnel and waits to
/// be killed.
#[test]
#[ignore = "a helper of the SSH tunnel test"]
fn a_tunnel_held_for_a_parent() {
    let Ok(hold) = std::env::var("WEEP_TEST_HOLD") else {
        return;
    };
    let mut parts = hold.split('|');
    let (program, port, local) = (
        parts.next().unwrap(),
        parts.next().unwrap(),
        parts.next().unwrap(),
    );
    let to: u16 = std::env::var("WEEP_TEST_HOLD_TO").unwrap().parse().unwrap();
    weep_db::ssh::set_program(program.into());
    let ssh = Ssh {
        host: "agent-host".to_string(),
        port: Some(port.parse().unwrap()),
        local_port: Some(local.parse().unwrap()),
        ..Ssh::default()
    };
    let _tunnel = weep_db::ssh::Tunnel::open(&ssh, ("localhost", to), None).unwrap();
    println!("tunnel up");
    std::thread::sleep(Duration::from_secs(120));
}

/// The pids of the `ssh.exe` processes forwarding the local port `local`.
#[cfg(windows)]
fn tunnel_pids(local: u16) -> Vec<u32> {
    let script = format!(
        "Get-CimInstance Win32_Process -Filter \"Name='ssh.exe'\" | Where-Object {{ \
         $_.CommandLine -like '*127.0.0.1:{local}:*' }} | ForEach-Object {{ $_.ProcessId }}"
    );
    run(Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &script]))
        .split_whitespace()
        .filter_map(|pid| pid.parse().ok())
        .collect()
}

/// The pids of the `ssh` processes forwarding the local port `local`.
#[cfg(not(windows))]
fn tunnel_pids(local: u16) -> Vec<u32> {
    // `pgrep` ends with 1 where nothing matches: no `run`.
    let out = Command::new("pgrep")
        .args(["-f", &format!("127.0.0.1:{local}:")])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .filter_map(|pid| pid.parse().ok())
        .collect()
}

/// Whether no `ssh` forwards `local` within a few seconds.
fn gone(local: u16) -> bool {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(5) {
        if tunnel_pids(local).is_empty() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    false
}

/// Step 17's join hints read the catalog an encrypted session and a
/// tunnelled one give: the shared check (`common::join_cardinalities`) on
/// PostgreSQL with `verify-full`, directly and through the SSH tunnel.
#[test]
fn join_hints_on_an_encrypted_and_a_tunnelled_session() {
    let needed = [
        "initdb",
        "postgres",
        "openssl",
        "ssh",
        "sshd",
        "ssh-keygen",
        "ssh-agent",
        "ssh-add",
    ];
    if let Some(absent) = missing(&needed) {
        eprintln!("skipped, the join hints on TLS and SSH: no {absent} on PATH");
        return;
    }
    let holder = tempfile::tempdir().unwrap();
    let dir = holder.path();
    for folder in ["pki", "pg", "ssh"] {
        std::fs::create_dir(dir.join(folder)).unwrap();
    }
    let certs = certs(&dir.join("pki"), "certuser");
    let pg = postgres(&dir.join("pg"), Some(&certs));
    let sshd = sshd(&dir.join("ssh"));
    let host_key = std::fs::read_to_string(sshd.host_key.with_extension("pub")).unwrap();
    std::fs::write(
        sshd.dir.join("known_hosts"),
        format!("[127.0.0.1]:{} {host_key}", sshd.port),
    )
    .unwrap();
    let verify = || ssl(SslMode::VerifyFull, Some(&certs.ca), None);
    let mut admin = scratch::pg(&pg, "localhost", "weep", verify()).unwrap();
    for sql in ["CREATE DATABASE hints_tls", "CREATE DATABASE hints_ssh"] {
        admin.run(sql, 10).unwrap();
    }
    for (database, ssh) in [
        ("hints_tls", None),
        ("hints_ssh", Some(tunnel(&sshd, SshAuth::Agent, None))),
    ] {
        let Target::Server(mut target) = pg_target(&pg, "localhost", "weep", verify()) else {
            unreachable!()
        };
        target.database = Some(database.to_string());
        target.ssh = ssh.clone();
        let mut session = Session::open(
            &Driver::Postgresql,
            &Target::Server(target),
            &Options::default(),
            &password(),
        )
        .unwrap();
        assert!(encrypted(&mut session), "{database}");
        let info = session.info().unwrap();
        assert_eq!(info.tunnel.is_some(), ssh.is_some(), "{database}");
        common::join_cardinalities(&mut session, &Driver::Postgresql);
    }
}

/// The same on MariaDB or MySQL with `VERIFY_IDENTITY` (run with the
/// filter `mysql`, as the other MySQL test).
#[test]
fn mysql_join_hints_on_an_encrypted_session() {
    if let Some(absent) = missing(&["openssl"]).or_else(|| {
        (!(on_path("mariadbd") || on_path("mysqld"))).then(|| "mariadbd or mysqld".to_string())
    }) {
        eprintln!("skipped, MySQL's join hints on TLS: no {absent} on PATH");
        return;
    }
    let holder = tempfile::tempdir().unwrap();
    let dir = holder.path();
    for folder in ["pki", "my"] {
        std::fs::create_dir(dir.join(folder)).unwrap();
    }
    let certs = certs(&dir.join("pki"), "certuser");
    let server = mysql(&dir.join("my"), Some(&certs));
    let none = Credentials {
        auth: Auth::None,
        ..Credentials::default()
    };
    let mut root =
        Session::open(&driver(&server), &root(&server), &Options::default(), &none).unwrap();
    for sql in [
        "CREATE DATABASE hints",
        "GRANT ALL ON hints.* TO 'weep'@'%'",
    ] {
        root.run(sql, 10).unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
    let target = Target::Server(Box::new(ServerTarget {
        host: "localhost".to_string(),
        port: server.port,
        user: Some("weep".to_string()),
        database: Some("hints".to_string()),
        ssl: ssl(SslMode::VerifyFull, Some(&certs.ca), None),
        ..ServerTarget::default()
    }));
    let mut session =
        Session::open(&driver(&server), &target, &Options::default(), &password()).unwrap();
    assert!(!cipher(&mut session).is_empty());
    common::join_cardinalities(&mut session, &driver(&server));
}
