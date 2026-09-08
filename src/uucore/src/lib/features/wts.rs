// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) INFOW StationName WinStation

//! Local Windows Terminal Services sessions shared by who and uptime.

use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::ptr::{self, NonNull};
pub use windows_sys::Win32::System::RemoteDesktop::WTSINFOW;
use windows_sys::Win32::System::RemoteDesktop::{
    ProcessIdToSessionId, WTS_CURRENT_SERVER_HANDLE, WTS_INFO_CLASS, WTS_SESSION_INFOW,
    WTSClientName, WTSEnumerateSessionsW, WTSFreeMemory, WTSQuerySessionInformationW,
    WTSSessionInfo, WTSUserName,
};

/// Owns a buffer allocated by the Windows Terminal Services API.
struct WtsBuffer<T>(NonNull<T>);

impl<T> Drop for WtsBuffer<T> {
    fn drop(&mut self) {
        // SAFETY: the pointer was returned by WTS and is freed exactly once.
        unsafe { WTSFreeMemory(self.0.as_ptr().cast()) };
    }
}

/// The sessions of the local server, enumerated once and freed on drop.
pub struct Sessions {
    buffer: Option<WtsBuffer<WTS_SESSION_INFOW>>,
    count: usize,
}

impl Sessions {
    /// Enumerate the sessions of the local server.
    pub fn enumerate() -> io::Result<Self> {
        let mut ptr = ptr::null_mut();
        let mut count = 0;
        // SAFETY: WTS_CURRENT_SERVER_HANDLE is always valid and the two
        // out-pointers are valid writable locations.
        let result = unsafe {
            WTSEnumerateSessionsW(
                WTS_CURRENT_SERVER_HANDLE,
                0,
                1,
                &raw mut ptr,
                &raw mut count,
            )
        };
        // A null buffer is not documented as impossible when the call reports
        // success with no sessions, and `ids()` may not build a slice from it.
        if result == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            buffer: NonNull::new(ptr).map(WtsBuffer),
            count: count as usize,
        })
    }

    /// The session identifiers, in enumeration order.
    pub fn ids(&self) -> impl Iterator<Item = u32> {
        let infos = match &self.buffer {
            // SAFETY: on success WTSEnumerateSessionsW produced an array of
            // `count` entries, owned by `self.buffer` and freed only on drop.
            Some(buf) => unsafe { std::slice::from_raw_parts(buf.0.as_ptr(), self.count) },
            None => &[],
        };
        infos.iter().map(|info| info.SessionId)
    }
}

fn query(id: u32, class: WTS_INFO_CLASS) -> Option<(WtsBuffer<u16>, usize)> {
    let mut buffer = ptr::null_mut();
    let mut bytes = 0;
    // SAFETY: both output pointers are writable; WTS allocates the result.
    if unsafe {
        WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            id,
            class,
            &raw mut buffer,
            &raw mut bytes,
        )
    } == 0
    {
        return None;
    }
    Some((WtsBuffer(NonNull::new(buffer)?), bytes as usize))
}

/// Get the session record if the caller can access it.
pub fn session_info(id: u32) -> Option<WTSINFOW> {
    let (buffer, bytes) = query(id, WTSSessionInfo)?;
    if bytes < size_of::<WTSINFOW>() {
        return None;
    }
    // SAFETY: WTSSessionInfo returned a complete record. Copy it before freeing the buffer.
    Some(unsafe { buffer.0.cast::<WTSINFOW>().read_unaligned() })
}

fn query_string(id: u32, class: WTS_INFO_CLASS) -> Option<OsString> {
    let (buffer, bytes) = query(id, class)?;
    // SAFETY: Both queried string classes return a UTF-16 string with a size in bytes.
    let units = unsafe { std::slice::from_raw_parts(buffer.0.as_ptr(), bytes / 2) };
    let name = units.split(|&unit| unit == 0).next().unwrap_or(&[]);
    Some(OsString::from_wide(name))
}

/// The user name, empty for sessions without a logged-in user.
pub fn session_user_name(id: u32) -> Option<OsString> {
    query_string(id, WTSUserName)
}

/// The client computer name for a remote session.
pub fn client_name(id: u32) -> Option<OsString> {
    query_string(id, WTSClientName)
}

/// The session containing the calling process.
pub fn current_session_id() -> io::Result<u32> {
    let mut session_id = 0;
    // SAFETY: the output pointer is writable and the process ID is read-only.
    let result = unsafe { ProcessIdToSessionId(std::process::id(), &raw mut session_id) };
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(session_id)
    }
}
