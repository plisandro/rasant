//! [Format]ter for [CBOR](https://cbor.io/) (RFC 8949) binary output.
//! See <https://cbor.io/> and <https://www.rfc-editor.org/rfc/rfc8949.html#jumptable> for details.
//!
//! Outputs one CBOR-formatted map per log entry.

use crate::attributes::container::StringPoolContainer;
use crate::attributes::map::{MapScalar, MapValue};
use crate::constant::ATTRIBUTE_KEY_MESSAGE;
use crate::constant::DEFAULT_LOG_DELIMITER_BINARY;
use crate::format::{FormatterConfig, OutputFormat};
use crate::log_update::LogUpdate;
use crate::write::Writer;
use ntime::Timestamp;
use ntime::{Format, Precision};

const MAX_8_BITS: u64 = (u8::MAX as u64) + 1;
const MAX_16_BITS: u64 = (u16::MAX as u64) + 1;
const MAX_32_BITS: u64 = (u32::MAX as u64) + 1;
const MAX_64_BITS: u128 = (u64::MAX as u128) + 1;

/// Returns a default [`FormatterConfig`] for [`OutputFormat::Cbor`].
pub fn default_format_config() -> FormatterConfig {
	FormatterConfig {
		format: OutputFormat::Cbor,
		time_format: ntime::Format::Timestamp(Precision::Milliseconds),
		delimiter: DEFAULT_LOG_DELIMITER_BINARY.into(),
	}
}

// Serializes a null into a CBOR stream.
#[inline]
fn write_null<W: Writer>(out: &mut W) {
	// tiny field type 7 (special), value 22 (null)
	out.u8(((7 << 5) + 22) as u8);
}

// Serializes a boolean into a CBOR stream.
#[inline]
fn write_bool<W: Writer>(out: &mut W, b: bool) {
	// tiny field type 7 (special), value 20 (false) / 21 (true).
	let val: u8 = match b {
		false => 20,
		true => 21,
	};

	out.u8((7 << 5) as u8 + val);
}

// Serializes a 64-bit unsigned integer into a CBOR stream, for a given major type.
#[inline]
fn write_u64_with_major<W: Writer>(out: &mut W, u: u64, major_mask: u8) {
	match u {
		// tiny field
		0..24 => out.u8(major_mask | (u as u8)),
		// short field
		24..MAX_8_BITS => {
			out.u8(major_mask | 24_u8);
			out.u8(u as u8)
		}
		MAX_8_BITS..MAX_16_BITS => {
			out.u8(major_mask | 25_u8);
			out.bytes((u as u16).to_be_bytes().as_slice());
		}
		// long fields
		MAX_16_BITS..MAX_32_BITS => {
			out.u8(major_mask | 26_u8);
			out.bytes((u as u32).to_be_bytes().as_slice());
		}
		MAX_32_BITS.. => {
			out.u8(major_mask | 27_u8);
			out.bytes(u.to_be_bytes().as_slice());
		}
	}
}

// Serializes a 128-bit unsigned integer into a CBOR stream, for a given major type.
#[inline]
fn write_u128_with_major<W: Writer>(out: &mut W, u: u128, major_mask: u8) {
	match u {
		0..MAX_64_BITS => write_u64_with_major(out, u as u64, major_mask),
		// bignum (tag 2 extension)
		MAX_64_BITS.. => {
			out.u8(((6 << 5) + 2) as u8);
			out.u8(((2 << 5) + 8) as u8);
			out.bytes(u.to_be_bytes().as_slice());
		}
	}
}

// Serializes a 64-bit unsigned integer into a CBOR stream.
#[inline]
fn write_u64<W: Writer>(out: &mut W, u: u64) {
	write_u64_with_major(out, u, 0);
}

// Serializes a 128-bit unsigned integer into a CBOR stream.
#[inline]
fn write_u128<W: Writer>(out: &mut W, u: u128) {
	write_u128_with_major(out, u, 0);
}

// Serializes a 64-bit signed integer into a CBOR stream.
#[inline]
fn write_i64<W: Writer>(out: &mut W, i: i64) {
	match i {
		0.. => write_u64_with_major(out, i as u64, 0),
		..0 => write_u64_with_major(out, ((-1) - i) as u64, 1 << 5),
	}
}

