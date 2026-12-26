// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore interner Interner

use hashbrown::HashTable;
use rustc_hash::FxHasher;
use std::hash::Hasher;

pub type Sym = usize;

/// Interns arbitrary byte strings.
///
/// During interning:
///
///     &[u8] -> Sym
///     Sym    -> &[u8]
///
/// Once `finish_interning()` is called, the hash table used for
/// `&[u8] -> Sym` lookups is dropped. `Sym -> &[u8]` resolution remains
/// available for the lifetime of the interner.
pub struct ByteInterner {
    /// Needed only while new values are being interned.
    table: Option<HashTable<Sym>>,

    /// All interned byte strings packed contiguously.
    bytes: Vec<u8>,

    /// Boundaries into `bytes`.
    ///
    /// Symbol `n` corresponds to:
    ///
    ///     bytes[offsets[n]..offsets[n + 1]]
    ///
    /// The initial zero is a sentinel, so the number of symbols is
    /// `offsets.len() - 1`.
    offsets: Vec<usize>,
}

impl Default for ByteInterner {
    fn default() -> Self {
        Self {
            table: Some(HashTable::new()),
            bytes: Vec::new(),
            offsets: vec![0],
        }
    }
}

impl ByteInterner {
    #[inline]
    fn hash(value: &[u8]) -> u64 {
        let mut hasher = FxHasher::default();
        hasher.write(value);
        hasher.finish()
    }

    #[inline]
    pub fn get_or_intern(&mut self, value: &[u8]) -> Sym {
        let hash = Self::hash(value);

        let Self {
            table,
            bytes,
            offsets,
        } = self;

        let table = table
            .as_mut()
            .expect("cannot intern values after finish_interning()");

        // Check whether this byte sequence is already interned.
        if let Some(&sym) = table.find(hash, |&sym| {
            let start = offsets[sym];
            let end = offsets[sym + 1];

            &bytes[start..end] == value
        }) {
            return sym;
        }

        if table.len() == table.capacity() {
            Self::grow_table(table, bytes, offsets);
        }

        // Allocate a new symbol and append the bytes directly to the arena.
        let sym = offsets.len() - 1;

        bytes.extend_from_slice(value);
        offsets.push(bytes.len());

        table.insert_unique(hash, sym, |&sym| {
            let start = offsets[sym];
            let end = offsets[sym + 1];

            Self::hash(&bytes[start..end])
        });

        sym
    }

    #[cold]
    fn grow_table(table: &mut HashTable<Sym>, bytes: &[u8], offsets: &[usize]) {
        // Dense symbols let us drop the old table before allocating its replacement.
        let len = std::mem::take(table).len();
        *table = HashTable::with_capacity(len + 1);

        // Rehash in symbol order to read the byte arena sequentially.
        let hash = |&sym: &Sym| Self::hash(&bytes[offsets[sym]..offsets[sym + 1]]);
        for sym in 0..len {
            table.insert_unique(hash(&sym), sym, hash);
        }
    }

    #[inline]
    pub fn resolve(&self, sym: Sym) -> Option<&[u8]> {
        let start = *self.offsets.get(sym)?;
        let end = *self.offsets.get(sym + 1)?;

        Some(&self.bytes[start..end])
    }

    /// Drop the `bytes -> Sym` lookup structure.
    ///
    /// Call this after all input has been parsed and no more values will
    /// be interned.
    pub fn finish_interning(&mut self) {
        drop(self.table.take());
    }
}

#[cfg(test)]
mod tests {
    use super::ByteInterner;

    #[test]
    fn test_byte_strings_after_growth() {
        let mut values = vec![Vec::new(), vec![b'x'; 8193], vec![b'x'; 8194]];
        values.extend((0..=u8::MAX).map(|byte| vec![byte]));
        values.extend((0..4096u32).map(|i| i.to_le_bytes().to_vec()));

        let mut interner = ByteInterner::default();
        for (sym, value) in values.iter().enumerate() {
            assert_eq!(interner.get_or_intern(value), sym);
            assert_eq!(interner.get_or_intern(value), sym);
        }
        for (sym, value) in values.iter().enumerate().rev() {
            assert_eq!(interner.get_or_intern(value), sym);
        }

        interner.finish_interning();
        assert_eq!(interner.offsets.len(), values.len() + 1);
        assert_eq!(interner.offsets[0], 0);
        assert_eq!(interner.offsets.last(), Some(&interner.bytes.len()));
        for (sym, value) in values.iter().enumerate() {
            assert_eq!(interner.resolve(sym), Some(value.as_slice()));
        }
    }

    #[test]
    fn test_repeated_values_do_not_grow() {
        let mut interner = ByteInterner::default();
        interner.get_or_intern(&0usize.to_le_bytes());
        let capacity = interner.table.as_ref().unwrap().capacity();
        for sym in 1..capacity {
            assert_eq!(interner.get_or_intern(&sym.to_le_bytes()), sym);
        }
        for sym in 0..capacity {
            assert_eq!(interner.get_or_intern(&sym.to_le_bytes()), sym);
        }
        assert_eq!(interner.table.as_ref().unwrap().capacity(), capacity);
        assert_eq!(interner.offsets.len(), capacity + 1);
    }
}
