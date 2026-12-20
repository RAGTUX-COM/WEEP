//! A named pipe's client end on Windows: where a server adapter listens
//! there (`docs/web/debug.md`, "A server adapter"; the review's B5).
//!
//! Node (js-debug's `dapDebugServer.js` given a path) makes the pipe with
//! its first instance claimed exclusively and Windows' default rights for a
//! pipe: full control for its owner, the administrators and the system,
//! reading only for everyone else, so no other user can send the debugger a
//! request, as no other user could enter the Unix socket's folder. The name
//! carries 64 random bits, so none can be taken first to make the server
//! fail; and WEEP checks that the process at the other end is the server's
//! own (in its job) before it says a word.
//!
//! The handle is opened for overlapped I/O: on a handle opened for
//! synchronous I/O Windows serialises every call, so the reader thread's
//! blocked read would hold up every write. Each half waits on its own event
//! and on the connection's "closed" event, which is how a [`super::Closer`]
//! ends a read in another thread.
//!
//! The decisions are plain functions tested on every platform; the rest
//! runs only on Windows.

/// What an error opening the pipe means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OnOpen {
    /// Every instance is taken by a connection: wait for one.
    WaitForInstance,
    /// Anything else: the server is not there.
    Fail,
}

const ERROR_BROKEN_PIPE: i32 = 109;
const ERROR_NO_DATA: i32 = 232;
const ERROR_PIPE_BUSY: i32 = 231;
const ERROR_PIPE_NOT_CONNECTED: i32 = 233;
const ERROR_OPERATION_ABORTED: i32 = 995;

/// What to do when opening the pipe failed with the Windows error `code`.
/// A pipe that is not found is not waited for: the server has said it
/// listens, so it has gone.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn on_open(code: Option<i32>) -> OnOpen {
    match code {
        Some(ERROR_PIPE_BUSY) => OnOpen::WaitForInstance,
        _ => OnOpen::Fail,
    }
}

/// Whether a read that failed with `code` is the connection's end: the
/// server closed it or went, or it was closed here.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn is_end(code: Option<i32>) -> bool {
    matches!(
        code,
        Some(
            ERROR_BROKEN_PIPE | ERROR_NO_DATA | ERROR_PIPE_NOT_CONNECTED | ERROR_OPERATION_ABORTED
        )
    )
}

/// A pipe's name no other process can guess: WEEP's process id, a count,
/// and 64 bits of the system's randomness.
pub(crate) fn name(pid: u32, n: u32, secret: u64) -> String {
    format!(r"\\.\pipe\weep-dap-{pid}-{n}-{secret:016x}")
}

/// 64 bits no other process can predict, without a crate for it: the
/// standard library's hash keys come from the system's random source.
pub(crate) fn secret() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u32(std::process::id());
    hasher.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0),
    );
    hasher.finish()
}

/// Whether the process at the server's end of the pipe, `peer`, is the
/// server WEEP started (`server`) or one it started: by the job when the
/// server has one (`in_job`), else by its id alone.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn peer_is_ours(peer: u32, server: u32, in_job: Option<bool>) -> bool {
    in_job.unwrap_or(peer == server)
}

#[cfg(windows)]
pub(crate) use windows::{connect, Pipe};

