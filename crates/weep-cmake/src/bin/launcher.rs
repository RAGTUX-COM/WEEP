//! The launcher on its own (`weep_cmake::launcher`): what WEEP does when
//! called with `--weep-cmake`, for the tests against the real CMake and
//! for a probe (`WEEP_CMAKE_LAUNCHER`).

fn main() {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    std::process::exit(weep_cmake::launcher::main(&args).unwrap_or(2));
}
