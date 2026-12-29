//! [Journald](https://www.freedesktop.org/software/systemd/man/latest/systemd-journald.service.html) logging [sink][crate::sink] module.
//!
//! Log updates are serialized to [journal entries](https://systemd.io/JOURNAL_NATIVE_PROTOCOL/),
//! and sent to [systemd daemons](https://systemd.io/) via UNIX local sockets, with log attribute
//! values converted to systemd journal structured fields:
//!
//!   - [Scalar][crate::attributes::Value::Scalar]s are converted directly
//!     to field values.
//!   - [List][crate::attributes::Value::List]s are converted directly to
//!     repeated field values.
//!   - [Map][crate::attributes::Value::Map]s have no native representation
//!     in journal entries, so they get converted into a repeated field of
//!     `{key: value}` entries.
//!
//! Log attributes can optionally also be serialized as text, alongside the journal
//! message, via [`MessageFormat::WithAttributes`].
//!
//! Note that systemd journal entries don't normally display in `journalctl`
//! output, unless explicitly set to JSON.

use std::os::unix::net::UnixDatagram;

use crate::attributes::container::StringPoolContainer;
use crate::attributes::map::{MapScalar, MapValue};
use crate::constant::{DEFAULT_JOURNALD_SOCKET, NETWORK_TIMEOUT, PROCESS_ID};
use crate::log_update::LogUpdate;
use crate::sink::{Sink, SinkError, SinkResult};
use crate::write::{Encoding, MemWriter, Writer};

/// Defines how journald messages are formatted.
#[derive(Debug, PartialEq)]
pub enum MessageFormat {
	/// Raw log message, unmodified.
	Raw,
	/// Attributes are appended as text at the end of the log message; note that
	/// attributes will still also be expanded as journald fields.
	WithAttributes,
}

/// Configuration struct for an journald [sink][crate::sink].
#[derive(Debug)]
pub struct JournaldConfig<'e> {
	/// Name for this sink.
	pub name: &'e str,
	/// journald socket path (f.ex. `/run/systemd/journal/socket`).
	pub path: &'e str,
	/// Message formatting.
	pub message_format: MessageFormat,
}

impl<'i> Default for JournaldConfig<'i> {
	fn default() -> Self {
		Self {
			name: "default journald",
			path: DEFAULT_JOURNALD_SOCKET,
			message_format: MessageFormat::Raw,
		}
	}
}

/// A general journald [sink][crate::sink].
pub struct Journald {
	name: String,
	message_format: MessageFormat,
	// datagram is optional only for testing purposes
	datagram: Option<UnixDatagram>,
	process_id: u32,
	buf: MemWriter,
}

impl Journald {
	/// Initializes a null [`Journald`] [sink][crate::sink]. Intended for testing.
	pub fn black_hole(conf: JournaldConfig<'_>) -> Self {
		Self {
			name: String::from(conf.name),
			message_format: conf.message_format,
			datagram: None,
			process_id: *PROCESS_ID,
			buf: MemWriter::new(),
		}
	}

	/// Initializes a new [`Journald`] [sink][crate::sink], from a given [`JournaldConfig`].
	pub fn new(conf: JournaldConfig<'_>) -> Result<Self, SinkError> {
		let dg = match UnixDatagram::unbound() {
			Ok(dg) => dg,
			Err(e) => return Err(SinkError::from(format!("failed to initialize Unix datagram socket for journald: {e}"))),
		};
		match dg.connect(conf.path) {
			Ok(_) => (),
			Err(e) => return Err(SinkError::from(format!("failed to open journald socket for \"{path}\": {e}", path = conf.path))),
		};
		match dg.set_write_timeout(Some(NETWORK_TIMEOUT)) {
			Ok(_) => (),
			Err(e) => return Err(SinkError::from(format!("failed to set journald socket timeout: {e}"))),
		};

		let mut sink = Self::black_hole(conf);
		sink.datagram = Some(dg);

		Ok(sink)
	}

	/// Serializes a [`MapScalar`] as text into the write buffer.
	#[inline]
	fn write_scalar<'f, C: StringPoolContainer<'f>>(&mut self, container: &'f C, s: &MapScalar) {
		let out = &mut self.buf;
		match s {
			MapScalar::None => out.str("<none>"),
			MapScalar::Bool(b) => out.bool(b),
			MapScalar::StringIndex(start, end) => out.str_escaped_quoted(container.str_by_idx_refs(start, end), &Encoding::Utf8Escaped),
			MapScalar::StringStatic(s) => out.str_escaped_quoted(s, &Encoding::Utf8Escaped),
			MapScalar::Int(i) => out.dec_i64(i),
			MapScalar::LongInt(i) => out.hex_i128(i),
			MapScalar::Size(i) => out.hex_isize(i),
			MapScalar::Uint(u) => out.dec_u64(u),
			MapScalar::LongUint(u) => out.hex_u128(u),
			MapScalar::Usize(u) => out.hex_usize(u),
			MapScalar::Float(f) => out.dec_f64(f),
		}
	}

