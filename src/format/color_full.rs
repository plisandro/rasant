//! [Format]ter for colorized full text output.
//!
//! Outputs multiple lines (fixed attributes, ephemeral attributes, message)
//! per hierarchical log entry.
//!
//! ```text
//! 2026-01-02 15:16:17.890 WARNING fixed_key_1=value_1
//!                                 ephemeral_key_2=[value_2, value_3]
//!                                 some log message
//! ```

use ntime::Format;

use crate::attributes::container::StringPoolContainer;
use crate::attributes::map::MapValue;
use crate::attributes::metadata::{Metadata, MetadataField, MetadataImpl};
use crate::console::Color;
use crate::constant::{
	DEFAULT_LOG_DELIMITER_STRING, FORMAT_FULL_DEPTH_ELLIPSIS, FORMAT_FULL_DEPTH_ELLIPSIS_LENGTH, FORMAT_FULL_DEPTH_SEPARATOR, FORMAT_FULL_DEPTH_SEPARATOR_LENGTH, FORMAT_FULL_MAX_DEPTH,
	LEVEL_LONG_NAME_MAX_LENGTH,
};
use crate::format::color_compact;
use crate::format::compact;
use crate::format::{FormatterConfig, OutputFormat};
use crate::log_update::{LogDepth, LogUpdate};
use crate::write::Writer;

/// Returns a default [`FormatterConfig`] for [`OutputFormat::ColorFull`].
pub fn default_format_config() -> FormatterConfig {
	FormatterConfig {
		format: OutputFormat::ColorFull,
		time_format: Format::DateTime(ntime::Timezone::Local, ntime::Precision::Milliseconds),
		delimiter: DEFAULT_LOG_DELIMITER_STRING.into(),
	}
}

/// Serializes a [`MapValue`] for [`OutputFormat::ColorFull`] into a [`Writer`].
fn write_value<'f, W: Writer, C: StringPoolContainer<'f>>(out: &mut W, container: &'f C, val: &MapValue) {
	compact::write_value(out, container, val);
}

/// Serializes a key:[`MapValue`] attribute for [`OutputFormat::ColorFull`] into a [`Writer`].
fn write_attribute<'f, W: Writer, C: StringPoolContainer<'f>>(out: &mut W, container: &'f C, key: &str, val: &MapValue, meta: Metadata) {
	out.space();
	out.str(color_compact::key_color(meta).to_escape_str());
	out.str(key);
	out.u8(b'=');
	out.str(color_compact::val_color(meta).to_escape_str());
	write_value(out, container, val);
}

// Compute spacer length based on the [`LogDepth`] for a [`LogUpdate`].
fn depth_spacer_len(depth: LogDepth) -> usize {
	if depth <= FORMAT_FULL_MAX_DEPTH {
		return depth as usize * FORMAT_FULL_DEPTH_SEPARATOR_LENGTH;
	}

	FORMAT_FULL_DEPTH_ELLIPSIS_LENGTH + (FORMAT_FULL_MAX_DEPTH - 1) as usize * FORMAT_FULL_DEPTH_SEPARATOR_LENGTH
}

// Write a spacer based on the [`LogDepth`] for a [`LogUpdate`].
fn write_depth_spacer<W: Writer>(out: &mut W, depth: LogDepth) {
	if depth <= FORMAT_FULL_MAX_DEPTH {
		for _ in 0..depth {
			out.str(FORMAT_FULL_DEPTH_SEPARATOR);
		}
		return;
	}

	let half: LogDepth = FORMAT_FULL_MAX_DEPTH / 2;

	for _ in 0..half {
		out.str(FORMAT_FULL_DEPTH_SEPARATOR);
	}
	out.str(Color::BrightBlack.to_escape_str());
	out.str(FORMAT_FULL_DEPTH_ELLIPSIS);
	for _ in 0..FORMAT_FULL_MAX_DEPTH - half - 1 {
		out.str(FORMAT_FULL_DEPTH_SEPARATOR);
	}
}

