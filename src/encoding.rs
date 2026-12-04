use crate::constant::{UTF_8_CHAR_MAX_SIZE, UTF8_BOM};
use crate::write::Writer;

// worst case scenario is '\x{NN}' for non-ASCII characters.
const CHAR_ESCAPE_BUFFER_SIZE: usize = 6 * UTF_8_CHAR_MAX_SIZE;

#[derive(Clone, Debug, PartialEq)]
// Allow enums for journald/syslog-specific strings on non-Unix platforms, even
// when not actively used.
#[allow(dead_code)]
pub enum Mode {
	/// Vanilla UTF-8 string
	Utf8,
	/// UTF-8 with byte-order mark.
	Utf8Bom,
	/// UTF-8 string with upper-cased characters (when possible).
	Utf8Uppercase,
	/// UTF-8 with escaped characters.
	Utf8Escaped,
	/// UTF-8 with journald formatting for k/v data values.
	Utf8JournalDataValue,
	/// UTF-8 with RFC 5424 formatting for syslog PARAM-VALUEs.
	Utf8Rfc5424ParamValue,
	/// RFC 8259 - a.k.a JSON strings.
	Rfc8259,
}

/// Evaluates whether a UTF-8 [`char`] needs escaping given its first [`u8`].
#[inline(always)]
fn byte_needs_escaping(b: u8, mode: &Mode) -> bool {
	// UTF-8-encoded printable ASCII characters are all over 0x19 (control) and below 0x7f
	let not_printable_ascii = || !(0x20u8..0x7fu8).contains(&b);

	match mode {
		Mode::Utf8 | Mode::Utf8Bom | Mode::Utf8JournalDataValue => false,
		Mode::Utf8Uppercase => (b'a'..(b'z' + 1)).contains(&b),
		// replicates the logic detailed in https://doc.rust-lang.org/std/primitive.char.html#method.escape_default.
		// unfortunately, the std lib offers no methods to evaluate escaping for individual chars without iterators :'(
		Mode::Utf8Escaped => not_printable_ascii() || matches!(b, b'\t' | b'\r' | b'\n' | b'\'' | b'\"' | b'\\'),
		Mode::Utf8Rfc5424ParamValue => not_printable_ascii() || matches!(b, b'"' | b'\\' | b']'),
		Mode::Rfc8259 => not_printable_ascii() || matches!(b, b'"' | b'\\'),
	}
}

/// Returns the byte index of the first [`char`] requiring escaping in a UTF-8 [`&str`], if any.
/// On most platforms this operation is vectorized by LLVM, so for the relatively short
/// strings used in logging it's very efficient.
#[inline(always)]
fn str_needs_escaping_idx(s: &str, mode: &Mode) -> Option<usize> {
	s.as_bytes().iter().position(|b| byte_needs_escaping(*b, mode))
}

