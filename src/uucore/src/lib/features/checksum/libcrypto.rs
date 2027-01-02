// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

//! Load system OpenSSL 3 only for the digests backed by EVP.
// spell-checker:ignore libcrypto dlopen atexit

use super::{ChecksumError, Digest, ShaLength, SizedAlgoKind};
use crate::sum::DigestOutput;
use libloading::os::unix::{Library, RTLD_LOCAL, RTLD_NOW};
use std::ffi::{c_int, c_uint, c_void};
use std::io;
use std::mem::MaybeUninit;
use std::ptr::{self, NonNull};
use std::sync::LazyLock;

type Method = unsafe extern "C" fn() -> *const c_void;

struct Crypto {
    _lib: Library,
    major: unsafe extern "C" fn() -> c_uint,
    initialize: unsafe extern "C" fn(u64, *const c_void) -> c_int,
    md5: Method,
    sha1: Method,
    sha224: Method,
    sha256: Method,
    sha384: Method,
    sha512: Method,
    new: unsafe extern "C" fn() -> *mut c_void,
    free: unsafe extern "C" fn(*mut c_void),
    init: unsafe extern "C" fn(*mut c_void, *const c_void, *mut c_void) -> c_int,
    update: unsafe extern "C" fn(*mut c_void, *const c_void, usize) -> c_int,
    finish: unsafe extern "C" fn(*mut c_void, *mut u8, *mut c_uint) -> c_int,
    clear_error: unsafe extern "C" fn(),
}

impl Crypto {
    fn load() -> Option<Self> {
        // Match openssl-sys's NO_ATEXIT policy and load the system configuration.
        const NO_ATEXIT: u64 = 0x0008_0000;
        const LOAD_CONFIG: u64 = 0x40;

        let crypto = Self::open().ok()?;
        // SAFETY: OPENSSL_version_major takes no arguments.
        if unsafe { (crypto.major)() } != 3 {
            return None;
        }
        // SAFETY: NULL settings select the system defaults.
        if unsafe { (crypto.initialize)(NO_ATEXIT | LOAD_CONFIG, ptr::null()) } != 1 {
            return None;
        }
        Some(crypto)
    }

    fn open() -> Result<Self, libloading::Error> {
        // SAFETY: dlopen can run constructors, and dlclose can run destructors
        // if symbol lookup or initialization fails. As with a linked build, we
        // trust the system loader to supply OpenSSL 3 and its dependencies.
        // They support loading and unloading without caller-provided state.
        // On success CRYPTO keeps the handle alive for the process lifetime.
        let lib = unsafe { Library::open(Some("libcrypto.so.3"), RTLD_LOCAL | RTLD_NOW) }?;
        // SAFETY: Signatures match OpenSSL 3 evp.h, err.h and crypto.h.
        // The handle remains alive for as long as any of the pointers.
        unsafe {
            Ok(Self {
                major: *lib.get(b"OPENSSL_version_major\0")?,
                initialize: *lib.get(b"OPENSSL_init_crypto\0")?,
                md5: *lib.get(b"EVP_md5\0")?,
                sha1: *lib.get(b"EVP_sha1\0")?,
                sha224: *lib.get(b"EVP_sha224\0")?,
                sha256: *lib.get(b"EVP_sha256\0")?,
                sha384: *lib.get(b"EVP_sha384\0")?,
                sha512: *lib.get(b"EVP_sha512\0")?,
                new: *lib.get(b"EVP_MD_CTX_new\0")?,
                free: *lib.get(b"EVP_MD_CTX_free\0")?,
                init: *lib.get(b"EVP_DigestInit_ex\0")?,
                update: *lib.get(b"EVP_DigestUpdate\0")?,
                finish: *lib.get(b"EVP_DigestFinal_ex\0")?,
                clear_error: *lib.get(b"ERR_clear_error\0")?,
                _lib: lib,
            })
        }
    }
}

struct Context {
    crypto: &'static Crypto,
    ctx: NonNull<c_void>,
    md: *const c_void,
    bits: usize,
    error: Option<&'static str>,
}

