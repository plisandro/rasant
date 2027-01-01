//! [Format]ter for JSON output.
//!
//! Outputs one map per log entry:
//! `{"timestamp":123456,"level":"info","message":"some log message","key_1":value_1,"key_2":[value_3, value_4]}`

use ntime::Format;

use crate::attributes::container::StringPoolContainer;
use crate::attributes::map::{MapScalar, MapValue};
use crate::constant::{ATTRIBUTE_KEY_MESSAGE, DEFAULT_LOG_DELIMITER_STRING};
use crate::format::{FormatterConfig, OutputFormat};
use crate::log_update::LogUpdate;
use crate::write::{Encoding, Writer};

/// Returns a default [`FormatterConfig`] for [`OutputFormat::Json`].
pub fn default_format_config() -> FormatterConfig {
	FormatterConfig {
		format: OutputFormat::Json,
		time_format: ntime::Format::Timestamp(ntime::Precision::Milliseconds),
		delimiter: DEFAULT_LOG_DELIMITER_STRING.into(),
	}
}

/// Serializes a [`Scalar`] for [`OutputFormat::Json`] into a [`Writer`].
pub fn write_scalar<'f, W: Writer, C: StringPoolContainer<'f>>(out: &mut W, container: &'f C, s: &MapScalar) {
	match s {
		MapScalar::None => out.str("null"),
		MapScalar::Bool(b) => out.bool(b),
		MapScalar::StringIndex(start, end) => out.str_escaped_quoted(container.str_by_idx_refs(start, end), &Encoding::Rfc8259),
		MapScalar::StringStatic(s) => out.str_escaped_quoted(s, &Encoding::Rfc8259),
		MapScalar::Int(i) => out.dec_i64(i),
		MapScalar::LongInt(i) => out.dec_i128(i),
		MapScalar::Size(s) => out.dec_isize(s),
		MapScalar::Uint(u) => out.dec_u64(u),
		MapScalar::LongUint(u) => out.dec_u128(u),
		MapScalar::Usize(s) => out.dec_usize(s),
		MapScalar::Float(f) => {
			if f.is_infinite() || f.is_nan() {
				out.str("null")
			} else {
				out.dec_f64_exp(f)
			}
		}
	}
}

/// Serializes a [`Value`] for [`OutputFormat::Json`] into a [`Writer`].
pub fn write_value<'f, W: Writer, C: StringPoolContainer<'f>>(out: &mut W, container: &'f C, val: &MapValue) {
	match val {
		MapValue::Scalar(s) => write_scalar(out, container, s),
		MapValue::List(ss) => {
			out.u8(b'[');
			for i in 0..ss.len() {
				if i != 0 {
					out.u8(b',');
				}
				write_scalar(out, container, &ss[i]);
			}
			out.u8(b']');
		}
		MapValue::Map(keys, ss) => {
			out.u8(b'{');
			for i in 0..keys.len() {
				if i != 0 {
					out.u8(b',');
				}
				write_scalar(out, container, &keys[i]);
				out.u8(b':');
				write_scalar(out, container, &ss[i]);
			}
			out.u8(b'}');
		}
	}
}

/// Serializes a [`LogUpdate`] as [`OutputFormat::Json`] into a [`Writer`].
pub fn write<W: Writer>(out: &mut W, time_format: &Format, time_key: &str, update: &LogUpdate) {
	match time_format.to_integer_for(update.when()) {
		Some(timestamp_int) => {
			out.str("{\"");
			out.str(time_key);
			out.str("\":");
			out.dec_u128(&timestamp_int);
			out.str(",\"level\":\"");
		}
		None => {
			out.str("{\"");
			out.str(time_key);
			out.str("\":\"");
			out.timestamp(update.when(), time_format);
			out.str("\",\"level\":\"");
		}
	}
	out.str(update.level().as_str());
	out.str("\",\"");
	out.str(ATTRIBUTE_KEY_MESSAGE.0);
	out.str("\":");
	out.str_escaped_quoted(update.message(), &Encoding::Rfc8259);

	// append fields
	for (key, val) in update.attribute_iter() {
		out.str(",\"");
		out.str(key);
		out.str("\":");
		write_value(out, update, &val);
	}

	out.u8(b'}');
}
/* ----------------------- Tests ----------------------- */

#[cfg(test)]
mod tests {
	use super::*;