/// Writes a [`char`] into a [`Writer`] with a given encoding.
/// Requires a temporary [`&[u8]`] reference, imposed by Rust's [`Char::escape_default()`]
#[inline(always)]
fn char_write<W: Writer>(out: &mut W, buf: &mut [u8], c: char, mode: &Mode) {
	match mode {
		Mode::Utf8Uppercase => out.str(c.to_ascii_uppercase().encode_utf8(buf)),
		Mode::Utf8Escaped => {
			for c in c.escape_default() {
				out.str(c.encode_utf8(buf));
			}
		}
		// https://www.rfc-editor.org/rfc/rfc5424?utm_source=chatgpt.com#section-6.3.3
		Mode::Utf8Rfc5424ParamValue => match c {
			'"' => out.bytes(b"\\\""),
			'\\' => out.bytes(b"\\\\"),
			']' => out.bytes(b"\\]"),
			_ => out.str(c.encode_utf8(buf)),
		},
		// https://www.rfc-editor.org/info/rfc8259/#section-7
		Mode::Rfc8259 => match c {
			'"' => out.bytes(b"\\\""),
			'\\' => out.bytes(b"\\\\"),
			// backspace
			'\x08' => out.bytes(b"\\b"),
			// form feed
			'\x0c' => out.bytes(b"\\f"),
			'\n' => out.bytes(b"\\n"),
			'\r' => out.bytes(b"\\r"),
			'\t' => out.bytes(b"\\t"),
			// other escape characters (0x00 to 0x1f)
			'\x00' => out.bytes(b"\\u0000"),
			'\x01' => out.bytes(b"\\u0001"),
			'\x02' => out.bytes(b"\\u0002"),
			'\x03' => out.bytes(b"\\u0003"),
			'\x04' => out.bytes(b"\\u0004"),
			'\x05' => out.bytes(b"\\u0005"),
			'\x06' => out.bytes(b"\\u0006"),
			'\x07' => out.bytes(b"\\u0007"),
			'\x0b' => out.bytes(b"\\u000b"),
			'\x0e' => out.bytes(b"\\u000e"),
			'\x0f' => out.bytes(b"\\u000f"),
			'\x10' => out.bytes(b"\\u0010"),
			'\x11' => out.bytes(b"\\u0011"),
			'\x12' => out.bytes(b"\\u0012"),
			'\x13' => out.bytes(b"\\u0013"),
			'\x14' => out.bytes(b"\\u0014"),
			'\x15' => out.bytes(b"\\u0015"),
			'\x16' => out.bytes(b"\\u0016"),
			'\x17' => out.bytes(b"\\u0017"),
			'\x18' => out.bytes(b"\\u0018"),
			'\x19' => out.bytes(b"\\u0019"),
			'\x1a' => out.bytes(b"\\u001a"),
			'\x1b' => out.bytes(b"\\u001b"),
			'\x1c' => out.bytes(b"\\u001c"),
			'\x1d' => out.bytes(b"\\u001d"),
			'\x1e' => out.bytes(b"\\u001e"),
			'\x1f' => out.bytes(b"\\u001f"),
			// UTF-8 bytes are valid within JSON strings
			_ => out.str(c.encode_utf8(buf)),
		},
		// all other encodings impact string generation rather than char encoding
		_ => out.str(c.encode_utf8(buf)),
	}
}

/// Writes a [`&str`] into a [`Writer`] with a given encoding.
#[inline]
pub fn str_write<W: Writer>(out: &mut W, s: &str, mode: &Mode) {
	match mode {
		Mode::Utf8 => {
			// `&str`s are UTF-8 encoded \o/
			out.str(s);
		}
		Mode::Utf8Bom => {
			// UTF-8 encoded strings with a byte order mark
			out.bytes(UTF8_BOM.as_slice());
			out.str(s);
		}
		Mode::Utf8JournalDataValue => {
			// Journald values are RLE; see https://systemd.io/JOURNAL_NATIVE_PROTOCOL for details.
			// "\n{string length as little-endian u64}{utf8}"
			out.newline();
			out.bytes((s.len() as u64).to_le_bytes().as_slice());
			out.str(s);
		}
		_ => {
			match str_needs_escaping_idx(s, mode) {
				None => out.str(s),
				Some(i) => {
					out.str(&s[0..i]);
					let s = &s[i..];

					// scan the UTF-8 string from the first char requiring escaping, and escape
					// only when necessary. printable ASCII blocks are written in one operation.

					let mut buf: [u8; CHAR_ESCAPE_BUFFER_SIZE] = [0; CHAR_ESCAPE_BUFFER_SIZE];
					let s_bytes = s.as_bytes();
					let mut start_idx = 0;
					let mut end_idx: usize = 0;

					for c in s.chars() {
						if !byte_needs_escaping(s_bytes[end_idx], mode) {
							end_idx += c.len_utf8();
							continue;
						}

						out.bytes(&s_bytes[start_idx..end_idx]);
						char_write(out, &mut buf, c, mode);
						start_idx = end_idx + c.len_utf8();
						end_idx = start_idx;
					}

					out.bytes(&s_bytes[start_idx..end_idx]);
				}
			}
		}
	}
}

/// Writes a quoted [`&str`] into a [`Writer`] with a given encoding.
// TODO: delete me.
#[inline(always)]
pub fn str_write_quoted<W: Writer>(out: &mut W, s: &str, mode: &Mode) {
	out.double_quote();
	str_write(out, s, mode);
	out.double_quote();
}

/* ----------------------- Tests ----------------------- */

#[cfg(test)]
mod tests {
	use super::*;

	use crate::write::MemWriter;

