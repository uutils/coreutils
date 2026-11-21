// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore logind libsystemd btime unref RAII testuser GETPW sysconf

//! Systemd-logind support for reading login records
//!
//! This module provides systemd-logind based implementation for reading
//! login records as an alternative to traditional utmp/utmpx files.
//! When the systemd-logind feature is enabled and systemd is available,
//! this will be used instead of traditional utmp files.

use core::ffi::CStr;
use std::cell::OnceCell;
use std::mem::MaybeUninit;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{UResult, USimpleError};

mod session_tty;

/// FFI bindings for libsystemd login and D-Bus functions
mod ffi {
    use core::ffi::{c_char, c_int, c_uint};

    #[link(name = "systemd")]
    unsafe extern "C" {
        pub fn sd_get_sessions(sessions: *mut *mut *mut c_char) -> c_int;
        pub fn sd_session_get_uid(session: *const c_char, uid: *mut c_uint) -> c_int;
        pub fn sd_session_get_start_time(session: *const c_char, usec: *mut u64) -> c_int;
        pub fn sd_session_get_tty(session: *const c_char, tty: *mut *mut c_char) -> c_int;
        pub fn sd_session_get_type(session: *const c_char, session_type: *mut *mut c_char)
        -> c_int;
        pub fn sd_session_get_service(session: *const c_char, service: *mut *mut c_char) -> c_int;
        pub fn sd_session_get_leader(session: *const c_char, leader: *mut libc::pid_t) -> c_int;
        pub fn sd_pid_get_session(pid: libc::pid_t, session: *mut *mut c_char) -> c_int;
        pub fn sd_session_get_remote_host(
            session: *const c_char,
            remote_host: *mut *mut c_char,
        ) -> c_int;
        pub fn sd_session_get_display(session: *const c_char, display: *mut *mut c_char) -> c_int;
        pub fn sd_session_get_seat(session: *const c_char, seat: *mut *mut c_char) -> c_int;

    }
}

fn combine_service_and_tty(service: &str, tty: &str) -> String {
    if service.is_empty() {
        tty.to_owned()
    } else if tty.is_empty() {
        service.to_owned()
    } else {
        format!("{service} {tty}")
    }
}

/// Return the displayed terminal label and, when available, its device name.
///
/// A `tty` session without a TTY property can acquire the device from its
/// process tree, falling back to the service name when recovery fails.
fn session_terminal(
    session_type: &str,
    service: &str,
    recorded_tty: &str,
    recovered_tty: Option<&str>,
) -> (String, String) {
    if !recorded_tty.is_empty() {
        return (recorded_tty.to_owned(), recorded_tty.to_owned());
    }

    match session_type {
        "tty" => recovered_tty.map_or_else(
            || (service.to_owned(), String::new()),
            |tty| (combine_service_and_tty(service, tty), tty.to_owned()),
        ),
        _ => (String::new(), String::new()),
    }
}

/// Safe wrapper functions for libsystemd FFI calls
mod login {
    use super::ffi;
    use core::ffi::{CStr, c_char, c_int};
    use std::ffi::CString;
    use std::ptr;
    use std::time::SystemTime;

    /// Get all active sessions
    pub fn get_sessions() -> Result<Vec<String>, Box<dyn std::error::Error>> {
        let mut sessions_ptr: *mut *mut c_char = ptr::null_mut();

        let result = unsafe { ffi::sd_get_sessions(&raw mut sessions_ptr) };

        if result < 0 {
            return Err(format!("sd_get_sessions failed: {result}").into());
        }

        let mut sessions = Vec::new();
        if !sessions_ptr.is_null() {
            let mut i = 0;
            loop {
                let session_ptr = unsafe { *sessions_ptr.add(i) };
                if session_ptr.is_null() {
                    break;
                }

                let session_cstr = unsafe { CStr::from_ptr(session_ptr) };
                sessions.push(session_cstr.to_string_lossy().into_owned());

                unsafe { libc::free(session_ptr.cast()) };
                i += 1;
            }

            unsafe { libc::free(sessions_ptr.cast()) };
        }

        Ok(sessions)
    }

