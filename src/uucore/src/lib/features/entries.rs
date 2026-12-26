// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (vars) Passwd cstr fnam gecos ngroups egid rgid jürgen xfcrgen FFFD rgen

//! Get password/group file entry
//!
//! # Examples:
//!
//! ```
//! use uucore::entries::{self, Locate};
//!
//! let root_group = if cfg!(any(target_os = "linux", target_os = "android")) {
//!     "root"
//! } else {
//!     "wheel"
//! };
//!
//! assert_eq!("root", entries::uid2usr(0).unwrap());
//! assert_eq!(0, entries::usr2uid("root").unwrap());
//! assert!(entries::gid2grp(0).is_ok());
//! assert!(entries::grp2gid(root_group).is_ok());
//!
//! assert!(entries::Passwd::locate(0).is_ok());
//! assert!(entries::Passwd::locate("0").is_ok());
//! assert!(entries::Passwd::locate("root").is_ok());
//!
//! assert!(entries::Group::locate(0).is_ok());
//! assert!(entries::Group::locate("0").is_ok());
//! assert!(entries::Group::locate(root_group).is_ok());
//! ```

use core::ffi::{CStr, c_char, c_int};
#[cfg(any(target_vendor = "apple", target_os = "freebsd"))]
use libc::time_t;
use libc::{getgrgid, getgrnam, getpwnam, getpwuid, gid_t, group, passwd, uid_t};

use std::ffi::{CString, OsStr};
use std::io::{Error as IOError, ErrorKind, Result as IOResult};
use std::os::unix::ffi::OsStrExt;
use std::ptr;
use std::sync::Mutex;

unsafe extern "C" {
    /// From: `<https://man7.org/linux/man-pages/man3/getgrouplist.3.html>`
    /// > The getgrouplist() function scans the group database to obtain
    /// > the list of groups that user belongs to.
    fn getgrouplist(
        name: *const c_char,
        gid: gid_t,
        groups: *mut gid_t,
        ngroups: *mut c_int,
    ) -> c_int;
}

/// The `groups=` list in `id`'s default output starts with the effective
/// group ID (egid). This wrapper for `getgroups()` mimics that behavior.
/// For `groups` and `id --groups`, see [`get_groups_real_gid_first`].
///
/// If `arg_id` is `None` (default), `get_groups_gnu` moves the effective
/// group id (egid) to the first entry in the returned Vector.
/// If `arg_id` is `Some(x)`, `get_groups_gnu` moves the id with value `x`
/// to the first entry in the returned Vector.
/// The chosen ID appears only once, followed by the supplementary IDs
/// with consecutive duplicates removed.
///
/// From: `<https://www.man7.org/linux/man-pages/man3/getgroups.3p.html>`
/// > As implied by the definition of supplementary groups, the
/// > effective group ID may appear in the array returned by
/// > getgroups() or it may be returned only by getegid().  Duplication
/// > may exist, but the application needs to call getegid() to be sure
/// > of getting all of the information. Various implementation
/// > variations and administrative sequences cause the set of groups
/// > appearing in the result of getgroups() to vary in order and as to
/// > whether the effective group ID is included, even when the set of
/// > groups is the same (in the mathematical sense of "set"). (The
/// > history of a process and its parents could affect the details of
/// > the result.)
#[cfg(all(unix, not(target_os = "redox"), feature = "process"))]
pub fn get_groups_gnu(arg_id: Option<u32>) -> IOResult<Vec<rustix::process::RawGid>> {
    let groups = rustix::process::getgroups()
        .map(|g| g.into_iter().map(rustix::fs::Gid::as_raw).collect())?;
    let egid = arg_id.unwrap_or_else(|| rustix::process::getegid().as_raw());
    Ok(sort_groups(groups, egid))
}

/// The group list for `groups` and `id --groups`: real GID first, then the
/// effective GID if different, then supplementary groups without duplicates.
/// The `id --real` option does not affect this list.
#[cfg(all(unix, not(target_os = "redox"), feature = "process"))]
pub fn get_groups_real_gid_first() -> IOResult<Vec<rustix::process::RawGid>> {
    Ok(sort_real_gid_first(
        rustix::process::getgid().as_raw(),
        rustix::process::getegid().as_raw(),
        get_groups_gnu(None)?,
    ))
}

#[cfg(all(unix, not(target_os = "redox"), feature = "process"))]
fn sort_real_gid_first(rgid: gid_t, egid: gid_t, supplementary: Vec<gid_t>) -> Vec<gid_t> {
    let mut ordered = vec![rgid];
    if egid != rgid {
        ordered.push(egid);
    }
    for group in supplementary {
        if !ordered.contains(&group) {
            ordered.push(group);
        }
    }
    ordered
}

