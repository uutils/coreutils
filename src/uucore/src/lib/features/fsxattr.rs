// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore getxattr posix_acl_default posix_acl_access ENOTSUP EOPNOTSUPP renamer posix1e nfsace

//! Set of functions to manage xattr on files and dirs

use itertools::Itertools;
use rustc_hash::FxHashMap;
use std::ffi::{OsStr, OsString};
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

/// True if the error is `ENOTSUP` / `EOPNOTSUPP` (same errno on Linux,
/// distinct on the BSDs).
#[cfg(unix)]
pub fn is_xattr_unsupported(err: &std::io::Error) -> bool {
    matches!(
        err.raw_os_error(),
        Some(e) if e == libc::ENOTSUP || e == libc::EOPNOTSUPP
    )
}

#[cfg(not(unix))]
pub fn is_xattr_unsupported(_err: &std::io::Error) -> bool {
    false
}

/// The result of copying xattrs: each attribute that could not be copied,
/// along with its error. Only failing to list the attributes of the source
/// is an `Err`.
pub type XattrCopyResult = std::io::Result<Vec<(OsString, std::io::Error)>>;

/// Leaves `ENOTSUP` / `EOPNOTSUPP` out of the result of copying xattrs, for
/// callers where xattr preservation is best-effort.
fn without_unsupported(result: XattrCopyResult) -> XattrCopyResult {
    match result {
        Ok(mut failed) => {
            failed.retain(|(_, e)| !is_xattr_unsupported(e));
            Ok(failed)
        }
        Err(e) if is_xattr_unsupported(&e) => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// Copies each attribute in `names` that `keep` accepts, reading its value
/// with `get` and writing it with `set`. An attribute that cannot be copied
/// does not stop the others; it is returned along with its error.
fn copy_each_xattr(
    names: impl IntoIterator<Item = OsString>,
    keep: impl Fn(&OsStr) -> bool,
    get: impl Fn(&OsStr) -> std::io::Result<Option<Vec<u8>>>,
    set: impl Fn(&OsStr, &[u8]) -> std::io::Result<()>,
) -> Vec<(OsString, std::io::Error)> {
    let mut failed = Vec::new();
    for attr_name in names.into_iter().filter(|name| keep(name)) {
        let result = get(&attr_name).and_then(|value| match value {
            Some(value) => set(&attr_name, &value),
            None => Ok(()),
        });
        if let Err(e) = result {
            failed.push((attr_name, e));
        }
    }
    failed
}

/// Copies extended attributes (xattrs) from one path to another.
///
/// An attribute that cannot be copied does not stop the others from being
/// copied. Returns each attribute that failed along with its error, including
/// `ENOTSUP` / `EOPNOTSUPP`; for best-effort callers see
/// [`copy_xattrs_ignore_unsupported`]. Only failing to list the attributes of
/// `source` is an `Err`.
pub fn copy_xattrs<P: AsRef<Path>>(source: P, dest: P) -> XattrCopyResult {
    Ok(copy_each_xattr(
        xattr::list(&source)?,
        |_| true,
        |name| xattr::get(&source, name),
        |name, value| xattr::set(&dest, name, value),
    ))
}

/// Like [`copy_xattrs`], but leaves out `ENOTSUP` / `EOPNOTSUPP` for callers
/// where xattr preservation is best-effort.
pub fn copy_xattrs_ignore_unsupported<P: AsRef<Path>>(source: P, dest: P) -> XattrCopyResult {
    without_unsupported(copy_xattrs(source, dest))
}

/// Copies xattrs between two open file descriptors. Pins both inodes so
/// list/get/set calls cannot be redirected by a concurrent renamer, unlike
/// the path-based [`copy_xattrs`], and reports failures the same way.
#[cfg(unix)]
pub fn copy_xattrs_fd(source: &std::fs::File, dest: &std::fs::File) -> XattrCopyResult {
    use xattr::FileExt;
    Ok(copy_each_xattr(
        source.list_xattr()?,
        |_| true,
        |name| source.get_xattr(name),
        |name, value| dest.set_xattr(name, value),
    ))
}

/// Like `copy_xattrs`, but skips the security.selinux attribute.
#[cfg(unix)]
pub fn copy_xattrs_skip_selinux<P: AsRef<Path>>(source: P, dest: P) -> XattrCopyResult {
    Ok(copy_each_xattr(
        xattr::list(&source)?,
        |name| name.as_bytes() != b"security.selinux",
        |name| xattr::get(&source, name),
        |name, value| xattr::set(&dest, name, value),
    ))
}

/// The xattrs Linux stores POSIX ACLs in.
const POSIX_ACL_XATTRS: [&str; 2] = ["system.posix_acl_access", "system.posix_acl_default"];

/// Copies only the POSIX ACL xattrs (`system.posix_acl_access` and
/// `system.posix_acl_default`) from `source` to `dest`.
///
/// GNU `cp -p` preserves ACLs as part of mode preservation but does not
/// preserve other (user/security) xattrs unless `--preserve=xattr` or
/// `-a` is requested. On Linux, POSIX ACLs are stored as the two `system.*`
/// xattrs above; copying them here without copying the rest gives the
/// GNU-compatible "preserve mode (incl. ACLs) but not user xattrs" behavior.
///
/// An ACL that `source` does not have is removed from `dest`, which may have
/// had one before or inherited it from the default ACL of its directory.
///
/// Errors from the underlying xattr calls are silently ignored: filesystems
/// without ACL/xattr support are common, and GNU cp itself does not surface
/// failures here when `mode` is the only thing being preserved.
#[cfg(unix)]
pub fn copy_acls<P: AsRef<Path>>(source: P, dest: P) {
    for name in POSIX_ACL_XATTRS {
        // Best-effort: silently skip if dest doesn't support ACL xattrs.
        match xattr::get(&source, name) {
            Ok(Some(value)) => {
                let _ = xattr::set(&dest, name, &value);
            }
            Ok(None) => {
                let _ = xattr::remove(&dest, name);
            }
            Err(_) => {}
        }
    }
}

/// Retrieves the extended attributes (xattrs) of a given file or directory.
///
/// # Arguments
///
/// * `source` - A reference to the path of the file or directory.
///
/// # Returns
///
/// A result containing a `HashMap` of attributes names and values, or an error.
pub fn retrieve_xattrs<P: AsRef<Path>>(source: P) -> std::io::Result<FxHashMap<OsString, Vec<u8>>> {
    let mut attrs = FxHashMap::default();
    for attr_name in xattr::list(&source)? {
        if let Some(value) = xattr::get(&source, &attr_name)? {
            attrs.insert(attr_name, value);
        }
    }
    Ok(attrs)
}

/// Retrieves the extended attributes (xattrs) of a given file using a file descriptor.
///
/// This version avoids TOCTOU races by operating on an open file descriptor
/// rather than a path, ensuring all operations target the same inode.
///
/// # Arguments
///
/// * `source` - A reference to the file (open file descriptor).
///
/// # Returns
///
/// A result containing a map of attribute names to values, or an error.
#[cfg(unix)]
pub fn retrieve_xattrs_fd(source: &std::fs::File) -> std::io::Result<FxHashMap<OsString, Vec<u8>>> {
    use xattr::FileExt;
    let mut attrs = FxHashMap::default();
    for attr_name in source.list_xattr()? {
        if let Some(value) = source.get_xattr(&attr_name)? {
            attrs.insert(attr_name, value);
        }
    }
    Ok(attrs)
}

/// Applies extended attributes (xattrs) to a given file or directory.
///
/// # Arguments
///
/// * `dest` - A reference to the path of the file or directory.
/// * `xattrs` - A `HashMap` containing attribute names and their corresponding values.
///
/// # Returns
///
/// A result indicating success or failure.
pub fn apply_xattrs<P: AsRef<Path>>(
    dest: P,
    xattrs: FxHashMap<OsString, Vec<u8>>,
) -> std::io::Result<()> {
    for (attr, value) in xattrs {
        xattr::set(&dest, &attr, &value)?;
    }
    Ok(())
}

/// Applies extended attributes (xattrs) to a given file using a file descriptor.
///
/// This version avoids TOCTOU races by operating on an open file descriptor
/// rather than a path, ensuring all operations target the same inode.
///
/// # Arguments
///
/// * `dest` - A reference to the file (open file descriptor).
/// * `xattrs` - A map of attribute names to their corresponding values.
///
/// # Returns
///
/// A result indicating success or failure.
#[cfg(unix)]
pub fn apply_xattrs_fd(
    dest: &std::fs::File,
    xattrs: FxHashMap<OsString, Vec<u8>>,
) -> std::io::Result<()> {
    use xattr::FileExt;
    for (attr, value) in xattrs {
        dest.set_xattr(&attr, &value)?;
    }
    Ok(())
}

/// Like [`apply_xattrs_fd`],  but skips unsupported attributes.
#[cfg(unix)]
pub fn apply_xattrs_fd_ignore_unsupported(
    dest: &std::fs::File,
    xattrs: FxHashMap<OsString, Vec<u8>>,
) -> std::io::Result<()> {
    use xattr::FileExt;
    for (attr, value) in xattrs {
        match dest.set_xattr(&attr, &value) {
            Err(e) if is_xattr_unsupported(&e) => {}
            Err(e) => return Err(e),
            Ok(()) => {}
        }
    }
    Ok(())
}

/// Checks if a file has an Access Control List (ACL).
///
/// On macOS this asks the ACL API; elsewhere it looks at the file's extended
/// attributes.
///
/// # Arguments
///
/// * `file` - A reference to the path of the file.
/// * `dereference` - Whether to inspect the target of a symlink instead of the link itself.
///
/// # Returns
///
/// `true` if the file carries a POSIX ACL or a non-trivial `NFSv4` ACL (an
/// extended ACL on macOS), `false` otherwise.
pub fn has_acl<P: AsRef<Path>>(file: P, dereference: bool) -> bool {
    // On macOS most files carry some xattr (e.g. com.apple.provenance) and the
    // ACL is not one of them, so ask the ACL API instead.
    #[cfg(target_os = "macos")]
    return macos_acl::has_extended_acl(file.as_ref(), dereference);

    // don't use exacl here, it is doing more getxattr call then needed
    #[cfg(not(target_os = "macos"))]
    let attrs = if dereference {
        xattr::list_deref(&file)
    } else {
        xattr::list(&file)
    };

    #[cfg(not(target_os = "macos"))]
    {
        let Ok(names) = attrs else { return false };
        // Only ACL attributes count; other xattrs such as security.selinux don't.
        let mut has_nfs4_acl = false;
        for name in names {
            if is_acl_xattr(&name) {
                return true;
            }
            has_nfs4_acl |= name == NFS4_ACL_XATTR;
        }
        if !has_nfs4_acl {
            return false;
        }
        let value = if dereference {
            xattr::get_deref(&file, NFS4_ACL_XATTR)
        } else {
            xattr::get(&file, NFS4_ACL_XATTR)
        };
        matches!(value, Ok(Some(acl)) if nfs4_acl_is_nontrivial(&acl))
    }
}

/// Whether `name` is an xattr that stores an ACL.
#[cfg(not(target_os = "macos"))]
fn is_acl_xattr(name: &OsStr) -> bool {
    // FreeBSD and NetBSD expose UFS POSIX.1e and NFSv4 ACLs under these names.
    #[cfg(any(target_os = "freebsd", target_os = "netbsd"))]
    const NAMES: &[&str] = &[
        "system.posix1e.acl_access",
        "system.posix1e.acl_default",
        "system.nfs4.acl",
    ];
    #[cfg(not(any(target_os = "freebsd", target_os = "netbsd")))]
    const NAMES: &[&str] = &POSIX_ACL_XATTRS;
    NAMES.iter().any(|acl| name == *acl)
}

/// The xattr the Linux `NFSv4` client exposes a file's ACL through.
#[cfg(not(target_os = "macos"))]
const NFS4_ACL_XATTR: &str = "system.nfs4_acl";

/// Whether an XDR-encoded `NFSv4` ACL (RFC 7530 `nfsace4` list) says more than
/// the mode bits.
///
/// The NFS client lists this xattr on every file, so only an ACL with
/// principals other than `OWNER@`, `GROUP@` and `EVERYONE@`, inheritance, or
/// audit/alarm entries counts. Unparsable data is treated as an ACL.
#[cfg(not(target_os = "macos"))]
fn nfs4_acl_is_nontrivial(mut xdr: &[u8]) -> bool {
    const ACE4_ACCESS_DENIED_ACE_TYPE: u32 = 1;
    // FILE_INHERIT, DIRECTORY_INHERIT, NO_PROPAGATE_INHERIT, INHERIT_ONLY;
    // not INHERITED_ACE (0x80), which says where an entry came from.
    const ACE4_INHERITANCE_FLAGS: u32 = 0x1 | 0x2 | 0x4 | 0x8;

    fn take<'a>(xdr: &mut &'a [u8], len: usize) -> Option<&'a [u8]> {
        let (head, tail) = xdr.split_at_checked(len)?;
        *xdr = tail;
        Some(head)
    }
    fn take_u32(xdr: &mut &[u8]) -> Option<u32> {
        take(xdr, 4)?.try_into().ok().map(u32::from_be_bytes)
    }
    fn nontrivial(xdr: &mut &[u8]) -> Option<bool> {
        for _ in 0..take_u32(xdr)? {
            let ace_type = take_u32(xdr)?;
            let flags = take_u32(xdr)?;
            let _access_mask = take_u32(xdr)?;
            let who_len = usize::try_from(take_u32(xdr)?).ok()?;
            let who = take(xdr, who_len)?;
            take(xdr, who_len.next_multiple_of(4) - who_len)?;
            if ace_type > ACE4_ACCESS_DENIED_ACE_TYPE
                || flags & ACE4_INHERITANCE_FLAGS != 0
                || !matches!(who, b"OWNER@" | b"GROUP@" | b"EVERYONE@")
            {
                return Some(true);
            }
        }
        Some(false)
    }

    nontrivial(&mut xdr).unwrap_or(true)
}

