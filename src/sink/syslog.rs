//! Syslog logging [sink][crate::sink] module.
//!
//! Provides syslog [RFC 5424](<https://datatracker.ietf.org/doc/html/rfc5424>) and
//! [RFC 3164](<https://datatracker.ietf.org/doc/html/rfc3164>) sinks over multiple
//! socket types:
//!
//!   - Unix datagram: [`SyslogSocket::Local`] and [`SyslogSocket::LocalPath`]. Only
//!     available for *NIX builds.
//!   - UDP, implementing [RFC 5426](https://datatracker.ietf.org/doc/html/rfc5426):
//!     [`SyslogSocket::Udp`].
//!   - TCP, implementing [RFC 6587](https://datatracker.ietf.org/doc/html/rfc6587)
//!     and supporting two modes: framed ([`SyslogSocket::Tcp`]) and "non-transparent
//!     framing" ([`SyslogSocket::TcpTransparent`]). Framed TCP should be favored
//!     whenever possible.
//!
//! Multiple syslog formats are supported:
//!
//!   - [`SyslogFormat::Rfc3164`] implements the older, but widely supported,
//!     [RFC 3164](<https://datatracker.ietf.org/doc/html/rfc3164>) BSD standard,
//!     pretty much guaranteed to work with all existing syslog server implementations.
//!     It has a number of limitations though...
//!
//!       - Rasant log attributes are rendered as part of the syslog message.
//!       - Log timestamp precision is seconds.
//!       - Can't properly handle newlines (ASCII LF) in log messages.
//!
//!     ...so [`SyslogFormat::Rfc5424`] should be favored whenever possible.
//!   - [`SyslogFormat::Rfc5424`] implements the 2009
//!     [RFC 5424](<https://datatracker.ietf.org/doc/html/rfc5424>) standard, with
//!     proper Unicode support, parameterized logging, and nanosecond precision. Most
//!     modern syslog servers (f.ex. [syslog-ng](https://www.syslog-ng.com/products/open-source-log-management/))
//!     support it out of the box.
//!
//!     Rasant log attributes are translated to syslog parameters with a
//!     SD-ID `rasant@<attribute_index_number>`:
//!
//!       - [`Scalar`][crate::attributes::Value::Scalar]s are encoded as
//!         string values, regardless of type.
//!       - [`List`][crate::attributes::Value::List]s have no native syslog
//!         representation, and encode as a single string: `["val_1", "val_2", ... ]`.
//!       - [`Map`][crate::attributes::Value::Map]s have no native syslog
//!         representation, and encode as a single string: `{"key_1": "val_1", "key_2": "val_2", ... }`.
//!   - [`SyslogFormat::Rfc5424Full`] is identical to [`SyslogFormat::Rfc5424`], but log
//!     attributes are also serialized as text and appended to the log message.

use std::io;
use std::net::{Shutdown, SocketAddr, TcpStream, UdpSocket};
#[cfg(unix)]
use std::os::unix::net::UnixDatagram;

use ntime;

use crate::attributes::container::StringPoolContainer;
use crate::attributes::map::{MapScalar, MapValue};
#[cfg(unix)]
use crate::constant::DEFAULT_LOCAL_SYSLOG_SOCKETS;
use crate::constant::{HOSTNAME, NETWORK_TIMEOUT, PROCESS_ID, PROCESS_NAME};
use crate::log_update::LogUpdate;
use crate::sink::{Sink, SinkError, SinkResult};
use crate::write::{Encoding, IoWriter, MemWriter, Writer};

/// Supported syslog formats.
#[derive(Debug, PartialEq, Clone)]
pub enum SyslogFormat {
	/// [RFC 5424](https://datatracker.ietf.org/doc/html/rfc5424).
	Rfc5424,
	/// [RFC 5424](https://datatracker.ietf.org/doc/html/rfc5424), with
	/// attributes rendered as part of the main message in addition to
	/// `STRUCTURED-DATA`.
	Rfc5424Full,
	/// [RFC 3164](https://datatracker.ietf.org/doc/html/rfc3164). This standard
	/// was obsoleted in 2009, and [`RFC 5424`][`SyslogFormat::Rfc5424`] should
	/// be favored when possible.
	Rfc3164,
}

