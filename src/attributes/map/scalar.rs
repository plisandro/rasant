use std::fmt;

use crate::attributes::container::StringPoolContainer;

/// Output scalar definitions for all log sinks.
///
/// These are effectively a subset of [`Scalar`][crate::attributes::Scalar], and
/// optimized for handling within ['Map'][crate::attributes::map::Map]s.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum MapScalar {
	/// An empty value.
	None,
	/// A [`bool`]ean.
	Bool(bool),
	/// An indexed string, stored in a string pool - f.ex. an attribute [`Map`][crate::attributes::map::Map].
	StringIndex(usize, usize),
	/// A static [`&str`]ing.
	StringStatic(&'static str),
	/// An integer, internally stored as a [`i64`].
	Int(i64),
	/// A long integer, internally stored as a [`i128`].
	LongInt(i128),
	/// A pointer-sized integer, stored as a [`isize`].
	Size(isize),
	/// An unsigned integer, internally stored as a [`u64`].
	Uint(u64),
	/// An unsigned long integer, internally stored as a [`i128`].
	LongUint(u128),
	/// A pointer-sized unsigned integer, stored as a [`usize`].
	Usize(usize),
	/// A float, internally stored as a [`f64`].
	Float(f64),
}

/* ----------------------- Implementations ----------------------- */

impl fmt::Display for MapScalar {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		match &self {
			Self::None => write!(f, "<none>"),
			Self::Bool(b) => write!(f, "{}", b),
			Self::StringIndex(start, end) => write!(f, "<indexed string [{start};{end}]>"),
			Self::StringStatic(s) => write!(f, "\"{}\"", s),
			Self::Int(i) => write!(f, "{}", i),
			Self::LongInt(i) => {
				if *i < 1 {
					write!(f, "-0x{:x}", -i)
				} else {
					write!(f, "0x{:x}", i)
				}
			}
			Self::Size(s) => {
				if *s < 1 {
					write!(f, "-0x{:x}", -s)
				} else {
					write!(f, "0x{:x}", s)
				}
			}
			Self::Uint(i) => write!(f, "{}", i),
			Self::LongUint(u) => write!(f, "0x{:x}", u),
			Self::Usize(u) => write!(f, "0x{:x}", u),
			Self::Float(fl) => write!(f, "{}", fl),
		}
	}
}

impl<'i> MapScalar {
	/// Writes a raw string representation of a [`MapScalar`] into an [`fmt::Write`].
	pub fn write_fmt_raw<W: fmt::Write, C: StringPoolContainer<'i>>(&self, out: &mut W, container: &'i C) -> fmt::Result {
		match self {
			Self::None => write!(out, "<none>"),
			Self::Bool(b) => write!(out, "{}", b),
			Self::StringIndex(start, end) => write!(out, "{}", container.str_by_idx_refs(start, end)),
			Self::StringStatic(s) => write!(out, "{}", s),
			Self::Int(i) => write!(out, "{}", i),
			Self::LongInt(i) => {
				if *i < 1 {
					write!(out, "-0x{:x}", -i)
				} else {
					write!(out, "0x{:x}", i)
				}
			}
			Self::Size(s) => {
				if *s < 1 {
					write!(out, "-0x{:x}", -s)
				} else {
					write!(out, "0x{:x}", s)
				}
			}
			Self::Uint(i) => write!(out, "{}", i),
			Self::LongUint(u) => write!(out, "0x{:x}", u),
			Self::Usize(u) => write!(out, "0x{:x}", u),
			Self::Float(fl) => write!(out, "{}", fl),
		}
	}

	/// Writes a string representation of a [`MapScalar`] into an [`fmt::Write`].
	pub fn write_fmt<W: fmt::Write, C: StringPoolContainer<'i>>(&self, out: &mut W, container: &'i C) -> fmt::Result {
		match self {
			Self::StringIndex(start, end) => write!(out, "\"{}\"", container.str_by_idx_refs(start, end).escape_default()),
			Self::StringStatic(s) => write!(out, "\"{}\"", s.escape_default()),
			_ => self.write_fmt_raw(out, container),
		}
	}

	/// Serializes a [`MapScalar`] into a pre-existing [`String`], whose contents are overwritten.
	pub fn into_string<C: StringPoolContainer<'i>>(&self, out: &mut String, container: &'i C) {
		out.clear();
		self.write_fmt(out, container).expect("failed to serialize MapScalar into_string()");
	}

	/// Serializes a raw [`MapScalar`] into a pre-existing [`String`], whose contents are overwritten.
	pub fn into_raw_string<C: StringPoolContainer<'i>>(&self, out: &mut String, container: &'i C) {
		out.clear();
		self.write_fmt_raw(out, container).expect("failed to serialize MapScalar into_raw_string()");
	}
}