#[cfg(target_os = "macos")]
mod macos_acl {
    use std::ffi::{CString, c_char, c_int, c_void};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    // <sys/acl.h>
    const ACL_TYPE_EXTENDED: c_int = 0x0000_0100;
    const ACL_FIRST_ENTRY: c_int = 0;

    unsafe extern "C" {
        fn acl_get_file(path: *const c_char, acl_type: c_int) -> *mut c_void;
        fn acl_get_link_np(path: *const c_char, acl_type: c_int) -> *mut c_void;
        fn acl_get_entry(acl: *mut c_void, entry_id: c_int, entry: *mut *mut c_void) -> c_int;
        fn acl_free(obj: *mut c_void) -> c_int;
    }

    /// Whether `path` has an extended ACL with at least one entry.
    pub(super) fn has_extended_acl(path: &Path, dereference: bool) -> bool {
        let Ok(c_path) = CString::new(path.as_os_str().as_bytes()) else {
            return false;
        };
        // SAFETY: `c_path` is a valid NUL-terminated string that outlives the
        // call. A NULL result means there is no ACL (or it can't be read).
        let acl = unsafe {
            if dereference {
                acl_get_file(c_path.as_ptr(), ACL_TYPE_EXTENDED)
            } else {
                acl_get_link_np(c_path.as_ptr(), ACL_TYPE_EXTENDED)
            }
        };
        if acl.is_null() {
            return false;
        }
        let mut entry: *mut c_void = std::ptr::null_mut();
        // SAFETY: `acl` is a valid ACL returned above; `entry` is a valid
        // out-pointer. The ACL is freed exactly once below.
        let has_entry = unsafe { acl_get_entry(acl, ACL_FIRST_ENTRY, &raw mut entry) } == 0;
        // SAFETY: `acl` came from acl_get_file/acl_get_link_np and isn't used after this.
        unsafe { acl_free(acl) };
        has_entry
    }
}