// Serializes a 128-bit signed integer into a CBOR stream.
#[inline]
fn write_i128<W: Writer>(out: &mut W, i: i128) {
	match i {
		0.. => write_u128_with_major(out, i as u128, 0),
		..0 => write_u128_with_major(out, ((-1) - i) as u128, 1 << 5),
	}
}

// Serializes a string into a CBOR stream.
#[inline]
fn write_string<W: Writer>(out: &mut W, s: &str) {
	write_u64_with_major(out, s.len() as u64, 3 << 5);
	out.bytes(s.as_bytes());
}

// Serializes a double precision float into a CBOR stream.
#[inline]
fn write_float<W: Writer>(out: &mut W, f: f64) {
	// TODO: is this the best possible way to downcast?
	let sf = f as f32;
	match (sf as f64) == f {
		true => {
			// type 7, single precision float
			out.u8(((7 << 5) + 26) as u8);
			out.bytes(sf.to_be_bytes().as_slice());
		}
		false => {
			// type 7, double precision float
			out.u8(((7 << 5) + 27) as u8);
			out.bytes(f.to_be_bytes().as_slice());
		}
	}
}

// Serializes a timestamp into a CBOR stream; turns out there're dedicated types for second timestamps and RFC3339.
#[inline]
fn write_timestamp<W: Writer>(out: &mut W, t: &Timestamp, f: &Format) {
	if let Some(i) = t.to_integer_as(f) {
		if *f == Format::Timestamp(Precision::Seconds) {
			// major type 6, tag 1 (epoch timestamp in seconds)
			out.u8(((6 << 5) + 1) as u8);
		}
		return write_u128(out, i);
	}

	if matches!(f, Format::Rfc3339(_, _)) {
		// major type 6, tag 0 (date/time string)
		out.u8((6 << 5) as u8);
	}

	// write timestamp as string
	write_u64_with_major(out, t.string_len_as(f) as u64, 3 << 5);
	out.timestamp(t, f);
}

/// Serializes a [`Scalar`] for [`OutputFormat::Cbor`] into a [`Writer`].
pub fn write_scalar<'f, W: Writer, C: StringPoolContainer<'f>>(out: &mut W, container: &'f C, s: &MapScalar) {
	match s {
		MapScalar::None => write_null(out),
		MapScalar::Bool(b) => write_bool(out, *b),
		MapScalar::StringIndex(start, end) => write_string(out, container.str_by_idx_refs(start, end)),
		MapScalar::StringStatic(s) => write_string(out, s),
		MapScalar::Int(i) => write_i64(out, *i),
		MapScalar::LongInt(i) => write_i128(out, *i),
		MapScalar::Size(s) => write_i128(out, *s as i128),
		MapScalar::Uint(u) => write_u64(out, *u),
		MapScalar::LongUint(u) => write_u128(out, *u),
		MapScalar::Usize(s) => write_u128(out, *s as u128),
		MapScalar::Float(f) => write_float(out, *f),
	}
}

/// Serializes a [`Value`] for [`OutputFormat::Cbor`] into a [`Writer`].
pub fn write_value<'f, W: Writer, C: StringPoolContainer<'f>>(out: &mut W, container: &'f C, val: &MapValue) {
	match val {
		MapValue::Scalar(s) => write_scalar(out, container, s),
		MapValue::List(ss) => {
			// major type 4 (array)
			write_u64_with_major(out, ss.len() as u64, 4 << 5);
			for i in 0..ss.len() {
				write_scalar(out, container, &ss[i]);
			}
		}
		MapValue::Map(keys, ss) => {
			// major type 5 (map)
			write_u64_with_major(out, ss.len() as u64, 5 << 5);
			for i in 0..keys.len() {
				write_scalar(out, container, &keys[i]);
				write_scalar(out, container, &ss[i]);
			}
		}
	}
}

