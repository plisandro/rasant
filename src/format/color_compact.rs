//! [Format]ter for colorized compact text output.
//!
//! Outputs one line per log entry:
//! `2026-01-02 15:16:17.890 INF some log message key_1=value_1 key2=[value_2, value_3]`

use ntime::Format;

use crate::attributes::container::StringPoolContainer;
use crate::attributes::map::MapValue;
use crate::attributes::metadata::{Metadata, MetadataField, MetadataImpl};
use crate::console::Color;
use crate::constant::DEFAULT_LOG_DELIMITER_STRING;
use crate::format::compact;
use crate::format::{FormatterConfig, OutputFormat};
use crate::level::Level;
use crate::log_update::LogUpdate;
use crate::write::Writer;

/// Returns a default [`FormatterConfig`] for [`OutputFormat::ColorCompact`].
pub fn default_format_config() -> FormatterConfig {
	FormatterConfig {
		format: OutputFormat::ColorCompact,
		time_format: Format::DateTime(ntime::Timezone::Local, ntime::Precision::Milliseconds),
		delimiter: DEFAULT_LOG_DELIMITER_STRING.into(),
	}
}

/// Serializes a [`MapValue`] for [`OutputFormat::ColorCompact`] into a [`Writer`].
fn write_value<'f, W: Writer, C: StringPoolContainer<'f>>(out: &mut W, container: &'f C, val: &MapValue) {
	compact::write_value(out, container, val)
}

/// Computes the message color escape string for an [`LogUpdate`]s.
#[inline]
pub fn message_color(update: &LogUpdate) -> Color {
	// update messages above debug are highlighted
	if Level::Debug.includes(update.level()) {
		return Color::White;
	}
	Color::BrightWhite
}

/// Computes the key color escape string given an attribute's [`Metadata`].
#[inline]
pub fn key_color(meta: Metadata) -> Color {
	// non-ephemeral key names are highlighted
	if meta.get(MetadataField::Ephemeral) {
		return Color::Cyan;
	}
	Color::BrightCyan
}

/// Computes the value color escape string given an attribute's [`Metadata`].
#[inline]
pub fn val_color(meta: Metadata) -> Color {
	if meta.get(MetadataField::Error) {
		return Color::BrightRed;
	}
	Color::White
}

/// Serializes a [`LogUpdate`] as [`OutputFormat::ColorCompact`] into a [`Writer`].
pub fn write<W: Writer>(out: &mut W, time_format: &Format, update: &LogUpdate) {
	// build output header: "timestamp level message"
	out.str(Color::White.to_escape_str());
	out.timestamp(update.when(), time_format);
	out.space();
	out.str(update.level().color().to_escape_str());
	out.str(update.level().as_short_str());
	out.space();
	out.str(message_color(update).to_escape_str());
	out.str(update.message());

	// append fields: " key=value"
	for (key, val, meta) in update.attribute_full_iter() {
		out.space();
		out.str(key_color(meta).to_escape_str());
		out.str(key);
		out.u8(b'=');
		out.str(val_color(meta).to_escape_str());
		write_value(out, update, &val);
	}

	// reset console color at the end
	out.str(Color::Default.to_escape_str());
}

/* ----------------------- Tests ----------------------- */

#[cfg(test)]
mod tests {
	use super::*;

	use ntime::{Format, Precision, Timestamp};

	use crate::attributes::container::FixedStringPool;
	use crate::attributes::map::{Map, MapScalar};
	use crate::attributes::{Scalar, Value};
	use crate::console;
	use crate::write::MemWriter;

	#[test]
	fn serialize_value() {
		let mut container = FixedStringPool::new();
		let (str_a_start, str_a_end) = container.add("abcd 1234");
		let (str_b_start, str_b_end) = container.add("key_a");
		let (str_c_start, str_c_end) = container.add("key_b");
		let (str_d_start, str_d_end) = container.add("key_c");

		for tc in [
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
	fn serialize_color() {
		let mut attrs = Map::new();
		attrs.insert("an_int", Value::from(123_i32));
		attrs.insert_ephemeral("a_float", Value::from(-456.789));
		attrs.insert("some_string", Value::from("hi there!"));
		attrs.insert("nothing", Value::from(None::<u32>));
		attrs.insert_ephemeral("a_set", Value::from(&[Scalar::from(349834934_usize), Scalar::from(true)]));

		let when = Timestamp::try_from((2026, 4, 12, 17, 56, 39, 123, 456)).expect("failed to initialize timestamp");
		let update = LogUpdate::from((&when, Level::Warning, 1, "test compact update", &attrs));
		let time_format = &Format::Timestamp(Precision::Nanoseconds);

		for tc in [
			(
				false,
				"1776016599123000456 WRN test compact update an_int=123 a_float=-456.789 some_string=\"hi there!\" nothing=<none> a_set=[0x14da0eb6, true]",
			),
			(
				true,
				"\u{1b}[37m1776016599123000456 \u{1b}[33mWRN \u{1b}[97mtest compact update \u{1b}[96man_int=\u{1b}[37m123 \u{1b}[36ma_float=\u{1b}[37m-456.789 \u{1b}[96msome_string=\u{1b}[37m\"hi there!\" \u{1b}[96mnothing=\u{1b}[37m<none> \u{1b}[36ma_set=\u{1b}[37m[0x14da0eb6, true]\u{1b}[0m",
			),
		] {
			let (enable, want) = tc;

			console::mocks::with_colorterm(enable, || {
				let mut buf = MemWriter::new();

				write(&mut buf, time_format, &update);
				assert_eq!(buf.as_slice(), want.as_bytes());
			})
		}
	}
}
