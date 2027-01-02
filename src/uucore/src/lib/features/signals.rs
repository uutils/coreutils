// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (vars/api) fcntl setitimer rubout pollable sysconf pgrp GETFD pfds revents POLLRDBAND POLLERR unblockable
// spell-checker:ignore (vars/signals) ABRT ALRM CHLD SEGV SIGABRT SIGALRM SIGBUS SIGCHLD SIGCONT SIGDANGER SIGEMT SIGFPE SIGHUP SIGILL SIGINFO SIGINT SIGIO SIGIOT SIGKILL KILLTHR SIGMIGRATE SIGMSG SIGPIPE SIGPRE SIGPROF SIGPWR SIGQUIT SIGSEGV SIGSTOP SIGSYS SIGTALRM SIGTERM SIGTRAP SIGTSTP SIGTHR SIGTTIN SIGTTOU SIGURG SIGUSR SIGVIRT SIGVTALRM SIGWINCH SIGXCPU SIGXFSZ STKFLT PWR THR TSTP TTIN TTOU VIRT VTALRM XCPU XFSZ SIGCLD SIGPOLL SIGWAITING SIGAIOCANCEL SIGLWP SIGFREEZE SIGTHAW SIGCANCEL SIGLOST SIGXRES SIGJVM SIGRTMIN SIGRT SIGRTMAX TALRM AIOCANCEL XRES RTMIN RTMAX LTOSTOP SIGSIGTERM SIGSIGKILL

//! This module provides a way to handle signals in a platform-independent way.
//! It provides a way to convert signal names to their corresponding values and vice versa.
//! It also provides a way to ignore the SIGINT signal and enable pipe errors.

#[cfg(unix)]
use nix::errno::Errno;
#[cfg(unix)]
use nix::sys::signal::{
    SaFlags, SigAction, SigHandler, SigHandler::SigDfl, SigHandler::SigIgn, SigSet, Signal,
    Signal::SIGBUS, Signal::SIGINT, Signal::SIGPIPE, Signal::SIGSEGV, sigaction, signal,
};

/// The default signal value.
pub static DEFAULT_SIGNAL: usize = 15;

/*

Linux Programmer's Manual

 1 HUP      2 INT      3 QUIT     4 ILL      5 TRAP     6 ABRT     7 BUS
 8 FPE      9 KILL    10 USR1    11 SEGV    12 USR2    13 PIPE    14 ALRM
15 TERM    16 STKFLT  17 CHLD    18 CONT    19 STOP    20 TSTP    21 TTIN
22 TTOU    23 URG     24 XCPU    25 XFSZ    26 VTALRM  27 PROF    28 WINCH
29 POLL    30 PWR     31 SYS


*/

/// The list of all signals.
#[cfg(any(target_os = "linux", target_os = "android", target_os = "redox"))]
pub static ALL_SIGNALS: [&str; 32] = [
    "EXIT", "HUP", "INT", "QUIT", "ILL", "TRAP", "ABRT", "BUS", "FPE", "KILL", "USR1", "SEGV",
    "USR2", "PIPE", "ALRM", "TERM", "STKFLT", "CHLD", "CONT", "STOP", "TSTP", "TTIN", "TTOU",
    "URG", "XCPU", "XFSZ", "VTALRM", "PROF", "WINCH", "POLL", "PWR", "SYS",
];

/*


https://developer.apple.com/library/mac/documentation/Darwin/Reference/ManPages/man3/signal.3.html


No    Name         Default Action       Description
1     SIGHUP       terminate process    terminal line hangup
2     SIGINT       terminate process    interrupt program
3     SIGQUIT      create core image    quit program
4     SIGILL       create core image    illegal instruction
5     SIGTRAP      create core image    trace trap
6     SIGABRT      create core image    abort program (formerly SIGIOT)
7     SIGEMT       create core image    emulate instruction executed
8     SIGFPE       create core image    floating-point exception
9     SIGKILL      terminate process    kill program
10    SIGBUS       create core image    bus error
11    SIGSEGV      create core image    segmentation violation
12    SIGSYS       create core image    non-existent system call invoked
13    SIGPIPE      terminate process    write on a pipe with no reader
14    SIGALRM      terminate process    real-time timer expired
15    SIGTERM      terminate process    software termination signal
16    SIGURG       discard signal       urgent condition present on socket
17    SIGSTOP      stop process         stop (cannot be caught or ignored)
18    SIGTSTP      stop process         stop signal generated from keyboard
19    SIGCONT      discard signal       continue after stop
20    SIGCHLD      discard signal       child status has changed
21    SIGTTIN      stop process         background read attempted from control terminal
22    SIGTTOU      stop process         background write attempted to control terminal
23    SIGIO        discard signal       I/O is possible on a descriptor (see fcntl(2))
24    SIGXCPU      terminate process    cpu time limit exceeded (see setrlimit(2))
25    SIGXFSZ      terminate process    file size limit exceeded (see setrlimit(2))
26    SIGVTALRM    terminate process    virtual time alarm (see setitimer(2))
27    SIGPROF      terminate process    profiling timer alarm (see setitimer(2))
28    SIGWINCH     discard signal       Window size change
29    SIGINFO      discard signal       status request from keyboard
30    SIGUSR1      terminate process    User defined signal 1
31    SIGUSR2      terminate process    User defined signal 2

*/

#[cfg(any(target_vendor = "apple", target_os = "freebsd"))]
pub static ALL_SIGNALS: [&str; 32] = [
    "EXIT", "HUP", "INT", "QUIT", "ILL", "TRAP", "ABRT", "EMT", "FPE", "KILL", "BUS", "SEGV",
    "SYS", "PIPE", "ALRM", "TERM", "URG", "STOP", "TSTP", "CONT", "CHLD", "TTIN", "TTOU", "IO",
    "XCPU", "XFSZ", "VTALRM", "PROF", "WINCH", "INFO", "USR1", "USR2",
];

// spell-checker: disable
/*

     The following signals are defined in Haiku:
     // https://github.com/haiku/haiku/blob/master/headers/posix/signal.h

     SIGHUP           1     hangup -- tty is gone!
     SIGINT           2     interrupt
     SIGQUIT          3     `quit' special character typed in tty
     SIGILL           4     illegal instruction
     SIGCHLD          5     child process exited
     SIGABRT          6     abort() called, dont' catch
     SIGPIPE          7     write to a pipe w/no readers
     SIGFPE           8     floating point exception
     SIGKILL          9     kill a team (not catchable)
     SIGSTOP          10    suspend a thread (not catchable)
     SIGSEGV          11    segmentation violation (read: invalid pointer)
     SIGCONT          12    continue execution if suspended
     SIGTSTP          13    `stop' special character typed in tty
     SIGALRM          14    an alarm has gone off (see alarm())
     SIGTERM          15    termination requested
     SIGTTIN          16    read of tty from bg process
     SIGTTOU          17    write to tty from bg process
     SIGUSR1          18    app defined signal 1
     SIGUSR2          19    app defined signal 2
     SIGWINCH         20    tty window size changed
     SIGKILLTHR       21    be specific: kill just the thread, not team
     SIGTRAP          22    Trace/breakpoint trap
     SIGPOLL          23    Pollable event
     SIGPROF          24    Profiling timer expired
     SIGSYS           25    Bad system call
     SIGURG           26    High bandwidth data is available at socket
     SIGVTALRM        27    Virtual timer expired
     SIGXCPU          28    CPU time limit exceeded
     SIGXFSZ          29    File size limit exceeded
     SIGBUS           30    access to undefined portion of a memory object
     SIGRESERVED1     31    reserved for future use
     SIGRESERVED2     32    reserved for future use
*/
// spell-checker: enable