#[cfg(windows)]
mod windows {
    use super::{is_end, on_open, OnOpen};
    use std::ffi::OsStr;
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::Arc;
    use std::time::Instant;
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_IO_PENDING, FALSE, GENERIC_READ, GENERIC_WRITE, HANDLE,
        INVALID_HANDLE_VALUE, TRUE, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, OPEN_EXISTING,
        SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
    };
    use windows_sys::Win32::System::Pipes::{GetNamedPipeServerProcessId, WaitNamedPipeW};
    use windows_sys::Win32::System::Threading::{
        CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE,
    };
    use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

    /// An owned kernel handle.
    struct Owned(HANDLE);

    // Kernel handles may be used from any thread.
    unsafe impl Send for Owned {}
    unsafe impl Sync for Owned {}

    impl Drop for Owned {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    fn event() -> io::Result<Owned> {
        // Manual reset: a read or write sets it back itself when it starts.
        let handle = unsafe { CreateEventW(std::ptr::null(), TRUE, FALSE, std::ptr::null()) };
        match handle.is_null() {
            true => Err(io::Error::last_os_error()),
            false => Ok(Owned(handle)),
        }
    }

    /// One connection to a pipe: the handle and the event that closes it.
    pub(crate) struct Pipe {
        handle: Owned,
        closed: Owned,
    }

    impl Pipe {
        /// The id of the process at the server's end.
        pub fn server_pid(&self) -> io::Result<u32> {
            let mut pid = 0u32;
            match unsafe { GetNamedPipeServerProcessId(self.handle.0, &mut pid) } {
                0 => Err(io::Error::last_os_error()),
                _ => Ok(pid),
            }
        }

        /// Ends the connection's reads and writes, here and in every
        /// thread: the closed event stays set, so a read started after it
        /// ends at once too. The handle itself closes with its last half.
        pub fn close(&self) {
            unsafe {
                SetEvent(self.closed.0);
                CancelIoEx(self.handle.0, std::ptr::null());
            }
        }

        /// The two halves, each with an event of its own.
        pub fn halves(self: &Arc<Pipe>) -> io::Result<(Half, Half)> {
            Ok((
                Half {
                    pipe: self.clone(),
                    event: event()?,
                },
                Half {
                    pipe: self.clone(),
                    event: event()?,
                },
            ))
        }
    }

    /// Opens the pipe `name` for reading and writing, waiting for a free
    /// instance until `deadline`. The server may not impersonate WEEP
    /// beyond identifying it.
    pub(crate) fn connect(name: &OsStr, deadline: Instant) -> io::Result<Arc<Pipe>> {
        let wide: Vec<u16> = name.encode_wide().chain(Some(0)).collect();
        loop {
            let handle = unsafe {
                CreateFileW(
                    wide.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    0,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                    std::ptr::null_mut(),
                )
            };
            if handle != INVALID_HANDLE_VALUE {
                return Ok(Arc::new(Pipe {
                    handle: Owned(handle),
                    closed: event()?,
                }));
            }
            let error = io::Error::last_os_error();
            let left = deadline.saturating_duration_since(Instant::now());
            match on_open(error.raw_os_error()) {
                OnOpen::WaitForInstance if !left.is_zero() => unsafe {
                    WaitNamedPipeW(wide.as_ptr(), left.as_millis().clamp(1, 60_000) as u32);
                },
                _ => return Err(error),
            }
        }
    }

    /// The reading or the writing half of a connection.
    pub(crate) struct Half {
        pipe: Arc<Pipe>,
        event: Owned,
    }

    impl Half {
        /// One overlapped read or write, waited for, or cancelled when the
        /// connection is closed meanwhile.
        fn transfer(&self, read: bool, buf: *mut u8, len: usize) -> io::Result<usize> {
            let handle = self.pipe.handle.0;
            let len = len.min(u32::MAX as usize) as u32;
            let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
            overlapped.hEvent = self.event.0;
            let started = unsafe {
                match read {
                    true => ReadFile(handle, buf, len, std::ptr::null_mut(), &mut overlapped),
                    false => WriteFile(handle, buf, len, std::ptr::null_mut(), &mut overlapped),
                }
            };
            if started == 0 {
                let code = unsafe { GetLastError() };
                if code != ERROR_IO_PENDING {
                    return Err(io::Error::from_raw_os_error(code as i32));
                }
                let events = [self.event.0, self.pipe.closed.0];
                let woken = unsafe { WaitForMultipleObjects(2, events.as_ptr(), FALSE, INFINITE) };
                if woken != WAIT_OBJECT_0 {
                    unsafe {
                        CancelIoEx(handle, &overlapped);
                    }
                }
            }
            // Waited for even after a cancel: the system writes into
            // `overlapped` and the buffer until the call is done.
            let mut done = 0u32;
            match unsafe { GetOverlappedResult(handle, &overlapped, &mut done, TRUE) } {
                0 => Err(io::Error::last_os_error()),
                _ => Ok(done as usize),
            }
        }

        fn is_closed(&self) -> bool {
            use windows_sys::Win32::System::Threading::WaitForSingleObject;
            unsafe { WaitForSingleObject(self.pipe.closed.0, 0) == WAIT_OBJECT_0 }
        }
    }

    impl io::Read for Half {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.is_closed() || buf.is_empty() {
                return Ok(0);
            }
            match self.transfer(true, buf.as_mut_ptr(), buf.len()) {
                Err(e) if is_end(e.raw_os_error()) => Ok(0),
                other => other,
            }
        }
    }

    impl io::Write for Half {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.is_closed() {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            self.transfer(false, buf.as_ptr() as *mut u8, buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[cfg(test)]
    mod tests {
        //! Against a pipe server of the test's own, the one end a test can
        //! make without Node.
        use super::*;
        use std::io::{Read, Write};
        use std::os::windows::io::FromRawHandle;
        use std::time::Duration;
        use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
        use windows_sys::Win32::System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
        };

        /// A one-instance pipe server that echoes what it reads, line by
        /// line, until the client goes; the pipe exists when this returns.
        fn echo_server(name: &str) -> std::thread::JoinHandle<()> {
            let wide: Vec<u16> = OsStr::new(name).encode_wide().chain(Some(0)).collect();
            let handle = unsafe {
                CreateNamedPipeW(
                    wide.as_ptr(),
                    PIPE_ACCESS_DUPLEX,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                    1,
                    4096,
                    4096,
                    0,
                    std::ptr::null(),
                )
            };
            assert_ne!(
                handle,
                INVALID_HANDLE_VALUE,
                "{}",
                io::Error::last_os_error()
            );
            let handle = handle as usize;
            std::thread::spawn(move || {
                let handle = handle as HANDLE;
                unsafe {
                    ConnectNamedPipe(handle, std::ptr::null_mut());
                }
                let mut file = unsafe { std::fs::File::from_raw_handle(handle as _) };
                let mut buf = [0u8; 256];
                loop {
                    match file.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if file.write_all(&buf[..n]).is_err() {
                                break;
                            }
                        }
                    }
                }
            })
        }

        fn fresh_name() -> String {
            super::super::name(std::process::id(), 7, super::super::secret())
        }

        #[test]
        fn a_write_goes_while_a_read_waits_and_close_ends_the_read() {
            let name = fresh_name();
            let server = echo_server(&name);
            let deadline = Instant::now() + Duration::from_secs(5);
            let pipe = connect(OsStr::new(&name), deadline).unwrap();
            assert_eq!(pipe.server_pid().unwrap(), std::process::id());
            let (mut reader, mut writer) = pipe.halves().unwrap();
            // The reader waits before anything is written: on a handle
            // for synchronous I/O the write below would wait behind it.
            let (tx, rx) = std::sync::mpsc::channel();
            let reading = std::thread::spawn(move || {
                let mut got = Vec::new();
                let mut buf = [0u8; 64];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            got.extend_from_slice(&buf[..n]);
                            let _ = tx.send(got.clone());
                        }
                        Err(e) => panic!("{e}"),
                    }
                }
                got
            });
            std::thread::sleep(Duration::from_millis(100));
            writer.write_all(b"ping\n").unwrap();
            let echoed = rx.recv_timeout(Duration::from_secs(5)).expect("the echo");
            assert_eq!(echoed, b"ping\n");
            // Closed here: the reader's waiting read ends as the stream's end.
            pipe.close();
            let got = reading.join().unwrap();
            assert_eq!(got, b"ping\n");
            assert!(writer.write_all(b"more").is_err());
            drop(writer);
            drop(pipe);
            server.join().unwrap();
        }

        #[test]
        fn the_servers_end_is_the_streams_end() {
            let name = fresh_name();
            let wide: Vec<u16> = OsStr::new(&name).encode_wide().chain(Some(0)).collect();
            let handle = unsafe {
                CreateNamedPipeW(
                    wide.as_ptr(),
                    PIPE_ACCESS_DUPLEX,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                    1,
                    4096,
                    4096,
                    0,
                    std::ptr::null(),
                )
            };
            assert_ne!(handle, INVALID_HANDLE_VALUE);
            let pipe = connect(OsStr::new(&name), Instant::now() + Duration::from_secs(5)).unwrap();
            unsafe {
                CloseHandle(handle);
            }
            let (mut reader, _writer) = pipe.halves().unwrap();
            let mut buf = [0u8; 8];
            assert_eq!(reader.read(&mut buf).unwrap(), 0);
        }

        #[test]
        fn a_pipe_no_one_made_is_not_waited_for() {
            let started = Instant::now();
            let name = fresh_name();
            let result = connect(OsStr::new(&name), started + Duration::from_secs(10));
            assert!(result.is_err());
            assert!(started.elapsed() < Duration::from_secs(5));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ERROR_FILE_NOT_FOUND: i32 = 2;

    #[test]
    fn a_busy_pipe_is_waited_for_and_nothing_else() {
        assert_eq!(on_open(Some(ERROR_PIPE_BUSY)), OnOpen::WaitForInstance);
        assert_eq!(on_open(Some(ERROR_FILE_NOT_FOUND)), OnOpen::Fail);
        assert_eq!(on_open(Some(5)), OnOpen::Fail);
        assert_eq!(on_open(None), OnOpen::Fail);
    }

    #[test]
    fn a_closed_or_broken_pipe_is_the_streams_end() {
        for code in [109, 232, 233, 995] {
            assert!(is_end(Some(code)), "{code}");
        }
        assert!(!is_end(Some(5)));
        assert!(!is_end(None));
    }

    #[test]
    fn a_pipes_name_is_one_no_one_can_guess() {
        let a = name(1234, 0, secret());
        let b = name(1234, 0, secret());
        assert!(a.starts_with(r"\\.\pipe\weep-dap-1234-0-"), "{a}");
        assert_ne!(a, b);
        // One component after the prefix, well within the 256 characters
        // a pipe's name may have.
        assert!(!a[r"\\.\pipe\".len()..].contains('\\'));
        assert!(a.len() < 256);
        assert_eq!(name(7, 3, 0xab), r"\\.\pipe\weep-dap-7-3-00000000000000ab");
    }

    #[test]
    fn the_peer_is_the_server_or_in_its_job() {
        assert!(peer_is_ours(10, 10, None));
        assert!(!peer_is_ours(11, 10, None));
        assert!(peer_is_ours(11, 10, Some(true)));
        assert!(!peer_is_ours(10, 10, Some(false)));
    }
}