/// Serializes a [`LogUpdate`] as [`OutputFormat::Cbor`] into a [`Writer`].
pub fn write<W: Writer>(out: &mut W, time_format: &Format, time_key: &str, update: &LogUpdate) {
	// write output as a map (major type 5)
	write_u64_with_major(out, (update.attributes_len() + 2) as u64, 5 << 5);

	// time / timestamp
	write_string(out, time_key);
	write_timestamp(out, update.when(), time_format);

	// message
	write_string(out, ATTRIBUTE_KEY_MESSAGE);
	write_string(out, update.message());

	// attributes
	for (key, val) in update.attribute_iter() {
		write_string(out, key);
		write_value(out, update, &val);
	}
}

/* ----------------------- Tests ----------------------- */

#[cfg(test)]
mod tests {
	use super::*;

	use ntime::{Format, Precision, Timezone};

	use crate::attributes::container::FixedStringPool;
	use crate::attributes::map::Map;
	use crate::attributes::{Scalar, Value};
	use crate::level::Level;
	use crate::write::MemWriter;

	#[test]
	fn serialize_scalar() {
		let mut container = FixedStringPool::new();
		let (str_a_start, str_a_end) = container.add("");
		let (str_b_start, str_b_end) = container.add("abcd 1234");
		let (str_c_start, str_c_end) = container.add("quizás\n\"lala\"");

		for tc in [
			// none
			(MapScalar::None, [0xf6].as_slice()),
			// booleans
			(MapScalar::Bool(false), [0xf4].as_slice()),
			(MapScalar::Bool(true), [0xf5].as_slice()),
			// tiny integer
			(MapScalar::Uint(0x00), [0x00].as_slice()),
			(MapScalar::Uint(0x01), [0x01].as_slice()),
			(MapScalar::Uint(0x17), [0x17].as_slice()),
			// single byte integer
			(MapScalar::Uint(0x18), [0x18, 0x18].as_slice()),
			(MapScalar::Uint(0xcd), [0x18, 0xcd].as_slice()),
			(MapScalar::Uint(0xff), [0x18, 0xff].as_slice()),
			// 2-bytes integer
			(MapScalar::Uint(0x0100), [0x19, 0x01, 0x00].as_slice()),
			(MapScalar::Uint(0xabcd), [0x19, 0xab, 0xcd].as_slice()),
			(MapScalar::Uint(0xffff), [0x19, 0xff, 0xff].as_slice()),
			// 4-bytes integer
			(MapScalar::Uint(0x00010000), [0x1a, 0x00, 0x01, 0x00, 0x00].as_slice()),
			(MapScalar::Uint(0x1234abcd), [0x1a, 0x12, 0x34, 0xab, 0xcd].as_slice()),
			(MapScalar::Uint(0xffffffff), [0x1a, 0xff, 0xff, 0xff, 0xff].as_slice()),
			// 8-bytes long integer
			(MapScalar::LongUint(0x0000000100000000), [0x1b, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00].as_slice()),
			(MapScalar::LongUint(0x1234567890abcdef), [0x1b, 0x12, 0x34, 0x56, 0x78, 0x90, 0xab, 0xcd, 0xef].as_slice()),
			// negatives
			(MapScalar::Int(-0x01), [0x20].as_slice()),
			(MapScalar::Int(-0x18), [0x37].as_slice()),
			(MapScalar::Int(-0x19), [0x38, 0x18].as_slice()),
			(MapScalar::Int(-0xcd), [0x38, 0xcc].as_slice()),
			(MapScalar::Int(-0x0100), [0x38, 0xff].as_slice()),
			(MapScalar::Int(-0x0101), [0x39, 0x01, 0x00].as_slice()),
			(MapScalar::Int(-0xabcd), [0x39, 0xab, 0xcc].as_slice()),
			(MapScalar::Int(-0xffff), [0x39, 0xff, 0xfe].as_slice()),
			(MapScalar::Int(-0x00010000), [0x39, 0xff, 0xff].as_slice()),
			(MapScalar::Int(-0x00010001), [0x3a, 0x00, 0x01, 0x00, 0x00].as_slice()),
			(MapScalar::Int(-0x1234abcd), [0x3a, 0x12, 0x34, 0xab, 0xcc].as_slice()),
			(MapScalar::Int(-0xffffff_i64), [0x3a, 0x00, 0xff, 0xff, 0xfe].as_slice()),
			(MapScalar::LongInt(-0x000000100000000), [0x3a, 0xff, 0xff, 0xff, 0xff].as_slice()),
			(MapScalar::LongInt(-0x234567890abcdef), [0x3b, 0x02, 0x34, 0x56, 0x78, 0x90, 0xab, 0xcd, 0xee].as_slice()),
			// strings
			(MapScalar::StringIndex(str_a_start, str_a_end), [0x60].as_slice()),
			(
				MapScalar::StringIndex(str_b_start, str_b_end),
				[0x69, 0x61, 0x62, 0x63, 0x64, 0x20, 0x31, 0x32, 0x33, 0x34].as_slice(),
			),
			(
				MapScalar::StringIndex(str_c_start, str_c_end),
				[0x6E, 0x71, 0x75, 0x69, 0x7A, 0xC3, 0xA1, 0x73, 0x0A, 0x22, 0x6C, 0x61, 0x6C, 0x61, 0x22].as_slice(),
			),
			// floats
			(MapScalar::Float(2.666015625), [0xfa, 0x40, 0x2a, 0xa0, 0x00].as_slice()),
			(MapScalar::Float(5.1415926535897), [0xfb, 0x40, 0x14, 0x90, 0xfd, 0xaa, 0x22, 0x16, 0x23].as_slice()),
		] {
			let (s, want): (MapScalar, &[u8]) = tc;
			let mut buf = MemWriter::new();

			write_scalar(&mut buf, &container, &s);
			assert_eq!(buf.as_slice(), want, "{}", s);
		}
	}