pub(super) fn new(algo: SizedAlgoKind) -> Option<impl Digest> {
    use SizedAlgoKind::{Md5, Sha1, Sha2};
    static CRYPTO: LazyLock<Option<Crypto>> = LazyLock::new(Crypto::load);
    if !matches!(algo, Md5 | Sha1 | Sha2(_)) {
        return None;
    }

    let crypto = CRYPTO.as_ref()?;
    let (method, bits) = match algo {
        Md5 => (crypto.md5, 128),
        Sha1 => (crypto.sha1, 160),
        Sha2(ShaLength::Len224) => (crypto.sha224, 224),
        Sha2(ShaLength::Len256) => (crypto.sha256, 256),
        Sha2(ShaLength::Len384) => (crypto.sha384, 384),
        Sha2(ShaLength::Len512) => (crypto.sha512, 512),
        _ => return None,
    };
    // SAFETY: The method is owned by libcrypto. A new context is uniquely
    // owned here and released by Drop, including when a provider refuses it.
    unsafe {
        let md = method();
        if md.is_null() {
            return None;
        }
        if let Some(ctx) = NonNull::new((crypto.new)()) {
            let digest = Context {
                crypto,
                ctx,
                md,
                bits,
                error: None,
            };
            if (crypto.init)(ctx.as_ptr(), md, ptr::null_mut()) == 1 {
                return Some(digest);
            }
        }
        // Match impl_digest_openssl's fallback on Hasher::new failure only.
        (crypto.clear_error)();
    }
    None
}

impl Context {
    fn finish(&mut self) -> io::Result<Vec<u8>> {
        if let Some(error) = self.error {
            return Err(io::Error::other(ChecksumError::OpenSsl(error.into())));
        }
        let mut buf = Vec::with_capacity(64);
        let mut len = MaybeUninit::uninit();
        // SAFETY: The context is initialized, buf has EVP_MAX_MD_SIZE bytes
        // of spare capacity for OpenSSL 3, and len points to writable storage.
        let ok =
            unsafe { (self.crypto.finish)(self.ctx.as_ptr(), buf.as_mut_ptr(), len.as_mut_ptr()) }
                == 1;
        self.reset();
        // SAFETY: EVP_DigestFinal_ex initializes len on success.
        if !ok || unsafe { len.assume_init() } as usize != self.output_bytes() {
            return Err(io::Error::other(ChecksumError::OpenSsl(
                "EVP_DigestFinal_ex".into(),
            )));
        }
        // SAFETY: OpenSSL initialized exactly the verified digest length,
        // which is at most 64 bytes for the supported algorithms.
        unsafe { buf.set_len(self.output_bytes()) };
        Ok(buf)
    }
}

impl Digest for Context {
    fn hash_update(&mut self, input: &[u8]) {
        // SAFETY: The context is initialized and the slice lives through this call.
        if self.error.is_none()
            && unsafe {
                (self.crypto.update)(self.ctx.as_ptr(), input.as_ptr().cast(), input.len())
            } != 1
        {
            self.error = Some("EVP_DigestUpdate");
        }
    }

    fn hash_finalize(&mut self, out: &mut [u8]) {
        out.copy_from_slice(&self.finish().expect("OpenSSL hasher finish failed"));
    }

    fn result(&mut self) -> io::Result<DigestOutput> {
        self.finish().map(DigestOutput::Vec)
    }

    fn reset(&mut self) {
        // SAFETY: Both pointers belong to the same live library.
        let ok = unsafe { (self.crypto.init)(self.ctx.as_ptr(), self.md, ptr::null_mut()) };
        self.error = (ok != 1).then_some("EVP_DigestInit_ex");
    }

    fn output_bits(&self) -> usize {
        self.bits
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: We own this context from EVP_MD_CTX_new exclusively.
        unsafe { (self.crypto.free)(self.ctx.as_ptr()) }
    }
}

#[test]
#[ignore = "requires system OpenSSL 3 with SHA-256 enabled"]
fn sha256_uses_libcrypto() {
    // A correct checksum alone would also pass with the Rust fallback.
    let mut digest = new(SizedAlgoKind::Sha2(ShaLength::Len256)).expect("OpenSSL refused SHA-256");
    // Reuse the context after finalizing a shorter input.
    assert_eq!(
        digest.result().unwrap().to_hex().unwrap(),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    digest.hash_update(b"abc");
    assert_eq!(
        digest.result().unwrap().to_hex().unwrap(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}