#[cfg(target_os = "haiku")]
pub static ALL_SIGNALS: [&str; 33] = [
    "EXIT",
    "HUP",
    "INT",
    "QUIT",
    "ILL",
    "CHLD",
    "ABRT",
    "PIPE",
    "FPE",
    "KILL",
    "STOP",
    "SEGV",
    "CONT",
    "TSTP",
    "ALRM",
    "TERM",
    "TTIN",
    "TTOU",
    "USR1",
    "USR2",
    "WINCH",
    "KILLTHR",
    "TRAP",
    "POLL",
    "PROF",
    "SYS",
    "URG",
    "VTALRM",
    "XCPU",
    "XFSZ",
    "BUS",
    "RESERVED1",
    "RESERVED2",
];

/*

     The following signals are defined in GNU/Hurd:
     // https://github.com/sailfishos-mirror/glibc/blob/glibc-2.35/bits/signum-generic.h
     // https://github.com/sailfishos-mirror/glibc/blob/glibc-2.35/sysdeps/mach/hurd/bits/signum-arch.h

     SIGHUP           1     Hangup.
     SIGINT           2     Interactive attention signal.
     SIGQUIT          3     Quit.
     SIGILL           4     Illegal instruction.
     SIGTRAP          5     Trace/breakpoint trap.
     SIGABRT          6     Abnormal termination.
     SIGEMT           7     Emulator trap (4.2 BSD).
     SIGFPE           8     Erroneous arithmetic operation.
     SIGKILL          9     Killed.
     SIGBUS           10    Bus error.
     SIGSEGV          11    Invalid access to storage.
     SIGSYS           12    Bad system call.
     SIGPIPE          13    Broken pipe.
     SIGALRM          14    Alarm clock.
     SIGTERM          15    Termination request.
     SIGURG           16    Urgent data is available at a socket.
     SIGSTOP          17    Stop, unblockable.
     SIGTSTP          18    Keyboard stop.
     SIGCONT          19    Continue.
     SIGCHLD          20    Child terminated or stopped.
     SIGTTIN          21    Background read from control terminal.
     SIGTTOU          22    Background write to control terminal.
     SIGPOLL          23    Pollable event occurred (System V).
     SIGXCPU          24    CPU time limit exceeded.
     SIGXFSZ          25    File size limit exceeded.
     SIGVTALRM        26    Virtual timer expired.
     SIGPROF          27    Profiling timer expired.
     SIGWINCH         28    Window size change (4.3 BSD, Sun).
     SIGINFO          29    Information request (4.4 BSD).
     SIGUSR1          30    User-defined signal 1.
     SIGUSR2          31    User-defined signal 2.
     SIGLOST          32    Resource lost (Sun); server died (GNU).
*/

#[cfg(target_os = "hurd")]
pub static ALL_SIGNALS: [&str; 33] = [
    "EXIT", "HUP", "INT", "QUIT", "ILL", "TRAP", "ABRT", "EMT", "FPE", "KILL", "BUS", "SEGV",
    "SYS", "PIPE", "ALRM", "TERM", "URG", "STOP", "TSTP", "CONT", "CHLD", "TTIN", "TTOU", "POLL",
    "XCPU", "XFSZ", "VTALRM", "PROF", "WINCH", "INFO", "USR1", "USR2", "LOST",
];

/*

     The following signals are defined in NetBSD:

     SIGHUP           1     Hangup
     SIGINT           2     Interrupt
     SIGQUIT          3     Quit
     SIGILL           4     Illegal instruction
     SIGTRAP          5     Trace/BPT trap
     SIGABRT          6     Abort trap
     SIGEMT           7     EMT trap
     SIGFPE           8     Floating point exception
     SIGKILL          9     Killed
     SIGBUS           10    Bus error
     SIGSEGV          11    Segmentation fault
     SIGSYS           12    Bad system call
     SIGPIPE          13    Broken pipe
     SIGALRM          14    Alarm clock
     SIGTERM          15    Terminated
     SIGURG           16    Urgent I/O condition
     SIGSTOP          17    Suspended (signal)
     SIGTSTP          18    Suspended
     SIGCONT          19    Continued
     SIGCHLD          20    Child exited, stopped or continued
     SIGTTIN          21    Stopped (tty input)
     SIGTTOU          22    Stopped (tty output)
     SIGIO            23    I/O possible
     SIGXCPU          24    CPU time limit exceeded
     SIGXFSZ          25    File size limit exceeded
     SIGVTALRM        26    Virtual timer expired
     SIGPROF          27    Profiling timer expired
     SIGWINCH         28    Window size changed
     SIGINFO          29    Information request
     SIGUSR1          30    User defined signal 1
     SIGUSR2          31    User defined signal 2
     SIGPWR           32    Power fail/restart
*/

#[cfg(target_os = "netbsd")]
pub static ALL_SIGNALS: [&str; 33] = [
    "EXIT", "HUP", "INT", "QUIT", "ILL", "TRAP", "ABRT", "EMT", "FPE", "KILL", "BUS", "SEGV",
    "SYS", "PIPE", "ALRM", "TERM", "URG", "STOP", "TSTP", "CONT", "CHLD", "TTIN", "TTOU", "IO",
    "XCPU", "XFSZ", "VTALRM", "PROF", "WINCH", "INFO", "USR1", "USR2", "PWR",
];

