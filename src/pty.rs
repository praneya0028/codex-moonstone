//! Runs Codex in a terminal of its own and talks to the real one.

use std::ffi::{CString, OsStr, OsString};
use std::io;
use std::os::fd::RawFd;
use std::os::unix::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

pub struct Child {
    pub pid: libc::pid_t,
    pub master: RawFd,
}

fn check(result: libc::c_int) -> io::Result<libc::c_int> {
    if result < 0 { Err(io::Error::last_os_error()) } else { Ok(result) }
}

pub fn spawn(program: &str, args: &[OsString], mut size: libc::winsize) -> io::Result<Child> {
    let argv: Vec<CString> = std::iter::once(OsStr::new(program))
        .chain(args.iter().map(OsString::as_os_str))
        .map(|arg| CString::new(arg.as_bytes()).map_err(io::Error::other))
        .collect::<Result<_, _>>()?;
    let mut pointers: Vec<*const libc::c_char> = argv.iter().map(|arg| arg.as_ptr()).collect();
    pointers.push(std::ptr::null());
    let mut mode: libc::termios = unsafe { std::mem::zeroed() };
    let same = unsafe { libc::tcgetattr(0, &mut mode) } == 0;
    // Someone who sends errors to a file still gets them there.
    let errors = if is_terminal(2) { -1 } else { unsafe { libc::fcntl(2, libc::F_DUPFD_CLOEXEC, 3) } };
    let mut master = 0;
    // SAFETY: between fork and exec the child only makes calls that are allowed there, and every pointer outlives them.
    let mode = if same { std::ptr::from_mut(&mut mode) } else { std::ptr::null_mut() };
    let pid = unsafe { libc::forkpty(&mut master, std::ptr::null_mut(), mode, std::ptr::from_mut(&mut size)) };
    if check(pid)? == 0 {
        unsafe {
            for signal in SIGNALS {
                libc::signal(signal, libc::SIG_DFL);
            }
            if errors >= 0 {
                libc::dup2(errors, 2);
            }
            libc::execvp(pointers[0], pointers.as_ptr());
            libc::_exit(127);
        }
    }
    if errors >= 0 {
        unsafe { libc::close(errors) };
    }
    set_nonblocking(master)?;
    unsafe { libc::fcntl(master, libc::F_SETFD, libc::FD_CLOEXEC) };
    Ok(Child { pid, master })
}

impl Child {
    pub fn resize(&self, size: libc::winsize) {
        unsafe { libc::ioctl(self.master, libc::TIOCSWINSZ as _, &size) };
    }

    pub fn signal(&self, signal: libc::c_int) -> bool {
        unsafe { libc::kill(self.pid, signal) == 0 }
    }

    /// A paused program cannot notice that its terminal is gone. If this process is killed while Codex is paused, a small watcher
    /// wakes Codex up, so it ends like it would without us. Returns how to call the watcher off.
    pub fn guard(&self) -> impl FnOnce() + use<> {
        let mut ends = [-1; 2];
        let made = unsafe { libc::pipe(ends.as_mut_ptr()) } == 0;
        // SAFETY: after the fork the watcher only makes calls that are allowed there.
        // The pause that comes next goes to the whole group, and the watcher must sleep through it.
        let before = unsafe { libc::signal(libc::SIGTSTP, libc::SIG_IGN) };
        let watcher = if made { unsafe { libc::fork() } } else { -1 };
        if watcher != 0 {
            unsafe { libc::signal(libc::SIGTSTP, before) };
        }
        if watcher == 0 {
            unsafe {
                libc::setsid();
                for fd in (0..1024).filter(|fd| *fd != ends[0]) {
                    libc::close(fd);
                }
                for signal in SIGNALS {
                    libc::signal(signal, libc::SIG_DFL);
                }
                let mut byte = 0u8;
                if libc::read(ends[0], std::ptr::from_mut(&mut byte).cast(), 1) == 0 {
                    libc::kill(self.pid, libc::SIGCONT);
                    libc::kill(self.pid, libc::SIGHUP);
                }
                libc::_exit(0);
            }
        }
        move || unsafe {
            if watcher > 0 {
                libc::write(ends[1], c"x".as_ptr().cast(), 1);
                libc::waitpid(watcher, std::ptr::null_mut(), 0);
            }
            if made {
                libc::close(ends[0]);
                libc::close(ends[1]);
            }
        }
    }

    /// The exit code once Codex has ended, the way a shell reports it.
    pub fn exit_code(&self, wait: bool) -> Option<i32> {
        let mut status = 0;
        let done = unsafe { libc::waitpid(self.pid, &mut status, if wait { 0 } else { libc::WNOHANG }) };
        if done != self.pid {
            return None;
        }
        Some(if libc::WIFSIGNALED(status) { 128 + libc::WTERMSIG(status) } else { libc::WEXITSTATUS(status) })
    }
}

pub fn set_nonblocking(fd: RawFd) -> io::Result<()> {
    let flags = check(unsafe { libc::fcntl(fd, libc::F_GETFL) })?;
    check(unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) })?;
    Ok(())
}

