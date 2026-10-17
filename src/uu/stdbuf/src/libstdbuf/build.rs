// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) libstdbuf libgcc lgcc

use std::env;

fn main() {
    println!("cargo:rustc-check-cfg=cfg(stdbuf_no_std)");

    // do not compile libstdbuf for windows target. The windows stdbuf.exe loads libstdbuf.dll compiled for the cygwin target.
    if env::var("CARGO_CFG_UNIX").is_err() {
        return;
    }
    // Make sure we're building position-independent code for use with LD_PRELOAD
    println!("cargo:rustc-link-arg=-fPIC");

    let target = env::var("TARGET").unwrap_or_else(|_| "unknown".to_string());
    // Ensure the library doesn't have any undefined symbols (-z flag not supported on macOS and Cygwin)
    if !target.contains("apple-darwin") && !target.contains("cygwin") {
        println!("cargo:rustc-link-arg=-z");
        println!("cargo:rustc-link-arg=defs");
    }

    if env::var_os("CARGO_CFG_STDBUF_NO_STD").is_some() {
        // Without std, nothing links the C library.
        println!("cargo:rustc-link-arg=-lc");
        // ARM unwind tables refer to libgcc_s routines.
        if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("arm")
            && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
        {
            println!("cargo:rustc-link-arg=-lgcc_s");
        }
    }

    println!("cargo:rerun-if-changed=src/libstdbuf.rs");
}