/*

     The following signals are defined in OpenBSD:

     SIGHUP       terminate process    terminal line hangup
     SIGINT       terminate process    interrupt program
     SIGQUIT      create core image    quit program
     SIGILL       create core image    illegal instruction
     SIGTRAP      create core image    trace trap
     SIGABRT      create core image    abort(3) call (formerly SIGIOT)
     SIGEMT       create core image    emulate instruction executed
     SIGFPE       create core image    floating-point exception
     SIGKILL      terminate process    kill program (cannot be caught or
                                       ignored)
     SIGBUS       create core image    bus error
     SIGSEGV      create core image    segmentation violation
     SIGSYS       create core image    system call given invalid argument
     SIGPIPE      terminate process    write on a pipe with no reader
     SIGALRM      terminate process    real-time timer expired
     SIGTERM      terminate process    software termination signal
     SIGURG       discard signal       urgent condition present on socket
     SIGSTOP      stop process         stop (cannot be caught or ignored)
     SIGTSTP      stop process         stop signal generated from keyboard
     SIGCONT      discard signal       continue after stop
     SIGCHLD      discard signal       child status has changed
     SIGTTIN      stop process         background read attempted from control
                                       terminal
     SIGTTOU      stop process         background write attempted to control
                                       terminal
     SIGIO        discard signal       I/O is possible on a descriptor (see
                                       fcntl(2))
     SIGXCPU      terminate process    CPU time limit exceeded (see
                                       setrlimit(2))
     SIGXFSZ      terminate process    file size limit exceeded (see
                                       setrlimit(2))
     SIGVTALRM    terminate process    virtual time alarm (see setitimer(2))
     SIGPROF      terminate process    profiling timer alarm (see
                                       setitimer(2))
     SIGWINCH     discard signal       window size change
     SIGINFO      discard signal       status request from keyboard
     SIGUSR1      terminate process    user-defined signal 1
     SIGUSR2      terminate process    user-defined signal 2
     SIGTHR       discard signal       thread AST
*/

#[cfg(target_os = "openbsd")]
pub static ALL_SIGNALS: [&str; 33] = [
    "EXIT", "HUP", "INT", "QUIT", "ILL", "TRAP", "ABRT", "EMT", "FPE", "KILL", "BUS", "SEGV",
    "SYS", "PIPE", "ALRM", "TERM", "URG", "STOP", "TSTP", "CONT", "CHLD", "TTIN", "TTOU", "IO",
    "XCPU", "XFSZ", "VTALRM", "PROF", "WINCH", "INFO", "USR1", "USR2", "THR",
];

/*
     The following signals are defined in Solaris and illumos;
     (the signals for illumos are the same as Solaris, but illumos still has SIGLWP
     as well as the alias for SIGLWP (SIGAIOCANCEL)):

     SIGHUP       1       hangup
     SIGINT       2       interrupt (rubout)
     SIGQUIT      3       quit (ASCII FS)
     SIGILL       4       illegal instruction (not reset when caught)
     SIGTRAP      5       trace trap (not reset when caught)
     SIGIOT       6       IOT instruction
     SIGABRT      6       used by abort, replace SIGIOT in the future
     SIGEMT       7       EMT instruction
     SIGFPE       8       floating point exception
     SIGKILL      9       kill (cannot be caught or ignored)
     SIGBUS       10      bus error
     SIGSEGV      11      segmentation violation
     SIGSYS       12      bad argument to system call
     SIGPIPE      13      write on a pipe with no one to read it
     SIGALRM      14      alarm clock
     SIGTERM      15      software termination signal from kill
     SIGUSR1      16      user defined signal 1
     SIGUSR2      17      user defined signal 2
     SIGCLD       18      child status change
     SIGCHLD      18      child status change alias (POSIX)
     SIGPWR       19      power-fail restart
     SIGWINCH     20      window size change
     SIGURG       21      urgent socket condition
     SIGPOLL      22      pollable event occurred
     SIGIO        SIGPOLL socket I/O possible (SIGPOLL alias)
     SIGSTOP      23      stop (cannot be caught or ignored)
     SIGTSTP      24      user stop requested from tty
     SIGCONT      25      stopped process has been continued
     SIGTTIN      26      background tty read attempted
     SIGTTOU      27      background tty write attempted
     SIGVTALRM    28      virtual timer expired
     SIGPROF      29      profiling timer expired
     SIGXCPU      30      exceeded cpu limit
     SIGXFSZ      31      exceeded file size limit
     SIGWAITING   32      reserved signal no longer used by threading code
     SIGAIOCANCEL 33      reserved signal no longer used by threading code (formerly SIGLWP)
     SIGFREEZE    34      special signal used by CPR
     SIGTHAW      35      special signal used by CPR
     SIGCANCEL    36      reserved signal for thread cancellation
     SIGLOST      37      resource lost (eg, record-lock lost)
     SIGXRES      38      resource control exceeded
     SIGJVM1      39      reserved signal for Java Virtual Machine
     SIGJVM2      40      reserved signal for Java Virtual Machine
     SIGINFO      41      information request
     SIGRTMIN     ((int)_sysconf(_SC_SIGRT_MIN)) first realtime signal
     SIGRTMAX     ((int)_sysconf(_SC_SIGRT_MAX)) last realtime signal
*/

#[cfg(target_os = "solaris")]
const SIGNALS_SIZE: usize = 46;

#[cfg(target_os = "illumos")]
const SIGNALS_SIZE: usize = 47;

#[cfg(any(target_os = "solaris", target_os = "illumos"))]
static ALL_SIGNALS: [&str; SIGNALS_SIZE] = [
    "HUP",
    "INT",
    "QUIT",
    "ILL",
    "TRAP",
    "IOT",
    "ABRT",
    "EMT",
    "FPE",
    "KILL",
    "BUS",
    "SEGV",
    "SYS",
    "PIPE",
    "ALRM",
    "TERM",
    "USR1",
    "USR2",
    "CLD",
    "CHLD",
    "PWR",
    "WINCH",
    "URG",
    "POLL",
    "IO",
    "STOP",
    "TSTP",
    "CONT",
    "TTIN",
    "TTOU",
    "VTALRM",
    "PROF",
    "XCPU",
    "XFSZ",
    "WAITING",
    "AIOCANCEL",
    #[cfg(target_os = "illumos")]
    "LWP",
    "FREEZE",
    "THAW",
    "CANCEL",
    "LOST",
    "XRES",
    "JVM1",
    "JVM2",
    "INFO",
    "RTMIN",
    "RTMAX",
];

/*
   The following signals are defined in AIX:

   SIGHUP     hangup, generated when terminal disconnects
   SIGINT     interrupt, generated from terminal special char
   SIGQUIT    quit, generated from terminal special char
   SIGILL     illegal instruction (not reset when caught)
   SIGTRAP    trace trap (not reset when caught)
   SIGABRT    abort process
   SIGEMT     EMT instruction
   SIGFPE     floating point exception
   SIGKILL    kill (cannot be caught or ignored)
   SIGBUS     bus error (specification exception)
   SIGSEGV    segmentation violation
   SIGSYS     bad argument to system call
   SIGPIPE    write on a pipe with no one to read it
   SIGALRM    alarm clock timeout
   SIGTERM    software termination signal
   SIGURG     urgent condition on I/O channel
   SIGSTOP    stop (cannot be caught or ignored)
   SIGTSTP    interactive stop
   SIGCONT    continue (cannot be caught or ignored)
   SIGCHLD    sent to parent on child stop or exit
   SIGTTIN    background read attempted from control terminal
   SIGTTOU    background write attempted to control terminal
   SIGIO      I/O possible, or completed
   SIGXCPU    cpu time limit exceeded (see setrlimit())
   SIGXFSZ    file size limit exceeded (see setrlimit())
   SIGMSG     input data is in the ring buffer
   SIGWINCH   window size changed
   SIGPWR     power-fail restart
   SIGUSR1    user defined signal 1
   SIGUSR2    user defined signal 2
   SIGPROF    profiling time alarm (see setitimer)
   SIGDANGER  system crash imminent; free up some page space
   SIGVTALRM  virtual time alarm (see setitimer)
   SIGMIGRATE migrate process
   SIGPRE     programming exception
   SIGVIRT    AIX virtual time alarm
   SIGTALRM   per-thread alarm clock
*/
#[cfg(target_os = "aix")]
pub static ALL_SIGNALS: [&str; 37] = [
    "HUP", "INT", "QUIT", "ILL", "TRAP", "ABRT", "EMT", "FPE", "KILL", "BUS", "SEGV", "SYS",
    "PIPE", "ALRM", "TERM", "URG", "STOP", "TSTP", "CONT", "CHLD", "TTIN", "TTOU", "IO", "XCPU",
    "XFSZ", "MSG", "WINCH", "PWR", "USR1", "USR2", "PROF", "DANGER", "VTALRM", "MIGRATE", "PRE",
    "VIRT", "TALRM",
];