    /// Get UID for a session
    pub fn get_session_uid(session_id: &str) -> Result<u32, Box<dyn std::error::Error>> {
        let session_cstring = CString::new(session_id)?;
        let mut uid: core::ffi::c_uint = 0;

        let result = unsafe { ffi::sd_session_get_uid(session_cstring.as_ptr(), &raw mut uid) };

        if result < 0 {
            return Err(
                format!("sd_session_get_uid failed for session '{session_id}': {result}").into(),
            );
        }

        Ok(uid)
    }

    /// Get start time for a session (in microseconds since Unix epoch)
    pub fn get_session_start_time(session_id: &str) -> Result<u64, Box<dyn std::error::Error>> {
        let session_cstring = CString::new(session_id)?;
        let mut usec: u64 = 0;

        let result =
            unsafe { ffi::sd_session_get_start_time(session_cstring.as_ptr(), &raw mut usec) };

        if result < 0 {
            return Err(format!(
                "sd_session_get_start_time failed for session '{session_id}': {result}",
            )
            .into());
        }

        Ok(usec)
    }

    /// Read a string property of a session, such as its TTY or seat, with one of
    /// the `sd_session_get_*` getters. An error or an unset property gives an
    /// empty string.
    pub fn get_session_string(
        session_id: &str,
        getter: unsafe extern "C" fn(*const c_char, *mut *mut c_char) -> c_int,
    ) -> String {
        let Ok(session_cstring) = CString::new(session_id) else {
            return String::new();
        };
        get_string(session_cstring.as_ptr(), getter).unwrap_or_default()
    }

    fn get_string<T>(
        id: T,
        getter: unsafe extern "C" fn(T, *mut *mut c_char) -> c_int,
    ) -> Option<String> {
        let mut value_ptr: *mut c_char = ptr::null_mut();

        // SAFETY: callers pair each getter with the ID type it requires, and
        // provide a valid output pointer.
        let result = unsafe { getter(id, &raw mut value_ptr) };
        if result < 0 || value_ptr.is_null() {
            return None;
        }

        // SAFETY: on success `value_ptr` is a NUL-terminated string allocated by
        // libsystemd, which we own and free once copied.
        let value = unsafe { CStr::from_ptr(value_ptr) }
            .to_string_lossy()
            .into_owned();
        // SAFETY: libsystemd requires the caller to free this allocation once.
        unsafe { libc::free(value_ptr.cast()) };
        Some(value)
    }

    pub fn get_session_leader(session_id: &str) -> Option<libc::pid_t> {
        let session = CString::new(session_id).ok()?;
        let mut leader = 0;
        // SAFETY: the session string and output pointer are valid for the call.
        let result = unsafe { ffi::sd_session_get_leader(session.as_ptr(), &raw mut leader) };
        (result >= 0 && leader > 0).then_some(leader)
    }

    pub fn get_process_session(pid: libc::pid_t) -> Option<String> {
        get_string(pid, ffi::sd_pid_get_session)
    }

    /// Get system boot time using systemd random-seed file fallback
    ///
    /// TODO: This replicates GNU coreutils' fallback behavior for compatibility.
    /// GNU coreutils uses the mtime of /var/lib/systemd/random-seed as a heuristic for boot time
    /// when utmp is unavailable, rather than querying systemd's authoritative `KernelTimestamp`.
    /// This creates inconsistency: `uptime -s` shows the actual kernel boot time
    /// while `who -b` shows ~1 minute later when systemd services start.
    ///
    /// Ideally, both should use the same source (`KernelTimestamp`) for semantic consistency.
    /// Consider proposing to GNU coreutils to use systemd's `KernelTimestamp` property instead.
    pub fn get_boot_time() -> Result<SystemTime, Box<dyn std::error::Error>> {
        use std::fs;

        let metadata = fs::metadata("/var/lib/systemd/random-seed")
            .map_err(|e| format!("Failed to read /var/lib/systemd/random-seed: {e}"))?;

        metadata
            .modified()
            .map_err(|e| format!("Failed to get modification time: {e}").into())
    }
}