impl SyslogFormat {
	/// [RFC 5424](https://datatracker.ietf.org/doc/html/rfc5424).
	#[deprecated(since = "1.4.0", note = "use SyslogFormat::Rfc5424 instead")]
	pub const RFC5424: Self = Self::Rfc5424;
	/// [RFC 5424](https://datatracker.ietf.org/doc/html/rfc5424), with
	/// attributes rendered as part of the main message in addition to
	/// `STRUCTURED-DATA`.
	#[deprecated(since = "1.4.0", note = "use SyslogFormat::Rfc5424Full instead")]
	#[allow(non_upper_case_globals)]
	pub const RFC5424Full: Self = Self::Rfc5424Full;
	/// [RFC 3164](https://datatracker.ietf.org/doc/html/rfc3164). This standard
	/// was obsoleted in 2009, and [`RFC 5424`][`SyslogFormat::Rfc5424`] should
	/// be favored when possible.
	#[deprecated(since = "1.4.0", note = "use SyslogFormat::Rfc3164 instead")]
	pub const RFC3164: Self = Self::Rfc3164;
}

/// Supported connection types for [`Syslog`] [sink][crate::sink]s.
#[derive(Debug, Clone)]
pub enum SyslogSocket<'e> {
	/// A local syslog socket, on standard *NIX paths.
	#[cfg(unix)]
	Local,
	/// A local syslog socket for a given path.
	#[cfg(unix)]
	LocalPath(&'e str),
	/// Syslog connection over TCP with octet-counting framing
	/// ([RFC 6587](https://datatracker.ietf.org/doc/html/rfc6587) for a given address.
	Tcp(&'e str),
	/// Syslog connection over TCP with transparent (i.e no) framing, for a given address. This is
	/// supported in [RFC 6587](https://datatracker.ietf.org/doc/html/rfc6587), but can cause issues
	/// with ASCII line feeds on log messages.
	TcpTransparent(&'e str),
	/// Syslog connection over UDP for a given address.
	Udp(&'e str),
	/// Dummy syslog connection, for testing.
	BlackHole(),
}

/// Configuration struct for an [`Syslog`] [sink][crate::sink].
#[derive(Debug)]
pub struct SyslogConfig<'e> {
	/// Name for this sink.
	pub name: String,
	/// Syslog server connection details.
	pub server: SyslogSocket<'e>,
	/// Syslog protocol format,
	pub format: SyslogFormat,
	/// Syslog facility code:
	pub facility: u8,
}

impl<'i> Default for SyslogConfig<'i> {
	fn default() -> Self {
		Self {
			name: String::from("default Syslog"),
			server: SyslogSocket::Tcp(""),
			format: SyslogFormat::Rfc5424Full,
			facility: 1, // user-level messages
		}
	}
}

impl<'i> SyslogConfig<'i> {
	#[cfg(unix)]
	/// Returns an default [`SyslogConfig`] for local syslog servers over *NIX sockets.
	pub fn default_local() -> Self {
		Self {
			name: String::from("default local Syslog"),
			server: SyslogSocket::Local,
			// most local syslogs (notably, journald) expect the older RFC 3146 format :(
			format: SyslogFormat::Rfc3164,
			..Self::default()
		}
	}

	/// Returns a default [`SyslogConfig`] for syslog over UDP.
	pub fn default_udp() -> Self {
		Self {
			name: String::from("default UDP Syslog"),
			server: SyslogSocket::Udp("127.0.0.1:541"),
			..SyslogConfig::default()
		}
	}

	/// Returns a default [`SyslogConfig`] for syslog over TCP.
	/// Most syslog servers require RFC 6587 octet framing by default.
	pub fn default_tcp() -> Self {
		Self {
			name: String::from("default TCP Syslog"),
			server: SyslogSocket::Tcp("127.0.0.1:601"),
			..SyslogConfig::default()
		}
	}

	/// Returns a default no-op [`SyslogConfig`].
	pub fn default_black_hole() -> Self {
		Self {
			name: String::from("default TCP Syslog"),
			server: SyslogSocket::BlackHole(),
			..SyslogConfig::default()
		}
	}
}

// Syslog writer implementation for different connection types.
enum SyslogWriter {
	#[cfg(unix)]
	Datagram(UnixDatagram),
	Udp(UdpSocket, SocketAddr),
	TcpTransparent(IoWriter),
	TcpFramed(IoWriter),
	BlackHole(),
}

impl SyslogWriter {
	pub fn write(&mut self, buf: &MemWriter) -> io::Result<()> {
		match self {
			#[cfg(unix)]
			SyslogWriter::Datagram(d) => d.send(buf.as_slice()).map(|_| ()),
			SyslogWriter::Udp(us, addr) => us.send_to(buf.as_slice(), *addr).map(|_| ()),
			SyslogWriter::TcpTransparent(ts) => {
				ts.bytes(buf.as_slice());
				ts.newline();
				ts.status()
			}
			SyslogWriter::TcpFramed(ts) => {
				ts.dec_usize(&buf.len());
				ts.space();
				ts.bytes(buf.as_slice());
				ts.status()
			}
			SyslogWriter::BlackHole() => Ok(()),
		}
	}

	pub fn flush(&mut self) -> io::Result<()> {
		match self {
			#[cfg(unix)]
			SyslogWriter::Datagram(_) => Ok(()),
			SyslogWriter::Udp(_, _) => Ok(()),
			SyslogWriter::TcpTransparent(ts) => ts.flush(),
			SyslogWriter::TcpFramed(ts) => ts.flush(),
			SyslogWriter::BlackHole() => Ok(()),
		}
	}
}

/// A general syslog log [sink][crate::sink].
pub struct Syslog {
	name: String,
	hostname: String,
	process_name: String,
	process_id: u32,
	facility_mask: u16,
	writer: SyslogWriter,
	format: SyslogFormat,
	buf: MemWriter,
}

impl Syslog {
	/// Initializes a new [`Syslog`] log [sink][crate::sink], from a given [`SyslogConfig`].
	pub fn new(conf: SyslogConfig<'_>) -> Result<Self, SinkError> {
		let hostname = HOSTNAME.clone();
		let process_name = PROCESS_NAME.to_string();
		let process_id = *PROCESS_ID;
		let facility_mask = (conf.facility as u16) << 3;
		let buf = MemWriter::new();

		match conf.server {
			#[cfg(unix)]
			SyslogSocket::Local => {
				let mut errs = String::new();
				let dg = match UnixDatagram::unbound() {
					Ok(dg) => dg,
					Err(e) => return Err(SinkError::from(format!("failed to initialize Unix datagram socket for syslog: {e}"))),
				};
				for path in DEFAULT_LOCAL_SYSLOG_SOCKETS {
					match dg.connect(path) {
						Ok(_) => break,
						Err(e) => errs.push_str(format!("\"{path}\": {e}").as_str()),
					};
				}
				if let Err(e) = dg.local_addr() {
					return Err(SinkError::from(format!("failed to open a local Syslog socket: {e}, {errs}")));
				}

				Ok(Self {
					name: conf.name,
					hostname,
					process_name,
					process_id,
					facility_mask,
					writer: SyslogWriter::Datagram(dg),
					format: conf.format,
					buf,
				})
			}
			#[cfg(unix)]
			SyslogSocket::LocalPath(path) => {
				let dg = match UnixDatagram::unbound() {
					Ok(dg) => dg,
					Err(e) => return Err(SinkError::from(format!("failed to initialize Unix datagram socket for syslog: {e}"))),
				};
				if let Err(e) = dg.connect(path) {
					return Err(SinkError::from(format!("failed to open local Syslog socket \"{path}\": {e}")));
				}

				Ok(Self {
					name: conf.name,
					hostname,
					process_name,
					process_id,
					facility_mask,
					writer: SyslogWriter::Datagram(dg),
					format: conf.format,
					buf,
				})
			}
			SyslogSocket::Udp(addr) => {
				let addr: SocketAddr = match addr.parse() {
					Ok(a) => a,
					Err(e) => return Err(SinkError::from(format!("invalid UDP address \"{addr}\": {e}"))),
				};
				let sock = match UdpSocket::bind("127.0.0.1:0") {
					Ok(s) => s,
					Err(e) => return Err(SinkError::from(format!("failed to open Syslog UDP socket to \"{addr}\": {e}"))),
				};
				if let Err(e) = sock.set_write_timeout(Some(NETWORK_TIMEOUT)) {
					return Err(SinkError::from(format!("failed to set Syslog UDP socket timeout: {e}")));
				}

				Ok(Self {
					name: conf.name,
					hostname,
					process_name,
					process_id,
					facility_mask,
					writer: SyslogWriter::Udp(sock, addr),
					format: conf.format,
					buf,
				})
			}
			SyslogSocket::Tcp(addr) => {
				let addr: SocketAddr = match addr.parse() {
					Ok(a) => a,
					Err(e) => return Err(SinkError::from(format!("invalid TCP address \"{addr}\": {e}"))),
				};
				let stream = match TcpStream::connect(addr) {
					Ok(s) => s,
					Err(e) => return Err(SinkError::from(format!("failed to open framed Syslog TCP socket to \"{addr}\": {e}"))),
				};
				if let Err(e) = stream.shutdown(Shutdown::Read) {
					return Err(SinkError::from(format!("failed to set framed Syslog TCP socket as write-only: {e}")));
				}
				if let Err(e) = stream.set_write_timeout(Some(NETWORK_TIMEOUT)) {
					return Err(SinkError::from(format!("failed to set framed Syslog TCP socket timeout: {e}")));
				}

				Ok(Self {
					name: conf.name,
					hostname,
					process_name,
					process_id,
					facility_mask,
					writer: SyslogWriter::TcpFramed(IoWriter::new(stream)),
					format: conf.format,
					buf,
				})
			}
			SyslogSocket::TcpTransparent(addr) => {
				let addr: SocketAddr = match addr.parse() {
					Ok(a) => a,
					Err(e) => return Err(SinkError::from(format!("invalid TCP address \"{addr}\": {e}"))),
				};
				let stream = match TcpStream::connect(addr) {
					Ok(s) => s,
					Err(e) => return Err(SinkError::from(format!("failed to open Syslog TCP socket to \"{addr}\": {e}"))),
				};
				if let Err(e) = stream.shutdown(Shutdown::Read) {
					return Err(SinkError::from(format!("failed to set Syslog TCP socket as write-only: {e}")));
				}
				if let Err(e) = stream.set_write_timeout(Some(NETWORK_TIMEOUT)) {
					return Err(SinkError::from(format!("failed to set Syslog TCP socket timeout: {e}")));
				}

				Ok(Self {
					name: conf.name,
					hostname,
					process_name,
					process_id,
					facility_mask,
					writer: SyslogWriter::TcpTransparent(IoWriter::new(stream)),
					format: conf.format,
					buf,
				})
			}
			SyslogSocket::BlackHole() => Ok(Self {
				name: conf.name,
				hostname,
				process_name,
				process_id,
				facility_mask,
				writer: SyslogWriter::BlackHole(),
				format: conf.format,
				buf,
			}),
		}
	}

	/// Serializes a [`MapScalar`] as text into the output buffer.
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
			MapScalar::Size(s) => out.hex_isize(s),
			MapScalar::Uint(u) => out.dec_u64(u),
			MapScalar::LongUint(u) => out.hex_u128(u),
			MapScalar::Usize(u) => out.hex_usize(u),
			MapScalar::Float(f) => out.dec_f64(f),
		}
	}

	/// Serializes a [`MapValue`] as text into the output buffer.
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
				self.buf.str("{");
				for i in 0..mkeys.len() {
					if i != 0 {
						self.buf.str(", ");
					}
					self.write_scalar(container, &mkeys[i]);
					self.buf.str(": ");
					self.write_scalar(container, &mvals[i]);
				}
				self.buf.str("}");
			}
		}
	}

	/// Serializes a [`MapScalar`] as text into the output buffer for RFC 5424 messages.
	#[inline]
	fn write_scalar_5424<'f, C: StringPoolContainer<'f>>(&mut self, container: &'f C, s: &MapScalar) {
		let out = &mut self.buf;
		match s {
			// None's are serialized as empty strings.
			MapScalar::None => (),
			MapScalar::Bool(b) => out.bool(b),
			MapScalar::StringIndex(start, end) => out.str_escaped(container.str_by_idx_refs(start, end), &Encoding::Utf8Rfc5424ParamValue),
			MapScalar::StringStatic(s) => out.str_escaped(s, &Encoding::Utf8Rfc5424ParamValue),
			MapScalar::Int(i) => out.dec_i64(i),
			MapScalar::LongInt(i) => out.dec_i128(i),
			MapScalar::Size(s) => out.dec_isize(s),
			MapScalar::Uint(u) => out.dec_u64(u),
			MapScalar::LongUint(u) => out.dec_u128(u),
			MapScalar::Usize(u) => out.dec_usize(u),
			MapScalar::Float(f) => out.dec_f64(f),
		}
	}

	/// Serializes a [`MapValue`] as text into the output buffer for RFC 5424 messages.
	#[inline]
	fn write_value_5424<'f, C: StringPoolContainer<'f>>(&mut self, container: &'f C, v: &MapValue) {
		match v {
			MapValue::Scalar(s) => {
				// scalars are always encoded as strings: "scalar_value"
				self.buf.double_quote();
				self.write_scalar_5424(container, s);
				self.buf.double_quote();
			}
			MapValue::List(ss) => {
				// lists are encoded as a single string: "[\"val_1\", \"val_2\", ... ]".
				// note the escaping on the final bracket!
				self.buf.str("\"[");
				for i in 0..ss.len() {
					if i != 0 {
						self.buf.str(", ");
					}
					self.buf.str("\\\"");
					self.write_scalar_5424(container, &ss[i]);
					self.buf.str("\\\"");
				}
				self.buf.str("\\]\"");
			}
			MapValue::Map(mkeys, mvals) => {
				// maps are encoded as a single string: "{\"key_1\": \"val_1\", ... }"
				self.buf.str("\"{");
				for i in 0..mkeys.len() {
					if i != 0 {
						self.buf.str(", ");
					}
					self.buf.str("\\\"");
					self.write_scalar_5424(container, &mkeys[i]);
					self.buf.str("\\\": \\\"");
					self.write_scalar_5424(container, &mvals[i]);
					self.buf.str("\\\"");
				}
				self.buf.str("}\"");
			}
		}
	}

	// Serializes all attributes into the output buffer for RFC 5424 messages.
	#[inline]
	fn write_attributes_5424(&mut self, update: &LogUpdate) {
		if update.no_attributes() {
			self.buf.u8(b'-');
			return;
		}

		// "[rasant@0 error=\"timeout reading from socket\" items=1120213 done=3493 extra=\"\\[1, 2, 3, 4, 5\\]\" more_extra=\"{{\\\"lala\\\": 1, \\\"lele\\\": 2}}\"]"
		for (i, (key, val)) in update.attribute_iter().enumerate() {
			self.buf.str("[rasant@");
			self.buf.dec_usize(&i);
			self.buf.space();
			self.buf.str(key);
			self.buf.u8(b'=');
			self.write_value_5424(update, &val);
			self.buf.u8(b']');
		}
	}

	// Serializes all attributes as text into the output buffer.
	// These are rendered in plaintext, as part of the message, as older syslog versions
	// don't support for structured data.
	#[inline]
	fn write_attributes_text(&mut self, update: &LogUpdate) {
		// TODO: handle escaping?
		for (key, val) in update.attribute_iter() {
			self.buf.space();
			self.buf.str(key);
			self.buf.u8(b'=');
			self.write_value(update, &val);
		}
	}
}

