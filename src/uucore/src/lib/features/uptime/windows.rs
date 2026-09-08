// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore nusers loadavg INFOW

//! Windows implementation of the platform side of `uucore::uptime`:
//! `GetTickCount64` for the uptime, WTS session enumeration for the user
//! count, and no load average.

use super::UptimeError;
use crate::error::UResult;
use crate::wts::{Sessions, session_user_name};
use std::time::Duration;

/// Get the system uptime
///
/// # Arguments
///
/// `boot_time` will be ignored, pass None.
///
/// # Returns
///
/// Returns a `UResult` with the elapsed duration since boot if successful, otherwise an `UptimeError`.
#[allow(clippy::unnecessary_wraps, reason = "needed on some platforms")]
pub fn get_uptime(_boot_time: Option<i64>) -> UResult<Duration> {
    // GetTickCount64 (unlike GetTickCount) does not wrap after 49.7 days.
    use windows_sys::Win32::System::SystemInformation::GetTickCount64;
    // SAFETY: no preconditions; always returns milliseconds since boot
    let uptime = unsafe { GetTickCount64() };
    Ok(Duration::from_millis(uptime))
}

/// Get the number of users currently logged in
///
/// # Returns
///
/// Returns the number of users currently logged in if successful, otherwise 0
pub fn get_nusers() -> usize {
    let Ok(sessions) = Sessions::enumerate() else {
        return 0;
    };
    sessions
        .ids()
        .filter(|&id| session_user_name(id).is_some_and(|name| !name.is_empty()))
        .count()
}

/// Get the number of users from the default system source, for
/// [`super::get_formatted_nusers`].
pub fn default_nusers() -> usize {
    get_nusers()
}

/// Get the system load average
/// Windows does not have an equivalent to the load average on Unix-like systems.
///
/// # Returns
///
/// Returns a `UResult` with an `UptimeError`.
pub fn get_loadavg() -> UResult<(f64, f64, f64)> {
    Err(UptimeError::WindowsLoadavg)?
}
