// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) getreent reent IOFBF IOLBF IONBF setvbuf stderrp stdinp stdoutp fdopen fprintf getenv

// The library is loaded into every process stdbuf runs, so stdbuf's build script builds it without
// std to keep it small. The compiled code of core refers to an unwinding routine that only std
// defines, so nothing here may call a function of core that is neither generic nor inline: no
// `str::parse`, no formatting, no panics. Without LTO, such a call fails to link.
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

/// Returns the value of the environment variable `name`, if it is set.
fn env_var(name: &CStr) -> Option<&'static CStr> {
    // SAFETY: name is NUL-terminated.
    let value = unsafe { libc::getenv(name.as_ptr()) };
    if value.is_null() {
        return None;
    }
    // SAFETY: getenv returned a NUL-terminated string, and nothing changes the environment while
    // the library is being loaded.
    Some(unsafe { CStr::from_ptr(value) })
}

/// Parses a decimal buffer size.
fn parse_size(input: &[u8]) -> Option<size_t> {
    if input.is_empty() {
        return None;
    }
    input.iter().try_fold(0_usize, |size, byte| {
        let digit = byte.checked_sub(b'0').filter(|digit| *digit <= 9)?;
        size.checked_mul(10)?.checked_add(usize::from(digit))
    })
}

fn set_buffer(stream: *mut FILE, value: &CStr) {
    let (mode, size): (c_int, size_t) = match value.to_bytes() {
        b"0" => (_IONBF, 0),
        b"L" => (_IOLBF, 0),
        input => {
            let Some(buff_size) = parse_size(input) else {
                // SAFETY: getting the stream has no preconditions.
                let stderr = unsafe { __stdbuf_get_stderr() };
                // SAFETY: stderr is a valid C stream, and the format takes one NUL-terminated
                // string.
                unsafe {
                    libc::fprintf(
                        stderr,
                        c"failed to allocate a %s byte stdio buffer\n".as_ptr(),
                        value.as_ptr(),
                    );
                }
                // SAFETY: the library is being loaded, so no other thread is calling exit.
                unsafe { libc::exit(1) };
            };
            (_IOFBF, buff_size)
        }
    };
    // SAFETY: stream is a valid C stream, and the C library allocates the buffer.
    let res = unsafe { libc::setvbuf(stream, ptr::null_mut(), mode, size) };
    if res != 0 {
        // SAFETY: stream is a valid C stream.
        let fd = unsafe { fileno(stream) };
        // SAFETY: getting the stream has no preconditions.
        let stderr = unsafe { __stdbuf_get_stderr() };
        // SAFETY: stderr is a valid C stream, and the format takes two ints.
        unsafe {
            libc::fprintf(
                stderr,
                c"could not set buffering of %d to mode %d\n".as_ptr(),
                fd,
                mode,
            );
        }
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
        assert_eq!(
            parse_size(usize::MAX.to_string().as_bytes()),
            Some(usize::MAX)
        );
        let too_large = (usize::MAX as u128 + 1).to_string();
        for input in ["", "1x", "-1", &too_large, "99999999999999999999"] {
            assert_eq!(parse_size(input.as_bytes()), None, "{input}");
        }
    }
}