#[cfg(all(unix, not(target_os = "redox"), feature = "process"))]
fn sort_groups(mut groups: Vec<gid_t>, egid: gid_t) -> Vec<gid_t> {
    groups.retain(|&gid| gid != egid);
    groups.dedup();
    groups.insert(0, egid);
    groups
}

#[derive(Clone, Debug)]
pub struct Passwd {
    /// AKA `passwd.pw_name`, lossily converted to UTF-8 for printing
    pub name: String,
    /// AKA `passwd.pw_name`, byte for byte, to look the user up again
    raw_name: CString,
    /// AKA `passwd.pw_uid`
    pub uid: uid_t,
    /// AKA `passwd.pw_gid`
    pub gid: gid_t,
    /// AKA `passwd.pw_gecos`
    pub user_info: Option<String>,
    /// AKA `passwd.pw_shell`
    pub user_shell: Option<String>,
    /// AKA `passwd.pw_dir`
    pub user_dir: Option<String>,
    /// AKA `passwd.pw_passwd`
    #[expect(clippy::struct_field_names)]
    pub user_passwd: Option<String>,
    /// AKA `passwd.pw_class`
    #[cfg(any(target_vendor = "apple", target_os = "freebsd"))]
    pub user_access_class: Option<String>,
    /// AKA `passwd.pw_change`
    #[cfg(any(target_vendor = "apple", target_os = "freebsd"))]
    #[expect(clippy::struct_field_names)]
    pub passwd_change_time: time_t,
    /// AKA `passwd.pw_expire`
    #[cfg(any(target_vendor = "apple", target_os = "freebsd"))]
    pub expiration: time_t,
}

/// # Safety
///
/// If `ptr` is non-null, it must point to a valid, NUL-terminated C string
///
/// # Returns
///
/// Returns `None` if `ptr` is null.
unsafe fn cstr2string(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        None
    } else {
        Some(unsafe { CStr::from_ptr(ptr).to_string_lossy().into_owned() })
    }
}

impl Passwd {
    /// # Safety
    /// All the pointed-to strings must be valid and not change while
    /// the function runs. That means `PW_LOCK` must be held.
    unsafe fn from_raw(raw: passwd) -> Self {
        assert!(!raw.pw_name.is_null(), "passwd without name");
        let raw_name = unsafe { CStr::from_ptr(raw.pw_name) }.to_owned();
        Self {
            name: raw_name.to_string_lossy().into_owned(),
            raw_name,
            uid: raw.pw_uid,
            gid: raw.pw_gid,
            #[cfg(not(all(
                target_os = "android",
                any(target_arch = "x86", target_arch = "arm")
            )))]
            user_info: unsafe { cstr2string(raw.pw_gecos) },
            #[cfg(all(target_os = "android", any(target_arch = "x86", target_arch = "arm")))]
            user_info: None,
            user_shell: unsafe { cstr2string(raw.pw_shell) },
            user_dir: unsafe { cstr2string(raw.pw_dir) },
            user_passwd: unsafe { cstr2string(raw.pw_passwd) },
            #[cfg(any(target_vendor = "apple", target_os = "freebsd"))]
            user_access_class: unsafe { cstr2string(raw.pw_class) },
            #[cfg(any(target_vendor = "apple", target_os = "freebsd"))]
            passwd_change_time: raw.pw_change,
            #[cfg(any(target_vendor = "apple", target_os = "freebsd"))]
            expiration: raw.pw_expire,
        }
    }

    /// This is a wrapper function for `libc::getgrouplist`.
    ///
    /// From: `<https://man7.org/linux/man-pages/man3/getgrouplist.3.html>`
    /// > If the number of groups of which user is a member is less than or
    /// > equal to *ngroups, then the value *ngroups is returned.
    /// > If the user is a member of more than *ngroups groups, then
    /// > getgrouplist() returns -1.  In this case, the value returned in
    /// > *ngroups can be used to resize the buffer passed to a further
    /// > call getgrouplist().
    ///
    /// However, on macOS/darwin (and maybe others?) `getgrouplist` does
    /// not update `ngroups` if `ngroups` is too small. Therefore, if not
    /// updated by `getgrouplist`, `ngroups` needs to be increased in a
    /// loop until `getgrouplist` stops returning -1.
    pub fn belongs_to(&self) -> Vec<gid_t> {
        self.belongs_to_with_gid(self.gid)
    }

    /// Like [`Passwd::belongs_to`], but with `gid` as the user's primary
    /// group instead of the one from the password database.
    pub fn belongs_to_with_gid(&self, gid: gid_t) -> Vec<gid_t> {
        let mut ngroups: c_int = 8;
        let mut ngroups_old: c_int;
        let mut groups = vec![0; ngroups.try_into().unwrap()];
        loop {
            ngroups_old = ngroups;
            if unsafe {
                getgrouplist(
                    self.raw_name.as_ptr(),
                    gid,
                    groups.as_mut_ptr(),
                    &raw mut ngroups,
                )
            } == -1
            {
                if ngroups == ngroups_old {
                    ngroups *= 2;
                }
                groups.resize(ngroups.try_into().unwrap(), 0);
            } else {
                break;
            }
        }
        let ngroups = ngroups.try_into().unwrap();
        assert!(ngroups <= groups.len());
        groups.truncate(ngroups);
        groups
    }
}