	use ntime::Timestamp;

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
			(MapScalar::None, "null"),
			(MapScalar::Bool(true), "true"),
			(MapScalar::StringIndex(str_a_start, str_a_end), "\"\""),
			(MapScalar::StringIndex(str_b_start, str_b_end), "\"abcd 1234\""),
			(MapScalar::StringIndex(str_c_start, str_c_end), "\"quizás\\n\\\"lala\\\"\""),
			(MapScalar::Int(-123), "-123"),
			(MapScalar::LongInt(-12345678901234567), "-12345678901234567"),
			(MapScalar::LongInt(89801234567890123), "89801234567890123"),
			(MapScalar::Size(-12345678901234567), "-12345678901234567"),
			(MapScalar::Size(89801234567890123), "89801234567890123"),
			(MapScalar::Uint(123456), "123456"),
			(MapScalar::LongUint(12345678901234567), "12345678901234567"),
			(MapScalar::Usize(89801234567890123), "89801234567890123"),
			(MapScalar::Float(-1234.56789012345), "-1.23456789012345e3"),
			(MapScalar::Float(5678901.2345), "5.6789012345e6"),
			(MapScalar::Float(f64::INFINITY), "null"),
			(MapScalar::Float(f64::NEG_INFINITY), "null"),
			(MapScalar::Float(f64::NAN), "null"),
		] {
			let (s, want): (MapScalar, &str) = tc;
			let mut buf = MemWriter::new();

			write_scalar(&mut buf, &container, &s);
			assert_eq!(buf.as_slice(), want.as_bytes());
		}
	}

	#[test]
	fn serialize_value() {
		let mut container = FixedStringPool::new();
		let (str_a_start, str_a_end) = container.add("abcd 1234");
		let (str_b_start, str_b_end) = container.add("key_a");
		let (str_c_start, str_c_end) = container.add("key_b");
		let (str_d_start, str_d_end) = container.add("key_c");

		for tc in [
			(MapValue::Scalar(MapScalar::None), "null"),
			(MapValue::Scalar(MapScalar::Bool(true)), "true"),
			(MapValue::Scalar(MapScalar::Usize(89801234567890123)), "89801234567890123"),
			(
				MapValue::List(&[
					MapScalar::Bool(false),
					MapScalar::StringIndex(str_a_start, str_a_end),
					MapScalar::Uint(123),
					MapScalar::Size(-89801234567890123),
					MapScalar::Float(5678901.2345),
				]),
				"[false,\"abcd 1234\",123,-89801234567890123,5.6789012345e6]",
			),
			(
				MapValue::Map(
					&[
						MapScalar::StringIndex(str_b_start, str_b_end),
						MapScalar::StringIndex(str_c_start, str_c_end),
						MapScalar::StringIndex(str_d_start, str_d_end),
					],
					&[MapScalar::Bool(false), MapScalar::Int(-123), MapScalar::Float(456.789)],
				),
				"{\"key_a\":false,\"key_b\":-123,\"key_c\":4.56789e2}",
			),
		] {
			let (v, want): (MapValue, &str) = tc;
			let mut buf = MemWriter::new();

			write_value(&mut buf, &container, &v);
			assert_eq!(buf.as_slice(), want.as_bytes());
		}
	}

	#[test]
	fn serialize() {
		let mut attrs = Map::new();
		attrs.insert("an_int", Value::from(123_i32));
		attrs.insert("a_float", Value::from(-456.789));
		attrs.insert("some_string", Value::from("hi there! \\o/"));
		attrs.insert("nothing", Value::from(None::<f64>));
		attrs.insert("a_list", Value::from(&[Scalar::from(349834934_usize), Scalar::from(true)]));
		attrs.insert("a_map", Value::from((&[Scalar::from("key #1"), Scalar::from("key #2")], &[Scalar::from(false), Scalar::from("weee")])));

		let when = Timestamp::try_from((2026, 4, 12, 17, 56, 39, 123, 456)).expect("failed to initialize timestamp");
		let update = LogUpdate::from((&when, Level::Warning, 3, "test JSON update ❤️", &attrs));

		let time_key: &str = "timestamp";
		let time_format = &ntime::Format::Timestamp(ntime::Precision::Nanoseconds);

		let want = "{\"timestamp\":1776016599123000456,\"level\":\"warning\",\"message\":\"test JSON update ❤\u{fe0f}\",\"an_int\":123,\"a_float\":-4.56789e2,\"some_string\":\"hi there! \\\\o/\",\"nothing\":null,\"a_list\":[349834934,true],\"a_map\":{\"key #1\":false,\"key #2\":\"weee\"}}";

		let mut buf = MemWriter::new();
		write(&mut buf, time_format, time_key, &update);
		assert_eq!(buf.as_slice(), want.as_bytes());
	}
}
