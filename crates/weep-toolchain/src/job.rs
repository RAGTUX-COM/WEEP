//! A process and everything it starts, ended as one on Windows: a Job
//! Object that kills its processes when its last handle closes (the web
//! pack's review B6 and A5, `docs/web/debug.md`, "Leftovers").
//!
//! Unix has process groups for this, which the standard library sets up
//! (`process_group(0)`); Windows has none, and `taskkill /T` finds a tree
//! only through processes still running, so what a tool started is out of
//! its reach once the tool itself has exited. A job holds every process
//! started inside it, whatever became of its parent, and the kernel closes
//! the job's handle when WEEP ends however it ends, so the job also stands
//! for the watchdog the Unix side needs.
//!
//! The process is started suspended, put in the job, then let run, so
//! nothing it starts is outside the job. The handle is not inheritable:
//! no other process holds the job open past WEEP.

use std::io;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command};
use windows_sys::Win32::Foundation::{
    CloseHandle, FALSE, HANDLE, INVALID_HANDLE_VALUE, STILL_ACTIVE,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Module32FirstW, Module32NextW, Thread32First, Thread32Next,
    MODULEENTRY32W, TH32CS_SNAPMODULE, TH32CS_SNAPMODULE32, TH32CS_SNAPTHREAD, THREADENTRY32,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, OpenThread, ResumeThread, CREATE_SUSPENDED,
    PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, THREAD_SUSPEND_RESUME,
};

/// A Job Object whose processes die when it is closed (dropped, or WEEP
/// gone), unless [`Job::let_go`] says otherwise first.
pub struct Job {
    handle: HANDLE,
}

// The handle is the kernel's; the calls made on it are safe from any thread.
unsafe impl Send for Job {}
unsafe impl Sync for Job {}

impl Job {
    /// Starts `command` with the creation `flags` it needs (they replace
    /// any set before) and puts the process in a job of its own before it
    /// runs. The job is `None` where one could not be made or joined (an
    /// old Windows without nested jobs): the process then runs as
    /// `spawn` would have run it, and its owner falls back on whatever it
    /// did before.
    pub fn spawn(command: &mut Command, flags: u32) -> io::Result<(Child, Option<Job>)> {
        command.creation_flags(flags | CREATE_SUSPENDED);
        let mut child = command.spawn()?;
        let job = Job::new().and_then(|job| job.assign(&child).map(|()| job));
        if let Err(e) = resume_main(&child).or_else(|_| resume(child.id())) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
        Ok((child, job.ok()))
    }

    fn new() -> io::Result<Job> {
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = Job { handle };
        job.limit(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE)?;
        Ok(job)
    }

    fn limit(&self, flags: u32) -> io::Result<()> {
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        info.BasicLimitInformation.LimitFlags = flags;
        let ok = unsafe {
            SetInformationJobObject(
                self.handle,
                JobObjectExtendedLimitInformation,
                &info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION as *const core::ffi::c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        match ok {
            0 => Err(io::Error::last_os_error()),
            _ => Ok(()),
        }
    }

    fn assign(&self, child: &Child) -> io::Result<()> {
        let process = child.as_raw_handle() as HANDLE;
        match unsafe { AssignProcessToJobObject(self.handle, process) } {
            0 => Err(io::Error::last_os_error()),
            _ => Ok(()),
        }
    }

    /// Kills every process in the job now.
    pub fn kill(&self) {
        unsafe {
            TerminateJobObject(self.handle, 1);
        }
    }

    /// Whether the process `pid` runs in this job (or in a job inside it).
    pub fn holds(&self, pid: u32) -> bool {
        // The full query right first: Windows takes the limited one, Wine
        // only the full one; a process that grants neither is not ours.
        let process = [PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION]
            .into_iter()
            .map(|access| unsafe { OpenProcess(access, FALSE, pid) })
            .find(|process| !process.is_null());
        let Some(process) = process else {
            return false;
        };
        let mut inside = FALSE;
        let ok = unsafe { IsProcessInJob(process, self.handle, &mut inside) };
        unsafe {
            CloseHandle(process);
        }
        ok != 0 && inside != 0
    }

    /// Closes the job without killing what is left in it: what a Unix
    /// process group's leftovers get when nothing kills the group.
    pub fn let_go(self) {
        self.outlived();
    }

    /// From now on what is in the job outlives it: only [`Job::kill`] ends
    /// it, not the job's closing nor WEEP's end.
    pub fn outlived(&self) {
        let _ = self.limit(0);
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.handle);
        }
    }
}

