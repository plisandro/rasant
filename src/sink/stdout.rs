//! A [stdout](https://en.wikipedia.org/wiki/Standard_streams) [sink][`crate::sink`] module.
use std::io;

use crate::format;
use crate::sink::SinkError;
use crate::sink::io::{IO, IOConfig};

/// Configuration struct for an `stdout` [sink][`crate::sink`].
pub struct StdoutConfig {
	/// Name for this sink.
	pub name: String,
	/// Output formatting configuration.
	pub formatter_cfg: format::FormatterConfig,
	/// Whether writes to `stdout` are buffered or not.
	pub buffered: bool,
	/// Whether to flush immediately after every `stdout` write.
	pub flush_on_write: bool,
}

impl Default for StdoutConfig {
	fn default() -> Self {
		Self {
			name: String::from("STDOUT"),
			formatter_cfg: format::FormatterConfig {
				format: format::OutputFormat::ColorCompact,
				..format::FormatterConfig::default()
			},
			buffered: true,
			flush_on_write: false,
		}
	}
}

/// Initializes a `stdout` [sink][`crate::sink`] from a [`StdoutConfig`].
pub fn new(conf: StdoutConfig) -> Result<IO, SinkError> {
	IO::new(IOConfig {
		name: conf.name,
		formatter_cfg: conf.formatter_cfg,
		buffered: conf.buffered,
		flush_on_write: conf.flush_on_write,
		delimiter_after_write: true,
		out: Some(io::stdout()),
		..IOConfig::default()
	})
}

/// Returns an initialized `IO` [sink][`crate::sink`] for `stdout`, with default values.
pub fn default() -> Result<IO, SinkError> {
	new(StdoutConfig::default())
}
