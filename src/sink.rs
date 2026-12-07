//! Log sinks for use with Rasant [logger][crate::Logger] instances.
//!
//! This module defines the [`Sink`] trait for sinks, and
//! exports all available sink types.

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

use crate::log_update;
use std::io as std_io;

#[deprecated(note = "use `rasant::LogUpdate` instead")]
/// Encapsulates a full log update.
pub type LogUpdate<'s> = crate::log_update::LogUpdate<'s>;
#[deprecated(note = "use `rasant::LogDepth` instead")]
/// [`Logger`][crate::logger::Logger] depth - i.e. how many parent instances it has.
pub type LogDepth = crate::log_update::LogDepth;

/// Defines a log sink usable by [Logger][`crate::logger::Logger`]s.
pub trait Sink {
	/// Returns a [`&str`] name for the sink.
	fn name(&self) -> &str;
	/// Write a [`LogUpdate`][log_update::LogUpdate] to this sink, with associated attributes.
	fn log(&mut self, update: &log_update::LogUpdate) -> std_io::Result<()>;
	/// Flushes any pending writes for the sink.
	fn flush(&mut self) -> std_io::Result<()>;
}