impl Sink for Syslog {
	fn name(&self) -> &str {
		self.name.as_str()
	}

	fn log(&mut self, update: &LogUpdate) -> SinkResult {
		self.buf.clear();

		match self.format {
			SyslogFormat::Rfc5424 | SyslogFormat::Rfc5424Full => {
				self.buf.u8(b'<');
				self.buf.dec_u64(&((self.facility_mask + update.level().syslog_severity()) as u64));
				self.buf.str(">1 ");

				self.buf.timestamp(update.when(), &ntime::Format::Rfc3339(ntime::Timezone::Utc, ntime::Precision::Nanoseconds));

				self.buf.space();
				self.buf.string(&self.hostname);
				self.buf.space();
				self.buf.string(&self.process_name);
				self.buf.space();
				self.buf.dec_u64(&(self.process_id as u64));
				self.buf.str(" - ");

				self.write_attributes_5424(update);
				self.buf.space();

				self.buf.str_escaped(update.message(), &Encoding::Utf8Bom);
				if self.format == SyslogFormat::Rfc5424Full {
					self.write_attributes_text(update);
				}
			}
			SyslogFormat::Rfc3164 => {
				self.buf.u8(b'<');
				self.buf.dec_u64(&((self.facility_mask + update.level().syslog_severity()) as u64));
				self.buf.u8(b'>');

				self.buf.timestamp(update.when(), &ntime::Format::Rfc3164(ntime::Timezone::Local));

				self.buf.space();
				self.buf.string(&self.process_name);
				self.buf.u8(b'[');
				self.buf.dec_u64(&(self.process_id as u64));
				self.buf.str("]: ");
				self.buf.str(update.message());

				self.write_attributes_text(update);
			}
		}

		self.writer.write(&self.buf)?;
		Ok(())
	}