/// Whether the process `pid` is still running (a test's question, and a
/// caller's that holds no handle of it).
pub fn alive(pid: u32) -> bool {
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid) };
    if process.is_null() {
        return false;
    }
    let mut code = 0u32;
    let ok = unsafe { GetExitCodeProcess(process, &mut code) };
    unsafe {
        CloseHandle(process);
    }
    ok != 0 && code == STILL_ACTIVE as u32
}

/// Whether the process `pid` has a module named `name` loaded (its file
/// name, case ignored: `coreclr.dll` in a .NET program). False when the
/// process cannot be looked into.
pub fn has_module(pid: u32, name: &str) -> bool {
    let snapshot =
        unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid) };
    if snapshot == INVALID_HANDLE_VALUE {
        return false;
    }
    let mut entry: MODULEENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<MODULEENTRY32W>() as u32;
    let mut found = false;
    let mut more = unsafe { Module32FirstW(snapshot, &mut entry) } != 0;
    while more && !found {
        let len = entry
            .szModule
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.szModule.len());
        found = String::from_utf16_lossy(&entry.szModule[..len]).eq_ignore_ascii_case(name);
        more = unsafe { Module32NextW(snapshot, &mut entry) } != 0;
    }
    unsafe {
        CloseHandle(snapshot);
    }
    found
}

