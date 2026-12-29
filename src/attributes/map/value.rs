use std::fmt;

use crate::attributes::container::StringPoolContainer;
use crate::attributes::map::MapScalar;

/// Output value definition for all log operations.
///
/// Mirrors [`Value`][crate::attributes::Value], but optimized for handling
/// [`MapScalar`]s within ['Map'][crate::attributes::map::Map]s.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum MapValue<'e> {
	/// A single [`MapScalar`] value.
	Scalar(MapScalar),
	/// An ordered set of [`MapScalar`] values.
	List(&'e [MapScalar]),
	/// A map-like ordered set of { [`MapScalar`] -> [`MapScalar`] } value tuples.
	Map(&'e [MapScalar], &'e [MapScalar]),
}

/* ----------------------- Implementations ----------------------- */

impl<'i> fmt::Display for MapValue<'i> {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		match &self {
			Self::Scalar(s) => write!(f, "{}", s),
			Self::List(ss) => {
				write!(f, "[")?;
				for i in 0..ss.len() {
					if i != 0 {
						write!(f, ", ")?;
					}
					write!(f, "{}", ss[i])?;
				}
				write!(f, "]")
			}
			Self::Map(keys, ss) => {
				write!(f, "{{")?;
				for i in 0..keys.len() {
					if i != 0 {
						write!(f, ", ")?;
					}
					write!(f, "{}: {}", keys[i], ss[i])?;
				}
				write!(f, "}}")
			}
		}
	}
}

impl<'i> MapValue<'i> {
	/// Writes a string representation of a [`MapValue`] into an [`fmt::Write`].
	pub fn write_fmt<W: fmt::Write, C: StringPoolContainer<'i>>(&self, out: &mut W, container: &'i C) -> fmt::Result {
		match &self {
			Self::Scalar(s) => s.write_fmt(out, container),
			Self::List(ss) => {
				write!(out, "[")?;
				for i in 0..ss.len() {
					if i != 0 {
						write!(out, ", ")?;
					}
					ss[i].write_fmt(out, container)?;
				}
				write!(out, "]")
			}
			Self::Map(keys, ss) => {
				write!(out, "{{")?;
				for i in 0..keys.len() {
					if i != 0 {
						write!(out, ", ")?;
					}
					keys[i].write_fmt(out, container)?;
					write!(out, ": ")?;
					ss[i].write_fmt(out, container)?;
				}
				write!(out, "}}")
			}
		}
	}

	/// Serializes a [`MapScalar`] into a pre-existing [`String`], whose contents are overwritten.
	pub fn into_string<C: StringPoolContainer<'i>>(&self, out: &mut String, container: &'i C) {
		out.clear();
		self.write_fmt(out, container).expect("failed to serialize MapValue into_string()");
	}
}

/* ----------------------- MapValue casting ----------------------- */

// TODO: complete me!

/* ----------------------- Tests ----------------------- */

#[cfg(test)]
mod tests {
	use super::*;

	use crate::attributes::container::FixedStringPool;

	#[test]
	fn to_string() {
		for tc in [
			(MapValue::Scalar(MapScalar::Bool(true)), "true"),
			(MapValue::Scalar(MapScalar::StringIndex(0, 10)), "<indexed string [0;10]>"),
			(MapValue::Scalar(MapScalar::Size(-12345678901234567)), "-0x2bdc545d6b4b87"),
			(MapValue::Scalar(MapScalar::Uint(123456)), "123456"),
			(
				MapValue::List(&[MapScalar::Bool(true), MapScalar::StringIndex(3, 5), MapScalar::Size(-12345678901234567), MapScalar::Uint(123456)]),
				"[true, <indexed string [3;5]>, -0x2bdc545d6b4b87, 123456]",
			),
			(
				MapValue::Map(
					&[MapScalar::Int(123), MapScalar::Int(456), MapScalar::Int(-789)],
					&[MapScalar::Bool(true), MapScalar::StringIndex(6, 9), MapScalar::Size(-111)],
				),
				"{123: true, 456: <indexed string [6;9]>, -789: -0x6f}",
			),
		] {
			let (v, want): (MapValue, &str) = tc;

			assert_eq!(v.to_string(), want);
		}
	}

	#[test]
	fn into_string() {
		let mut container = FixedStringPool::new();
		let (str_a_start, str_a_end) = container.add("");
		let (str_b_start, str_b_end) = container.add("abcd 1234");
		let (str_c_start, str_c_end) = container.add("declaró\nen\tcontra");

		for tc in [
			(MapValue::Scalar(MapScalar::Bool(true)), "true"),
			(MapValue::Scalar(MapScalar::StringIndex(str_a_start, str_a_end)), "\"\""),
			(MapValue::Scalar(MapScalar::Size(-12345678901234567)), "-0x2bdc545d6b4b87"),
			(MapValue::Scalar(MapScalar::Uint(123456)), "123456"),
			(
				MapValue::List(&[
					MapScalar::Bool(true),
					MapScalar::StringIndex(str_b_start, str_b_end),
					MapScalar::Size(-12345678901234567),
					MapScalar::Uint(123456),
				]),
				"[true, \"abcd 1234\", -0x2bdc545d6b4b87, 123456]",
			),
			(
				MapValue::Map(
					&[MapScalar::Int(123), MapScalar::Int(456), MapScalar::Int(-789)],
					&[MapScalar::Bool(true), MapScalar::StringIndex(str_c_start, str_c_end), MapScalar::Size(-111)],
				),
				"{123: true, 456: \"declar\\u{f3}\\nen\\tcontra\", -789: -0x6f}",
			),
		] {
			let (v, want): (MapValue, &str) = tc;

			let mut out = String::from("lalalala!");

			v.into_string(&mut out, &container);
			assert_eq!(out, want);
		}
	}
}