#[derive(Clone, Debug)]
pub struct Group {
    /// AKA `group.gr_name`
    pub name: String,
    /// AKA `group.gr_gid`
    pub gid: gid_t,
}

impl Group {
    /// # Safety
    /// `gr_name` must be valid and not change while
    /// the function runs. That means `PW_LOCK` must be held.
    unsafe fn from_raw(raw: group) -> Self {
        Self {
            name: unsafe { cstr2string(raw.gr_name).expect("group without name") },
            gid: raw.gr_gid,
        }
    }
}

/// Fetch desired entry.
pub trait Locate<K> {
    fn locate(key: K) -> IOResult<Self>
    where
        Self: ::std::marker::Sized;
}

// These functions are not thread-safe:
// > The return value may point to a static area, and may be
// > overwritten by subsequent calls to getpwent(3), getpwnam(),
// > or getpwuid().
// This applies not just to the struct but also the strings it points
// to, so we must copy all the data we want before releasing the lock.
// (Technically we must also ensure that the raw functions aren't being called
// anywhere else in the program.)
static PW_LOCK: Mutex<()> = Mutex::new(());

macro_rules! f {
    ($fnam:ident, $fid:ident, $t:ident, $st:ident) => {
        impl Locate<$t> for $st {
            fn locate(k: $t) -> IOResult<Self> {
                let _guard = PW_LOCK.lock();
                // SAFETY: We're holding PW_LOCK.
                unsafe {
                    let data = $fid(k);
                    if !data.is_null() {
                        Ok($st::from_raw(ptr::read(data.cast_const())))
                    } else {
                        // FIXME: Resource limits, signals and I/O failure may
                        // cause this too. See getpwnam(3).
                        // errno must be set to zero before the call. We can
                        // use libc::__errno_location() on some platforms.
                        // The same applies for the two cases below.
                        Err(IOError::new(
                            ErrorKind::NotFound,
                            format!("No such id: {k}"),
                        ))
                    }
                }
            }
        }

        impl $st {
            /// Look up an entry by name only, without falling back to
            /// parsing `k` as a numeric ID like [`Locate::locate`] does.
            pub fn locate_name(k: &str) -> IOResult<Self> {
                Self::locate(CString::new(k)?.as_c_str())
            }
        }

        impl Locate<&CStr> for $st {
            fn locate(k: &CStr) -> IOResult<Self> {
                let _guard = PW_LOCK.lock();
                // SAFETY: We're holding PW_LOCK and k is NUL-terminated.
                unsafe {
                    let data = $fnam(k.as_ptr());
                    if !data.is_null() {
                        Ok($st::from_raw(ptr::read(data.cast_const())))
                    } else {
                        Err(IOError::new(
                            ErrorKind::NotFound,
                            format!("Not found: {}", k.to_string_lossy()),
                        ))
                    }
                }
            }
        }

        impl Locate<&OsStr> for $st {
            fn locate(k: &OsStr) -> IOResult<Self> {
                let name = CString::new(k.as_bytes())?;
                Self::locate(name.as_c_str()).or_else(|error| {
                    match k.to_str().and_then(|s| s.parse::<$t>().ok()) {
                        Some(id) => Self::locate(id),
                        None => Err(error),
                    }
                })
            }
        }

        impl Locate<&str> for $st {
            fn locate(k: &str) -> IOResult<Self> {
                Self::locate(OsStr::new(k))
            }
        }
    };
}

f!(getpwnam, getpwuid, uid_t, Passwd);
f!(getgrnam, getgrgid, gid_t, Group);

#[inline]
pub fn uid2usr(id: uid_t) -> IOResult<String> {
    Passwd::locate(id).map(|p| p.name)
}

#[inline]
pub fn gid2grp(id: gid_t) -> IOResult<String> {
    Group::locate(id).map(|p| p.name)
}

#[inline]
pub fn usr2uid(name: &str) -> IOResult<uid_t> {
    Passwd::locate(name).map(|p| p.uid)
}

