//! WEEP's askpass on its own (`weep_db::ssh::askpass_main`), for the tests'
//! SSH tunnels: the app's executable does the same before anything else.
//!
//! On Windows it is a windowed program as WEEP's release build is, and it
//! attaches to its parent's console first as `ParentConsole` in
//! `crates/weep/src/main.rs` does, so the tests see whether `ssh.exe` reads
//! the answer from such a program's standard output.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn AttachConsole(process_id: u32) -> i32;
}

fn main() {
    #[cfg(windows)]
    // SAFETY: no pointer is passed; a failed attach changes nothing.
    unsafe {
        AttachConsole(u32::MAX);
    }
    std::process::exit(weep_db::ssh::askpass_main().unwrap_or(2));
}
