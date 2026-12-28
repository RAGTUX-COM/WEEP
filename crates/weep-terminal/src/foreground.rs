//! Which program a terminal's shell has in the foreground (M13), as the
//! system tells it without asking the shell: the process group its terminal
//! belongs to now. Windows has no such thing: there a shell is busy while it
//! has a process of its own.

/// The shells, by their program's name: at the prompt of one, nothing would
/// be missed.
const SHELLS: [&str; 16] = [
    "ash",
    "bash",
    "cmd",
    "csh",
    "dash",
    "elvish",
    "fish",
    "ksh",
    "mksh",
    "nu",
    "oksh",
    "powershell",
    "pwsh",
    "sh",
    "tcsh",
    "zsh",
];

fn names_a_shell(name: &str) -> bool {
    let name = name.strip_prefix('-').unwrap_or(name);
    let name = name.strip_suffix(".exe").unwrap_or(name);
    SHELLS.contains(&name) || name == "xonsh"
}

/// Whether the process `pid` runs a shell (now: `exec` makes it another).
pub fn is_shell(pid: u32) -> bool {
    name(pid).is_some_and(|name| names_a_shell(&name))
}

/// Whether the terminal of the process `pid` runs something other than a
/// shell at its prompt.
#[cfg(unix)]
pub fn busy(pid: u32) -> bool {
    match group(pid) {
        Some(group) => group != pid || !is_shell(pid),
        None => false,
    }
}

/// The process group in the foreground of `pid`'s terminal.
#[cfg(target_os = "linux")]
pub fn group(pid: u32) -> Option<u32> {
    foreground_in(&std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
}

/// The foreground process group in a `/proc/<pid>/stat` line: `pid (comm)
/// state ppid pgrp session tty_nr tpgid ...`, the name with any character
/// in it; none for a process without a terminal (`-1`).
#[cfg(any(target_os = "linux", test))]
fn foreground_in(stat: &str) -> Option<u32> {
    let (_, rest) = stat.rsplit_once(')')?;
    let group: i32 = rest.split_whitespace().nth(5)?.parse().ok()?;
    u32::try_from(group).ok().filter(|g| *g > 0)
}

/// The program's name of the process `pid`.
#[cfg(target_os = "linux")]
pub fn name(pid: u32) -> Option<String> {
    let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    Some(name.trim_end().to_string())
}

#[cfg(target_os = "macos")]
fn info(pid: u32) -> Option<libc::proc_bsdinfo> {
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::zeroed();
    // SAFETY: the buffer is the struct this flavor fills, its size passed
    // in; it is read only when the whole of it was written.
    unsafe {
        let got = libc::proc_pidinfo(
            i32::try_from(pid).ok()?,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        );
        (got == size).then(|| info.assume_init())
    }
}

/// The process group in the foreground of `pid`'s terminal.
#[cfg(target_os = "macos")]
pub fn group(pid: u32) -> Option<u32> {
    info(pid)
        .map(|i| i.e_tpgid)
        .filter(|g| i32::try_from(*g).is_ok_and(|g| g > 0))
}

/// The program's name of the process `pid`.
#[cfg(target_os = "macos")]
pub fn name(pid: u32) -> Option<String> {
    let info = info(pid)?;
    let bytes: Vec<u8> = info
        .pbi_comm
        .iter()
        .map(|c| *c as u8)
        .take_while(|c| *c != 0)
        .collect();
    let name = String::from_utf8_lossy(&bytes).into_owned();
    (!name.is_empty()).then_some(name)
}

/// Whether no process of `group` is left.
#[cfg(unix)]
pub fn group_gone(group: u32) -> bool {
    let Some(group) = i32::try_from(group).ok().filter(|g| *g > 1) else {
        return false;
    };
    // SAFETY: signal 0 sends nothing, it only looks.
    let sent = unsafe { libc::kill(-group, 0) };
    sent != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn group(_pid: u32) -> Option<u32> {
    None
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn name(_pid: u32) -> Option<String> {
    None
}

#[cfg(not(unix))]
pub fn group_gone(_group: u32) -> bool {
    false
}

/// The processes with their parents, from Toolhelp's snapshot.
#[cfg(windows)]
pub fn busy(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    // SAFETY: the entry's size is set as the calls ask, the handle is
    // checked and closed once.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        let mut busy = false;
        while more && !busy {
            busy = entry.th32ParentProcessID == pid;
            more = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
        busy
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shells_by_name() {
        for name in ["zsh", "-zsh", "pwsh.exe", "fish"] {
            assert!(names_a_shell(name), "{name}");
        }
        for name in ["claude", "node", "ssh", ""] {
            assert!(!names_a_shell(name), "{name}");
        }
    }

    #[test]
    fn the_foreground_group_of_a_stat_line() {
        let stat = "839842 (bash) S 837142 839842 839842 34823 993935 4194304 1 0";
        assert_eq!(foreground_in(stat), Some(993935));
        // A name may hold spaces and brackets.
        let odd = "7 (a) b (c) R 1 7 7 34816 7 0";
        assert_eq!(foreground_in(odd), Some(7));
        // No terminal, or a line cut short.
        assert_eq!(foreground_in("9 (cron) S 1 9 9 0 -1 4194560"), None);
        assert_eq!(foreground_in("9 (cron) S 1"), None);
        assert_eq!(foreground_in(""), None);
    }
}
