//! The launcher as a program of its own: what WEEP itself does when it is
//! called with `--weep-http`, for the tests and for a probe
//! (`WEEP_HTTP_LAUNCHER`).

fn main() {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    std::process::exit(weep_http::launcher::main(&args).unwrap_or(2));
}
