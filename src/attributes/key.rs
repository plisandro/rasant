use std::fmt;

use crate::constant::{ATTRIBUTE_KEY_ERROR, ATTRIBUTE_KEYS_PRIORITY, ATTRIBUTE_KEYS_RESTRICTED};

/// A 32-bit hash associated with every attribute key, used to quickly
/// weed out mismatches.
///
/// Note that 32 bits of hash space is not enough to guarantee no key
/// collisions on normal usage.
pub type Hash = u32;

type Fields = u8;

/// Constructs a fast FNV-1a hash for a given key.
/// See <https://www.isthe.com/chongo/tech/comp/fnv/index.html> for details.
pub fn hash(key: &str) -> Hash {
	let mut key_hash: Hash = 0x811c9dc5;

	for b in key.as_bytes() {
		key_hash = (key_hash ^ *b as Hash).wrapping_mul(0x01000193);
	}

	key_hash
}

/// Metadata fields for attributes.
pub enum MetadataField {
	/// The attribute key is restricted - i.e. it cannot be set by users.
	Restricted = (1 << 0),
	/// Priority attribute, which are always listed/returned first.
	Priority = (1 << 1),
	/// An attribute for an error.
	Error = (1 << 2),
	/// Ephemeral attribute - i.e. defined just for an individual log write.
	Ephemeral = (1 << 3),
}

/// Metadata associated with [`Map`][crate::attributes::map::Map] keys.
#[derive(Copy, Debug, Clone, Eq, PartialEq)]
pub struct Metadata {
	hash: Hash,
	fields: Fields,
}

impl fmt::Display for Metadata {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "<hash: {hash}, fields: {fields}>", hash = self.hash, fields = self.fields)
	}
}

impl Metadata {
	/// Computes metadata fields for a given [`&str`] key and [`tyalias@Hash`].
	#[inline(always)]
	fn compute_fields(key: &str, hash: Hash) -> Fields {
		let mut fields: Fields = 0;

		if ATTRIBUTE_KEYS_RESTRICTED.iter().any(|&(attr_name, attr_hash)| hash == attr_hash && key == attr_name) {
			// don't bother resolving the rest of metadata for restricted keys
			fields = MetadataField::Restricted as Fields;
		} else {
			if ATTRIBUTE_KEYS_PRIORITY.iter().any(|&(attr_name, attr_hash)| hash == attr_hash && key == attr_name) {
				fields |= MetadataField::Priority as Fields;
			}
			if ATTRIBUTE_KEY_ERROR.1 == hash && ATTRIBUTE_KEY_ERROR.0 == key {
				fields |= MetadataField::Error as Fields;
			}
		}

		fields
	}

	/// Initializes a [`Metadata`] for a given attribute [`&str`] key.
	#[cfg(test)]
	pub(crate) fn from_key(key: &str) -> Self {
		let hash = hash(key);
		let fields = Self::compute_fields(key, hash);

		Self { hash, fields }
	}

	/// Initializes a [`Metadata`] for a given attribute [`&str`] key and precomputed [`tyalias@Hash`].
	pub(crate) fn from_key_and_hash(key: &str, hash: Hash) -> Self {
		let fields = Self::compute_fields(key, hash);

		Self { hash, fields }
	}

	/// Returns the computed hash for a key.
	#[inline(always)]
	pub fn hash(&self) -> Hash {
		self.hash
	}

	/// Returns the contents of a given [`MetadataField`].
	#[inline(always)]
	pub fn get_field(&self, field: MetadataField) -> bool {
		self.fields & (field as Fields) != 0
	}

	/// Updates a given [`MetadataField`].
	#[inline(always)]
	pub fn set_field(&mut self, field: MetadataField, value: bool) {
		match value {
			true => self.fields |= field as Fields,
			false => self.fields &= !(field as Fields),
		}
	}
}

/* ----------------------- Tests ----------------------- */

#[cfg(test)]
mod metadata {
	use super::*;

	#[test]
	fn from_key() {
		for tc in [
			("random_key", 0xaeaa2bfe, 0),
			("message", 0x24f208e4, MetadataField::Priority as Fields),
			("error", 0x21918751, MetadataField::Priority as Fields | MetadataField::Error as Fields),
		] {
			let (key, want_hash, want_fields): (&str, Hash, Fields) = tc;

			let got = Metadata::from_key(key);
			assert_eq!(got.hash, want_hash, "invalid hash for key \"{key}\"");
			assert_eq!(got.fields, want_fields, "invalid fields for key \"{key}\"");
		}
	}
}

#[cfg(test)]
mod attribute_consts {
	use super::*;

	use crate::constant::{ATTRIBUTE_KEY_LEVEL, ATTRIBUTE_KEY_MESSAGE, ATTRIBUTE_KEY_TIME, ATTRIBUTE_KEY_TIMESTAMP};

	#[test]
	fn precomputed_hashes() {
		// validate the hash for all ATTRIBUTE_KEY_* constants.
		for (key, got) in [ATTRIBUTE_KEY_ERROR, ATTRIBUTE_KEY_LEVEL, ATTRIBUTE_KEY_MESSAGE, ATTRIBUTE_KEY_TIME, ATTRIBUTE_KEY_TIMESTAMP] {
			let want = hash(key);
			assert_eq!(got, want, "invalid hash for key \"{key}\": got {got:x}, want {want:x}");
		}
	}
}