/// Lets a process started suspended run: its one thread resumed, by the
/// handle the standard library keeps. A snapshot of every thread of the
/// system ([`resume`]) took 0.5 to 0.8 s with five started at once on a
/// busy machine, past a pack call's budget.
fn resume_main(child: &Child) -> io::Result<()> {
    use std::os::windows::process::ChildExt;
    let thread = child.main_thread_handle().as_raw_handle() as HANDLE;
    match unsafe { ResumeThread(thread) } {
        u32::MAX => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}

/// [`resume_main`]'s fallback: every thread of `pid`, found in a snapshot.
fn resume(pid: u32) -> io::Result<()> {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let mut entry: THREADENTRY32 = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
    let mut resumed = 0;
    let mut more = unsafe { Thread32First(snapshot, &mut entry) } != 0;
    while more {
        if entry.th32OwnerProcessID == pid {
            let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, FALSE, entry.th32ThreadID) };
            if !thread.is_null() {
                if unsafe { ResumeThread(thread) } != u32::MAX {
                    resumed += 1;
                }
                unsafe {
                    CloseHandle(thread);
                }
            }
        }
        more = unsafe { Thread32Next(snapshot, &mut entry) } != 0;
    }
    unsafe {
        CloseHandle(snapshot);
    }
    match resumed {
        0 => Err(io::Error::other(
            "the process started suspended could not be resumed",
        )),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    //! Each test starts this test binary again in a role (`WEEP_JOB_ROLE`):
    //! a sleeper, or a parent that starts a sleeper, says its id and exits,
    //! so what is left behind is a process whose parent is gone.
    use super::*;
    use std::io::Write;
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const ROLE: &str = "WEEP_JOB_ROLE";

    /// The roles, when this binary was started as one; else nothing.
    #[test]
    #[allow(clippy::zombie_processes)] // the sleeper is to outlive its parent
    fn role() {
        match std::env::var(ROLE).as_deref() {
            Ok("sleep") => std::thread::sleep(Duration::from_secs(60)),
            Ok("parent") => {
                let child = me("sleep").spawn().unwrap();
                say(child.id());
            }
            Ok("owner") => {
                // A job's owner that will be killed with the job open: its
                // sleeper must die with it.
                let mut command = me("parent");
                command.stdout(Stdio::piped());
                let (mut child, job) = Job::spawn(&mut command, CREATE_NO_WINDOW).unwrap();
                assert!(job.is_some());
                say(orphan(child.stdout.as_mut().unwrap()));
                let _ = child.wait();
                std::thread::sleep(Duration::from_secs(60));
                drop(job);
            }
            _ => {}
        }
    }

    fn say(pid: u32) {
        let mut out = std::io::stdout();
        let _ = writeln!(out, "pid={pid}");
        let _ = out.flush();
    }

    /// The id a role says on `out`, read up to the end of its line: the
    /// sleeper holds the pipe open (on Windows a child inherits its
    /// parent's standard handles), so the pipe's end does not come.
    fn orphan(out: &mut impl std::io::Read) -> u32 {
        let mut said = Vec::new();
        let mut byte = [0u8; 1];
        while out.read(&mut byte).unwrap_or(0) == 1 {
            said.push(byte[0]);
            let text = String::from_utf8_lossy(&said);
            if let Some((_, rest)) = text.rsplit_once("pid=") {
                if let Some((digits, _)) = rest.split_once(|c: char| !c.is_ascii_digit()) {
                    return digits.parse().unwrap();
                }
            }
        }
        panic!("no process id in {:?}", String::from_utf8_lossy(&said))
    }

    fn me(role: &str) -> Command {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "job::tests::role",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(ROLE, role)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    /// A parent started in a job, run to its end: the job and the id of
    /// the sleeper it left.
    fn parent_in_a_job() -> (Option<Job>, u32) {
        let mut command = me("parent");
        command.stdout(Stdio::piped());
        let (mut child, job) = Job::spawn(&mut command, CREATE_NO_WINDOW).unwrap();
        let orphan = orphan(child.stdout.as_mut().unwrap());
        let _ = child.wait();
        (job, orphan)
    }

    fn ends_soon(pid: u32) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if !alive(pid) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    #[test]
    fn a_kill_reaches_what_a_gone_parent_left() {
        let (job, orphan) = parent_in_a_job();
        let job = job.expect("a job");
        assert!(alive(orphan));
        assert!(job.holds(orphan));
        let mut outside = me("sleep").spawn().unwrap();
        assert!(!job.holds(outside.id()));
        job.kill();
        assert!(alive(outside.id()));
        let _ = outside.kill();
        let _ = outside.wait();
        assert!(ends_soon(orphan));
    }

    #[test]
    fn an_outlived_job_still_kills() {
        let (job, orphan) = parent_in_a_job();
        let job = job.expect("a job");
        job.outlived();
        assert!(alive(orphan));
        job.kill();
        assert!(ends_soon(orphan));
    }

    #[test]
    fn a_dropped_job_kills_and_one_let_go_does_not() {
        let (job, orphan) = parent_in_a_job();
        assert!(job.is_some());
        drop(job);
        assert!(ends_soon(orphan));

        let (job, orphan) = parent_in_a_job();
        job.expect("a job").let_go();
        std::thread::sleep(Duration::from_millis(300));
        let left = alive(orphan);
        let _ = Command::new("taskkill")
            .args(["/PID", &orphan.to_string(), "/F"])
            .output();
        assert!(left);
    }

    /// The owner of a job killed outright (WEEP ended from the task
    /// manager): the kernel closes its handle and the job's processes die.
    #[test]
    fn the_job_dies_with_its_owner() {
        let mut owner = me("owner").stdout(Stdio::piped()).spawn().unwrap();
        let orphan = orphan(owner.stdout.as_mut().unwrap());
        assert!(alive(orphan));
        owner.kill().unwrap();
        owner.wait().unwrap();
        assert!(ends_soon(orphan));
    }

    #[test]
    fn a_processs_modules_are_known_by_name() {
        let me = std::process::id();
        assert!(has_module(me, "KERNEL32.DLL"));
        assert!(has_module(me, "kernel32.dll"));
        assert!(!has_module(me, "coreclr.dll"));
        assert!(!has_module(u32::MAX - 1, "kernel32.dll"));
    }
}
