//! Memory buffer logging [sink][crate::sink] module.
//!
//! Buffer sinks are useful mostly for testing and, as a result, their focus is
//! not performance, but usability.
//!
//! This sink writes all log updates into a [`Vec<u8>`], and supports mocking a
//! number of attributes which can cause non-deterministic test results:
//!
//!   - If `mock_time` is `true`, time is pinned to a fixed start value, and
//!     increases monolithically with every log write.
//!   - If `mock_details` is `true`, detail attribute `caller_filename` is
//!     pinned to a fixed value, while `caller_line` increases monolithically
//!     with every detail log write.
//!
//! Output is encapsulated in [`MemoryOutput`] instances, which supports casting
//! to common types such as [`String`].
//!
//! Unless you're writing tests, you _really_ want to use another
//! [sink][crate::sink] type :)

use ntime;
use std::sync::{Arc, Mutex};

use crate::attributes;
use crate::constant::{ATTRIBUTE_KEY_DETAIL_FILENAME, ATTRIBUTE_KEY_DETAIL_LINE};
use crate::format;
use crate::log_update::LogUpdate;
use crate::sink::{Sink, SinkResult};
use crate::write::{MemWriter, Writer};

/// Configuration struct for an [`Memory`] [sink][crate::sink].
pub struct MemoryConfig {
	/// A type string, used to define the sink's name.
	pub type_str: String,
	/// Output formatting configuration.
	pub formatter_cfg: format::FormatterConfig,
	/// Whether to mock log update times.
	pub mock_time: bool,
	/// Whether to mock detail attributes, if present.
	pub mock_details: bool,
}

/// Container for [`Memory`] [sink][crate::sink] output, intended to inspect
/// sink contents within tests et al.
pub struct MemoryOutput {
	/// [`std::sync::Arc`]ed and [`std::sync::Mutex`]ed [`MemWriter`] output buffer.
	buf: Arc<Mutex<MemWriter>>,
}

impl MemoryOutput {
	fn new(out: &Arc<Mutex<MemWriter>>) -> Self {
		Self { buf: out.clone() }
	}

	/// Returns the buffer contents as a [`Vec<u8>`].
	pub fn as_bytes(&self) -> Vec<u8> {
		self.buf.lock().unwrap().clone().into_vec()
	}

	/// Returns the buffer contents as a [`String`].
	pub fn as_string(&self) -> String {
		String::from_utf8(self.as_bytes()).expect("invalid UTF-8 contents for Memory sink")
	}
}

impl Default for MemoryConfig {
	fn default() -> Self {
		Self {
			type_str: "default".into(),
			formatter_cfg: format::FormatterConfig {
				time_format: ntime::Format::DateTime(ntime::Timezone::Utc, ntime::Precision::Milliseconds),
				delimiter: vec![b'\n'],
				..format::FormatterConfig::default()
			},
			mock_time: false,
			mock_details: false,
		}
	}
}

/// Byte buffer logging [sink][crate::sink] definition.
pub struct Memory {
	name: String,
	formatter: format::Formatter,
	buf: Arc<Mutex<MemWriter>>,
	frozen_now: Option<ntime::Timestamp>,
	frozen_now_tick: Option<ntime::Duration>,
	frozen_detail_filename: Option<&'static str>,
	frozen_detail_line: Option<u64>,
	mock_attributes: attributes::Map,
}

impl Memory {
	/// Initializes an in-[`Memory`] byte buffer [sink][crate::sink] from a [`MemoryConfig`].
	pub fn new(conf: MemoryConfig) -> Self {
		let formatter = format::Formatter::new(conf.formatter_cfg);

		Self {
			name: format!("{} log sink", conf.type_str),
			formatter,
			buf: Arc::new(Mutex::new(MemWriter::new())),
			frozen_now: if conf.mock_time {
				// 2026-03-04 15:10:15 GMT
				Some(ntime::Timestamp::from_secs(1772637015))
			} else {
				None
			},
			frozen_now_tick: if conf.mock_time { Some(ntime::Duration::from_millis(1234)) } else { None },
			frozen_detail_filename: if conf.mock_details { Some("src/some_file.rs") } else { None },
			frozen_detail_line: if conf.mock_details { Some(567) } else { None },
			mock_attributes: attributes::Map::new(),
		}
	}

	/// Returns a [`MemoryOutput`] with contents for the sink.
	pub fn output(&self) -> MemoryOutput {
		MemoryOutput::new(&self.buf)
	}

	/// Clears the underlying [`&[u8]`] buffer for this sink.
	pub fn clear(&mut self) {
		(*self.buf.lock().unwrap()).clear();
	}

	#[inline]
	fn has_mocks(&self) -> bool {
		self.frozen_now.is_some() || self.frozen_detail_filename.is_some() || self.frozen_detail_line.is_some()
	}
}

impl Sink for Memory {
	fn name(&self) -> &str {
		self.name.as_str()
	}

	fn log(&mut self, update: &LogUpdate) -> SinkResult {
		let mut buf = self.buf.lock().unwrap();

		if buf.len() != 0 {
			buf.bytes(self.formatter.delimiter());
		}

		if self.has_mocks() {
			// apply mocks
			update.copy_attributes_into(&mut self.mock_attributes);

			let when = match &mut self.frozen_now {
				Some(t) => *t,
				None => *update.when(),
			};

			if let Some(filename) = self.frozen_detail_filename {
				// mock detail filename
				if self.mock_attributes.has(ATTRIBUTE_KEY_DETAIL_FILENAME) {
					self.mock_attributes.insert(ATTRIBUTE_KEY_DETAIL_FILENAME, attributes::Value::from(filename));
				};
			}
			if let Some(line) = self.frozen_detail_line {
				// mock detail file line
				if self.mock_attributes.has(ATTRIBUTE_KEY_DETAIL_LINE) {
					self.mock_attributes.insert(ATTRIBUTE_KEY_DETAIL_LINE, attributes::Value::from(line));
					self.frozen_detail_line = Some(line + 10);
				};
			}

			self.formatter
				.write(&mut *buf, &LogUpdate::from((&when, *update.level(), *update.depth(), update.message(), &self.mock_attributes)));
		} else {
			self.formatter.write(&mut *buf, update);
		};

		if let Some(now) = &mut (self.frozen_now) {
			if let Some(tick) = self.frozen_now_tick {
				*now += tick;
			}
		}

		Ok(())
	}

	fn flush(&mut self) -> SinkResult {
		Ok(())
	}
}

/// Returns an initialized memory buffer [sink][`crate::sink`], with default values.
pub fn default() -> Memory {
	Memory::new(MemoryConfig::default())
}
