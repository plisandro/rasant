//! Log update definition for Rasant.
//!
//! [`LogUpdate`] encapsulates all necessary details for log [sink][crate::sink]s
//! to serialize updates.

use ntime::Timestamp;

use crate::attributes::container::StringIndexContainer;
use crate::attributes::map::{Map, MapFullIter, MapIter, MapKeyIter, MapValue};
use crate::attributes::metadata::Metadata;
use crate::level;

/// [`Logger`][crate::logger::Logger] depth - i.e. how many parent instances it has.
pub type LogDepth = u16;

/// Encapsulates a full log update.
#[derive(Clone, Debug)]
pub struct LogUpdate<'s> {
	/// [`Timestamp`] for the log update.
	when: &'s Timestamp,
	/// [`Level`][level::Level] for the log update.
	level: level::Level,
	/// Number of parent instances for the [`Logger`][crate::logger::Logger] generating this log update.
	depth: LogDepth,
	/// Message for the log update.
	msg: &'s str,
	/// Attributes for the log update.
	attrs: &'s Map,
}

/// Initializes a dummy [`LogUpdate`] from a [`Timestamp`] and attributes [`Map`].
impl<'i> From<(&'i Timestamp, &'i Map)> for LogUpdate<'i> {
	fn from((when, attrs): (&'i Timestamp, &'i Map)) -> Self {
		Self {
			when,
			level: level::Level::Trace,
			depth: 1,
			msg: "no message",
			attrs,
		}
	}
}

/// Initializes a [`LogUpdate`] from another [`LogUpdate`] and a new attributes [`Map`].
impl<'i> From<(&'i LogUpdate<'i>, &'i Map)> for LogUpdate<'i> {
	fn from((other, attrs): (&'i LogUpdate, &'i Map)) -> Self {
		Self {
			when: other.when,
			level: other.level,
			depth: other.depth,
			msg: other.msg,
			attrs,
		}
	}
}

/// Initializes a [`LogUpdate`] from a full set of details.
impl<'i> From<(&'i Timestamp, level::Level, LogDepth, &'i str, &'i Map)> for LogUpdate<'i> {
	fn from((when, level, depth, msg, attrs): (&'i Timestamp, level::Level, LogDepth, &'i str, &'i Map)) -> Self {
		Self { when, level, depth, msg, attrs }
	}
}

impl<'i> LogUpdate<'i> {
	/// Returns the [`Timestamp`] for the [`LogUpdate`].
	#[inline]
	pub fn when(&'i self) -> &'i Timestamp {
		self.when
	}

	/// Returns the [`Level`][level::Level] for the [`LogUpdate`].
	#[inline]
	pub fn level(&'i self) -> &'i level::Level {
		&self.level
	}

	/// Returns the [`LogDepth`] for the [`LogUpdate`].
	#[inline]
	pub fn depth(&'i self) -> &'i LogDepth {
		&self.depth
	}

	/// Returns the log message for the [`LogUpdate`].
	#[inline]
	pub fn message(&'i self) -> &'i str {
		self.msg
	}

	/// Evaluates whether the [`LogUpdate`] has any attributes defined.
	#[inline]
	pub fn no_attributes(&self) -> bool {
		self.attrs.is_empty()
	}

	/// Returns the number of attributes defined for the [`LogUpdate`].
	#[inline]
	pub fn attributes_len(&self) -> usize {
		self.attrs.len()
	}

	/// Returns whether an attribute is present in the [`LogUpdate`].
	#[inline]
	pub fn attribute_has(&self, key: &str) -> bool {
		self.attrs.has(key)
	}

	// TODO: fix me!
	/// Returns an attribute [`MapValue`] and [`Metadata`] by key from the [`LogUpdate`].
	#[inline]
	pub fn attribute_get(&'i self, key: &'i str) -> Option<(MapValue<'i>, Metadata)> {
		self.attrs.get(key)
	}

	/// Returns an attribute {key, [`MapValue`]} iterator for all attributes in the [`LogUpdate`].
	#[inline]
	pub fn attribute_iter(&'i self) -> MapIter<'i> {
		self.attrs.iter()
	}

	/// Returns an attribute key iterator for all attributes in the [`LogUpdate`].
	#[inline]
	pub fn attribute_key_iter(&'i self) -> MapKeyIter<'i> {
		self.attrs.iter_key()
	}

	/// Returns an {attribute key, [`MapValue`], [`Metadata`]} iterator for all attributes in the [`LogUpdate`].
	#[inline]
	pub fn attribute_full_iter(&'i self) -> MapFullIter<'i> {
		self.attrs.iter_full()
	}

	/// Copies all [`LogUpdate`] attributes into a [`Map`] instance.
	#[inline]
	pub fn copy_attributes_into(&'i self, attrs: &'i mut Map) {
		attrs.copy_from(self.attrs);
	}

	// TODO: Test me!
	/// Converts a given [`MapValue`] to a string representation, expanding strings when possible.
	pub fn value_as_string(&'i self, val: &MapValue) -> String {
		let mut s = String::new();
		val.into_string(&mut s, self.attrs);

		s
	}
}

impl<'i> StringIndexContainer<'i> for LogUpdate<'i> {
	#[inline]
	fn str_by_idx(&'i self, idx: usize) -> &'i str {
		self.attrs.str_by_idx(idx)
	}
}
