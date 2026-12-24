// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore logind ppid ptmx devpts

//! Resolve a session's terminal from its process tree and device identities.

use std::collections::{HashSet, VecDeque};
use std::fs;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};

use libc::pid_t;
use procfs::process::{Process as ProcProcess, Stat as ProcStat};

pub(super) struct ProcessTerminals {
    proc_dir: PathBuf,
    pts_dir: PathBuf,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ProcessInfo {
    parent: pid_t,
    terminal: u64,
    start_time: u64,
}

impl ProcessInfo {
    fn from_stat(stat: &ProcStat) -> Self {
        Self {
            parent: stat.ppid,
            terminal: terminal_number(stat.tty_nr),
            start_time: stat.starttime,
        }
    }
}

fn terminal_number(raw: i32) -> u64 {
    u64::from(raw as u32)
}

impl ProcessTerminals {
    pub(super) fn read() -> Self {
        Self::read_from(Path::new("/proc"), Path::new("/dev/pts"))
    }

    fn read_from(proc_dir: &Path, pts_dir: &Path) -> Self {
        Self {
            proc_dir: proc_dir.to_owned(),
            pts_dir: pts_dir.to_owned(),
        }
    }

    fn read_process(&self, pid: pid_t) -> Option<(ProcProcess, ProcessInfo)> {
        let process = ProcProcess::new_with_root(self.proc_dir.join(pid.to_string())).ok()?;
        let info = ProcessInfo::from_stat(&process.stat().ok()?);
        Some((process, info))
    }

    fn thread_children(process: &ProcProcess) -> Result<Vec<pid_t>, ()> {
        let tasks = process.tasks().map_err(|_| ())?;
        let mut children = Vec::new();
        for task in tasks {
            let task = task.map_err(|_| ())?;
            children.extend(
                task.children()
                    .map_err(|_| ())?
                    .into_iter()
                    .filter_map(|child| i32::try_from(child).ok())
                    .filter(|&child| child > 0),
            );
        }
        Ok(children)
    }

    fn resolve_terminal(&self, terminal: u64) -> Option<String> {
        if terminal == 0 {
            return None;
        }

        let minor = libc::minor(terminal as libc::dev_t).to_string();
        let path = self.pts_dir.join(&minor);
        let metadata = fs::metadata(path).ok()?;
        if metadata.file_type().is_char_device() && metadata.rdev() as u64 == terminal {
            Some(format!("pts/{minor}"))
        } else {
            None
        }
    }

    pub(super) fn find(
        &self,
        leader: pid_t,
        session: &str,
        mut session_for_pid: impl FnMut(pid_t) -> Option<String>,
    ) -> Option<String> {
        let mut pending = VecDeque::from([(leader, None)]);
        let mut queued = HashSet::from([leader]);
        while let Some((pid, expected_parent)) = pending.pop_front() {
            let Some((process, info)) = self.read_process(pid) else {
                continue;
            };
            // Recheck after the logind query to reject stale process data.
            if expected_parent.is_some_and(|parent| info.parent != parent)
                || session_for_pid(pid).as_deref() != Some(session)
                || self.read_process(pid).map(|(_, current)| current) != Some(info)
            {
                continue;
            }
            if let Some(tty) = self.resolve_terminal(info.terminal) {
                return Some(tty);
            }
            let Ok(children) = Self::thread_children(&process) else {
                continue;
            };
            for child in children {
                if queued.insert(child) {
                    pending.push_back((child, Some(pid)));
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write as _;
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
            // SAFETY: output pointers are valid and optional arguments are null.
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
            // SAFETY: openpty returned two new descriptors owned exactly once.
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
        fs::create_dir_all(&dir).unwrap();

        let mut fields = format!("S {parent} {pid} {pid} {}", terminal as i32);
        fields.push_str(&" 0".repeat(14));
        write!(&mut fields, " {start_time}").unwrap();
        fields.push_str(&" 0".repeat(15));
        fs::write(dir.join("stat"), format!("{pid} (shell) {fields}\n")).unwrap();
        write_thread(root, pid, pid, children);
    }

    fn write_thread(root: &Path, pid: pid_t, tid: pid_t, children: &[pid_t]) {
        let task = root.join(pid.to_string()).join(format!("task/{tid}"));
        fs::create_dir_all(&task).unwrap();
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

        write_process(proc_dir.path(), 400, 1, 0, 1, &[410, 420]);
        write_process(proc_dir.path(), 410, 400, 0, 1, &[200]);
        write_process(proc_dir.path(), 420, 400, login.device, 1, &[]);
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
    fn test_follows_children_of_worker_threads() {
        let login = Pty::new();
        let proc_dir = tempfile::tempdir().unwrap();

        write_process(proc_dir.path(), 400, 1, 0, 1, &[]);
        write_thread(proc_dir.path(), 400, 401, &[410]);
        write_process(proc_dir.path(), 410, 400, login.device, 1, &[]);

        let terminals = ProcessTerminals::read_from(proc_dir.path(), Path::new("/dev/pts"));
        assert_eq!(
            terminals.find(400, "ssh", |_| Some("ssh".into())),
            Some(login.name)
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
        fs::create_dir(proc_dir.path().join("430")).unwrap();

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
        for replacement in [Some((0, 1)), Some((tty.device, 2)), None] {
            write_process(proc_dir.path(), 400, 1, tty.device, 1, &[]);
            assert_eq!(
                terminals.find(400, "ssh", |_| {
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
        assert_eq!(terminal_number(-2_147_483_648), 0x8000_0000);
    }

    #[test]
    fn test_resolves_only_complete_terminal_device_number() {
        let pty = Pty::new();
        let pts_dir = tempfile::tempdir().unwrap();
        let minor = libc::minor(pty.device as libc::dev_t).to_string();
        let link = pts_dir.path().join(&minor);

        std::os::unix::fs::symlink(Path::new("/dev").join(&pty.name), &link).unwrap();
        let terminals = ProcessTerminals::read_from(Path::new("/proc"), pts_dir.path());
        assert_eq!(
            terminals.resolve_terminal(pty.device),
            Some(format!("pts/{minor}"))
        );

        fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink("/dev/null", &link).unwrap();
        assert_eq!(terminals.resolve_terminal(pty.device), None);
    }
}