	#[test]
	fn char_encoding() {
		for tc in [
			('A', Mode::Utf8, "A"),
			('A', Mode::Utf8Uppercase, "A"),
			('A', Mode::Utf8Escaped, "A"),
			('A', Mode::Utf8JournalDataValue, "A"),
			('A', Mode::Utf8Rfc5424ParamValue, "A"),
			('A', Mode::Rfc8259, "A"),
			('z', Mode::Utf8, "z"),
			('z', Mode::Utf8Uppercase, "Z"),
			('z', Mode::Utf8Escaped, "z"),
			('z', Mode::Utf8JournalDataValue, "z"),
			('z', Mode::Utf8Rfc5424ParamValue, "z"),
			('z', Mode::Rfc8259, "z"),
			('"', Mode::Utf8, "\""),
			('"', Mode::Utf8Uppercase, "\""),
			('"', Mode::Utf8Escaped, "\\\""),
			('"', Mode::Utf8JournalDataValue, "\""),
			('"', Mode::Utf8Rfc5424ParamValue, "\\\""),
			('"', Mode::Rfc8259, "\\\""),
			('\t', Mode::Utf8, "\t"),
			('\t', Mode::Utf8Uppercase, "\t"),
			('\t', Mode::Utf8Escaped, "\\t"),
			('\t', Mode::Utf8JournalDataValue, "\t"),
			('\t', Mode::Utf8Rfc5424ParamValue, "\t"),
			('\t', Mode::Rfc8259, "\\t"),
			('❤', Mode::Utf8, "❤"),
			('❤', Mode::Utf8Uppercase, "❤"),
			('❤', Mode::Utf8Escaped, "\\u{2764}"),
			('❤', Mode::Utf8JournalDataValue, "❤"),
			('❤', Mode::Utf8Rfc5424ParamValue, "❤"),
			('❤', Mode::Rfc8259, "❤"),
			('\"', Mode::Utf8, "\""),
			('\"', Mode::Utf8Rfc5424ParamValue, "\\\""),
			('\"', Mode::Rfc8259, "\\\""),
			('\\', Mode::Utf8, "\\"),
			('\\', Mode::Utf8Rfc5424ParamValue, "\\\\"),
			('\\', Mode::Rfc8259, "\\\\"),
			(']', Mode::Utf8, "]"),
			(']', Mode::Utf8Rfc5424ParamValue, "\\]"),
			(']', Mode::Rfc8259, "]"),
		] {
			let (c, mode, want): (char, Mode, &str) = tc;

			let mut cbuf: [u8; CHAR_ESCAPE_BUFFER_SIZE] = [0; CHAR_ESCAPE_BUFFER_SIZE];
			let mut buf = MemWriter::new();
			char_write(&mut buf, &mut cbuf, c, &mode);
			assert_eq!(buf.as_slice(), want.as_bytes(), "expected {} for {}", want, c);
		}
	}

	#[test]
	fn string_encoding() {
		for tc in [
			("lalala ❤ 1234", Mode::Utf8, b"lalala \xe2\x9d\xa4 1234".as_slice()),
			("lalala ❤ 1234", Mode::Utf8Uppercase, b"LALALA \xe2\x9d\xa4 1234".as_slice()),
			("lalala ❤ 1234", Mode::Utf8Escaped, b"lalala \\u{2764} 1234".as_slice()),
			("lalala ❤ 1234", Mode::Utf8Bom, b"\xef\xbb\xbflalala \xe2\x9d\xa4 1234".as_slice()),
			("lalala\n❤ 1234", Mode::Utf8JournalDataValue, b"\n\x0f\x00\x00\x00\x00\x00\x00\x00lalala\n\xe2\x9d\xa4 1234".as_slice()),
			("lalala ❤ \\ \" [ ] 1234", Mode::Utf8Rfc5424ParamValue, b"lalala \xe2\x9d\xa4 \\\\ \\\" [ \\] 1234".as_slice()),
			("lalala ❤ \\ \" [ ] 1234", Mode::Rfc8259, b"lalala \xe2\x9d\xa4 \\\\ \\\" [ ] 1234".as_slice()),
		] {
			let (s, mode, want): (&str, Mode, &[u8]) = tc;

			let mut out = MemWriter::new();
			str_write(&mut out, s, &mode);
			assert_eq!(out.as_slice(), want);
		}
	}
}