/// Serializes a [`LogUpdate`] as [`OutputFormat::ColorFull`] into a [`Writer`].
pub fn write<W: Writer>(out: &mut W, delimiter: &Vec<u8>, time_format: &Format, update: &LogUpdate) {
	// compute header length to properly align all log output lines
	// "<time str> WARNING" + <depth spacer>
	let header_len: usize = update.when().string_len_as(time_format) + 8 + depth_spacer_len(*update.depth());

	// write header
	out.str(Color::White.to_escape_str());
	out.timestamp(update.when(), time_format);
	out.space();
	out.str(update.level().color().to_escape_str());
	out.str_right_padded(update.level().as_long_str(), b' ', LEVEL_LONG_NAME_MAX_LENGTH);
	write_depth_spacer(out, *update.depth());

	// output fixed attributes on the first line, if any...
	let mut wrote: bool = false;
	for (key, val, meta) in update.attribute_full_iter() {
		if !meta.get(MetadataField::Ephemeral) {
			write_attribute(out, update, key, &val, meta);
			wrote = true
		}
	}
	if wrote {
		out.bytes(delimiter.as_slice());
		out.u8_repeated(b' ', header_len);
	}

	// ...ephemeral attributes on a second line, if any...
	wrote = false;
	for (key, val, meta) in update.attribute_full_iter() {
		if meta.get(MetadataField::Ephemeral) {
			write_attribute(out, update, key, &val, meta);
			wrote = true;
		}
	}
	if wrote {
		out.bytes(delimiter.as_slice());
		out.u8_repeated(b' ', header_len);
	}

	// ...then the message body.
	out.space();
	out.str(color_compact::message_color(update).to_escape_str());
	out.str(update.message());
	out.str(Color::Default.to_escape_str())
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
	use crate::level::Level;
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
					MapScalar::Usize(89801234567890123),
					MapScalar::Float(5678901.2345),
				]),
				"[false, \"abcd 1234\", -123, 0x13f09bf3ecf84cb, 5678901.2345]",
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
		attrs.insert_ephemeral("a_set", Value::from(&[Scalar::from(349834934_usize), Scalar::from(true)]));
		attrs.insert("nothing", Value::from(None::<bool>));

		let when = Timestamp::try_from((2026, 4, 12, 17, 56, 39, 123, 456)).expect("failed to initialize timestamp");

		for tc in [
			(
				false,
				LogUpdate::from((&when, Level::Warning, 0, "test full, no depth", &attrs)),
				"1776016599123000456 WARNING an_int=123 some_string=\"hi there!\" nothing=<none>
                            a_float=-456.789 a_set=[0x14da0eb6, true]
                            test full, no depth",
			),
			(
				true,
				LogUpdate::from((&when, Level::Warning, 0, "test full, no depth", &attrs)),
				"\u{1b}[37m1776016599123000456 \u{1b}[33mWARNING \u{1b}[96man_int=\u{1b}[37m123 \u{1b}[96msome_string=\u{1b}[37m\"hi there!\" \u{1b}[96mnothing=\u{1b}[37m<none>
                            \u{1b}[36ma_float=\u{1b}[37m-456.789 \u{1b}[36ma_set=\u{1b}[37m[0x14da0eb6, true]
                            \u{1b}[97mtest full, no depth\u{1b}[0m",
			),
			(
				false,
				LogUpdate::from((&when, Level::Info, 3, "test full, half depth", &attrs)),
				"1776016599123000456 INFO             an_int=123 some_string=\"hi there!\" nothing=<none>
                                     a_float=-456.789 a_set=[0x14da0eb6, true]
                                     test full, half depth",
			),
			(
				true,
				LogUpdate::from((&when, Level::Info, 3, "test full, half depth", &attrs)),
				"\u{1b}[37m1776016599123000456 \u{1b}[32mINFO             \u{1b}[96man_int=\u{1b}[37m123 \u{1b}[96msome_string=\u{1b}[37m\"hi there!\" \u{1b}[96mnothing=\u{1b}[37m<none>
                                     \u{1b}[36ma_float=\u{1b}[37m-456.789 \u{1b}[36ma_set=\u{1b}[37m[0x14da0eb6, true]
                                     \u{1b}[97mtest full, half depth\u{1b}[0m",
			),
			(
				false,
				LogUpdate::from((&when, Level::Panic, 7, "test full, over max depth", &attrs)),
				"1776016599123000456 PANIC        ...       an_int=123 some_string=\"hi there!\" nothing=<none>
                                           a_float=-456.789 a_set=[0x14da0eb6, true]
                                           test full, over max depth",
			),
			(
				true,
				LogUpdate::from((&when, Level::Panic, 7, "test full, over max depth", &attrs)),
				"\u{1b}[37m1776016599123000456 \u{1b}[35mPANIC        \u{1b}[90m...       \u{1b}[96man_int=\u{1b}[37m123 \u{1b}[96msome_string=\u{1b}[37m\"hi there!\" \u{1b}[96mnothing=\u{1b}[37m<none>
                                           \u{1b}[36ma_float=\u{1b}[37m-456.789 \u{1b}[36ma_set=\u{1b}[37m[0x14da0eb6, true]
                                           \u{1b}[97mtest full, over max depth\u{1b}[0m",
			),
		] {
			let (enable, update, want) = tc;

			console::mocks::with_colorterm(enable, || {
				let delimiter: Vec<u8> = b"\n".to_vec();
				let time_format = &Format::Timestamp(Precision::Nanoseconds);
				let mut buf = MemWriter::new();

				write(&mut buf, &delimiter, time_format, &update);
				assert_eq!(buf.as_slice(), want.as_bytes());
			});
		}
	}
}