	#[test]
	fn serialize_timestamp() {
		let ts = Timestamp::try_from((2026, 5, 7, 16, 4, 34, 123, 456)).unwrap();
		for tc in [
			// 1778169874; second timestamps get CBOR tag 1
			(Format::Timestamp(Precision::Seconds), [0xc1, 0x1a, 0x69, 0xfc, 0xb8, 0x12].as_slice()),
			// 1778169874123000456
			(Format::Timestamp(Precision::Nanoseconds), [0x1b, 0x18, 0xad, 0x54, 0x14, 0x51, 0x67, 0x0a, 0x88].as_slice()),
			// "2026-05-07T16:04:34Z"; RFC 3339 strings get CBOR tag 0
			(
				Format::Rfc3339(Timezone::Utc, Precision::Seconds),
				[
					0xc0, 0x74, 0x32, 0x30, 0x32, 0x36, 0x2d, 0x30, 0x35, 0x2d, 0x30, 0x37, 0x54, 0x31, 0x36, 0x3a, 0x30, 0x34, 0x3a, 0x33, 0x34, 0x5a,
				]
				.as_slice(),
			),
			// "2026-05-07 16:04:34.123000456"
			(
				Format::DateTime(Timezone::Utc, Precision::Nanoseconds),
				[
					0x78, 0x1d, 0x32, 0x30, 0x32, 0x36, 0x2d, 0x30, 0x35, 0x2d, 0x30, 0x37, 0x20, 0x31, 0x36, 0x3a, 0x30, 0x34, 0x3a, 0x33, 0x34, 0x2e, 0x31, 0x32, 0x33, 0x30, 0x30, 0x30, 0x34, 0x35,
					0x36,
				]
				.as_slice(),
			),
		] {
			let (f, want): (Format, &[u8]) = tc;
			let mut buf = MemWriter::new();

			write_timestamp(&mut buf, &ts, &f);
			assert_eq!(buf.as_slice(), want);
		}
	}