/* ----------------------- Tests ----------------------- */

#[cfg(test)]
mod tests {
	use super::*;
	use crate::attributes::container::FixedStringPool;

	#[test]
	fn to_string() {
		for tc in [
			(MapScalar::None, "<none>"),
			(MapScalar::Bool(true), "true"),
			(MapScalar::Bool(false), "false"),
			(MapScalar::StringIndex(3, 10), "<indexed string [3;10]>"),
			(MapScalar::StringStatic("lalala"), "\"lalala\""),
			(MapScalar::Int(-123), "-123"),
			(MapScalar::Int(456), "456"),
			(MapScalar::LongInt(-12345678901234567), "-0x2bdc545d6b4b87"),
			(MapScalar::LongInt(89801234567890123), "0x13f09bf3ecf84cb"),
			(MapScalar::Size(-12345678901234567), "-0x2bdc545d6b4b87"),
			(MapScalar::Size(89801234567890123), "0x13f09bf3ecf84cb"),
			(MapScalar::Uint(123456), "123456"),
			(MapScalar::LongUint(12345678901234567), "0x2bdc545d6b4b87"),
			(MapScalar::Usize(89801234567890123), "0x13f09bf3ecf84cb"),
			(MapScalar::Float(-1.2345), "-1.2345"),
			(MapScalar::Float(6.78901), "6.78901"),
		] {
			let (s, want): (MapScalar, &str) = tc;

			assert_eq!(s.to_string(), want);
		}
	}

	#[test]
	fn into_string() {
		let mut container = FixedStringPool::new();
		let (str_a_start, str_a_end) = container.add("");
		let (str_b_start, str_b_end) = container.add("abcd 1234");
		let (str_c_start, str_c_end) = container.add("declaró\nen\tcontra");

		for tc in [
			(MapScalar::None, "<none>", "<none>"),
			(MapScalar::Bool(true), "true", "true"),
			(MapScalar::Bool(false), "false", "false"),
			(MapScalar::StringIndex(str_a_start, str_a_end), "\"\"", ""),
			(MapScalar::StringIndex(str_b_start, str_b_end), "\"abcd 1234\"", "abcd 1234"),
			(MapScalar::StringIndex(str_c_start, str_c_end), "\"declar\\u{f3}\\nen\\tcontra\"", "declaró\nen\tcontra"),
			(MapScalar::StringStatic("lalala"), "\"lalala\"", "lalala"),
			(MapScalar::Int(-123), "-123", "-123"),
			(MapScalar::Int(456), "456", "456"),
			(MapScalar::LongInt(-12345678901234567), "-0x2bdc545d6b4b87", "-0x2bdc545d6b4b87"),
			(MapScalar::LongInt(89801234567890123), "0x13f09bf3ecf84cb", "0x13f09bf3ecf84cb"),
			(MapScalar::Size(-12345678901234567), "-0x2bdc545d6b4b87", "-0x2bdc545d6b4b87"),
			(MapScalar::Size(89801234567890123), "0x13f09bf3ecf84cb", "0x13f09bf3ecf84cb"),
			(MapScalar::Uint(123456), "123456", "123456"),
			(MapScalar::LongUint(12345678901234567), "0x2bdc545d6b4b87", "0x2bdc545d6b4b87"),
			(MapScalar::Usize(89801234567890123), "0x13f09bf3ecf84cb", "0x13f09bf3ecf84cb"),
			(MapScalar::Float(-1.2345), "-1.2345", "-1.2345"),
			(MapScalar::Float(6.78901), "6.78901", "6.78901"),
		] {
			let (s, want, want_raw): (MapScalar, &str, &str) = tc;

			let mut out = String::from("lalalala!");
			let mut out_raw = String::from("lalalala!");

			s.into_string(&mut out, &container);
			s.into_raw_string(&mut out_raw, &container);
			assert_eq!(out, want);
			assert_eq!(out_raw, want_raw);
		}
	}
}
