// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) getreent reent IOFBF IOLBF IONBF setvbuf stderrp stdinp stdoutp fdopen fprintf getenv

// stdbuf's build script builds this library without std, as every process stdbuf runs loads it.
// Avoid `str::parse`, formatting and panics: they link compiled code of core, which needs std.
#![cfg_attr(stdbuf_no_std, no_std)]

use core::ffi::{CStr, c_int};
use core::ptr;
use ctor::ctor;
use libc::{_IOFBF, _IOLBF, _IONBF, FILE, fileno, size_t};

#[cfg(stdbuf_no_std)]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    // SAFETY: abort can be called at any time.
    unsafe { libc::abort() }
}

// This runs automatically when the library is loaded via LD_PRELOAD
#[ctor(unsafe)]
fn init() {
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
        unsafe { __stdinp }
    }

    #[cfg(target_os = "openbsd")]
    {
        unsafe extern "C" {
            static mut __stdin: *mut FILE;
        }
        unsafe { __stdin }
    }

    #[cfg(target_os = "netbsd")]
    {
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
        unsafe { __stdoutp }
    }

    #[cfg(target_os = "openbsd")]
    {
        unsafe extern "C" {
            static mut __stdout: *mut FILE;
        }
        unsafe { __stdout }
    }

    #[cfg(target_os = "netbsd")]
    {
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
        unsafe { __stderrp }
    }

    #[cfg(target_os = "openbsd")]
    {
        unsafe extern "C" {
            static mut __stderr: *mut FILE;
        }
        unsafe { __stderr }
    }

    #[cfg(target_os = "netbsd")]
    {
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
        unsafe { stderr }
    }
}

fn env_var(name: &CStr) -> Option<&'static CStr> {
    // SAFETY: name is NUL-terminated.
    let value = unsafe { libc::getenv(name.as_ptr()) };
    // SAFETY: value is NUL-terminated, and nothing changes the environment during loading.
    (!value.is_null()).then(|| unsafe { CStr::from_ptr(value) })
}

fn parse_size(input: &[u8]) -> Option<size_t> {
    if input.is_empty() {
        return None;
    }
    input.iter().try_fold(0_usize, |size, byte| {
        let digit = byte.checked_sub(b'0').filter(|digit| *digit <= 9)?;
        size.checked_mul(10)?.checked_add(digit.into())
    })
}

fn set_buffer(stream: *mut FILE, value: &CStr) {
    let (mode, size): (c_int, size_t) = match value.to_bytes() {
        b"0" => (_IONBF, 0),
        b"L" => (_IOLBF, 0),
        input => {
            let Some(size) = parse_size(input) else {
                let message = c"failed to allocate a %s byte stdio buffer\n";
                // SAFETY: getting the stream has no preconditions.
                let stderr = unsafe { __stdbuf_get_stderr() };
                // SAFETY: stderr is a valid stream, and %s takes a C string.
                unsafe { libc::fprintf(stderr, message.as_ptr(), value.as_ptr()) };
                // SAFETY: no other thread calls exit during loading.
                unsafe { libc::exit(1) };
            };
            (_IOFBF, size)
        }
    };
    // SAFETY: stream is valid, and the C library allocates the buffer.
    let res = unsafe { libc::setvbuf(stream, ptr::null_mut(), mode, size) };
    if res != 0 {
        let message = c"could not set buffering of %d to mode %d\n";
        // SAFETY: stream is valid.
        let fd = unsafe { fileno(stream) };
        // SAFETY: getting the stream has no preconditions.
        let stderr = unsafe { __stdbuf_get_stderr() };
        // SAFETY: stderr is a valid stream, and %d takes an int.
        unsafe { libc::fprintf(stderr, message.as_ptr(), fd, mode) };
    }
}

/// # Safety
/// This function is intended to be called automatically when the library is loaded via `LD_PRELOAD`.
/// It assumes that the standard streams are valid and that calling setvbuf on them is safe.
/// The caller must ensure this function is only called in a compatible runtime environment.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __stdbuf() {
    if let Some(val) = env_var(c"_STDBUF_E") {
        set_buffer(unsafe { __stdbuf_get_stderr() }, val);
    }
    if let Some(val) = env_var(c"_STDBUF_I") {
        set_buffer(unsafe { __stdbuf_get_stdin() }, val);
    }
    if let Some(val) = env_var(c"_STDBUF_O") {
        set_buffer(unsafe { __stdbuf_get_stdout() }, val);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    // Each getter must return its own stream, not another one.
    #[test]
    fn test_stream_getters_return_matching_streams() {
        unsafe {
            assert_eq!(fileno(__stdbuf_get_stdin()), libc::STDIN_FILENO);
            assert_eq!(fileno(__stdbuf_get_stdout()), libc::STDOUT_FILENO);
            assert_eq!(fileno(__stdbuf_get_stderr()), libc::STDERR_FILENO);
        }
    }

    #[test]
    fn test_parse_size() {
        assert_eq!(parse_size(b"0"), Some(0));
        assert_eq!(parse_size(b"4096"), Some(4096));
        for input in ["", "1x", "-1", "18446744073709551616"] {
            assert_eq!(parse_size(input.as_bytes()), None, "{input}");
        }
    }
}