/// Login record compatible with utmpx structure
#[derive(Debug, Clone)]
pub struct SystemdLoginRecord {
    pub user: String,
    pub session_id: String,
    pub seat_or_tty: String,
    pub raw_device: String,
    pub host: String,
    pub login_time: SystemTime,
    pub pid: u32,
    pub session_leader_pid: u32,
    pub record_type: SystemdRecordType,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SystemdRecordType {
    UserProcess = 7,  // USER_PROCESS
    LoginProcess = 6, // LOGIN_PROCESS
    BootTime = 2,     // BOOT_TIME
}

impl SystemdLoginRecord {
    /// Check if this is a user process record
    pub fn is_user_process(&self) -> bool {
        !self.user.is_empty() && self.record_type == SystemdRecordType::UserProcess
    }

    /// Get login time as [`time::OffsetDateTime`] compatible with utmpx
    pub fn login_time_offset(&self) -> time::OffsetDateTime {
        let duration = self
            .login_time
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let ts_nanos: i128 = (duration.as_nanos()).try_into().unwrap_or(0);
        let local_offset = time::OffsetDateTime::now_local()
            .map_or_else(|_| time::UtcOffset::UTC, time::OffsetDateTime::offset);
        time::OffsetDateTime::from_unix_timestamp_nanos(ts_nanos)
            .unwrap_or_else(|_| {
                time::OffsetDateTime::now_local()
                    .unwrap_or_else(|_| time::OffsetDateTime::now_utc())
            })
            .to_offset(local_offset)
    }
}

/// Read login records from systemd-logind using safe wrapper functions
pub fn read_login_records() -> UResult<Vec<SystemdLoginRecord>> {
    let mut records = Vec::new();
    let process_terminals = OnceCell::new();

    // Add boot time record first
    if let Ok(boot_time) = login::get_boot_time() {
        let boot_record = SystemdLoginRecord {
            user: "reboot".to_string(),
            session_id: "boot".to_string(),
            seat_or_tty: "~".to_string(), // Traditional boot time indicator
            raw_device: String::new(),
            host: String::new(),
            login_time: boot_time,
            pid: 0,
            session_leader_pid: 0,
            record_type: SystemdRecordType::BootTime,
        };
        records.push(boot_record);
    }

    // Get all active sessions using safe wrapper
    let mut sessions = login::get_sessions()
        .map_err(|e| USimpleError::new(1, format!("Failed to get systemd sessions: {e}")))?;

    // Sort sessions consistently for reproducible output (reverse for TTY sessions first)
    sessions.sort();
    sessions.reverse();

    // Iterate through all sessions
    for session_id in sessions {
        // Get session UID using safe wrapper
        let Ok(uid) = login::get_session_uid(&session_id) else {
            continue;
        };

        // Get username from UID
        let user = unsafe {
            let mut passwd = MaybeUninit::<libc::passwd>::uninit();

            // Get recommended buffer size, fall back if indeterminate
            let buf_size = {
                let size = libc::sysconf(libc::_SC_GETPW_R_SIZE_MAX);
                if size == -1 {
                    16384 // Value was indeterminate, use fallback from getpwuid_r man page
                } else {
                    size as usize
                }
            };
            let mut buf = vec![0u8; buf_size];
            let mut result: *mut libc::passwd = std::ptr::null_mut();

            let ret = libc::getpwuid_r(
                uid,
                passwd.as_mut_ptr(),
                buf.as_mut_ptr().cast(),
                buf.len(),
                &raw mut result,
            );

            if ret == 0 && !result.is_null() {
                let passwd = passwd.assume_init();
                CStr::from_ptr(passwd.pw_name)
                    .to_string_lossy()
                    .into_owned()
            } else {
                format!("{uid}") // fallback to UID if username not found
            }
        };

        // Get start time using safe wrapper, fallback to epoch if unavailable
        let start_time = login::get_session_start_time(&session_id).map_or(UNIX_EPOCH, |usec| {
            UNIX_EPOCH + std::time::Duration::from_micros(usec)
        });

        // Get TTY using safe wrapper.
        let mut tty = login::get_session_string(&session_id, ffi::sd_session_get_tty);
        if tty.starts_with('?') {
            tty = tty[1..].to_string();
        }
        let mut tty_device = tty.clone();

        if tty.is_empty() {
            let session_type = login::get_session_string(&session_id, ffi::sd_session_get_type);
            let service = login::get_session_string(&session_id, ffi::sd_session_get_service);
            let recovered = if session_type == "tty" {
                login::get_session_leader(&session_id).and_then(|leader| {
                    process_terminals
                        .get_or_init(session_tty::ProcessTerminals::read)
                        .find(leader, &session_id, login::get_process_session)
                })
            } else {
                None
            };
            (tty, tty_device) =
                session_terminal(&session_type, &service, &tty, recovered.as_deref());
        }

        // Get seat using safe wrapper
        let mut seat = login::get_session_string(&session_id, ffi::sd_session_get_seat);

        // Strip any existing prefixes from systemd values (if any)
        if seat.starts_with('?') {
            seat = seat[1..].to_string();
        }

        // Get remote host using safe wrapper
        let remote_host = login::get_session_string(&session_id, ffi::sd_session_get_remote_host);

        // Get display using safe wrapper (for GUI sessions)
        let display = login::get_session_string(&session_id, ffi::sd_session_get_display);

        // Determine host (use remote_host if available)
        // If host is local (non-remote) we use display,
        let host = if remote_host.is_empty() {
            display.clone()
        } else {
            remote_host
        };

        // Skip sessions that have neither TTY nor seat (e.g., manager sessions)
        if tty.is_empty() && seat.is_empty() && display.is_empty() {
            continue;
        }

        // A single session can be associated with both a TTY and a seat.
        // GNU `who` and `pinky` create separate records for each.
        // We replicate that behavior here.
        // Order: seat first, then TTY to match expected output

        // Helper closure to create a record
        let create_record = |seat_or_tty: String,
                             raw_device: String,
                             user: String,
                             session_id: String,
                             host: String| {
            SystemdLoginRecord {
                user,
                session_id,
                seat_or_tty,
                raw_device,
                host,
                login_time: start_time,
                pid: 0,
                session_leader_pid: 0,
                record_type: SystemdRecordType::UserProcess,
            }
        };

        // Create records based on available seat/tty/display
        if !seat.is_empty() && !tty.is_empty() {
            // Both seat and tty - need 2 records, clone for first.
            records.push(create_record(
                seat.clone(),
                seat,
                user.clone(),
                session_id.clone(),
                host.clone(),
            ));

            records.push(create_record(tty, tty_device, user, session_id, host));
        } else if !seat.is_empty() {
            // Only seat
            records.push(create_record(seat.clone(), seat, user, session_id, host));
        } else if !tty.is_empty() {
            // Only tty
            records.push(create_record(tty, tty_device, user, session_id, host));
        } else if !display.is_empty() {
            // Only display
            // No raw device for display sessions
            records.push(create_record(
                display,
                String::new(),
                user,
                session_id,
                host,
            ));
        }
    }

    Ok(records)
}

/// Wrapper to provide utmpx-compatible interface for a single record
pub struct SystemdUtmpxCompat {
    record: SystemdLoginRecord,
}

impl SystemdUtmpxCompat {
    /// Create new instance from a [`SystemdLoginRecord`]
    pub fn new(record: SystemdLoginRecord) -> Self {
        Self { record }
    }