/*
   The following signals are defined in Cygwin
   https://cygwin.com/cgit/newlib-cygwin/tree/winsup/cygwin/include/cygwin/signal.h

   SIGHUP     1   hangup
   SIGINT     2   interrupt
   SIGQUIT    3   quit
   SIGILL     4   illegal instruction (not reset when caught)
   SIGTRAP    5   trace trap (not reset when caught)
   SIGABRT    6   used by abort
   SIGEMT     7   EMT instruction
   SIGFPE     8   floating point exception
   SIGKILL    9   kill (cannot be caught or ignored)
   SIGBUS     10  bus error
   SIGSEGV    11  segmentation violation
   SIGSYS     12  bad argument to system call
   SIGPIPE    13  write on a pipe with no one to read it
   SIGALRM    14  alarm clock
   SIGTERM    15  software termination signal from kill
   SIGURG     16  urgent condition on IO channel
   SIGSTOP    17  sendable stop signal not from tty
   SIGTSTP    18  stop signal from tty
   SIGCONT    19  continue a stopped process
   SIGCHLD    20  to parent on child stop or exit
   SIGTTIN    21  to readers pgrp upon background tty read
   SIGTTOU    22  like TTIN for output if (tp->t_local&LTOSTOP)
   SIGIO      23  input/output possible signal
   SIGXCPU    24  exceeded CPU time limit
   SIGXFSZ    25  exceeded file size limit
   SIGVTALRM  26  virtual time alarm
   SIGPROF    27  profiling time alarm
   SIGWINCH   28  window changed
   SIGLOST    29  resource lost (eg, record-lock lost)
   SIGUSR1    30  user defined signal 1
   SIGUSR2    31  user defined signal 2
*/
#[cfg(target_os = "cygwin")]
pub static ALL_SIGNALS: [&str; 32] = [
    "EXIT", "HUP", "INT", "QUIT", "ILL", "TRAP", "ABRT", "EMT", "FPE", "KILL", "BUS", "SEGV",
    "SYS", "PIPE", "ALRM", "TERM", "URG", "STOP", "TSTP", "CONT", "CHLD", "TTIN", "TTOU", "IO",
    "XCPU", "XFSZ", "VTALRM", "PROF", "WINCH", "PWR", "USR1", "USR2",
];

// Windows has no POSIX signals, but utilities that emulate signal delivery
// (e.g. `timeout`) accept the POSIX names/numbers so cross-platform scripts
// keep working. The Linux layout is used so that synthesized `128 + n` exit
// codes (130, 137, 143, ...) match what such scripts expect.
#[cfg(windows)]
pub static ALL_SIGNALS: [&str; 32] = [
    "EXIT", "HUP", "INT", "QUIT", "ILL", "TRAP", "ABRT", "BUS", "FPE", "KILL", "USR1", "SEGV",
    "USR2", "PIPE", "ALRM", "TERM", "STKFLT", "CHLD", "CONT", "STOP", "TSTP", "TTIN", "TTOU",
    "URG", "XCPU", "XFSZ", "VTALRM", "PROF", "WINCH", "POLL", "PWR", "SYS",
];

/// Disables the custom signal handlers installed by Rust for stack-overflow handling. With those custom signal handlers processes ignore the first SIGBUS and SIGSEGV signal they receive.
/// See <https://github.com/rust-lang/rust/blob/8ac1525e091d3db28e67adcbbd6db1e1deaa37fb/src/libstd/sys/unix/stack_overflow.rs#L71-L92> for details.
///
/// # Safety
///
/// Must be called from a single-threaded process before installing other signal handlers.
#[cfg(unix)]
pub unsafe fn disable_rust_signal_handlers() -> Result<(), Errno> {
    let default = &SigAction::new(SigDfl, SaFlags::empty(), SigSet::all());
    unsafe { sigaction(SIGSEGV, default) }?;
    unsafe { sigaction(SIGBUS, default) }?;
    Ok(())
}

