use crate::constant::{ATTRIBUTE_KEY_ERROR, ATTRIBUTE_KEYS_PRIORITY, ATTRIBUTE_KEYS_RESTRICTED};

/// Metadata associated with {key: attribute} pairs.
// usize is overkill for this usecase, but guarantees memory alignment within the vectors used by Map.
pub type Metadata = usize;

/// Metadata flags for attributes.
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

/// Attribute metadata implementation.
/// Necessary as Rust won't allow trait implementations on primitive type aliases.
pub trait MetadataImpl {
	/// Resolves base [`Metadata`] for a given attribute key, as [`&str`].
	fn from_key(key: &str) -> Self;
	/// Evaluates whether a [`MetadataField`] is set or not.
	fn get(&self, field: MetadataField) -> bool;
	/// Sets/unsets a [`MetadataField`].
	fn set(&mut self, field: MetadataField, value: bool);
}

impl MetadataImpl for Metadata {
	fn from_key(key: &str) -> Self {
		let mut res: Metadata = 0;

		if ATTRIBUTE_KEYS_RESTRICTED.contains(&key) {
			// don't bother resolving the rest of metadata for restricted keys
			return MetadataField::Restricted as Metadata;
		}

		if ATTRIBUTE_KEYS_PRIORITY.contains(&key) {
			res |= MetadataField::Priority as Metadata;
		}

		if key == ATTRIBUTE_KEY_ERROR {
			res |= MetadataField::Error as Metadata;
		}

		res
	}

	#[inline]
	fn get(&self, field: MetadataField) -> bool {
		self & (field as Metadata) != 0
	}

	#[inline]
	fn set(&mut self, field: MetadataField, value: bool) {
		match value {
			true => *self |= field as Metadata,
			false => *self &= !(field as Metadata),
		}
	}
}