/// Checks if a file has an Access Control List (ACL) named "security.capability" based on its extended attributes.
///
/// # Arguments
///
/// * `file` - A reference to the path of the file.
/// * `dereference` - Whether to inspect the target of a symlink instead of the link itself.
///
/// # Returns
///
/// `true` if the file has an extended attribute named "security.capability", `false` otherwise.
pub fn has_security_cap_acl<P: AsRef<Path>>(file: P, dereference: bool) -> bool {
    // don't use exacl here, it is doing more getxattr call then needed
    let attrs = if dereference {
        xattr::list_deref(file)
    } else {
        xattr::list(file)
    };

    attrs.is_ok_and(|mut acl| {
        #[cfg(unix)]
        return acl.contains(OsStr::from_bytes(b"security.capability"));

        #[cfg(not(unix))]
        return false;
    })
}

/// Returns the permissions bits of a file or directory which has Access Control List (ACL) entries based on its
/// extended attributes (Only works for linux)
///
/// # Arguments
///
/// * `source` - A reference to the path of the file.
///
/// # Returns
///
/// `u32`  the perm bits of a file having extended attributes of type `system.posix_acl_default` with permissions
/// otherwise returns a 0 if perm bits are 0 or the file has no extended attributes
pub fn get_acl_perm_bits_from_xattr<P: AsRef<Path>>(source: P) -> u32 {
    // TODO: Modify this to work on non linux unix systems.

    // Only default acl entries get inherited by objects under the path i.e. if child directories
    // will have their permissions modified.
    if let Ok(entries) = retrieve_xattrs(source) {
        let mut perm: u32 = 0;
        if let Some(value) = entries.get(&OsString::from("system.posix_acl_default")) {
            // value is xattr byte vector
            // value follows a starts with a 4 byte header, and then has posix_acl_entries, each
            // posix_acl_entry is separated by a u32 sequence i.e. 0xFFFFFFFF
            //
            // struct posix_acl_entries {
            // e_tag: u16
            //  e_perm: u16
            //  e_id: u32
            // }
            //
            // Reference: `https://github.com/torvalds/linux/blob/master/include/uapi/linux/posix_acl_xattr.h`
            //
            // The value of the header is 0x0002, so we skip the first four bytes of the value and
            // process the rest

            let acl_entries = value
                .split_at(3)
                .1
                .iter()
                .filter(|&x| *x != 255)
                .copied()
                .collect::<Vec<u8>>();

            for entry in acl_entries.as_chunks::<4>().0 {
                // Third byte and fourth byte will be the perm bits
                perm = (perm << 3) | u32::from(entry[2]) | u32::from(entry[3]);
            }
            return perm;
        }
    }
    0
}

