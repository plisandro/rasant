//! [Format]ter for JSON output.
//!
//! Outputs one map per log entry:
//! `{"timestamp":123456,"level":"info","message":"some log message","key_1":value_1,"key_2":[value_3, value_4]}`

use ntime::Format;

use crate::attributes::{Scalar, StringIndexContainer, Value};
use crate::constant::{ATTRIBUTE_KEY_MESSAGE, DEFAULT_LOG_DELIMITER_STRING};
use crate::encoding;
use crate::format::{FormatterConfig, OutputFormat};
use crate::sink::LogUpdate;
use crate::write::IoWriter;

/// Returns a default [`FormatterConfig`] for [`OutputFormat::Json`].
pub fn default_format_config() -> FormatterConfig {
	FormatterConfig {
		format: OutputFormat::Json,
		time_format: ntime::Format::Timestamp(ntime::Precision::Milliseconds),
		delimiter: DEFAULT_LOG_DELIMITER_STRING.into(),
	}
}

/// Serializes a [`Scalar`] for [`OutputFormat::Json`] into a [`IoWriter`].
pub fn write_scalar(out: &mut IoWriter, update: &LogUpdate, s: &Scalar) {
	match s {
		Scalar::None => out.str("null"),
		Scalar::Bool(b) => out.bool(b),
		// TODO: improve encoding handling. unwraping here is safe as IoWritter's write() is infallible.
		Scalar::String(s, escape) => encoding::write_quoted_str(out, s.as_str(), if *escape { &encoding::Mode::Rfc8259 } else { &encoding::Mode::Utf8 }).unwrap(),
		Scalar::StringSlice(s, escape) => encoding::write_quoted_str(out, s, if *escape { &encoding::Mode::Rfc8259 } else { &encoding::Mode::Utf8 }).unwrap(),
		Scalar::StringIndex(idx, escape) => encoding::write_quoted_str(out, update.str_by_idx(*idx), if *escape { &encoding::Mode::Rfc8259 } else { &encoding::Mode::Utf8 }).unwrap(),
		Scalar::Int(i) => out.dec_i64(i),
		Scalar::LongInt(i) => out.dec_i128(i),
		Scalar::Size(s) => out.dec_isize(s),
		Scalar::Uint(u) => out.dec_u64(u),
		Scalar::LongUint(u) => out.dec_u128(u),
		Scalar::Usize(s) => out.dec_usize(s),
		Scalar::Float(f) => {
			if f.is_infinite() || f.is_nan() {
				out.str("null")
			} else {
				out.dec_f64_exp(f)
			}
		}
	}
}

/// Serializes a [`Value`] for [`OutputFormat::Json`] into a [`IoWriter`].
pub fn write_value(out: &mut IoWriter, update: &LogUpdate, val: &Value) {
	match val {
		Value::Scalar(s) => write_scalar(out, update, s),
		Value::List(ss) => {
			out.u8(b'[');
			for i in 0..ss.len() {
				if i != 0 {
					out.u8(b',');
				}
				write_scalar(out, update, &ss[i]);
			}
			out.u8(b']');
		}
		Value::Map(keys, ss) => {
			out.u8(b'{');
			for i in 0..keys.len() {
				if i != 0 {
					out.u8(b',');
				}
				write_scalar(out, update, &keys[i]);
				out.u8(b':');
				write_scalar(out, update, &ss[i]);
			}
			out.u8(b'}');
		}
	}
}

