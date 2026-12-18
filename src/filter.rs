//! Log filters for Rasant [logger][crate::logger::Logger] instances.
//!
//! This module defines the [`Filter`] traits for filter, and
//! exports all available filter types.
//!
//! ## Third-Party Filters
//!
//! Rasant supports third-party filter implementations; the only requirement
//! is for the [`Filter`] trait to be implemented on a [`Send`] + `'static` type.
//!
//! Constructors for filters can either return `impl `[`Filter`] (infallible
//! initialization) or [`Result<impl Filter, FilterError>`] (fallible
//! initialization); both types will be accepted by [`add_filter()`][crate::Logger::add_filter()].
//!
//! Note that Rasant has limited support for in-filter panic handling, which
//! should not be relied upon; [`Filter`] implementations are expected to
//! propagate errors through [`FilterError`]s when applicable.

pub mod level;
pub mod matches;
pub mod sample;

use std::error::Error;
use std::fmt;
use std::io as std_io;

use crate::log_update::LogUpdate;

/// A wrapper for [`Error`]s associated with [`Filter`]s.
#[derive(Debug)]
pub struct FilterError {
	err: Box<dyn Error + Send + Sync + 'static>,
}

/// Represents either success ([`Ok<bool>`]) or failure ([`Err<FilterError>`]) for a [`Filter`] operation.
pub type FilterResult = Result<bool, FilterError>;

impl Error for FilterError {
	fn source(&self) -> Option<&(dyn Error + 'static)> {
		self.err.source()
	}
}

impl FilterError {
	/// Wraps a generic [`Error`] with a [`FilterError`].
	pub fn new<E: Error + Send + Sync + 'static>(e: E) -> Self {
		Self { err: Box::new(e) }
	}

	/// Consumes the [`FilterError`], yielding its wrapped [`Error`].
	pub fn into_inner(self) -> Box<dyn Error + Send + Sync + 'static> {
		self.err
	}

	/// Returns a reference to the [`Error`] wrapped by the [`FilterError`].
	pub fn downcast_ref<E: Error + 'static>(&self) -> Option<&E> {
		self.err.downcast_ref()
	}
}

impl fmt::Display for FilterError {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "{}", self.err)
	}
}

impl From<std_io::Error> for FilterError {
	fn from(e: std_io::Error) -> Self {
		Self::new(e)
	}
}

impl From<&str> for FilterError {
	fn from(s: &str) -> Self {
		Self { err: s.into() }
	}
}

impl From<String> for FilterError {
	fn from(s: String) -> Self {
		Self { err: s.into() }
	}
}

/// Defines a log filter usable by [Logger][`crate::logger::Logger`]s.
pub trait Filter {
	/// Returns a [`&str`] name for the filter.
	fn name(&self) -> &str;
	/// Verifies whether a [`LogUpdate`] with attributes should be logged.
	fn pass(&mut self, update: &LogUpdate) -> FilterResult;

	/// Verifies whether a [`LogUpdate`] with attributes should be skipped.
	#[inline]
	fn skip(&mut self, update: &LogUpdate) -> FilterResult {
		self.pass(update).map(|b| !b)
	}
}
