// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

#[cfg(unix)]
pub use self::unix::OutputIdentity;

#[cfg(windows)]
pub use self::windows::OutputIdentity;

// WASI: when stdout is inherited from a host file descriptor, wasmtime
// reports its fstat as all-zero (st_dev == st_ino == 0), so the dev/inode
// comparison against any input file descriptor can never match. There is
// no reliable way to detect unsafe overwrite here; assume safe rather than
// risk a spurious error.
#[cfg(target_os = "wasi")]
pub struct OutputIdentity;

#[cfg(target_os = "wasi")]
impl OutputIdentity {
    pub fn from_output<O>(_output: &O) -> Self {
        Self
    }

    pub fn is_safe_overwrite<I, O>(&self, _input: &I, _output: &O) -> bool {
        true
    }
}

#[cfg(unix)]
mod unix;

#[cfg(windows)]
mod windows;
