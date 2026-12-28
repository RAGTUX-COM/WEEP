//! The launcher: the one process a `weep.http` row starts, WEEP's own
//! program called with `--weep-http` ([`main`]). It reads the request
//! file and its environments, sends the request (or each of the file's in
//! order) and prints the response for the run tab. Stopping the run kills
//! the process, and with it the connection.
//!
//! What it prints of the request is the request line as written, never a
//! resolved value; a failure's words go through the request's mask.

use crate::call::Call;
use crate::parse::Request;
use crate::resolve::{resolve, Options, Source};
use crate::send::{send, Outcome, Settings};
use crate::{env, parse, rows, show};
use std::ffi::OsString;
use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

/// The program a row's command starts: `WEEP_HTTP_LAUNCHER` where set (the
/// tests' and probes' way to point at a launcher of their own), else WEEP
/// itself.
pub fn program() -> PathBuf {
    std::env::var_os("WEEP_HTTP_LAUNCHER")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok())
        .unwrap_or_else(|| PathBuf::from("weep"))
}

/// Runs the launcher when `args` (a process's, without its own name) are
/// its call, and gives the exit code; `None` for any other command line.
pub fn main(args: &[OsString]) -> Option<i32> {
    if args.first().and_then(|a| a.to_str()) != Some(crate::call::FLAG) {
        return None;
    }
    let Some(call) = Call::parse_os(args) else {
        eprintln!("weep --weep-http: --root <dir> --file <file> [--request <name|#n>] [--environment <name>]");
        return Some(2);
    };
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    Some(run(&call, &mut out))
}

/// Sends what `call` names and writes what the run tab shows to `out`.
/// 0 when every request was answered (whatever the status), 1 when one
/// was not sent or not answered, 2 when the call names nothing to send.
pub fn run(call: &Call, out: &mut dyn Write) -> i32 {
    let text = match std::fs::read_to_string(&call.file) {
        Ok(text) => text,
        Err(e) => {
            let _ = writeln!(out, "{} could not be read: {e}", call.file.display());
            return 2;
        }
    };
    let file = parse::parse(&text);
    let environments = env::read(&call.file, &call.root);
    for (path, why) in &environments.problems {
        let _ = writeln!(out, "{} is not read: {why}", path.display());
    }
    let environment = match &call.environment {
        Some(name) => match environments.get(name) {
            Some(variables) => Some(variables),
            None => {
                let known = environments.names();
                let _ = if known.is_empty() {
                    writeln!(
                        out,
                        "Not sent: no environment \"{name}\": no {} or {} is beside the file or above it.",
                        env::PUBLIC,
                        env::PRIVATE
                    )
                } else {
                    writeln!(
                        out,
                        "Not sent: no environment \"{name}\". The file's environments: {}.",
                        known.join(", ")
                    )
                };
                return 2;
            }
        },
        None => None,
    };
    let requests: Vec<&Request> = match &call.request {
        Some(pick) => match file.pick(pick) {
            Some(request) => vec![request],
            None => {
                let _ = writeln!(
                    out,
                    "Not sent: no request {} in {} (it has {}). Save the file if you changed it.",
                    pick.text(),
                    call.file.display(),
                    file.requests.len()
                );
                return 2;
            }
        },
        None => file.requests.iter().collect(),
    };
    if requests.is_empty() {
        let _ = writeln!(out, "{} has no request.", call.file.display());
        return 2;
    }
    let source = Source {
        file: &file,
        path: &call.file,
        root: &call.root,
        environment,
        options: Options {
            outside_files: call.outside_files,
            system_environment: call.system_environment,
        },
    };
    let mut settings = Settings {
        follow_redirects: call.follow_redirects,
        ca_file: call.ca_file.clone(),
        ..Settings::default()
    };
    // The certificate's check: off only by the private file's word.
    let check = environment.map_or(env::HostCheck::Verify, |e| e.host_check());
    settings.verify_certificates = check != env::HostCheck::Skip;
    let chosen = call.environment.as_deref().unwrap_or("");
    let mut tls_notes = Vec::new();
    match check {
        env::HostCheck::Verify => {}
        env::HostCheck::Skip => tls_notes.push(format!(
            "The server's certificate is not checked: the environment \"{chosen}\" in {} says \"verifyHostCertificate\": false.",
            env::PRIVATE
        )),
        env::HostCheck::PublicIgnored => tls_notes.push(format!(
            "\"{}\" in {} is not read: only {} may turn the certificate's check off. The certificate is checked.",
            env::SSL,
            env::PUBLIC,
            env::PRIVATE
        )),
    }
    if environment.is_some_and(|e| e.names_client_certificate()) {
        tls_notes.push(format!(
            "The client certificate \"{}\" names is not sent: WEEP sends none.",
            env::SSL
        ));
    }
    if let Some(seconds) = call.timeout {
        settings.timeout = Duration::from_secs(seconds);
        settings.connection_timeout = Duration::from_secs(seconds);
    }
    let mut failed = false;
    let many = requests.len() > 1;
    for (ix, request) in requests.iter().enumerate() {
        if ix > 0 {
            let _ = writeln!(out);
        }
        if many {
            let _ = writeln!(out, "### {}", rows::row_name(&call.file, request));
        }
        let _ = writeln!(out, "{}", request.written());
        let resolved = match resolve(request, &source) {
            Ok(resolved) => resolved,
            Err(refusal) => {
                let _ = writeln!(out, "{refusal}");
                failed = true;
                continue;
            }
        };
        for note in &resolved.notes {
            let _ = writeln!(out, "{note}");
        }
        if is_https(&resolved.url) {
            for note in &tls_notes {
                let _ = writeln!(out, "{note}");
            }
        } else if check == env::HostCheck::Skip
            && settings.follow_redirects
            && !resolved.no_redirect
        {
            // The agent's check is off for a redirect's host too: said
            // before it can happen.
            let _ = writeln!(
                out,
                "A redirect to https is followed without checking the server's certificate: the environment \"{chosen}\" in {} says \"verifyHostCertificate\": false.",
                env::PRIVATE
            );
        }
        let _ = writeln!(out);
        let _ = out.flush();
        match send(resolved, settings.clone()).wait(&|| false) {
            Outcome::Response(response) => {
                let _ = write!(out, "{}", show::shown(&response));
            }
            Outcome::Failed(why) => {
                let _ = writeln!(out, "No response: {why}");
                failed = true;
            }
            Outcome::Cancelled => {
                let _ = writeln!(out, "Cancelled");
                failed = true;
            }
        }
        let _ = out.flush();
    }
    i32::from(failed)
}

/// Whether a request's own address is an `https` one, however written.
fn is_https(url: &str) -> bool {
    url.get(..6)
        .is_some_and(|start| start.eq_ignore_ascii_case("https:"))
}
