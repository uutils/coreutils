// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) getreent reent IOFBF IOLBF IONBF setvbuf stderrp stdinp stdoutp fdopen

use core::ffi::{c_char, c_int};
use ctor::ctor;
use libc::{_IOFBF, _IOLBF, _IONBF, FILE, fileno, size_t};
use std::io::{Write, stderr};
use std::{env, ptr};

// This runs automatically when the library is loaded via LD_PRELOAD
#[ctor(unsafe)]
fn init() {
    // SAFETY: runs as a load-time constructor, before `main` and any stdio use.
    unsafe { __stdbuf() };
}

/// # Safety
/// This function is unsafe because it calls a C API
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __stdbuf_get_stdin() -> *mut FILE {
    #[cfg(any(target_vendor = "apple", target_os = "freebsd"))]
    {
        unsafe extern "C" {
            static mut __stdinp: *mut FILE;
        }
        // SAFETY: `__stdinp` is libc's `stdin` global; we only copy the pointer.
        unsafe { __stdinp }
    }

    #[cfg(target_os = "openbsd")]
    {
        unsafe extern "C" {
            static mut __stdin: *mut FILE;
        }
        // SAFETY: `__stdin` is OpenBSD's `stdin` global; we only copy the pointer.
        unsafe { __stdin }
    }

    #[cfg(target_os = "netbsd")]
    {
        // SAFETY: NUL-terminated mode literal; fdopen returns NULL if fd 0 is not open.
        unsafe { libc::fdopen(0, c"r".as_ptr()) }
    }

    #[cfg(target_os = "cygwin")]
    {
        // _getreent()->_std{in,out,err}
        // see:
        // echo '#include <stdio.h>\nstd{in,out,err}' | gcc -E -xc - -std=c23 | tail -n1
        // echo '#include <stdio.h>' | grep -E -xc - -std=c23 | grep 'struct _reent' -A91 | grep 580 -A91 | tail -n+2

        #[repr(C)]
        struct _reent {
            _errno: c_int,
            _stdin: *mut FILE,
            _stdout: *mut FILE,
            _stderr: *mut FILE,
            // other stuff
        }

        unsafe extern "C" {
            fn __getreent() -> *mut _reent;
        }

        // SAFETY: `__getreent()` is non-null and `_reent` mirrors its leading fields.
        unsafe { (*__getreent())._stdin }
    }

    #[cfg(not(any(
        target_vendor = "apple",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd",
        target_os = "cygwin"
    )))]
    {
        unsafe extern "C" {
            static mut stdin: *mut FILE;
        }
        // SAFETY: `stdin` is libc's global FILE pointer; we only copy the pointer.
        unsafe { stdin }
    }
}

/// # Safety
/// This function is unsafe because it calls a C API
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __stdbuf_get_stdout() -> *mut FILE {
    #[cfg(any(target_vendor = "apple", target_os = "freebsd"))]
    {
        unsafe extern "C" {
            static mut __stdoutp: *mut FILE;
        }
        // SAFETY: `__stdoutp` is libc's `stdout` global; we only copy the pointer.
        unsafe { __stdoutp }
    }

    #[cfg(target_os = "openbsd")]
    {
        unsafe extern "C" {
            static mut __stdout: *mut FILE;
        }
        // SAFETY: `__stdout` is OpenBSD's `stdout` global; we only copy the pointer.
        unsafe { __stdout }
    }

    #[cfg(target_os = "netbsd")]
    {
        // SAFETY: NUL-terminated mode literal; fdopen returns NULL if fd 1 is not open.
        unsafe { libc::fdopen(1, c"w".as_ptr()) }
    }

    #[cfg(target_os = "cygwin")]
    {
        // _getreent()->_std{in,out,err}
        // see:
        // echo '#include <stdio.h>\nstd{in,out,err}' | gcc -E -xc - -std=c23 | tail -n1
        // echo '#include <stdio.h>' | grep -E -xc - -std=c23 | grep 'struct _reent' -A91 | grep 580 -A91 | tail -n+2

        #[repr(C)]
        struct _reent {
            _errno: c_int,
            _stdin: *mut FILE,
            _stdout: *mut FILE,
            _stderr: *mut FILE,
            // other stuff
        }

        unsafe extern "C" {
            fn __getreent() -> *mut _reent;
        }

        // SAFETY: `__getreent()` is non-null and `_reent` mirrors its leading fields.
        unsafe { (*__getreent())._stdout }
    }

    #[cfg(not(any(
        target_vendor = "apple",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd",
        target_os = "cygwin"
    )))]
    {
        unsafe extern "C" {
            static mut stdout: *mut FILE;
        }
        // SAFETY: `stdout` is libc's global FILE pointer; we only copy the pointer.
        unsafe { stdout }
    }
}