	fn flush(&mut self) -> SinkResult {
		self.writer.flush()?;
		Ok(())
	}
}

impl Drop for Syslog {
	fn drop(&mut self) {
		if let Err(e) = self.writer.flush() {
			panic!("failed to flush sink {name} on drop(): {e}", name = self.name);
		}
	}
}

#[cfg(unix)]
/// Returns an initialized [`Syslog`] log [sink][crate::sink], with defaults for local syslog servers.
pub fn local() -> Result<Syslog, SinkError> {
	Syslog::new(SyslogConfig::default_local())
}

#[cfg(unix)]
/// Returns an initialized [`Syslog`] log [sink][crate::sink], with defaults for local syslog servers over UDP.
pub fn local_udp() -> Result<Syslog, SinkError> {
	Syslog::new(SyslogConfig::default_udp())
}

#[cfg(unix)]
/// Returns an initialized [`Syslog`] log [sink][crate::sink], with defaults for local syslog servers over TCP.
pub fn local_tcp() -> Result<Syslog, SinkError> {
	Syslog::new(SyslogConfig::default_tcp())
}

/* ----------------------- Tests ----------------------- */

#[cfg(test)]
mod tests {
	use super::*;

	use ntime::Timestamp;
	use std::str;

	use crate::attributes::map::Map;
	use crate::attributes::{Scalar, Value};
	use crate::level::Level;
	use crate::sink::Sink;

