// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

//! Traits and implementations for iterating over lines in a file-like object.
//!
//! This module provides a [`WordCountable`] trait and implementations
//! for some common file-like objects. Use the [`WordCountable::buffered`]
//! method to get an iterator over lines of a file-like object.

use std::fs::File;
use std::io::{BufRead, BufReader, Read};

#[cfg(not(any(unix, target_os = "wasi")))]
use std::io::StdinLock;

#[cfg(unix)]
use std::os::fd::AsFd;

#[cfg(any(unix, target_os = "wasi"))]
use uucore::stdio::StdinRaw;

#[cfg(unix)]
pub trait WordCountable: AsFd + Read {
    type Buffered: BufRead;
    fn buffered(self) -> Self::Buffered;
}

#[cfg(all(not(unix), not(target_os = "wasi")))]
pub trait WordCountable: Read {
    type Buffered: BufRead;
    fn buffered(self) -> Self::Buffered;
    fn inner_file(&mut self) -> Option<&mut File>;
}

#[cfg(target_os = "wasi")]
pub trait WordCountable: Read {
    type Buffered: BufRead;
    fn buffered(self) -> Self::Buffered;
}

#[cfg(not(any(unix, target_os = "wasi")))]
impl WordCountable for StdinLock<'_> {
    type Buffered = Self;

    fn buffered(self) -> Self::Buffered {
        self
    }
    fn inner_file(&mut self) -> Option<&mut File> {
        None
    }
}

#[cfg(any(unix, target_os = "wasi"))]
impl WordCountable for StdinRaw {
    type Buffered = BufReader<Self>;

    fn buffered(self) -> Self::Buffered {
        BufReader::new(self)
    }
}

#[cfg(not(target_os = "wasi"))]
impl WordCountable for File {
    type Buffered = BufReader<Self>;

    fn buffered(self) -> Self::Buffered {
        BufReader::new(self)
    }

    #[cfg(not(unix))]
    fn inner_file(&mut self) -> Option<&mut File> {
        Some(self)
    }
}

#[cfg(target_os = "wasi")]
impl WordCountable for File {
    type Buffered = BufReader<Self>;

    fn buffered(self) -> Self::Buffered {
        BufReader::new(self)
    }
}