// FIXME: 3 tests failed on OpenBSD
#[cfg(not(target_os = "openbsd"))]
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use tempfile::tempdir;

    #[test]
    fn test_copy_xattrs() {
        let temp_dir = tempdir().unwrap();
        let source_path = temp_dir.path().join("source.txt");
        let dest_path = temp_dir.path().join("dest.txt");

        File::create(&source_path).unwrap();
        File::create(&dest_path).unwrap();

        let test_attr = "user.test";
        let test_value = b"test value";
        xattr::set(&source_path, test_attr, test_value).unwrap();

        assert!(copy_xattrs(&source_path, &dest_path).unwrap().is_empty());

        let copied_value = xattr::get(&dest_path, test_attr).unwrap().unwrap();
        assert_eq!(copied_value, test_value);
    }

    #[test]
    #[cfg(unix)]
    fn test_copy_xattrs_fd() {
        let temp_dir = tempdir().unwrap();
        let source_path = temp_dir.path().join("source.txt");
        let dest_path = temp_dir.path().join("dest.txt");

        File::create(&source_path).unwrap();
        File::create(&dest_path).unwrap();

        let test_attr = "user.fd_test";
        let test_value = b"fd value";
        // Skip silently if the test fs doesn't support user xattrs.
        if xattr::set(&source_path, test_attr, test_value).is_err() {
            return;
        }

        let src = File::open(&source_path).unwrap();
        let dst = std::fs::OpenOptions::new()
            .write(true)
            .open(&dest_path)
            .unwrap();

        assert!(copy_xattrs_fd(&src, &dst).unwrap().is_empty());

        let copied = xattr::get(&dest_path, test_attr).unwrap().unwrap();
        assert_eq!(copied, test_value);
    }

    #[test]
    fn test_apply_and_retrieve_xattrs() {
        let temp_dir = tempdir().unwrap();
        let file_path = temp_dir.path().join("test_file.txt");

        File::create(&file_path).unwrap();

        let mut test_xattrs = FxHashMap::default();
        let test_attr = "user.test_attr";
        let test_value = b"test value";
        test_xattrs.insert(OsString::from(test_attr), test_value.to_vec());
        apply_xattrs(&file_path, test_xattrs).unwrap();

        let retrieved_xattrs = retrieve_xattrs(&file_path).unwrap();
        assert!(retrieved_xattrs.contains_key(OsString::from(test_attr).as_os_str()));
        assert_eq!(
            retrieved_xattrs
                .get(OsString::from(test_attr).as_os_str())
                .unwrap(),
            test_value
        );
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn test_get_perm_bits_from_xattrs() {
        let temp_dir = tempdir().unwrap();
        let source_path = temp_dir.path().join("source_dir");

        std::fs::create_dir(&source_path).unwrap();

        let test_attr = "system.posix_acl_default";
        // posix_acl entries are in the form of
        // struct posix_acl_entry{
        //  tag: u16,
        //  perm: u16,
        //  id: u32,
        // }
        // the fields are serialized in little endian.
        // The entries are preceded by a header of value of 0x0002
        // Reference: `<https://github.com/torvalds/linux/blob/master/include/uapi/linux/posix_acl_xattr.h>`
        // The id is undefined i.e. -1 which in u32 is 0xFFFFFFFF and tag and perm bits as given in the
        // header file.
        // Reference: `<https://github.com/torvalds/linux/blob/master/include/uapi/linux/posix_acl.h>`
        //
        //
        // There is a bindgen bug which generates the ACL_OTHER constant whose value is 0x20 into 32.
        // which when the bug is fixed will need to be changed back to 20 from 32 in the vec 'test_value'.
        //
        // Reference `<https://github.com/rust-lang/rust-bindgen/issues/2926>`
        //
        // The test_value vector is the header 0x0002 followed by tag and permissions for user_obj , tag
        // and permissions and for group_obj and finally the tag and permissions for ACL_OTHER. Each
        // entry has undefined id as mentioned above.
        //
        //

        let test_value = vec![
            2, 0, 0, 0, 1, 0, 7, 0, 255, 255, 255, 255, 4, 0, 0, 0, 255, 255, 255, 255, 32, 0, 0,
            0, 255, 255, 255, 255,
        ];

        xattr::set(&source_path, test_attr, test_value.as_slice()).unwrap();

        let perm_bits = get_acl_perm_bits_from_xattr(source_path);

        assert_eq!(0o700, perm_bits);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn test_file_has_acl_macos() {
        let temp_dir = tempdir().unwrap();
        let file_path = temp_dir.path().join("test_file.txt");
        File::create(&file_path).unwrap();
        assert!(!has_acl(&file_path, true));

        let status = std::process::Command::new("chmod")
            .args(["+a", "everyone allow read"])
            .arg(&file_path)
            .status()
            .unwrap();
        assert!(status.success());
        assert!(has_acl(&file_path, true));
        assert!(has_acl(&file_path, false));
    }

    /// Encodes `NFSv4` ACEs as XDR: (type, flags, who), access mask 0.
    #[cfg(not(target_os = "macos"))]
    fn nfs4_acl(aces: &[(u32, u32, &str)]) -> Vec<u8> {
        let mut xdr = (aces.len() as u32).to_be_bytes().to_vec();
        for (ace_type, flags, who) in aces {
            for word in [*ace_type, *flags, 0, who.len() as u32] {
                xdr.extend(word.to_be_bytes());
            }
            xdr.extend(who.as_bytes());
            xdr.resize(xdr.len().next_multiple_of(4), 0);
        }
        xdr
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn test_nfs4_acl_is_nontrivial() {
        let mode_only = [(0, 0, "OWNER@"), (1, 0x40, "GROUP@"), (0, 0, "EVERYONE@")];
        assert!(!nfs4_acl_is_nontrivial(&nfs4_acl(&mode_only)));
        assert!(nfs4_acl_is_nontrivial(&nfs4_acl(&[(0, 0, "1000@example")])));
        assert!(nfs4_acl_is_nontrivial(&nfs4_acl(&[(0, 0x1, "OWNER@")])));
        let inherited = [
            (0, 0x80, "OWNER@"),
            (0, 0xc0, "GROUP@"),
            (0, 0x80, "EVERYONE@"),
        ];
        assert!(!nfs4_acl_is_nontrivial(&nfs4_acl(&inherited)));
        assert!(nfs4_acl_is_nontrivial(&nfs4_acl(&[(
            0,
            0x80,
            "1000@example"
        )])));
        assert!(nfs4_acl_is_nontrivial(&nfs4_acl(&[(2, 0, "EVERYONE@")])));
        let truncated = nfs4_acl(&mode_only);
        assert!(nfs4_acl_is_nontrivial(&truncated[..truncated.len() - 4]));
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn test_is_acl_xattr() {
        #[cfg(any(target_os = "freebsd", target_os = "netbsd"))]
        let acl_names = [
            "system.posix1e.acl_access",
            "system.posix1e.acl_default",
            "system.nfs4.acl",
        ];
        #[cfg(not(any(target_os = "freebsd", target_os = "netbsd")))]
        let acl_names = ["system.posix_acl_access", "system.posix_acl_default"];
        for name in acl_names {
            assert!(is_acl_xattr(OsStr::new(name)), "{name}");
        }
        for name in ["user.test", "security.selinux", "security.capability"] {
            assert!(!is_acl_xattr(OsStr::new(name)), "{name}");
        }
    }

    #[test]
    fn test_file_has_acl() {
        let temp_dir = tempdir().unwrap();
        let file_path = temp_dir.path().join("test_file.txt");

        File::create(&file_path).unwrap();

        assert!(!has_acl(&file_path, true));

        let test_attr = "user.test_acl";
        let test_value = b"test value";
        xattr::set(&file_path, test_attr, test_value).unwrap();

        // An unrelated xattr is not an ACL on any platform.
        assert!(!has_acl(&file_path, true));
        assert!(!has_security_cap_acl(&file_path, true));

        // FreeBSD/NetBSD's xattr library does not support the "security" namespace
        // (https://github.com/Stebalien/xattr/blob/master/src/sys/bsd.rs#L148).
        // However, individual file systems might still implement additional namespaces according to
        // https://man.freebsd.org/cgi/man.cgi?query=extattr&sektion=9&manpath=FreeBSD+14.3-RELEASE+and+Ports
        #[cfg(not(any(target_os = "freebsd", target_os = "netbsd")))]
        {
            let test_attr = "security.capability";
            let test_value = b"";
            xattr::set(&file_path, test_attr, test_value).unwrap();

            assert!(has_security_cap_acl(&file_path, true));
        }
    }

    #[test]
    fn test_apply_and_retrieve_xattrs_fd() {
        use std::fs::OpenOptions;

        let temp_dir = tempdir().unwrap();
        let file_path = temp_dir.path().join("test_file.txt");

        File::create(&file_path).unwrap();

        let mut test_xattrs = FxHashMap::default();
        let test_attr = "user.test_attr_fd";
        let test_value = b"test value fd";
        test_xattrs.insert(OsString::from(test_attr), test_value.to_vec());

        // Apply using file descriptor
        let file = OpenOptions::new().write(true).open(&file_path).unwrap();
        apply_xattrs_fd(&file, test_xattrs).unwrap();
        drop(file);

        // Retrieve using file descriptor
        let file = File::open(&file_path).unwrap();
        let retrieved_xattrs = retrieve_xattrs_fd(&file).unwrap();
        assert!(retrieved_xattrs.contains_key(OsString::from(test_attr).as_os_str()));
        assert_eq!(
            retrieved_xattrs
                .get(OsString::from(test_attr).as_os_str())
                .unwrap(),
            test_value
        );
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn test_apply_xattrs_fd_ignore_unsupported() {
        let temp_dir = tempdir().unwrap();
        let file_path = temp_dir.path().join("test_file.txt");

        File::create(&file_path).unwrap();

        // Skip silently if the test fs doesn't support user xattrs.
        if xattr::set(&file_path, "user.probe", b"probe").is_err() {
            return;
        }
        xattr::remove(&file_path, "user.probe").unwrap();

        // Names in an unknown namespace get EOPNOTSUPP from the kernel.
        let unsupported = ["foo.x", "bar.x", "baz.x"];
        for name in unsupported {
            let err = xattr::set(&file_path, name, b"unsupported").unwrap_err();
            assert!(is_xattr_unsupported(&err));
        }

        let supported = ["user.a", "user.b", "user.c", "user.d", "user.e"];

        let mut test_xattrs = FxHashMap::default();
        for name in unsupported {
            test_xattrs.insert(OsString::from(name), b"unsupported".to_vec());
        }
        for name in supported {
            test_xattrs.insert(OsString::from(name), name.as_bytes().to_vec());
        }

        let dest = std::fs::OpenOptions::new()
            .write(true)
            .open(&file_path)
            .unwrap();

        apply_xattrs_fd_ignore_unsupported(&dest, test_xattrs).unwrap();

        for name in supported {
            assert_eq!(
                xattr::get(&file_path, name).unwrap().unwrap(),
                name.as_bytes()
            );
        }
    }
}