/// Returns the signal number for a given signal name or value.
pub fn signal_by_name_or_value(signal_name_or_value: &str) -> Option<usize> {
    let signal_name_upcase = signal_name_or_value.to_uppercase();
    if let Some(value) = signal_name_upcase.parse().ok().filter(|&v| is_signal(v)) {
        return Some(value);
    }

    let signal_name = signal_name_upcase
        .strip_prefix("SIG")
        .unwrap_or(&signal_name_upcase);

    if let Some(pos) = ALL_SIGNALS.iter().position(|&s| s == signal_name) {
        return Some(pos);
    }

    if let Some(value) = signal_alias_value(signal_name) {
        return Some(value);
    }

    realtime_signal_bounds().and_then(|(rtmin, rtmax)| {
        if let Some(s) = signal_name.strip_prefix("RTMIN+")
            && let Ok(n) = s.parse::<usize>()
        {
            let value = rtmin + n;
            return (value >= rtmin && value <= rtmax).then_some(value);
        }

        if let Some(s) = signal_name.strip_prefix("RTMAX-")
            && let Ok(n) = s.parse::<usize>()
        {
            let value = rtmax - n;
            return (value >= rtmin && value <= rtmax).then_some(value);
        }

        match signal_name {
            "RTMIN" => Some(rtmin),
            "RTMAX" => Some(rtmax),
            _ => None,
        }
    })
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn signal_alias_value(signal_name: &str) -> Option<usize> {
    match signal_name {
        "IO" => Some(libc::SIGIO as usize),
        _ => None,
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn signal_alias_value(_signal_name: &str) -> Option<usize> {
    None
}

/// Returns true if the given number is a valid signal number.
pub fn is_signal(num: usize) -> bool {
    if num < ALL_SIGNALS.len() {
        return true;
    }

    if let Some((rtmin, rtmax)) = realtime_signal_bounds() {
        return num >= rtmin && num <= rtmax;
    }

    false
}

/// Returns the signal name for a given signal value.
pub fn signal_name_by_value(signal_value: usize) -> Option<String> {
    if let Some(name) = ALL_SIGNALS.get(signal_value).copied() {
        return Some(name.to_string());
    }

    realtime_signal_bounds().and_then(|(rtmin, rtmax)| {
        if signal_value == rtmin {
            Some("RTMIN".to_string())
        } else if signal_value == rtmax {
            Some("RTMAX".to_string())
        } else if signal_value > rtmin && signal_value < rtmax {
            let n = signal_value - rtmin;
            Some(format!("RTMIN+{n}"))
        } else {
            None
        }
    })
}

/// Returns the values of SIGRTMIN and SIGRTMAX if defined on this platform.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn realtime_signal_bounds() -> Option<(usize, usize)> {
    let rtmin = libc::SIGRTMIN();
    let rtmax = libc::SIGRTMAX();

    (0 < rtmin && rtmin <= rtmax).then_some((rtmin as usize, rtmax as usize))
}

/// Returns the values of SIGRTMIN and SIGRTMAX if defined on this platform.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub fn realtime_signal_bounds() -> Option<(usize, usize)> {
    None
}

/// Returns the largest signal number that list-style interfaces should accept.
pub fn signal_number_upper_bound() -> usize {
    let base = ALL_SIGNALS.len() - 1;

    realtime_signal_bounds().map_or(base, |(_, rtmax)| rtmax.max(base))
}

/// Returns the signal name for list-style interfaces.
pub fn signal_list_name_by_value(signal_value: usize) -> Option<String> {
    if let Some(signal_name) = signal_name_by_value(signal_value) {
        return Some(signal_name);
    }

    realtime_signal_bounds().and_then(|(rtmin, rtmax)| {
        if signal_value == rtmin {
            Some("RTMIN".to_string())
        } else if signal_value == rtmax {
            Some("RTMAX".to_string())
        } else {
            None
        }
    })
}

/// Returns the signal value for list-style interfaces.
pub fn signal_list_value_by_name_or_number(spec: &str) -> Option<usize> {
    let spec_upcase = spec.to_uppercase();

    if let Ok(value) = spec_upcase.parse::<usize>() {
        return (value <= signal_number_upper_bound()).then_some(value);
    }

    if let Some(value) = signal_by_name_or_value(&spec_upcase) {
        return Some(value);
    }

    let signal_name = spec_upcase.strip_prefix("SIG").unwrap_or(&spec_upcase);
    realtime_signal_bounds().and_then(|(rtmin, rtmax)| match signal_name {
        "RTMIN" => Some(rtmin),
        "RTMAX" => Some(rtmax),
        _ => None,
    })
}

/// Restores SIGPIPE to default behavior (process terminates on broken pipe).
#[cfg(unix)]
pub fn enable_pipe_errors() -> Result<(), Errno> {
    // We pass the error as is, the return value would just be Ok(SigDfl), so we can safely ignore it.
    // SAFETY: this function is safe as long as we do not use a custom SigHandler -- we use the default one.
    unsafe { signal(SIGPIPE, SigDfl) }.map(|_| ())
}

/// Ignores SIGPIPE signal (broken pipe errors are returned instead of terminating).
/// Use this to override the default SIGPIPE handling when you need to handle
/// broken pipe errors gracefully (e.g., tee with --output-error).
#[cfg(unix)]
pub fn disable_pipe_errors() -> Result<(), Errno> {
    // SAFETY: this function is safe as long as we do not use a custom SigHandler -- we use the default one.
    unsafe { signal(SIGPIPE, SigIgn) }.map(|_| ())
}

/// Runs a sequence of pipe writes with SIGPIPE blocked only on the calling thread.
/// Consumes a newly generated SIGPIPE even if the operation handles or converts
/// EPIPE, preserving any already pending signal and restoring the original mask
/// even if the operation panics. Include buffered flushes in the operation, and
/// spawn children before calling this function so they do not inherit the mask.
#[cfg(all(unix, not(target_vendor = "apple")))]
pub fn with_sigpipe_blocked<T>(write: impl FnOnce() -> std::io::Result<T>) -> std::io::Result<T> {
    use nix::{libc, sys::signal::SigmaskHow};

    struct RestoreMask {
        original: Option<SigSet>,
        blocked: SigSet,
        was_pending: bool,
    }

    impl RestoreMask {
        fn restore(&mut self) -> std::io::Result<()> {
            let Some(original) = &self.original else {
                return Ok(());
            };
            let consumed = self.consume_sigpipe();
            original.thread_set_mask()?;
            self.original = None;
            consumed
        }

        fn consume_sigpipe(&self) -> std::io::Result<()> {
            if !self.was_pending {
                // Platforms such as FreeBSD can queue multiple SIGPIPE instances
                // across repeated EPIPE writes (e.g. BufWriter::flush + Drop),
                // so drain all of them before unblocking.
                while pipe_pending()? {
                    let mut received = 0;
                    // SAFETY: SIGPIPE is blocked and pending; the set and output are valid.
                    // Use libc because nix does not expose sigwait on all Unix targets.
                    let error = unsafe { libc::sigwait(self.blocked.as_ref(), &raw mut received) };
                    if error != 0 {
                        return Err(std::io::Error::from_raw_os_error(error));
                    }
                }
            }
            Ok(())
        }
    }

    impl Drop for RestoreMask {
        fn drop(&mut self) {
            let _ = self.restore();
        }
    }

    fn pipe_pending() -> std::io::Result<bool> {
        let mut pending = std::mem::MaybeUninit::<libc::sigset_t>::uninit();
        // SAFETY: sigpending initializes valid storage on success.
        Errno::result(unsafe { libc::sigpending(pending.as_mut_ptr()) })?;
        // SAFETY: sigpending succeeded and SIGPIPE is a valid signal number.
        let member = unsafe { libc::sigismember(pending.as_ptr(), libc::SIGPIPE) };
        Ok(Errno::result(member)? != 0)
    }

    let mut blocked = SigSet::empty();
    blocked.add(SIGPIPE);
    let original = blocked.thread_swap_mask(SigmaskHow::SIG_BLOCK)?;
    let mut restore = RestoreMask {
        original: Some(original),
        blocked,
        // Preserve pending signals if the initial query fails.
        was_pending: true,
    };
    restore.was_pending = pipe_pending()?;
    let result = write();
    restore.restore()?;
    result
}

/// Suppresses SIGPIPE on a private pipe descriptor, returning EPIPE instead.
/// Darwin pipe writes can signal other threads, so a thread mask is insufficient.
#[cfg(target_vendor = "apple")]
pub fn disable_pipe_errors_for_fd(fd: impl std::os::fd::AsFd) -> std::io::Result<()> {
    use nix::libc;
    use std::os::fd::AsRawFd;

    // Darwin's <sys/fcntl.h> defines this command, but libc does not expose it.
    const F_SETNOSIGPIPE: libc::c_int = 73;
    // SAFETY: fd is valid and this command takes an integer argument.
    Errno::result(unsafe { libc::fcntl(fd.as_fd().as_raw_fd(), F_SETNOSIGPIPE, 1) })?;
    Ok(())
}

/// Makes child exit statuses waitable when SIGCHLD was explicitly ignored.
/// Leaves the default disposition and custom handlers unchanged.
#[cfg(unix)]
pub fn prepare_child_wait() -> Result<(), Errno> {
    use nix::libc;

    let mut action = std::mem::MaybeUninit::<libc::sigaction>::uninit();
    // nix's sigaction requires a new action; use libc to query without changing it.
    // SAFETY: a null new action queries the disposition into valid storage.
    Errno::result(unsafe {
        libc::sigaction(libc::SIGCHLD, std::ptr::null(), action.as_mut_ptr())
    })?;
    // SAFETY: the successful sigaction call initialized action.
    let action = unsafe { action.assume_init() };
    if action.sa_sigaction == libc::SIG_IGN {
        // Ignoring SIGCHLD can auto-reap children, making wait return ECHILD.
        // SAFETY: SigDfl is a predefined disposition, not a custom handler.
        unsafe { signal(Signal::SIGCHLD, SigDfl) }?;
    }
    Ok(())
}

/// Ignores the SIGINT signal.
#[cfg(unix)]
pub fn ignore_interrupts() -> Result<(), Errno> {
    // We pass the error as is, the return value would just be Ok(SigIgn), so we can safely ignore it.
    // SAFETY: this function is safe as long as we do not use a custom SigHandler -- we use the default one.
    unsafe { signal(SIGINT, SigIgn) }.map(|_| ())
}

/// Installs a signal handler. The handler must be async-signal-safe.
#[cfg(unix)]
pub fn install_signal_handler(
    sig: i32,
    handler: extern "C" fn(core::ffi::c_int),
) -> Result<(), Errno> {
    let signal = Signal::try_from(sig).map_err(|_| Errno::EINVAL)?;
    let action = SigAction::new(
        SigHandler::Handler(handler),
        SaFlags::SA_RESTART,
        SigSet::empty(),
    );
    unsafe { sigaction(signal, &action) }?;
    Ok(())
}

// Detect closed stdin/stdout before Rust reopens them as /dev/null (see issue #2873)
#[cfg(unix)]
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(unix)]
static STDIN_WAS_CLOSED: AtomicBool = AtomicBool::new(false);
#[cfg(unix)]
static STDERR_WAS_CLOSED: AtomicBool = AtomicBool::new(false);