    /// A.K.A. `ut.ut_type`
    pub fn record_type(&self) -> i16 {
        self.record.record_type as i16
    }

    /// A.K.A. `ut.ut_pid`
    pub fn pid(&self) -> i32 {
        self.record.pid as i32
    }

    /// A.K.A. `ut.ut_id`
    pub fn terminal_suffix(&self) -> String {
        // Extract last part of session ID or use session ID
        self.record.session_id.clone()
    }

    /// A.K.A. `ut.ut_user`
    pub fn user(&self) -> String {
        self.record.user.clone()
    }

    /// A.K.A. `ut.ut_host`
    pub fn host(&self) -> String {
        self.record.host.clone()
    }

    /// A.K.A. `ut.ut_line`
    pub fn tty_device(&self) -> String {
        // A service label or display name is not a device path.
        self.record.raw_device.clone()
    }

    /// Terminal label for display, including the service for recovered terminals.
    pub fn tty_display(&self) -> String {
        self.record.seat_or_tty.clone()
    }

    /// Login time
    pub fn login_time(&self) -> time::OffsetDateTime {
        self.record.login_time_offset()
    }

    /// Exit status (not available from systemd)
    pub fn exit_status(&self) -> (i16, i16) {
        (0, 0) // Not available from systemd
    }

