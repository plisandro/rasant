//! [Format]ter for compact text output.
//!
//! Outputs one line per log entry:
//1 `2026-01-02 15:16:17.890 [INF] some log message key_1=value_1 key2=[value_2, value_3]`
use ntime::Format;

use crate::attributes::container::StringPoolContainer;
use crate::attributes::map::{MapScalar, MapValue};
use crate::constant::DEFAULT_LOG_DELIMITER_STRING;
use crate::format::{FormatterConfig, OutputFormat};
use crate::log_update::LogUpdate;
use crate::write::{Encoding, Writer};

/// Returns a default [`FormatterConfig`] for [`OutputFormat::Compact`].
pub fn default_format_config() -> FormatterConfig {
	FormatterConfig {
		format: OutputFormat::Compact,
		time_format: Format::DateTime(ntime::Timezone::Local, ntime::Precision::Milliseconds),
		delimiter: DEFAULT_LOG_DELIMITER_STRING.into(),
	}
}

/// Serializes a [`Scalar`] for [`OutputFormat::Compact`] into a [`Writer`].
pub fn write_scalar<'f, W: Writer, C: StringPoolContainer<'f>>(out: &mut W, container: &'f C, s: &MapScalar) {
	match s {
		MapScalar::None => out.str("<none>"),
		MapScalar::Bool(b) => out.bool(b),
		MapScalar::StringIndex(start, end) => out.str_escaped_quoted(container.str_by_idx_refs(start, end), &Encoding::Utf8Escaped),
		MapScalar::StringStatic(s) => out.str_escaped_quoted(s, &Encoding::Utf8Escaped),
		MapScalar::Int(i) => out.dec_i64(i),
		MapScalar::LongInt(i) => out.hex_i128(i),
		MapScalar::Size(s) => out.hex_isize(s),
		MapScalar::Uint(i) => out.dec_u64(i),
		MapScalar::LongUint(u) => out.hex_u128(u),
		MapScalar::Usize(u) => out.hex_usize(u),
		MapScalar::Float(f) => out.dec_f64(f),
	}
}

/// Serializes a [`MapValue`]s for [`OutputFormat::Compact`] into a [`Writer`].
pub fn write_value<'f, W: Writer, C: StringPoolContainer<'f>>(out: &mut W, container: &'f C, val: &MapValue) {
	match val {
		MapValue::Scalar(s) => write_scalar(out, container, s),
		MapValue::List(ss) => {
			out.u8(b'[');
			for i in 0..ss.len() {
				if i != 0 {
					out.str(", ");
				}
				write_scalar(out, container, &ss[i]);
			}
			out.u8(b']');
		}
		MapValue::Map(keys, ss) => {
			out.u8(b'{');
			for i in 0..keys.len() {
				if i != 0 {
					out.str(", ");
				}
				write_scalar(out, container, &keys[i]);
				out.str(": ");
				write_scalar(out, container, &ss[i]);
			}
			out.u8(b'}');
		}
	}
}

/// Serializes a [`LogUpdate`] as [`OutputFormat::Compact`] into a [`Writer`].
pub fn write<W: Writer>(out: &mut W, time_format: &Format, update: &LogUpdate) {
	// build output header: "timestamp [level] message"
	out.timestamp(update.when(), time_format);
	out.str(" [");
	out.str(update.level().as_short_str());
	out.str("] ");
	out.str(update.message());

	// append fields: " key=value"
	for (key, val) in update.attribute_iter() {
		out.space();
		out.str(key);
		out.u8(b'=');
		write_value(out, update, &val);
	}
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
			(MapScalar::None, "<none>"),
			(MapScalar::Bool(true), "true"),
			(MapScalar::StringIndex(str_a_start, str_a_end), "\"\""),
			(MapScalar::StringIndex(str_b_start, str_b_end), "\"abcd 1234\""),
			(MapScalar::StringIndex(str_c_start, str_c_end), "\"quiz\\u{e1}s\\n\\\"lala\\\"\""),
			(MapScalar::Int(-123), "-123"),
			(MapScalar::LongInt(-12345678901234567), "-0x2bdc545d6b4b87"),
			(MapScalar::Size(89801234567890123), "0x13f09bf3ecf84cb"),
			(MapScalar::Int(123456), "123456"),
			(MapScalar::LongUint(12345678901234567), "0x2bdc545d6b4b87"),
			(MapScalar::Usize(89801234567890123), "0x13f09bf3ecf84cb"),
			(MapScalar::Float(-1.2345), "-1.2345"),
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
			(MapValue::Scalar(MapScalar::None), "<none>"),
			(MapValue::Scalar(MapScalar::Bool(true)), "true"),
			(MapValue::Scalar(MapScalar::Usize(89801234567890123)), "0x13f09bf3ecf84cb"),
			(
				MapValue::List(&[
					MapScalar::Bool(false),
					MapScalar::StringIndex(str_a_start, str_a_end),
					MapScalar::Int(-123),
					MapScalar::None,
					MapScalar::Usize(89801234567890123),
					MapScalar::Float(5678901.2345),
				]),
				"[false, \"abcd 1234\", -123, <none>, 0x13f09bf3ecf84cb, 5678901.2345]",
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
				"{\"key_a\": false, \"key_b\": -123, \"key_c\": 456.789}",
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
		attrs.insert("an_int", Value::from(123));
		attrs.insert("a_float", Value::from(-456.789));
		attrs.insert("some_string", Value::from("hi there!"));
		attrs.insert("nothing", Value::from(None::<f32>));
		attrs.insert("a_list", Value::from(&[Scalar::from(349834934_usize), Scalar::from(true)]));
		attrs.insert("a_map", Value::from((&[Scalar::from("key #1"), Scalar::from("key #2")], &[Scalar::from(false), Scalar::from("weee")])));

		let when = Timestamp::try_from((2026, 4, 12, 17, 56, 39, 123, 456)).expect("failed to initialize timestamp");
		let update = LogUpdate::from((&when, Level::Warning, 2, "test compact update ❤️", &attrs));

		let time_format = &ntime::Format::Timestamp(ntime::Precision::Nanoseconds);
		let want = "1776016599123000456 [WRN] test compact update ❤\u{fe0f} an_int=123 a_float=-456.789 some_string=\"hi there!\" nothing=<none> a_list=[0x14da0eb6, true] a_map={\"key #1\": false, \"key #2\": \"weee\"}";

		let mut buf = MemWriter::new();
		write(&mut buf, time_format, &update);
		assert_eq!(buf.as_slice(), want.as_bytes());
	}
}