// SIGPIPE state capture - captures whether SIGPIPE was ignored at process startup
#[cfg(unix)]
static SIGPIPE_WAS_IGNORED: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
static STARTUP_STATE_WAS_CAPTURED: AtomicBool = AtomicBool::new(false);

/// Captures stdio and SIGPIPE state at process initialization, before `main()` runs.
///
/// # Safety
/// Called from `.init_array` before `main()`. Only reads stdio/SIGPIPE state and reopens closed stdio.
#[cfg(unix)]
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "C" fn capture_startup_state() {
    use nix::libc;
    use std::mem::MaybeUninit;
    use std::ptr;

    // No spinlock because we're single-threaded at this point
    if STARTUP_STATE_WAS_CAPTURED.swap(true, Ordering::Relaxed) {
        return;
    }

    // Capture stdio state
    let is_closed = |i: libc::c_int| unsafe { libc::fcntl(i, libc::F_GETFD) == -1 };
    let stdin_was_closed = is_closed(libc::STDIN_FILENO);
    STDIN_WAS_CLOSED.store(stdin_was_closed, Ordering::Relaxed);
    let stdout_was_closed = is_closed(libc::STDOUT_FILENO);
    let stderr_was_closed = is_closed(libc::STDERR_FILENO);
    STDERR_WAS_CLOSED.store(stderr_was_closed, Ordering::Relaxed);
    // open read-only stdout and stderr, and write-only stdin. Then `rustix::io` reports `EBADF`.
    // TODO(MSRV>=1.102): remove all of STD*_WAS_CLOSED <https://github.com/rust-lang/rust/pull/166117>
    let dev_null = c"/dev/null".as_ptr();
    // SAFETY: `dev_null` is a valid NUL-terminated path.
    if (stdin_was_closed && unsafe { libc::open(dev_null, libc::O_WRONLY) } != libc::STDIN_FILENO)
        || (stdout_was_closed
            && unsafe { libc::open(dev_null, libc::O_RDONLY) } != libc::STDOUT_FILENO)
        || (stderr_was_closed
            && unsafe { libc::open(dev_null, libc::O_RDONLY) } != libc::STDERR_FILENO)
    {
        // `std` crashes when `/dev` is not mounted and stdio was closed.
        // SAFETY: no preconditions.
        unsafe { libc::abort() }
    }

    // Capture SIGPIPE state
    let mut current = MaybeUninit::<libc::sigaction>::uninit();
    // SAFETY: sigaction with null new-action just queries current state
    if unsafe { libc::sigaction(libc::SIGPIPE, ptr::null(), current.as_mut_ptr()) } == 0 {
        // SAFETY: sigaction succeeded, so current is initialized
        let ignored = unsafe { current.assume_init() }.sa_sigaction == libc::SIG_IGN;
        SIGPIPE_WAS_IGNORED.store(ignored, Ordering::Release);
    }
}

/// Initializes startup state capture. Call once at crate root level.
#[macro_export]
#[cfg(unix)]
macro_rules! init_startup_state_capture {
    () => {
        #[cfg(not(target_vendor = "apple"))]
        #[used]
        #[unsafe(link_section = ".init_array")]
        static CAPTURE_STARTUP_STATE: unsafe extern "C" fn() =
            $crate::signals::capture_startup_state;

        #[cfg(target_vendor = "apple")]
        #[used]
        #[unsafe(link_section = "__DATA,__mod_init_func")]
        static CAPTURE_STARTUP_STATE: unsafe extern "C" fn() =
            $crate::signals::capture_startup_state;
    };
}

#[macro_export]
#[cfg(not(unix))]
macro_rules! init_startup_state_capture {
    () => {};
}

#[cfg(unix)]
pub fn stdin_was_closed() -> bool {
    STDIN_WAS_CLOSED.load(Ordering::Relaxed)
}

#[cfg(not(unix))]
pub const fn stdin_was_closed() -> bool {
    false
}

#[cfg(unix)]
pub fn stderr_was_closed() -> bool {
    STDERR_WAS_CLOSED.load(Ordering::Relaxed)
}

#[cfg(not(unix))]
pub const fn stderr_was_closed() -> bool {
    false
}

