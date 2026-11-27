//! [Format]ter for JSON output.
//!
//! Outputs one map per log entry:
//! `{"timestamp":123456,"level":"info","message":"some log message","key_1":value_1,"key_2":[value_3, value_4]}`

use ntime::Format;
use std::io;

use crate::attributes::{Scalar, StringIndexContainer, Value};
use crate::constant::{ATTRIBUTE_KEY_MESSAGE, DEFAULT_LOG_DELIMITER_STRING};
use crate::encoding;
use crate::format::{FormatterConfig, OutputFormat};
use crate::sink::LogUpdate;

/// Returns a default [`FormatterConfig`] for [`OutputFormat::Json`].
pub fn default_format_config() -> FormatterConfig {
	FormatterConfig {
		format: OutputFormat::Json,
		time_format: ntime::Format::Timestamp(ntime::Precision::Milliseconds),
		delimiter: DEFAULT_LOG_DELIMITER_STRING.into(),
	}
}

/// Serializes a [`Scalar`] for [`OutputFormat::Json`] into a [`io::Write`].
pub fn write_scalar<W: io::Write>(out: &mut W, update: &LogUpdate, s: &Scalar) -> io::Result<()> {
	match s {
		Scalar::None => write!(out, "null"),
		Scalar::Bool(b) => write!(out, "{}", b),
		Scalar::String(s, escape) => encoding::write_quoted_str(out, s.as_str(), if *escape { &encoding::Mode::Rfc8259 } else { &encoding::Mode::Utf8 }),
		Scalar::StringSlice(s, escape) => encoding::write_quoted_str(out, s, if *escape { &encoding::Mode::Rfc8259 } else { &encoding::Mode::Utf8 }),
		Scalar::StringIndex(idx, escape) => encoding::write_quoted_str(out, update.str_by_idx(*idx), if *escape { &encoding::Mode::Rfc8259 } else { &encoding::Mode::Utf8 }),
		Scalar::Int(i) => write!(out, "{}", i),
		Scalar::LongInt(i) => write!(out, "{}", i),
		Scalar::Size(s) => write!(out, "{}", s),
		Scalar::Uint(i) => write!(out, "{}", i),
		Scalar::LongUint(u) => write!(out, "{}", u),
		Scalar::Usize(s) => write!(out, "{}", s),
		Scalar::Float(f) => {
			if f.is_infinite() || f.is_nan() {
				write!(out, "null")
			} else {
				write!(out, "{0:e}", f)
			}
		}
	}?;

	Ok(())
}

/// Serializes a [`Value`] for [`OutputFormat::Json`] into a [`io::Write`].
pub fn write_value<W: io::Write>(out: &mut W, update: &LogUpdate, val: &Value) -> io::Result<()> {
	match val {
		Value::Scalar(s) => write_scalar(out, update, s),
		Value::List(ss) => {
			write!(out, "[")?;
			for i in 0..ss.len() {
				if i != 0 {
					write!(out, ",")?;
				}
				write_scalar(out, update, &ss[i])?;
			}
			write!(out, "]")
		}
		Value::Map(keys, ss) => {
			write!(out, "{{")?;
			for i in 0..keys.len() {
				if i != 0 {
					write!(out, ",")?;
				}
				write_scalar(out, update, &keys[i])?;
				write!(out, ":")?;
				write_scalar(out, update, &ss[i])?;
			}
			write!(out, "}}")
		}
	}
}

/// Serializes a [`LogUpdate`] as [`OutputFormat::Json`] into a [`io::Write`].
pub fn write<T: io::Write>(out: &mut T, time_format: &Format, time_key: &str, update: &LogUpdate) -> io::Result<()> {
	// build output header
	match time_format.to_integer_for(update.when()) {
		Some(timestamp_int) => write!(
			out,
			"{{\"{time_key}\":{timestamp_int},\"level\":\"{level}\",\"{msg_key}\":",
			level = update.level().as_str(),
			msg_key = ATTRIBUTE_KEY_MESSAGE,
		)?,
		None => {
			write!(out, "{{\"{time_key}\":\"")?;
			update.when().write(out, time_format)?;
			write!(out, "\",\"level\":\"{level}\",\"{msg_key}\":", level = update.level().as_str(), msg_key = ATTRIBUTE_KEY_MESSAGE,)?;
		}
	}

	encoding::write_quoted_str(out, update.message(), &encoding::Mode::Rfc8259)?;

	// append fields
	for (key, val) in update.attribute_iter() {
		write!(out, ",\"{key}\":")?;
		write_value(out, update, &val)?;
	}
	write!(out, "}}")?;

	Ok(())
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
			let mut out = Vec::new();

			let when = Timestamp::now();
			let attrs = Map::new();
			let update = LogUpdate::from((&when, &attrs));

			assert!(write_scalar(&mut out, &update, &s).is_ok());
			assert_eq!(String::from_utf8(out).unwrap(), String::from(want), "{}", s);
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
			let mut out = Vec::new();

			let when = Timestamp::now();
			let attrs = Map::new();
			let update = LogUpdate::from((&when, &attrs));

			assert!(write_value(&mut out, &update, &v).is_ok());
			assert_eq!(String::from_utf8(out).unwrap(), want);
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
		let mut out = Vec::new();
		assert!(write(&mut out, time_format, time_key, &update).is_ok());
		assert_eq!(String::from_utf8(out).unwrap(), String::from(want));
	}
}