	#[test]
	fn output_format() {
		for tc in [
			// TODO: RFC 3164 mandates a local timestamp, fix this test to make it deterministic.
			/*
			(
				SyslogFormat::Rfc3164,
				"<12>Apr 12 19:56:39 test_process[1234]: test Syslog message update ❤\u{fe0f} an_int=123 a_float=-456.789 some_string=\"hi there!\" nothing=<none> a_list=[0x14da0eb6, true] a_map={\"key #1\": false, \"key #2\": \"weee\"}",
			),
			*/
			(
				SyslogFormat::Rfc5424,
				"<12>1 2026-04-12T17:56:39.123000456Z localhost test_process 1234 - [rasant@0 an_int=\"123\"][rasant@1 a_float=\"-456.789\"][rasant@2 some_string=\"hi there!\"][rasant@3 nothing=\"\"][rasant@4 a_list=\"[\\\"349834934\\\", \\\"true\\\"\\]\"][rasant@5 a_map=\"{\\\"key #1\\\": \\\"false\\\", \\\"key #2\\\": \\\"weee\\\"}\"] \u{feff}test Syslog message update ❤\u{fe0f}",
			),
			(
				SyslogFormat::Rfc5424Full,
				"<12>1 2026-04-12T17:56:39.123000456Z localhost test_process 1234 - [rasant@0 an_int=\"123\"][rasant@1 a_float=\"-456.789\"][rasant@2 some_string=\"hi there!\"][rasant@3 nothing=\"\"][rasant@4 a_list=\"[\\\"349834934\\\", \\\"true\\\"\\]\"][rasant@5 a_map=\"{\\\"key #1\\\": \\\"false\\\", \\\"key #2\\\": \\\"weee\\\"}\"] \u{feff}test Syslog message update ❤\u{fe0f} an_int=123 a_float=-456.789 some_string=\"hi there!\" nothing=<none> a_list=[0x14da0eb6, true] a_map={\"key #1\": false, \"key #2\": \"weee\"}",
			),
		] {
			let (format, want) = tc;

			let mut attrs = Map::new();
			attrs.insert("an_int", Value::from(123_i32));
			attrs.insert("a_float", Value::from(-456.789));
			attrs.insert("some_string", Value::from("hi there!"));
			attrs.insert("nothing", Value::from(None::<i32>));
			attrs.insert("a_list", Value::from(&[Scalar::from(349834934_usize), Scalar::from(true)]));
			attrs.insert("a_map", Value::from((&[Scalar::from("key #1"), Scalar::from("key #2")], &[Scalar::from(false), Scalar::from("weee")])));

			let when = Timestamp::try_from((2026, 4, 12, 17, 56, 39, 123, 456)).expect("failed to initialize timestamp");
			let update = LogUpdate::from((&when, Level::Warning, 0, "test Syslog message update ❤️", &attrs));

			let mut sink = Syslog::new(SyslogConfig {
				server: SyslogSocket::BlackHole(),
				format,
				..SyslogConfig::default()
			})
			.unwrap();
			sink.process_name = "test_process".into();
			sink.process_id = 1234;
			sink.hostname = "localhost".into();
			assert!(sink.log(&update).is_ok());

			let got = str::from_utf8(sink.buf.as_slice()).unwrap();

			assert_eq!(got, want);
		}
	}
}
