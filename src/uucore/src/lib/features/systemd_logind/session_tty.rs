// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore logind ppid ptmx devpts

//! Resolve a session's terminal using process ancestry and device identities.
//!
//! The process fields are documented in `proc_pid_stat(5)`:
//! <https://man7.org/linux/man-pages/man5/proc_pid_stat.5.html>.
//! Descendants are listed in `proc_tid_children(5)`:
//! <https://man7.org/linux/man-pages/man5/proc_tid_children.5.html>.
//! Session membership is supplied by `sd_pid_get_session(3)`:
//! <https://www.freedesktop.org/software/systemd/man/latest/sd_pid_get_session.html>.
//!
//! Recovery is best effort: independent devpts instances can reuse device numbers,
//! and `tty_nr` does not identify which filesystem owns a terminal.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};

use libc::pid_t;

pub(super) struct ProcessTerminals {
    proc_dir: PathBuf,
    devices: HashMap<u64, String>,
}

#[derive(PartialEq, Eq)]
struct Process {
    parent: pid_t,
    terminal: u64,
    start_time: u64,
}

impl Process {
    fn read(dir: &Path) -> Option<Self> {
        Self::parse(&fs::read(dir.join("stat")).ok()?)
    }

    fn parse(stat: &[u8]) -> Option<Self> {
        // The command name may contain parentheses, whitespace and non-UTF-8 bytes.
        // All fields after its final ')' are ASCII.
        let end = stat.iter().rposition(|&byte| byte == b')')?;
        let mut fields = std::str::from_utf8(&stat[end + 1..])
            .ok()?
            .split_ascii_whitespace();
        let parent = fields.nth(1)?.parse().ok()?; // field 4: ppid
        let terminal = fields.nth(2)?.parse::<i32>().ok()?; // field 7: tty_nr
        let start_time = fields.nth(14)?.parse().ok()?; // field 22: starttime
        Some(Self {
            parent,
            // proc_pid_stat(5) prints the device ID as a signed 32-bit integer.
            terminal: u64::from(terminal as u32),
            start_time,
        })
    }
}

impl ProcessTerminals {
    pub(super) fn read() -> Self {
        Self::read_from(Path::new("/proc"), Path::new("/dev/pts"))
    }