	#[test]
	fn serialize_value() {
		let mut container = FixedStringPool::new();
		let (str_a_start, str_a_end) = container.add("lalala");
		let (str_b_start, str_b_end) = container.add("abcd 1234");
		let (str_c_start, str_c_end) = container.add("key_a");
		let (str_d_start, str_d_end) = container.add("key_b");
		let (str_e_start, str_e_end) = container.add("key_c");

		for tc in [
			(MapValue::Scalar(MapScalar::None), [0xf6].as_slice()),
			(
				MapValue::Scalar(MapScalar::StringIndex(str_a_start, str_a_end)),
				[0x66, 0x6c, 0x61, 0x6c, 0x61, 0x6c, 0x61].as_slice(),
			),
			(MapValue::Scalar(MapScalar::Int(-1234)), [0x39, 0x04, 0xd1].as_slice()),
			(MapValue::Scalar(MapScalar::Bool(true)), [0xf5].as_slice()),
			(MapValue::Scalar(MapScalar::Usize(89801234567890123)), [0x1b, 0x01, 0x3f, 0x09, 0xbf, 0x3e, 0xcf, 0x84, 0xcb].as_slice()),
			(
				MapValue::List(&[
					MapScalar::Bool(false),
					MapScalar::StringIndex(str_b_start, str_b_end),
					MapScalar::None,
					MapScalar::Uint(123),
					MapScalar::Size(-89801234567890123),
					MapScalar::Float(5678901.2345),
				]),
				[
					0x86, 0xf4, 0x69, 0x61, 0x62, 0x63, 0x64, 0x20, 0x31, 0x32, 0x33, 0x34, 0xf6, 0x18, 0x7b, 0x3b, 0x01, 0x3f, 0x09, 0xbf, 0x3e, 0xcf, 0x84, 0xca, 0xfb, 0x41, 0x55, 0xa9, 0xcd, 0x4f,
					0x02, 0x0c, 0x4a,
				]
				.as_slice(),
			),
			(
				MapValue::Map(
					&[
						MapScalar::StringIndex(str_c_start, str_c_end),
						MapScalar::StringIndex(str_d_start, str_d_end),
						MapScalar::StringIndex(str_e_start, str_e_end),
					],
					&[MapScalar::Bool(false), MapScalar::Int(-123), MapScalar::Float(456.789)],
				),
				[
					0xa3, 0x65, 0x6b, 0x65, 0x79, 0x5f, 0x61, 0xf4, 0x65, 0x6b, 0x65, 0x79, 0x5f, 0x62, 0x38, 0x7a, 0x65, 0x6b, 0x65, 0x79, 0x5f, 0x63, 0xfb, 0x40, 0x7c, 0x8c, 0x9f, 0xbe, 0x76, 0xc8,
					0xb4,
				]
				.as_slice(),
			),
		] {
			let (v, want): (MapValue, &[u8]) = tc;
			let mut buf = MemWriter::new();

			write_value(&mut buf, &container, &v);
			assert_eq!(buf.as_slice(), want);
		}
	}

	#[test]
	fn serialize_single() {
		let mut attrs = Map::new();
		attrs.insert("an_int", Value::from(123_i32));
		attrs.insert("a_float", Value::from(-456.789));
		attrs.insert("some_string", Value::from("hi there!"));
		attrs.insert("a_list", Value::from(&[Scalar::from(349834934_usize), Scalar::from(true)]));
		attrs.insert("a_map", Value::from((&[Scalar::from("key #1"), Scalar::from("key #2")], &[Scalar::from(false), Scalar::from("weee")])));

		let when = Timestamp::try_from((2026, 4, 12, 17, 56, 39, 123, 456)).expect("failed to initialize timestamp");
		let update = LogUpdate::from((&when, Level::Warning, 0, "test CBOR update", &attrs));

		let time_key: &str = "timestamp";
		let time_format = &Format::Timestamp(Precision::Nanoseconds);

		let want = [
			0xa7, 0x69, 0x74, 0x69, 0x6d, 0x65, 0x73, 0x74, 0x61, 0x6d, 0x70, 0x1b, 0x18, 0xa5, 0xad, 0xaf, 0xe9, 0xec, 0x7c, 0x88, 0x67, 0x6d, 0x65, 0x73, 0x73, 0x61, 0x67, 0x65, 0x70, 0x74, 0x65,
			0x73, 0x74, 0x20, 0x43, 0x42, 0x4f, 0x52, 0x20, 0x75, 0x70, 0x64, 0x61, 0x74, 0x65, 0x66, 0x61, 0x6e, 0x5f, 0x69, 0x6e, 0x74, 0x18, 0x7b, 0x67, 0x61, 0x5f, 0x66, 0x6c, 0x6f, 0x61, 0x74,
			0xfb, 0xc0, 0x7c, 0x8c, 0x9f, 0xbe, 0x76, 0xc8, 0xb4, 0x6b, 0x73, 0x6f, 0x6d, 0x65, 0x5f, 0x73, 0x74, 0x72, 0x69, 0x6e, 0x67, 0x69, 0x68, 0x69, 0x20, 0x74, 0x68, 0x65, 0x72, 0x65, 0x21,
			0x66, 0x61, 0x5f, 0x6c, 0x69, 0x73, 0x74, 0x82, 0x1a, 0x14, 0xda, 0x0e, 0xb6, 0xf5, 0x65, 0x61, 0x5f, 0x6d, 0x61, 0x70, 0xa2, 0x66, 0x6b, 0x65, 0x79, 0x20, 0x23, 0x31, 0xf4, 0x66, 0x6b,
			0x65, 0x79, 0x20, 0x23, 0x32, 0x64, 0x77, 0x65, 0x65, 0x65,
		];

		let mut buf = MemWriter::new();
		write(&mut buf, time_format, time_key, &update);
		assert_eq!(buf.as_slice(), want);
	}

