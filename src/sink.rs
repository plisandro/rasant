//! Log sinks for use with Rasant [logger][crate::Logger] instances.
//!
//! This module defines the [`Sink`] trait for sinks, and
//! exports all available sink types.
//!
//! ## Third-Party Sinks
//!
//! Rasant supports third-party sink implementations; the only requirement
//! is for the [`Sink`] trait to be implemented on a [`Send`] + `'static` type.
//!
//! Constructors for sinks can either return `impl `[`Sink`] (infallible
//! initialization) or [`Result<impl Sink, SinkError>`] (fallible
//! initialization); both types will be accepted by [`add_sink()`][crate::Logger::add_sink()].
//!
//! Note that Rasant has limited support for in-sink panic handling, which
//! should not be relied upon; [`Sink`] implementations are expected to
//! propagate errors through [`SinkError`]s when applicable.

pub mod black_hole;
pub mod file;
pub mod io;
#[cfg(unix)]
pub mod journald;
pub mod log_file;
pub mod memory;
pub mod stderr;
pub mod stdout;
pub mod syslog;

use std::error::Error;
use std::fmt;
use std::io as std_io;

use crate::log_update;

#[deprecated(note = "use `rasant::LogUpdate` instead")]
/// Encapsulates a full log update.
pub type LogUpdate<'s> = crate::log_update::LogUpdate<'s>;
#[deprecated(note = "use `rasant::LogDepth` instead")]
/// [`Logger`][crate::logger::Logger] depth - i.e. how many parent instances it has.
pub type LogDepth = crate::log_update::LogDepth;

/// A wrapper for [`Error`]s associated with [`Sink`]s.
#[derive(Debug)]
pub struct SinkError {
	err: Box<dyn Error + Send + Sync + 'static>,
}

/// Represents either success ([`Ok`]) or failure ([`Err<SinkError>`]) for a [`Sink`] operation.
pub type SinkResult = Result<(), SinkError>;

impl Error for SinkError {
	fn source(&self) -> Option<&(dyn Error + 'static)> {
		self.err.source()
	}
}

impl SinkError {
	/// Wraps a generic [`Error`] with a [`SinkError`].
	pub fn new<E: Error + Send + Sync + 'static>(e: E) -> Self {
		Self { err: Box::new(e) }
	}

	/// Consumes the [`SinkError`], yielding its wrapped [`Error`].
	pub fn into_inner(self) -> Box<dyn Error + Send + Sync + 'static> {
		self.err
	}

	/// Returns a reference to the [`Error`] wrapped by the [`SinkError`].
	pub fn downcast_ref<E: Error + 'static>(&self) -> Option<&E> {
		self.err.downcast_ref()
	}
}

impl fmt::Display for SinkError {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "{}", self.err)
	}
}

impl From<std_io::Error> for SinkError {
	fn from(e: std_io::Error) -> Self {
		Self::new(e)
	}
}

impl From<&str> for SinkError {
	fn from(s: &str) -> Self {
		Self { err: s.into() }
	}
}

impl From<String> for SinkError {
	fn from(s: String) -> Self {
		Self { err: s.into() }
	}
}

/// Defines a log sink usable by [Logger][`crate::logger::Logger`]s.
pub trait Sink {
	/// Returns a [`&str`] name for the sink.
	fn name(&self) -> &str;
	/// Write a [`LogUpdate`][log_update::LogUpdate] to this sink, with associated attributes.
	fn log(&mut self, update: &log_update::LogUpdate) -> SinkResult;
	/// Flushes any pending writes for the sink.
	fn flush(&mut self) -> SinkResult;
}