    fn read_from(proc_dir: &Path, pts_dir: &Path) -> Self {
        let mut result = Self {
            proc_dir: proc_dir.to_owned(),
            devices: HashMap::new(),
        };
        if let Ok(entries) = fs::read_dir(pts_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let Some(name) = name.to_str() else {
                    continue;
                };
                // In particular, exclude the PTY multiplexer, ptmx.
                if name.is_empty() || !name.bytes().all(|byte| byte.is_ascii_digit()) {
                    continue;
                }
                if let Ok(metadata) = entry.metadata()
                    && metadata.file_type().is_char_device()
                {
                    result
                        .devices
                        .insert(metadata.rdev(), format!("pts/{name}"));
                }
            }
        }
        result
    }

    pub(super) fn find(
        &self,
        leader: pid_t,
        session: &str,
        mut session_for_pid: impl FnMut(pid_t) -> Option<String>,
    ) -> Option<String> {
        if self.devices.is_empty() {
            return None;
        }
        let mut pending = VecDeque::from([(leader, None)]);
        let mut visited = HashSet::new();
        while let Some((pid, parent)) = pending.pop_front() {
            if !visited.insert(pid) {
                continue;
            }
            let dir = self.proc_dir.join(pid.to_string());
            let Some(process) = Process::read(&dir) else {
                continue;
            };
            // Processes can exit, be reparented or enter another login session.
            // Recheck identity after querying logind to reject reused PIDs and
            // processes that detached from their terminal during the lookup.
            if parent.is_some_and(|parent| process.parent != parent)
                || session_for_pid(pid).as_deref() != Some(session)
                || Process::read(&dir).as_ref() != Some(&process)
            {
                continue;
            }
            if let Some(tty) = self.devices.get(&process.terminal) {
                return Some(tty.clone());
            }
            // Breadth-first traversal prefers the login shell's terminal over
            // terminals created by programs running inside that shell.
            if let Ok(children) = fs::read_to_string(dir.join(format!("task/{pid}/children"))) {
                pending.extend(
                    children
                        .split_ascii_whitespace()
                        .filter_map(|child| child.parse::<pid_t>().ok())
                        .filter(|&child| child > 0)
                        .map(|child| (child, Some(pid))),
                );
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    struct Pty {
        _master: OwnedFd,
        _slave: OwnedFd,
        name: String,
        device: u64,
    }

    impl Pty {
        fn new() -> Self {
            let mut master = -1;
            let mut slave = -1;
            // SAFETY: both output pointers are valid; null optional arguments
            // request default terminal settings and no name buffer.
            assert_eq!(
                unsafe {
                    libc::openpty(
                        &raw mut master,
                        &raw mut slave,
                        std::ptr::null_mut(),
                        std::ptr::null(),
                        std::ptr::null(),
                    )
                },
                0
            );
            // SAFETY: openpty returned two new descriptors, each owned exactly once.
            let (master, slave) =
                unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
            let path = fs::read_link(format!("/proc/self/fd/{}", slave.as_raw_fd())).unwrap();
            Self {
                _master: master,
                _slave: slave,
                name: path.strip_prefix("/dev").unwrap().to_str().unwrap().into(),
                device: fs::metadata(path).unwrap().rdev(),
            }
        }
    }

    fn write_process(
        root: &Path,
        pid: pid_t,
        parent: pid_t,
        terminal: u64,
        start_time: u64,
        children: &[pid_t],
    ) {
        let dir = root.join(pid.to_string());
        let task = dir.join(format!("task/{pid}"));
        fs::create_dir_all(&task).unwrap();
        let mut stat = format!("{pid} (shell ) ").into_bytes();
        stat.push(0xff);
        stat.extend_from_slice(
            format!(
                ") S {parent} {pid} {pid} {} {}{start_time}\n",
                terminal as i32,
                "0 ".repeat(14)
            )
            .as_bytes(),
        );
        fs::write(dir.join("stat"), stat).unwrap();
        fs::write(
            task.join("children"),
            children
                .iter()
                .map(pid_t::to_string)
                .collect::<Vec<_>>()
                .join(" "),
        )
        .unwrap();
    }

    #[test]
    fn test_recovers_separate_sessions_and_prefers_login_terminal() {
        let login = Pty::new();
        let nested = Pty::new();
        let other_login = Pty::new();
        let proc_dir = tempfile::tempdir().unwrap();
        let terminals = ProcessTerminals::read_from(proc_dir.path(), Path::new("/dev/pts"));

        // SSH's session leader has no controlling terminal; a descendant does.
        write_process(proc_dir.path(), 400, 1, 0, 1, &[410, 420]);
        write_process(proc_dir.path(), 410, 400, 0, 1, &[200]);
        write_process(proc_dir.path(), 420, 400, login.device, 1, &[]);
        // A smaller PID and an earlier branch must not take precedence over a
        // terminal closer to the leader.
        write_process(proc_dir.path(), 200, 410, nested.device, 1, &[]);
        write_process(proc_dir.path(), 500, 1, 0, 1, &[510]);
        write_process(proc_dir.path(), 510, 500, other_login.device, 1, &[]);

        let session_for_pid = |pid| match pid {
            200 | 400 | 410 | 420 => Some("ssh-a".to_owned()),
            500 | 510 => Some("ssh-b".to_owned()),
            _ => None,
        };
        assert_eq!(
            terminals.find(400, "ssh-a", session_for_pid),
            Some(login.name)
        );
        assert_eq!(
            terminals.find(500, "ssh-b", session_for_pid),
            Some(other_login.name)
        );
    }

    #[test]
    fn test_missing_data_and_other_sessions_are_not_used() {
        let other = Pty::new();
        let proc_dir = tempfile::tempdir().unwrap();
        write_process(proc_dir.path(), 400, 1, 0, 1, &[410, 420, 430]);
        write_process(proc_dir.path(), 410, 400, other.device, 1, &[]);
        write_process(proc_dir.path(), 420, 400, 0, 1, &[]);
        fs::write(proc_dir.path().join("420/stat"), b"incomplete").unwrap();
        fs::create_dir(proc_dir.path().join("430")).unwrap(); // process exited

        let terminals = ProcessTerminals::read_from(proc_dir.path(), Path::new("/dev/pts"));
        assert_eq!(
            terminals.find(400, "ssh", |pid| {
                Some(if pid == 400 { "ssh" } else { "another-session" }.to_owned())
            }),
            None
        );
        assert_eq!(terminals.find(400, "ssh", |_| None), None);
        assert_eq!(terminals.find(430, "ssh", |_| Some("ssh".into())), None);
        assert_eq!(
            ProcessTerminals::read_from(proc_dir.path(), &proc_dir.path().join("missing")).find(
                400,
                "ssh",
                |_| Some("ssh".into())
            ),
            None
        );
    }

    #[test]
    fn test_reparented_child_is_not_used() {
        let tty = Pty::new();
        let proc_dir = tempfile::tempdir().unwrap();
        write_process(proc_dir.path(), 400, 1, 0, 1, &[410]);
        write_process(proc_dir.path(), 410, 1, tty.device, 1, &[]);
        let terminals = ProcessTerminals::read_from(proc_dir.path(), Path::new("/dev/pts"));
        assert_eq!(terminals.find(400, "ssh", |_| Some("ssh".into())), None);
    }

    #[test]
    fn test_missing_children_does_not_scan_other_processes() {
        let tty = Pty::new();
        let proc_dir = tempfile::tempdir().unwrap();
        write_process(proc_dir.path(), 400, 1, 0, 1, &[410]);
        write_process(proc_dir.path(), 410, 400, tty.device, 1, &[]);
        fs::remove_file(proc_dir.path().join("400/task/400/children")).unwrap();
        let terminals = ProcessTerminals::read_from(proc_dir.path(), Path::new("/dev/pts"));
        assert_eq!(terminals.find(400, "ssh", |_| Some("ssh".into())), None);
    }

    #[test]
    fn test_stale_process_terminal_is_not_used() {
        let tty = Pty::new();
        let proc_dir = tempfile::tempdir().unwrap();
        let terminals = ProcessTerminals::read_from(proc_dir.path(), Path::new("/dev/pts"));
        // Detachment, PID reuse with the same terminal, and process exit.
        for replacement in [Some((0, 1)), Some((tty.device, 2)), None] {
            write_process(proc_dir.path(), 400, 1, tty.device, 1, &[]);
            assert_eq!(
                terminals.find(400, "ssh", |_| {
                    // Change the process while its logind membership is queried.
                    if let Some((terminal, start_time)) = replacement {
                        write_process(proc_dir.path(), 400, 1, terminal, start_time, &[]);
                    } else {
                        fs::remove_file(proc_dir.path().join("400/stat")).unwrap();
                    }
                    Some("ssh".into())
                }),
                None
            );
        }
    }

    #[test]
    fn test_process_cycles_terminate() {
        // Reading /proc is not atomic; PID reuse must not make traversal loop.
        let _tty = Pty::new();
        let proc_dir = tempfile::tempdir().unwrap();
        write_process(proc_dir.path(), 400, 410, 0, 1, &[410, 410]);
        write_process(proc_dir.path(), 410, 400, 0, 1, &[400]);
        let terminals = ProcessTerminals::read_from(proc_dir.path(), Path::new("/dev/pts"));
        let mut visits = 0;
        assert_eq!(
            terminals.find(400, "ssh", |_| {
                visits += 1;
                assert!(visits <= 2);
                Some("ssh".into())
            }),
            None
        );
        assert_eq!(visits, 2);
    }

    #[test]
    fn test_signed_terminal_device_number() {
        let process =
            Process::parse(b"4 (shell) S 1 4 4 -2147483648 0 0 0 0 0 0 0 0 0 0 0 0 0 0 42")
                .unwrap();
        assert_eq!(process.terminal, 0x8000_0000);
        assert_eq!(process.parent, 1);
        assert_eq!(process.start_time, 42);
    }
}