	#[test]
	fn serialize_multi() {
		let time_key: &str = "timestamp";
		let time_format = &Format::Timestamp(Precision::Nanoseconds);
		let mut attrs = Map::new();
		let mut buf = MemWriter::new();

		// update #1
		attrs.clear();
		attrs.insert("an_int", Value::from(123_i32));
		attrs.insert("a_float", Value::from(-456.789));

		let when = Timestamp::try_from((2026, 4, 12, 17, 56, 39, 123, 456)).expect("failed to initialize timestamp");
		let update = LogUpdate::from((&when, Level::Warning, 0, "test CBOR update #1", &attrs));

		write(&mut buf, time_format, time_key, &update);

		// update #2
		attrs.clear();
		attrs.insert("some_string", Value::from("hi there!"));
		attrs.insert("a_list", Value::from(&[Scalar::from(349834934_usize), Scalar::from(true)]));

		let when = Timestamp::try_from((2026, 4, 12, 17, 56, 39, 789, 12)).expect("failed to initialize timestamp");
		let update = LogUpdate::from((&when, Level::Info, 0, "test CBOR update #2", &attrs));

		write(&mut buf, time_format, time_key, &update);

		let want = [
			0xa4, 0x69, 0x74, 0x69, 0x6d, 0x65, 0x73, 0x74, 0x61, 0x6d, 0x70, 0x1b, 0x18, 0xa5, 0xad, 0xaf, 0xe9, 0xec, 0x7c, 0x88, 0x67, 0x6d, 0x65, 0x73, 0x73, 0x61, 0x67, 0x65, 0x73, 0x74, 0x65,
			0x73, 0x74, 0x20, 0x43, 0x42, 0x4f, 0x52, 0x20, 0x75, 0x70, 0x64, 0x61, 0x74, 0x65, 0x20, 0x23, 0x31, 0x66, 0x61, 0x6e, 0x5f, 0x69, 0x6e, 0x74, 0x18, 0x7b, 0x67, 0x61, 0x5f, 0x66, 0x6c,
			0x6f, 0x61, 0x74, 0xfb, 0xc0, 0x7c, 0x8c, 0x9f, 0xbe, 0x76, 0xc8, 0xb4, 0xa4, 0x69, 0x74, 0x69, 0x6d, 0x65, 0x73, 0x74, 0x61, 0x6d, 0x70, 0x1b, 0x18, 0xa5, 0xad, 0xb0, 0x11, 0x9e, 0xd5,
			0x4c, 0x67, 0x6d, 0x65, 0x73, 0x73, 0x61, 0x67, 0x65, 0x73, 0x74, 0x65, 0x73, 0x74, 0x20, 0x43, 0x42, 0x4f, 0x52, 0x20, 0x75, 0x70, 0x64, 0x61, 0x74, 0x65, 0x20, 0x23, 0x32, 0x6b, 0x73,
			0x6f, 0x6d, 0x65, 0x5f, 0x73, 0x74, 0x72, 0x69, 0x6e, 0x67, 0x69, 0x68, 0x69, 0x20, 0x74, 0x68, 0x65, 0x72, 0x65, 0x21, 0x66, 0x61, 0x5f, 0x6c, 0x69, 0x73, 0x74, 0x82, 0x1a, 0x14, 0xda,
			0x0e, 0xb6, 0xf5,
		];
		assert_eq!(buf.as_slice(), want);
	}
}