	/// Serializes a [`MapScalar`] as value for a key/value journald entry, into the write buffer.
	#[inline]
	fn write_kv_scalar<'f, C: StringPoolContainer<'f>>(&mut self, container: &'f C, s: &MapScalar) {
		let out = &mut self.buf;
		match s {
			MapScalar::None => out.u8(b'='),
			MapScalar::Bool(b) => {
				out.u8(b'=');
				out.bool(b);
			}
			MapScalar::StringIndex(start, end) => out.str_escaped(container.str_by_idx_refs(start, end), &Encoding::Utf8JournalDataValue),
			MapScalar::StringStatic(s) => out.str_escaped(s, &Encoding::Utf8JournalDataValue),
			MapScalar::Int(i) => {
				out.u8(b'=');
				out.dec_i64(i);
			}
			MapScalar::LongInt(i) => {
				out.u8(b'=');
				out.dec_i128(i);
			}
			MapScalar::Size(i) => {
				out.u8(b'=');
				out.dec_isize(i);
			}
			MapScalar::Uint(u) => {
				out.u8(b'=');
				out.dec_u64(u);
			}
			MapScalar::LongUint(u) => {
				out.u8(b'=');
				out.dec_u128(u);
			}
			MapScalar::Usize(u) => {
				out.u8(b'=');
				out.dec_usize(u);
			}
			MapScalar::Float(f) => {
				out.u8(b'=');
				out.dec_f64(f)
			}
		}
	}

	/// Serializes a [`MapValue`] as text into the write buffer.
	#[inline]
	fn write_value<'f, C: StringPoolContainer<'f>>(&mut self, container: &'f C, val: &MapValue) {
		match val {
			MapValue::Scalar(s) => self.write_scalar(container, s),
			MapValue::List(ss) => {
				self.buf.u8(b'[');
				for i in 0..ss.len() {
					if i != 0 {
						self.buf.str(", ");
					}
					self.write_scalar(container, &ss[i]);
				}
				self.buf.u8(b']');
			}
			MapValue::Map(mkeys, mvals) => {
				self.buf.u8(b'{');
				for i in 0..mkeys.len() {
					if i != 0 {
						self.buf.str(", ");
					}
					self.write_scalar(container, &mkeys[i]);
					self.buf.str(": ");
					self.write_scalar(container, &mvals[i]);
				}
				self.buf.u8(b'}');
			}
		}
	}

	/// Serializes a [`&str`]/[`MapValue`] pair as a key/value journald entry, into the write buffer.
	#[inline]
	fn write_kv<'f, C: StringPoolContainer<'f>>(&mut self, container: &'f C, key: &str, val: &MapValue) {
		match val {
			MapValue::Scalar(s) => {
				self.buf.str_escaped(key, &Encoding::Utf8Uppercase);
				self.write_kv_scalar(container, s);
				self.buf.newline();
			}
			// lists are represented as a repeated set of keys
			MapValue::List(ss) => {
				for s in *ss {
					self.buf.str_escaped(key, &Encoding::Utf8Uppercase);
					self.write_kv_scalar(container, s);
					self.buf.newline();
				}
			}
			// maps are represented as a repeated set of keys with "{key: value}" content
			MapValue::Map(mkeys, mvals) => {
				for i in 0..mkeys.len() {
					self.buf.str_escaped(key, &Encoding::Utf8Uppercase);
					self.buf.str("={");
					self.write_scalar(container, &mkeys[i]);
					self.buf.str(": ");
					self.write_scalar(container, &mvals[i]);
					self.buf.str("}\n");
				}
			}
		}
	}

	// Serializes all attributes as journald key/value entries into the write buffer.
	fn write_kv_attributes(&mut self, update: &LogUpdate) {
		for (key, val) in update.attribute_iter() {
			self.write_kv(update, key, &val);
		}
	}

	// Serializes all attributes as text into the write buffer.
	fn write_attributes(&mut self, update: &LogUpdate) {
		for (key, val) in update.attribute_iter() {
			self.buf.space();
			self.buf.str(key);
			self.buf.u8(b'=');
			self.write_value(update, &val);
		}
	}
}

impl Sink for Journald {
	fn name(&self) -> &str {
		self.name.as_str()
	}

	fn log<'f>(&mut self, update: &LogUpdate) -> SinkResult {
		self.buf.clear();