/// Serializes a [`LogUpdate`] as [`OutputFormat::Json`] into a [`IoWriter`].
pub fn write(mut out: &mut IoWriter, time_format: &Format, time_key: &str, update: &LogUpdate) {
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
			// TODO: use a dedicated IoWriter method for timestamps. unwrapping here is safe as IoWriter's write() is infallible.
			update.when().write(&mut out, time_format).unwrap();
			out.str("\",\"level\":\"");
		}
	}
	out.str(update.level().as_str());
	out.str("\",\"");
	out.str(ATTRIBUTE_KEY_MESSAGE);
	out.str("\":");
	// TODO: improve encoding handling. unwraping here is safe as IoWritter's write() is infallible.
	encoding::write_quoted_str(&mut out, update.message(), &encoding::Mode::Rfc8259).unwrap();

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

	use crate::attributes::{Map, Scalar, Value};
	use crate::level::Level;
	use ntime::Timestamp;

	#[test]
	fn serialize_scalar() {
		for tc in [
			(Scalar::from(None::<bool>), "null"),
			(Scalar::from(true), "true"),
			(Scalar::from(""), "\"\""),
			(Scalar::from("abcd 1234"), "\"abcd 1234\""),
			(Scalar::from("quizás\n\"lala\""), "\"quizás\\u000a\\u0022lala\\u0022\""),
			(Scalar::from(-123), "-123"),
			(Scalar::from(-12345678901234567_i128), "-12345678901234567"),
			(Scalar::from(89801234567890123_i128), "89801234567890123"),
			(Scalar::from(-12345678901234567_isize), "-12345678901234567"),
			(Scalar::from(89801234567890123_isize), "89801234567890123"),
			(Scalar::from(123456), "123456"),
			(Scalar::from(12345678901234567_u128), "12345678901234567"),
			(Scalar::from(89801234567890123_usize), "89801234567890123"),
			(Scalar::from(-1234.56789012345), "-1.23456789012345e3"),
			(Scalar::from(5678901.2345), "5.6789012345e6"),
			(Scalar::from(f64::INFINITY), "null"),
			(Scalar::from(f64::NEG_INFINITY), "null"),
			(Scalar::from(f64::NAN), "null"),
		] {
			let (s, want): (Scalar, &str) = tc;
			let mut out = IoWriter::new(Vec::<u8>::new());

			let when = Timestamp::now();
			let attrs = Map::new();
			let update = LogUpdate::from((&when, &attrs));

			write_scalar(&mut out, &update, &s);
			assert_eq!(out.into_string().unwrap(), String::from(want));
		}
	}

	#[test]
	fn serialize_value() {
		for tc in [
			(Value::from(None::<i32>), "null"),
			(Value::from(true), "true"),
			(Value::from(89801234567890123_usize), "89801234567890123"),
			(
				Value::from(&[
					Scalar::from(false),
					Scalar::from("abcd 1234"),
					Scalar::from(123),
					Scalar::from(-89801234567890123_isize),
					Scalar::from(5678901.2345),
				]),
				"[false,\"abcd 1234\",123,-89801234567890123,5.6789012345e6]",
			),
			(
				Value::from((
					&[Scalar::from("key_a"), Scalar::from("key_b"), Scalar::from("key_c")],
					&[Scalar::from(false), Scalar::from(-123), Scalar::from(456.789)],
				)),
				"{\"key_a\":false,\"key_b\":-123,\"key_c\":4.56789e2}",
			),
		] {
			let (v, want): (Value, &str) = tc;
			let mut out = IoWriter::new_bytes();

			let when = Timestamp::now();
			let attrs = Map::new();
			let update = LogUpdate::from((&when, &attrs));

			write_value(&mut out, &update, &v);
			assert_eq!(out.into_string().unwrap(), want);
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

		let want = "{\"timestamp\":1776016599123000456,\"level\":\"warning\",\"message\":\"test JSON update ❤\u{fe0f}\",\"an_int\":123,\"a_float\":-4.56789e2,\"some_string\":\"hi there! \\u005co\\u002f\",\"nothing\":null,\"a_list\":[349834934,true],\"a_map\":{\"key #1\":false,\"key #2\":\"weee\"}}";
		let mut out = IoWriter::new_bytes();

		write(&mut out, time_format, time_key, &update);
		assert_eq!(out.into_string().unwrap(), String::from(want));
	}
}