    /// Check if this is a user process record
    pub fn is_user_process(&self) -> bool {
        self.record.is_user_process()
    }

    /// Canonical host name
    pub fn canon_host(&self) -> String {
        // Simple implementation - just return the host as-is
        // Could be enhanced with DNS lookup like the original
        self.record.host.clone()
    }
}

/// Container for reading multiple systemd records
pub struct SystemdUtmpxIter {
    records: Vec<SystemdLoginRecord>,
    current_index: usize,
}

impl SystemdUtmpxIter {
    /// Create new instance and read records from systemd-logind
    pub fn new() -> UResult<Self> {
        let records = read_login_records()?;
        Ok(Self {
            records,
            current_index: 0,
        })
    }

    /// Create empty iterator (for when systemd initialization fails)
    pub fn empty() -> Self {
        Self {
            records: Vec::new(),
            current_index: 0,
        }
    }

    /// Get next record (similar to getutxent)
    pub fn next_record(&mut self) -> Option<SystemdUtmpxCompat> {
        if self.current_index >= self.records.len() {
            return None;
        }

        let record = self.records[self.current_index].clone();
        self.current_index += 1;

        Some(SystemdUtmpxCompat::new(record))
    }

    /// Get all records at once
    pub fn get_all_records(&self) -> Vec<SystemdUtmpxCompat> {
        self.records
            .iter()
            .cloned()
            .map(SystemdUtmpxCompat::new)
            .collect()
    }

    /// Reset iterator to beginning
    pub fn reset(&mut self) {
        self.current_index = 0;
    }

    /// Get number of records
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// Check if empty
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
}

impl Iterator for SystemdUtmpxIter {
    type Item = SystemdUtmpxCompat;