/// Reads what is there. Nothing means the other side is gone.
pub fn read(fd: RawFd, buffer: &mut [u8]) -> io::Result<Option<usize>> {
    let size = unsafe { libc::read(fd, buffer.as_mut_ptr().cast(), buffer.len()) };
    if size > 0 {
        return Ok(Some(size as usize));
    }
    let error = io::Error::last_os_error();
    if size < 0 && matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) { Ok(None) } else { Err(error) }
}

/// Writes as much as fits right now.
pub fn write(fd: RawFd, bytes: &[u8]) -> io::Result<usize> {
    let size = unsafe { libc::write(fd, bytes.as_ptr().cast(), bytes.len()) };
    if size >= 0 {
        return Ok(size as usize);
    }
    let error = io::Error::last_os_error();
    if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) { Ok(0) } else { Err(error) }
}

pub fn is_terminal(fd: RawFd) -> bool {
    unsafe { libc::isatty(fd) == 1 }
}

/// The size of the real terminal.
pub fn size() -> libc::winsize {
    let mut size: libc::winsize = unsafe { std::mem::zeroed() };
    let known = unsafe { libc::ioctl(1, libc::TIOCGWINSZ as _, &mut size) } == 0 && size.ws_col > 0 && size.ws_row > 0;
    if known { size } else { libc::winsize { ws_col: 80, ws_row: 24, ws_xpixel: 0, ws_ypixel: 0 } }
}

/// The real terminal's settings, so it can be handed back the way it was.
pub struct Raw {
    original: libc::termios,
}

impl Raw {
    pub fn new() -> io::Result<Self> {
        let mut original: libc::termios = unsafe { std::mem::zeroed() };
        check(unsafe { libc::tcgetattr(0, &mut original) })?;
        let raw = Raw { original };
        raw.on();
        Ok(raw)
    }

    pub fn on(&self) {
        let mut mode = self.original;
        unsafe {
            libc::cfmakeraw(&mut mode);
            libc::tcsetattr(0, libc::TCSADRAIN, &mode);
        }
    }

    pub fn off(&self) {
        unsafe { libc::tcsetattr(0, libc::TCSADRAIN, &self.original) };
    }
}

pub const SIGNALS: [libc::c_int; 7] = [libc::SIGWINCH, libc::SIGCHLD, libc::SIGCONT, libc::SIGHUP, libc::SIGTERM, libc::SIGINT, libc::SIGPIPE];
static WAKE: AtomicI32 = AtomicI32::new(-1);
static ENDING: AtomicBool = AtomicBool::new(false);

/// True when someone has asked this process to end since the last `forget_ending`.
pub fn is_ending() -> bool {
    ENDING.load(Ordering::Relaxed)
}

pub fn forget_ending() {
    ENDING.store(false, Ordering::Relaxed);
}

/// False when the shell has the terminal. Changing its settings then would only stop this process.
pub fn in_foreground() -> bool {
    let group = unsafe { libc::tcgetpgrp(0) };
    group < 0 || group == unsafe { libc::getpgrp() }
}

unsafe fn errno() -> *mut libc::c_int {
    #[cfg(target_os = "macos")]
    return unsafe { libc::__error() };
    #[cfg(not(target_os = "macos"))]
    return unsafe { libc::__errno_location() };
}

extern "C" fn on_signal(signal: libc::c_int) {
    if matches!(signal, libc::SIGTERM | libc::SIGHUP | libc::SIGINT) {
        ENDING.store(true, Ordering::Relaxed);
    }
    let byte = signal as u8;
    // What was interrupted may still want to read its own error.
    unsafe {
        let error = *errno();
        libc::write(WAKE.load(Ordering::Relaxed), std::ptr::from_ref(&byte).cast(), 1);
        *errno() = error;
    }
}

/// Turns signals into bytes on a pipe, so one loop can wait for everything.
pub fn signals() -> io::Result<RawFd> {
    let mut ends = [0; 2];
    check(unsafe { libc::pipe(ends.as_mut_ptr()) })?;
    for end in ends {
        set_nonblocking(end)?;
        unsafe { libc::fcntl(end, libc::F_SETFD, libc::FD_CLOEXEC) };
    }
    WAKE.store(ends[1], Ordering::Relaxed);
    for signal in SIGNALS {
        let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
        action.sa_sigaction = if signal == libc::SIGPIPE { libc::SIG_IGN } else { on_signal as *const () as usize };
        action.sa_flags = libc::SA_RESTART;
        check(unsafe { libc::sigaction(signal, &action, std::ptr::null_mut()) })?;
    }
    Ok(ends[0])
}

/// Waits until one of them has something, or for at most `timeout` milliseconds. Returns which are ready.
pub fn wait(fds: &[(RawFd, bool)], timeout: Option<i64>) -> Vec<bool> {
    let mut polls: Vec<libc::pollfd> =
        fds.iter().map(|&(fd, writing)| libc::pollfd { fd, events: if writing { libc::POLLIN | libc::POLLOUT } else { libc::POLLIN }, revents: 0 }).collect();
    let timeout = timeout.map_or(-1, |ms| ms.clamp(0, i32::MAX as i64) as i32);
    let ready = unsafe { libc::poll(polls.as_mut_ptr(), polls.len() as _, timeout) };
    polls.iter().map(|poll| ready > 0 && poll.revents != 0).collect()
}