		// TODO: add _HOSTNAME?
		self.buf.str("_PID=");
		self.buf.dec_u64(&(self.process_id as u64));
		self.buf.newline();
		self.buf.str("_SOURCE_REALTIME_TIMESTAMP=");
		// TODO: Use self.buf.timestamp() once ntime supports microseconds.
		//self.buf.timestamp(update.when(), &ntime::Format::Timestamp(ntime::Precision::Microseconds));
		self.buf.dec_u128(&(update.when().as_nanos() / 1000));
		self.buf.newline();
		self.buf.str("PRIORITY=");
		self.buf.dec_u64(&(update.level().syslog_severity() as u64));
		self.buf.newline();
		self.buf.str("MESSAGE");
		self.buf.newline();

		// MESSAGEs must be RLEncoded, per https://systemd.io/JOURNAL_NATIVE_PROTOCOL/, as
		// we a) need to account for possible LFs in the message body, and b) don't know
		// the size of the serialized arguments, if these are appended to the log message.
		//
		// the message byte count is then spliced on the right position to comply with the
		// journald protocol.
		//
		let msg_start = self.buf.len();
		self.buf.str(update.message());
		if self.message_format == MessageFormat::WithAttributes {
			self.write_attributes(update);
		}

		// the final LF doesn't count against the message size
		let msg_len = self.buf.len() - msg_start;
		self.buf.newline();
		self.buf.insert_bytes(msg_start, (msg_len as u64).to_le_bytes().as_slice());

		self.write_kv_attributes(update);

		if let Some(dg) = &self.datagram {
			dg.send(self.buf.as_slice())?;
		}

		Ok(())
	}

	fn flush(&mut self) -> SinkResult {
		Ok(())
	}
}

/// Returns an initialized journald log [sink][crate::sink] with defaults.
pub fn default() -> Result<Journald, SinkError> {
	Journald::new(JournaldConfig::default())
}

/// Returns an initialized null-writing journald log [sink][crate::sink] with defaults.
pub fn black_hole() -> Journald {
	Journald::black_hole(JournaldConfig::default())
}

/* ----------------------- Tests ----------------------- */

#[cfg(test)]
mod tests {
	use super::*;

	use ntime::Timestamp;

	use crate::attributes::map::Map;
	use crate::attributes::{Scalar, Value};
	use crate::level::Level;

	#[test]
	fn output_format() {
		let want_raw = b"_PID=12345
_SOURCE_REALTIME_TIMESTAMP=1776016599123456
PRIORITY=4
MESSAGE\n\x1c\0\0\0\0\0\0\0test Journald message update
AN_INT=123
A_FLOAT=-456.789
SOME_STRING\n\x0d\0\0\0\0\0\0\0hi there! \xe2\x9d\xa4
A_LIST=349834934
A_LIST=true
NOTHING=
A_MAP={\"key #1\": false}
A_MAP={\"key #2\": \"weee \\u{1f494}\"}
"
		.as_slice();
		let want_with_attrs = b"_PID=12345
_SOURCE_REALTIME_TIMESTAMP=1776016599123456
PRIORITY=4
MESSAGE\n\xb6\0\0\0\0\0\0\0test Journald message update an_int=123 a_float=-456.789 some_string=\"hi there! \\u{2764}\" a_list=[0x14da0eb6, true] nothing=<none> a_map={\"key #1\": false, \"key #2\": \"weee \\u{1f494}\"}
AN_INT=123
A_FLOAT=-456.789
SOME_STRING\n\x0d\0\0\0\0\0\0\0hi there! \xe2\x9d\xa4
A_LIST=349834934
A_LIST=true
NOTHING=
A_MAP={\"key #1\": false}
A_MAP={\"key #2\": \"weee \\u{1f494}\"}
".as_slice();

		for tc in [(MessageFormat::Raw, want_raw), (MessageFormat::WithAttributes, want_with_attrs)] {
			let (message_format, want) = tc;

			let mut attrs = Map::new();
			attrs.insert("an_int", Value::from(123_i32));
			attrs.insert("a_float", Value::from(-456.789));
			attrs.insert("some_string", Value::from("hi there! ❤"));
			attrs.insert("a_list", Value::from(&[Scalar::from(349834934_usize), Scalar::from(true)]));
			attrs.insert("nothing", Value::from(None::<bool>));
			attrs.insert(
				"a_map",
				Value::from((&[Scalar::from("key #1"), Scalar::from("key #2")], &[Scalar::from(false), Scalar::from("weee 💔")])),
			);

			let when = Timestamp::try_from((2026, 4, 12, 17, 56, 39, 123, 456789)).expect("failed to initialize timestamp");
			let update = LogUpdate::from((&when, Level::Warning, 1, "test Journald message update", &attrs));

			let mut sink = Journald::black_hole(JournaldConfig {
				message_format,
				..JournaldConfig::default()
			});
			sink.process_id = 12345;

			assert!(sink.log(&update).is_ok());
			assert_eq!(sink.buf.as_slice(), want);
		}
	}
}