    fn next(&mut self) -> Option<Self::Item> {
        self.next_record()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_empty_iterator() {
        let mut iter = SystemdUtmpxIter::empty();

        assert_eq!(iter.len(), 0);
        assert!(iter.is_empty());
        assert!(iter.next().is_none());
        assert!(iter.next_record().is_none());
    }

    #[test]
    fn test_iterator_with_mock_data() {
        // Create iterator with mock records
        let mock_records = vec![
            SystemdLoginRecord {
                session_id: "session1".to_string(),
                user: "user1".to_string(),
                seat_or_tty: "tty1".to_string(),
                raw_device: "tty1".to_string(),
                host: "host1".to_string(),
                login_time: UNIX_EPOCH,
                pid: 1234,
                session_leader_pid: 1234,
                record_type: SystemdRecordType::UserProcess,
            },
            SystemdLoginRecord {
                session_id: "session2".to_string(),
                user: "user2".to_string(),
                seat_or_tty: "pts/0".to_string(),
                raw_device: "pts/0".to_string(),
                host: "host2".to_string(),
                login_time: UNIX_EPOCH,
                pid: 5678,
                session_leader_pid: 5678,
                record_type: SystemdRecordType::UserProcess,
            },
        ];

        let mut iter = SystemdUtmpxIter {
            records: mock_records,
            current_index: 0,
        };

        assert_eq!(iter.len(), 2);
        assert!(!iter.is_empty());

        // Test iterator behavior
        let first = iter.next();
        assert!(first.is_some());

        let second = iter.next();
        assert!(second.is_some());

        let third = iter.next();
        assert!(third.is_none());

        // Iterator should be exhausted
        assert!(iter.next().is_none());
    }

    #[test]
    fn test_get_all_records() {
        let mock_records = vec![SystemdLoginRecord {
            session_id: "session1".to_string(),
            user: "user1".to_string(),
            seat_or_tty: "tty1".to_string(),
            raw_device: "tty1".to_string(),
            host: "host1".to_string(),
            login_time: UNIX_EPOCH,
            pid: 1234,
            session_leader_pid: 1234,
            record_type: SystemdRecordType::UserProcess,
        }];

        let iter = SystemdUtmpxIter {
            records: mock_records,
            current_index: 0,
        };

        let all_records = iter.get_all_records();
        assert_eq!(all_records.len(), 1);
    }

    #[test]
    fn test_systemd_record_conversion() {
        // Test that SystemdLoginRecord converts correctly to SystemdUtmpxCompat
        let record = SystemdLoginRecord {
            session_id: "c1".to_string(),
            user: "testuser".to_string(),
            seat_or_tty: "seat0".to_string(),
            raw_device: "seat0".to_string(),
            host: "localhost".to_string(),
            login_time: UNIX_EPOCH + std::time::Duration::from_secs(1000),
            pid: 9999,
            session_leader_pid: 9999,
            record_type: SystemdRecordType::UserProcess,
        };

        let compat = SystemdUtmpxCompat::new(record);

        // Test the actual conversion logic
        assert_eq!(compat.user(), "testuser");
        assert_eq!(compat.tty_device().as_str(), "seat0");
        assert_eq!(compat.tty_display(), "seat0");
        assert_eq!(compat.host(), "localhost");
    }

    #[rstest::rstest]
    #[case("tty", "sshd", "", Some("pts/7"), "sshd pts/7", "pts/7")]
    #[case("tty", "sshd", "", None, "sshd", "")]
    #[case("tty", "", "", Some("pts/7"), "pts/7", "pts/7")]
    #[case("unspecified", "manager", "", None, "", "")]
    #[case("tty", "ignored", "pts/3", None, "pts/3", "pts/3")]
    fn test_session_terminal_labels(
        #[case] session_type: &str,
        #[case] service: &str,
        #[case] recorded: &str,
        #[case] recovered: Option<&str>,
        #[case] label: &str,
        #[case] device: &str,
    ) {
        assert_eq!(
            session_terminal(session_type, service, recorded, recovered),
            (label.to_owned(), device.to_owned())
        );
    }

    #[test]
    fn test_recovered_terminal_display_and_device() {
        let record = SystemdLoginRecord {
            session_id: "ssh-session".into(),
            user: "testuser".into(),
            seat_or_tty: "sshd pts/17".into(),
            raw_device: "pts/17".into(),
            host: "192.0.2.10".into(),
            login_time: UNIX_EPOCH,
            pid: 1234,
            session_leader_pid: 1234,
            record_type: SystemdRecordType::UserProcess,
        };
        let compat = SystemdUtmpxCompat::new(record);
        assert_eq!(compat.tty_display(), "sshd pts/17");
        // Device access and `who -m` must keep using the real terminal path.
        assert_eq!(compat.tty_device(), "pts/17");
        assert_eq!(compat.pid(), 1234);
    }

    #[test]
    fn test_service_label_has_no_device() {
        let record = SystemdLoginRecord {
            session_id: "ssh-session".into(),
            user: "testuser".into(),
            seat_or_tty: "sshd".into(),
            raw_device: String::new(),
            host: String::new(),
            login_time: UNIX_EPOCH,
            pid: 0,
            session_leader_pid: 0,
            record_type: SystemdRecordType::UserProcess,
        };
        for label in ["sshd", "?sshd", "*sshd"] {
            let compat = SystemdUtmpxCompat::new(SystemdLoginRecord {
                seat_or_tty: label.into(),
                ..record.clone()
            });
            assert_eq!(compat.tty_display(), label);
            assert!(compat.tty_device().is_empty());
        }
    }
}