#[inline]
pub fn usr2gid(name: &str) -> IOResult<gid_t> {
    Passwd::locate(name).map(|p| p.gid)
}

#[inline]
pub fn grp2gid(name: &str) -> IOResult<gid_t> {
    Group::locate(name).map(|p| p.gid)
}

#[cfg(test)]
mod test {
    #[cfg(all(unix, not(target_os = "redox"), feature = "process"))]
    use super::*;

    #[test]
    #[cfg(all(unix, not(target_os = "redox"), feature = "process"))]
    fn test_sort_groups() {
        assert_eq!(sort_groups(vec![1, 2, 3], 4), vec![4, 1, 2, 3]);
        assert_eq!(sort_groups(vec![1, 2, 3], 3), vec![3, 1, 2]);
        assert_eq!(sort_groups(vec![1, 2, 3], 2), vec![2, 1, 3]);
        assert_eq!(sort_groups(vec![1, 2, 3], 1), vec![1, 2, 3]);
        assert_eq!(sort_groups(vec![1, 2, 3], 0), vec![0, 1, 2, 3]);
    }

    #[test]
    #[cfg(all(unix, not(target_os = "redox"), feature = "process"))]
    fn test_sort_real_gid_first() {
        // The real GID must be included even when no supplementary groups exist.
        assert_eq!(sort_real_gid_first(0, 65534, vec![]), vec![0, 65534]);
        assert_eq!(sort_real_gid_first(0, 65534, vec![65534]), vec![0, 65534]);
        assert_eq!(
            sort_real_gid_first(0, 65534, vec![3, 65534, 0, 2]),
            vec![0, 65534, 3, 2]
        );
        assert_eq!(sort_real_gid_first(5, 5, vec![]), vec![5]);
        assert_eq!(sort_real_gid_first(5, 5, vec![3, 5, 4]), vec![5, 3, 4]);
        // Both primary and supplementary group duplicates are removed.
        assert_eq!(
            sort_real_gid_first(1, 7, vec![7, 3, 7, 2, 3, 1, 2]),
            vec![1, 7, 3, 2]
        );
    }

    #[test]
    #[cfg(all(unix, not(target_os = "redox"), feature = "process"))]
    fn test_sort_groups_duplicates() {
        // Unmapped groups in a user namespace share the overflow group ID.
        assert_eq!(sort_groups(vec![65534; 5], 65534), vec![65534]);
        assert_eq!(sort_groups(vec![1, 1, 2, 2, 3, 3], 4), vec![4, 1, 2, 3]);
        assert_eq!(sort_groups(vec![1, 2, 2, 3], 2), vec![2, 1, 3]);
        assert_eq!(sort_groups(vec![1, 2, 1, 2], 2), vec![2, 1]);
        // GNU preserves nonconsecutive supplementary group duplicates.
        assert_eq!(sort_groups(vec![1, 2, 1, 2], 3), vec![3, 1, 2, 1, 2]);
        assert_eq!(sort_groups(vec![], 42), vec![42]);
    }

    #[test]
    #[cfg(all(unix, not(target_os = "redox")))]
    fn test_belongs_to_with_gid() {
        use super::{Locate, Passwd};

        let Ok(passwd) = Passwd::locate(0) else {
            return;
        };
        let groups = passwd.belongs_to();
        // The user is not listed in this group, so it only shows up as the seed.
        let gid = groups.iter().max().unwrap_or(&0) + 1;
        let seeded = passwd.belongs_to_with_gid(gid);
        assert!(seeded.contains(&gid));
        assert!(seeded.iter().all(|g| *g == gid || groups.contains(g)));
        assert!(
            groups
                .iter()
                .all(|g| *g == passwd.gid || seeded.contains(g))
        );
    }

    #[test]
    #[cfg(all(unix, not(target_os = "redox"), feature = "process"))]
    fn test_passwd_keeps_the_name_bytes() {
        // ISO-8859-1 "jürgen": getgrouplist() must get these bytes, not U+FFFD.
        let name = c"j\xfcrgen";
        // SAFETY: `passwd` holds only integers and pointers, so all zeroes
        // (null pointers) is a valid value.
        let mut raw: passwd = unsafe { std::mem::zeroed() };
        raw.pw_name = name.as_ptr().cast_mut();
        // SAFETY: `pw_name` points to a NUL-terminated string that outlives the
        // call and the other pointers are null. The string is ours, not libc's
        // static buffer, so `PW_LOCK` is not needed.
        let pw = unsafe { Passwd::from_raw(raw) };
        assert_eq!(pw.name, "j\u{FFFD}rgen");
        assert_eq!(pw.raw_name.as_c_str(), name);
    }
}