/// Returns whether SIGPIPE was ignored at process startup.
#[cfg(unix)]
pub fn sigpipe_was_ignored() -> bool {
    SIGPIPE_WAS_IGNORED.load(Ordering::Acquire)
}

#[cfg(not(unix))]
pub const fn sigpipe_was_ignored() -> bool {
    false
}

#[cfg(target_os = "linux")]
pub fn ensure_stdout_not_broken() -> std::io::Result<bool> {
    use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
    use nix::sys::stat::{SFlag, fstat};
    use std::io::stdout;
    use std::os::fd::AsFd;

    let out = stdout();

    // First, check that stdout is a fifo and return true if it's not the case
    let stat = fstat(&out)?;
    if !SFlag::from_bits_truncate(stat.st_mode).contains(SFlag::S_IFIFO) {
        return Ok(true);
    }

    // POLLRDBAND is the flag used by GNU tee.
    let mut pfds = [PollFd::new(out.as_fd(), PollFlags::POLLRDBAND)];

    // Then, ensure that the pipe is not broken.
    // Use ZERO timeout to return immediately - we just want to check the current state.
    let res = poll(&mut pfds, PollTimeout::ZERO)?;

    if res > 0 {
        // poll returned with events ready - check if POLLERR is set (pipe broken)
        let error = pfds.iter().any(|pfd| {
            if let Some(revents) = pfd.revents() {
                revents.contains(PollFlags::POLLERR)
            } else {
                true
            }
        });
        return Ok(!error);
    }

    // res == 0 means no events ready (timeout reached immediately with ZERO timeout).
    // This means the pipe is healthy (not broken).
    // res < 0 would be an error, but nix returns Err in that case.
    Ok(true)
}

#[cfg(all(test, unix, not(target_vendor = "apple")))]
mod with_sigpipe_blocked_tests {
    use super::*;
    use nix::{libc, sys::signal::raise};
    use std::io::{self, BufWriter, Write};

    /// Isolate process-wide signal changes and check that the mask and pending
    /// SIGPIPE are preserved after each case.
    fn run_isolated(name: &str, handler: SigHandler, pending: bool, check: impl FnOnce()) {
        const CHILD_TEST: &str = "UUCORE_TEST_WITH_SIGPIPE_BLOCKED";

        if std::env::var(CHILD_TEST).as_deref() != Ok(name) {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    &format!("features::signals::with_sigpipe_blocked_tests::{name}"),
                    "--nocapture",
                ])
                .env(CHILD_TEST, name)
                .output()
                .unwrap();
            assert!(output.status.success(), "{name}: {output:?}");
            assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
            return;
        }

        // SAFETY: callers pass only predefined dispositions, not custom handlers.
        unsafe { signal(SIGPIPE, handler) }.unwrap();
        let mut original_mask = SigSet::thread_get_mask().unwrap();
        original_mask.add(Signal::SIGUSR1);
        if pending {
            original_mask.add(SIGPIPE);
        } else {
            original_mask.remove(SIGPIPE);
        }
        original_mask.thread_set_mask().unwrap();
        if pending {
            raise(SIGPIPE).unwrap();
        }

        check();
        assert_eq!(SigSet::thread_get_mask().unwrap(), original_mask);
        assert_eq!(sigpipe_pending(), pending);
    }

    fn sigpipe_pending() -> bool {
        let mut pending = std::mem::MaybeUninit::<libc::sigset_t>::uninit();
        // SAFETY: sigpending initializes valid storage on success.
        assert_eq!(unsafe { libc::sigpending(pending.as_mut_ptr()) }, 0);
        // SAFETY: the preceding call succeeded and SIGPIPE is valid.
        let member = unsafe { libc::sigismember(pending.as_ptr(), libc::SIGPIPE) };
        assert_ne!(member, -1);
        member != 0
    }

    fn broken_pipe() -> std::fs::File {
        let (read_end, write_end) = nix::unistd::pipe().unwrap();
        drop(read_end);
        std::fs::File::from(write_end)
    }

    fn assert_epipe(error: io::Error) {
        assert_eq!(error.raw_os_error(), Some(libc::EPIPE));
    }

    fn check_broken_pipe() {
        let mut writer = broken_pipe();
        assert_epipe(with_sigpipe_blocked(|| writer.write(b"x")).unwrap_err());
    }

    #[test]
    fn returns_value() {
        run_isolated("returns_value", SigDfl, false, || {
            assert_eq!(with_sigpipe_blocked(|| Ok(42)).unwrap(), 42);
        });
    }

    #[test]
    fn default_sigpipe() {
        run_isolated("default_sigpipe", SigDfl, false, check_broken_pipe);
    }

    #[test]
    fn ignored_sigpipe() {
        run_isolated("ignored_sigpipe", SigIgn, false, check_broken_pipe);
    }

    #[test]
    fn pending_sigpipe() {
        run_isolated("pending_sigpipe", SigDfl, true, check_broken_pipe);
    }

    #[test]
    #[cfg(panic = "unwind")]
    fn panic() {
        run_isolated("panic", SigDfl, false, || {
            let result = std::panic::catch_unwind(|| {
                let _: io::Result<()> = with_sigpipe_blocked(|| panic!("test panic"));
            });
            assert!(result.is_err());
        });
    }

    #[test]
    #[cfg(panic = "unwind")]
    fn panic_after_broken_pipe() {
        run_isolated("panic_after_broken_pipe", SigDfl, false, || {
            let result = std::panic::catch_unwind(|| {
                let mut writer = broken_pipe();
                let _: io::Result<()> = with_sigpipe_blocked(|| {
                    assert_epipe(writer.write(b"x").unwrap_err());
                    panic!("panic after a broken pipe");
                });
            });
            assert!(result.is_err());
        });
    }

    #[test]
    fn handled_errors() {
        run_isolated("handled_errors", SigDfl, false, || {
            let mut writer = broken_pipe();
            with_sigpipe_blocked(|| {
                for _ in 0..3 {
                    assert_epipe(writer.write(b"x").unwrap_err());
                }
                Ok(())
            })
            .unwrap();
        });
    }

    #[test]
    fn mapped_error() {
        run_isolated("mapped_error", SigDfl, false, || {
            let mut writer = broken_pipe();
            let error = with_sigpipe_blocked(|| {
                writer
                    .write(b"x")
                    .map_err(|error| io::Error::other(error.to_string()))
            })
            .unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::Other);
        });
    }

    #[test]
    fn buffered_flush() {
        run_isolated("buffered_flush", SigDfl, false, || {
            let error = with_sigpipe_blocked(|| {
                let mut writer = BufWriter::new(broken_pipe());
                writer.write_all(b"x")?;
                writer.flush()
            })
            .unwrap_err();
            assert_epipe(error);
        });
    }
}