/// # Safety
/// This function is unsafe because it calls a C API
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __stdbuf_get_stderr() -> *mut FILE {
    #[cfg(any(target_vendor = "apple", target_os = "freebsd"))]
    {
        unsafe extern "C" {
            static mut __stderrp: *mut FILE;
        }
        // SAFETY: `__stderrp` is libc's `stderr` global; we only copy the pointer.
        unsafe { __stderrp }
    }

    #[cfg(target_os = "openbsd")]
    {
        unsafe extern "C" {
            static mut __stderr: *mut FILE;
        }
        // SAFETY: `__stderr` is OpenBSD's `stderr` global; we only copy the pointer.
        unsafe { __stderr }
    }

    #[cfg(target_os = "netbsd")]
    {
        // SAFETY: NUL-terminated mode literal; fdopen returns NULL if fd 2 is not open.
        unsafe { libc::fdopen(2, c"w".as_ptr()) }
    }

    #[cfg(target_os = "cygwin")]
    {
        // _getreent()->_std{in,out,err}
        // see:
        // echo '#include <stdio.h>\nstd{in,out,err}' | gcc -E -xc - -std=c23 | tail -n1
        // echo '#include <stdio.h>' | grep -E -xc - -std=c23 | grep 'struct _reent' -A91 | grep 580 -A91 | tail -n+2

        #[repr(C)]
        struct _reent {
            _errno: c_int,
            _stdin: *mut FILE,
            _stdout: *mut FILE,
            _stderr: *mut FILE,
            // other stuff
        }

        unsafe extern "C" {
            fn __getreent() -> *mut _reent;
        }

        // SAFETY: `__getreent()` is non-null and `_reent` mirrors its leading fields.
        unsafe { (*__getreent())._stderr }
    }

    #[cfg(not(any(
        target_vendor = "apple",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd",
        target_os = "cygwin"
    )))]
    {
        unsafe extern "C" {
            static mut stderr: *mut FILE;
        }
        // SAFETY: `stderr` is libc's global FILE pointer; we only copy the pointer.
        unsafe { stderr }
    }
}

fn set_buffer(stream: *mut FILE, value: &str) {
    let (mode, size): (c_int, size_t) = match value {
        "0" => (_IONBF, 0_usize),
        "L" => (_IOLBF, 0_usize),
        input => {
            let Ok(buff_size) = input.parse::<usize>() else {
                let _ = writeln!(stderr(), "failed to allocate a {value} byte stdio buffer");
                std::process::exit(1);
            };
            (_IOFBF, buff_size as size_t)
        }
    };
    let res: c_int;
    // SAFETY: `stream` is an unused std stream, as setvbuf needs (NetBSD: assumed non-null).
    unsafe {
        let buffer: *mut c_char = ptr::null_mut();
        assert!(buffer.is_null());
        res = libc::setvbuf(stream, buffer, mode, size);
    }
    if res != 0 {
        let _ = writeln!(
            stderr(),
            "could not set buffering of {} to mode {mode}",
            // SAFETY: `stream` is a valid libc standard stream (see above).
            unsafe { fileno(stream) }
        );
    }
}

/// # Safety
/// This function is intended to be called automatically when the library is loaded via `LD_PRELOAD`.
/// It assumes that the standard streams are valid and that calling setvbuf on them is safe.
/// The caller must ensure this function is only called in a compatible runtime environment.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __stdbuf() {
    if let Ok(val) = env::var("_STDBUF_E") {
        // SAFETY: the getter only reads libc's global stderr `FILE *`.
        set_buffer(unsafe { __stdbuf_get_stderr() }, &val);
    }
    if let Ok(val) = env::var("_STDBUF_I") {
        // SAFETY: the getter only reads libc's global stdin `FILE *`.
        set_buffer(unsafe { __stdbuf_get_stdin() }, &val);
    }
    if let Ok(val) = env::var("_STDBUF_O") {
        // SAFETY: the getter only reads libc's global stdout `FILE *`.
        set_buffer(unsafe { __stdbuf_get_stdout() }, &val);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    // Each getter must return its own stream, not another one.
    #[test]
    fn test_stream_getters_return_matching_streams() {
        // SAFETY: the getters return valid standard streams; fileno only reads the fd.
        unsafe {
            assert_eq!(fileno(__stdbuf_get_stdin()), libc::STDIN_FILENO);
            assert_eq!(fileno(__stdbuf_get_stdout()), libc::STDOUT_FILENO);
            assert_eq!(fileno(__stdbuf_get_stderr()), libc::STDERR_FILENO);
        }
    }
}