#[test]
#[cfg(unix)]
fn test_prepare_child_wait() {
    const CHILD_MODE: &str = "UUCORE_TEST_PREPARE_CHILD_WAIT";
    if let Ok(mode) = std::env::var(CHILD_MODE) {
        extern "C" fn handler(_: core::ffi::c_int) {}

        let initial_handler = match mode.as_str() {
            "ignored" => SigIgn,
            "default" => SigDfl,
            "custom" => SigHandler::Handler(handler),
            _ => panic!("unexpected child mode"),
        };
        let action = SigAction::new(initial_handler, SaFlags::SA_RESTART, SigSet::empty());
        // SAFETY: the custom handler does nothing and is async-signal-safe.
        unsafe { sigaction(Signal::SIGCHLD, &action) }.unwrap();
        prepare_child_wait().unwrap();
        // SAFETY: reinstall an async-signal-safe action to inspect the previous one.
        let previous = unsafe { sigaction(Signal::SIGCHLD, &action) }.unwrap();
        let expected = if mode == "ignored" {
            SigDfl
        } else {
            initial_handler
        };
        match (previous.handler(), expected) {
            (SigDfl, SigDfl) => (),
            (SigHandler::Handler(actual), SigHandler::Handler(expected)) => {
                assert!(std::ptr::fn_addr_eq(actual, expected));
            }
            (actual, expected) => panic!("expected {expected:?}, got {actual:?}"),
        }
        if mode != "ignored" {
            assert_eq!(previous.flags(), action.flags());
            assert_eq!(previous.mask(), action.mask());
        }
        return;
    }

    // Signal dispositions are process-wide: isolate each case from other tests.
    for mode in ["ignored", "default", "custom"] {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "features::signals::test_prepare_child_wait",
                "--nocapture",
            ])
            .env(CHILD_MODE, mode)
            .output()
            .unwrap();
        assert!(output.status.success(), "{mode}: {output:?}");
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
    }
}

#[test]
fn signal_by_value() {
    assert_eq!(signal_by_name_or_value("0"), Some(0));
    for (value, _signal) in ALL_SIGNALS.iter().enumerate() {
        assert_eq!(signal_by_name_or_value(&value.to_string()), Some(value));
    }
}

#[test]
fn signal_by_short_name() {
    for (value, signal) in ALL_SIGNALS.iter().enumerate() {
        assert_eq!(signal_by_name_or_value(signal), Some(value));
    }
}

#[test]
fn signal_by_long_name() {
    for (value, signal) in ALL_SIGNALS.iter().enumerate() {
        assert_eq!(
            signal_by_name_or_value(&format!("SIG{signal}")),
            Some(value)
        );
    }
}

#[test]
fn signal_by_doubled_sig_prefix_is_rejected() {
    // A doubled "SIG" (e.g. a typo'd "SIGSIGTERM") must not resolve to a real
    // signal: only one leading "SIG" is ever part of the canonical name.
    assert_eq!(signal_by_name_or_value("SIGSIGTERM"), None);
    assert_eq!(signal_list_value_by_name_or_number("SIGSIGKILL"), None);
}

#[test]
fn name() {
    for (value, signal) in ALL_SIGNALS.iter().enumerate() {
        assert_eq!(signal_name_by_value(value), Some(signal.to_string()));
    }
}

#[test]
fn list_signal_names_match_static_signal_names() {
    for (value, signal) in ALL_SIGNALS.iter().enumerate() {
        assert_eq!(signal_list_name_by_value(value), Some(signal.to_string()));
    }
}

#[test]
fn list_signal_numbers_follow_upper_bound() {
    assert_eq!(
        signal_list_value_by_name_or_number(&signal_number_upper_bound().to_string()),
        Some(signal_number_upper_bound())
    );
    assert_eq!(
        signal_list_value_by_name_or_number(&(signal_number_upper_bound() + 1).to_string()),
        None
    );
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn linux_realtime_signal_upper_bound_includes_rtmax() {
    let (_, rtmax) = realtime_signal_bounds().unwrap();
    assert!(signal_number_upper_bound() >= rtmax);
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn linux_realtime_signal_names_are_listed() {
    let (rtmin, rtmax) = realtime_signal_bounds().unwrap();

    assert_eq!(signal_list_name_by_value(rtmin), Some("RTMIN".to_string()));
    assert_eq!(signal_list_name_by_value(rtmax), Some("RTMAX".to_string()));
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn linux_realtime_signal_names_resolve_to_runtime_values() {
    let (rtmin, rtmax) = realtime_signal_bounds().unwrap();

    assert_eq!(signal_list_value_by_name_or_number("RTMIN"), Some(rtmin));
    assert_eq!(signal_list_value_by_name_or_number("RTMAX"), Some(rtmax));
    assert_eq!(signal_list_value_by_name_or_number("SIGRTMIN"), Some(rtmin));
    assert_eq!(signal_list_value_by_name_or_number("SIGRTMAX"), Some(rtmax));
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn linux_sigio_alias_resolves_to_poll_signal() {
    let sigio = libc::SIGIO as usize;

    assert_eq!(signal_by_name_or_value("IO"), Some(sigio));
    assert_eq!(signal_by_name_or_value("SIGIO"), Some(sigio));
    assert_eq!(signal_list_value_by_name_or_number("IO"), Some(sigio));
    assert_eq!(signal_list_value_by_name_or_number("SIGIO"), Some(sigio));
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn linux_unnamed_signal_numbers_are_valid_for_lists() {
    assert_eq!(signal_list_value_by_name_or_number("32"), Some(32));
    assert_eq!(signal_list_value_by_name_or_number("33"), Some(33));
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn linux_realtime_signals_resolve_by_name_or_value() {
    let (rtmin, rtmax) = realtime_signal_bounds().unwrap();

    // By name
    assert_eq!(signal_by_name_or_value("RTMIN"), Some(rtmin));
    for i in 1..rtmax - rtmin - 1 {
        assert_eq!(
            signal_by_name_or_value(&format!("RTMIN+{i}")),
            Some(rtmin + i)
        );
        assert_eq!(
            signal_by_name_or_value(&format!("RTMAX-{i}")),
            Some(rtmax - i)
        );
    }
    assert_eq!(signal_by_name_or_value("RTMAX"), Some(rtmax));
    assert_eq!(signal_by_name_or_value("SIGRTMIN"), Some(rtmin));
    for i in 1..rtmax - rtmin - 1 {
        assert_eq!(
            signal_by_name_or_value(&format!("SIGRTMIN+{i}")),
            Some(rtmin + i)
        );
        assert_eq!(
            signal_by_name_or_value(&format!("SIGRTMAX-{i}")),
            Some(rtmax - i)
        );
    }
    assert_eq!(signal_by_name_or_value("SIGRTMAX"), Some(rtmax));

    // By numeric value
    assert_eq!(signal_by_name_or_value(&rtmin.to_string()), Some(rtmin));
    for i in 1..rtmax - rtmin - 1 {
        let value = rtmin + i;
        assert_eq!(signal_by_name_or_value(&value.to_string()), Some(value));
    }
    assert_eq!(signal_by_name_or_value(&rtmax.to_string()), Some(rtmax));
}
