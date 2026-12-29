use ntime::{Duration, Timestamp};
use std::ffi;
use std::fmt;
use std::net;
use std::path;
use std::thread;

use crate::level::Level;

/// [Scalar] definitions for all log operations.
///
/// Scalars are the basic data units for Rasant, representing a single type, and
/// exposed on the public log API.
#[derive(Clone, Debug, PartialEq)]
pub enum Scalar<'s> {
	/// An empty value.
	None,
	/// A [`bool`]ean.
	Bool(bool),
	/// A single Unicode [`char`].
	Char(char),
	/// An owned [`String`].
	String(String),
	/// A lifetime-bound [`String`].
	StringRef(&'s String),
	/// A lifetime-bound [`&str`]ing.
	Str(&'s str),
	/// A static [`&str`]ing.
	StrStatic(&'static str),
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

impl<'i> fmt::Display for Scalar<'i> {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		match &self {
			Self::None => write!(f, "<none>"),
			Self::Bool(b) => write!(f, "{}", b),
			Self::Char(c) => write!(f, "\"{}\"", c),
			Self::String(s) => write!(f, "\"{}\"", s.as_str().escape_default()),
			Self::StringRef(s) => write!(f, "\"{}\"", s.as_str().escape_default()),
			Self::Str(s) => write!(f, "\"{}\"", s.escape_default()),
			Self::StrStatic(s) => write!(f, "\"{}\"", s.escape_default()),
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

impl<'i> Scalar<'i> {
	/// Writes a raw string representation of a [`Scalar`] into an [`fmt::Write`].
	pub fn write_fmt_raw<W: fmt::Write>(&self, out: &mut W) -> fmt::Result {
		match self {
			Self::None => write!(out, "<none>"),
			Self::Bool(b) => write!(out, "{}", b),
			Self::Char(c) => write!(out, "{}", c),
			Self::String(s) => write!(out, "{}", s.as_str().escape_default()),
			Self::StringRef(s) => write!(out, "{}", s.as_str().escape_default()),
			Self::Str(s) => write!(out, "{}", s.escape_default()),
			Self::StrStatic(s) => write!(out, "{}", s.escape_default()),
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

	/// Writes a string representation of a [`Scalar`] into an [`fmt::Write`].
	pub fn write_fmt<W: fmt::Write>(&self, out: &mut W) -> fmt::Result {
		match self {
			Self::Char(c) => write!(out, "\"{}\"", c),
			Self::String(s) => write!(out, "\"{}\"", s.as_str().escape_default()),
			Self::StringRef(s) => write!(out, "\"{}\"", s.as_str().escape_default()),
			Self::Str(s) => write!(out, "\"{}\"", s.escape_default()),
			Self::StrStatic(s) => write!(out, "\"{}\"", s.escape_default()),
			_ => self.write_fmt_raw(out),
		}
	}

	/// Serializes a [`Scalar`] into a pre-existing [`String`], whose contents are overwritten.
	pub fn into_string(&self, out: &mut String) {
		out.clear();
		self.write_fmt(out).expect("failed to serialize Scalar into_string()");
	}

	/// Serializes a raw [`Scalar`] into a pre-existing [`String`], whose contents are overwritten.
	pub fn into_raw_string(&self, out: &mut String) {
		out.clear();
		self.write_fmt_raw(out).expect("failed to serialize Scalar into_raw_string()");
	}

	/// Creates an array of [`Scalar`]s from a suitable type.
	pub fn to_array<const N: usize, T: ToScalarArray<'i, N>>(v: T) -> [Self; N] {
		v.to_scalar_array()
	}
}

/* ----------------------- Castings ----------------------- */

// Support Option<type> for all castable types.
impl<'i, T: Into<Scalar<'i>>> From<Option<T>> for Scalar<'i>
where
	Scalar<'i>: From<T>,
{
	fn from(ot: Option<T>) -> Self {
		match ot {
			None => Self::None,
			Some(t) => Self::from(t),
		}
	}
}

impl<'i, T: Clone + Into<Scalar<'i>>> From<&Option<T>> for Scalar<'i>
where
	Scalar<'i>: From<T>,
{
	fn from(ot: &Option<T>) -> Self {
		match ot {
			None => Self::None,
			Some(t) => Self::from(t.clone()),
		}
	}
}

// Rust basic data types
macro_rules! cast_type_to_scalar {
	($source_type: ty, $target_scalar: expr) => {
		// <type> to Scalar
		impl<'i> From<$source_type> for Scalar<'i> {
			fn from(x: $source_type) -> Self {
				$target_scalar(x.into())
			}
		}

		// &<type> to Scalar
		impl<'i> From<&$source_type> for Scalar<'i> {
			fn from(x: &$source_type) -> Self {
				$target_scalar((*x).into())
			}
		}
	};
}

cast_type_to_scalar!(bool, Self::Bool);
cast_type_to_scalar!(i8, Self::Int);
cast_type_to_scalar!(i16, Self::Int);
cast_type_to_scalar!(i32, Self::Int);
cast_type_to_scalar!(i64, Self::Int);
cast_type_to_scalar!(i128, Self::LongInt);
cast_type_to_scalar!(isize, Self::Size);
cast_type_to_scalar!(u8, Self::Uint);
cast_type_to_scalar!(u16, Self::Uint);
cast_type_to_scalar!(u32, Self::Uint);
cast_type_to_scalar!(u64, Self::Uint);
cast_type_to_scalar!(u128, Self::LongUint);
cast_type_to_scalar!(usize, Self::Usize);
cast_type_to_scalar!(f32, Self::Float);
cast_type_to_scalar!(f64, Self::Float);

impl<'i> Scalar<'i> {
	// TODO: integrate me with From somehow?
	/// Creates a [`Scalar`] from a lifetime-bound [`&str`]ing.
	pub fn from_str_ref(s: &'i str) -> Self {
		Self::Str(s)
	}
}

impl<'i> From<char> for Scalar<'i> {
	fn from(c: char) -> Self {
		Self::Char(c)
	}
}

impl<'i> From<&char> for Scalar<'i> {
	fn from(c: &char) -> Self {
		Self::Char(*c)
	}
}

impl<'i> From<&'static str> for Scalar<'i> {
	fn from(s: &'static str) -> Self {
		Self::StrStatic(s)
	}
}

// Complex data types
impl<'i> From<String> for Scalar<'i> {
	fn from(s: String) -> Self {
		Self::String(s)
	}
}

impl<'i> From<&'i String> for Scalar<'i> {
	fn from(s: &'i String) -> Self {
		Self::StringRef(s)
	}
}

impl<'i> From<Duration> for Scalar<'i> {
	fn from(d: Duration) -> Self {
		Self::Uint(d.as_secs())
	}
}

impl<'i> From<&Duration> for Scalar<'i> {
	fn from(d: &Duration) -> Self {
		Self::Uint(d.as_secs())
	}
}

impl<'i> From<Timestamp> for Scalar<'i> {
	fn from(t: Timestamp) -> Self {
		Self::Uint(t.as_secs())
	}
}

impl<'i> From<&Timestamp> for Scalar<'i> {
	fn from(t: &Timestamp) -> Self {
		Self::Uint(t.as_secs())
	}
}

impl<'i> From<thread::ThreadId> for Scalar<'i> {
	fn from(t: thread::ThreadId) -> Self {
		Scalar::from(format!("{:?}", t))
	}
}

impl<'i> From<&thread::ThreadId> for Scalar<'i> {
	fn from(t: &thread::ThreadId) -> Self {
		Scalar::from(format!("{:?}", t))
	}
}

impl<'i> From<Level> for Scalar<'i> {
	fn from(l: Level) -> Self {
		Scalar::from(l.as_str())
	}
}

impl<'i> From<&Level> for Scalar<'i> {
	fn from(l: &Level) -> Self {
		Scalar::from(l.as_str())
	}
}

impl<'i> From<net::Ipv4Addr> for Scalar<'i> {
	fn from(a: net::Ipv4Addr) -> Self {
		Scalar::from(a.to_string())
	}
}

impl<'i> From<&net::Ipv4Addr> for Scalar<'i> {
	fn from(a: &net::Ipv4Addr) -> Self {
		Scalar::from(a.to_string())
	}
}

impl<'i> From<net::Ipv6Addr> for Scalar<'i> {
	fn from(a: net::Ipv6Addr) -> Self {
		Scalar::from(a.to_string())
	}
}

impl<'i> From<&net::Ipv6Addr> for Scalar<'i> {
	fn from(a: &net::Ipv6Addr) -> Self {
		Scalar::from(a.to_string())
	}
}

impl<'i> From<net::IpAddr> for Scalar<'i> {
	fn from(a: net::IpAddr) -> Self {
		Scalar::from(a.to_string())
	}
}

impl<'i> From<&net::IpAddr> for Scalar<'i> {
	fn from(a: &net::IpAddr) -> Self {
		Scalar::from(a.to_string())
	}
}

impl<'i> From<net::SocketAddrV4> for Scalar<'i> {
	fn from(a: net::SocketAddrV4) -> Self {
		Scalar::from(a.to_string())
	}
}

impl<'i> From<&net::SocketAddrV4> for Scalar<'i> {
	fn from(a: &net::SocketAddrV4) -> Self {
		Scalar::from(a.to_string())
	}
}

impl<'i> From<net::SocketAddrV6> for Scalar<'i> {
	fn from(a: net::SocketAddrV6) -> Self {
		Scalar::from(a.to_string())
	}
}

impl<'i> From<&net::SocketAddrV6> for Scalar<'i> {
	fn from(a: &net::SocketAddrV6) -> Self {
		Scalar::from(a.to_string())
	}
}

impl<'i> From<net::SocketAddr> for Scalar<'i> {
	fn from(a: net::SocketAddr) -> Self {
		Scalar::from(a.to_string())
	}
}

impl<'i> From<&net::SocketAddr> for Scalar<'i> {
	fn from(a: &net::SocketAddr) -> Self {
		Scalar::from(a.to_string())
	}
}

impl<'i> From<&ffi::OsString> for Scalar<'i> {
	fn from(pb: &ffi::OsString) -> Self {
		Scalar::from(String::from(pb.to_string_lossy()))
	}
}

impl<'i> From<&ffi::OsStr> for Scalar<'i> {
	fn from(os: &ffi::OsStr) -> Self {
		Scalar::from(String::from(os.to_string_lossy()))
	}
}

impl<'i> From<&path::PathBuf> for Scalar<'i> {
	fn from(pb: &path::PathBuf) -> Self {
		Scalar::from(String::from(pb.to_string_lossy()))
	}
}

impl<'i> From<&path::Path> for Scalar<'i> {
	fn from(p: &path::Path) -> Self {
		Scalar::from(String::from(p.to_string_lossy()))
	}
}

/* ----------------------- Slice helper implementations ----------------------- */

/// Trait for known types/structs which can be casted into an array of [`Scalar`].
pub trait ToScalarArray<'t, const N: usize> {
	/// Casts the type to a [`Scalar`] array.
	fn to_scalar_array(self) -> [Scalar<'t>; N];
}

impl<'i, T: Into<Scalar<'i>>> ToScalarArray<'i, 1> for T
where
	Scalar<'i>: From<T>,
{
	fn to_scalar_array(self) -> [Scalar<'i>; 1] {
		[Scalar::from(self)]
	}
}

impl<'i, T: Into<Scalar<'i>>, const N: usize> ToScalarArray<'i, N> for [T; N]
where
	Scalar<'i>: From<T>,
{
	fn to_scalar_array(self) -> [Scalar<'i>; N] {
		self.map(|x| Scalar::from(x))
	}
}

/*
impl<'i, T: ToScalar, const N: usize> ToScalarArray<'i, N> for &[T] {
	fn to_scalar_array(self) -> [Scalar; N] {
		let out: [Scalar; N] = array::from_fn(|i| self[i].to_scalar());
		out
	}
}
*/

/* ----------------------- Tests ----------------------- */

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn from_string() {
		assert_eq!(Scalar::from(None::<&str>), Scalar::None);
		assert_eq!(Scalar::from(None::<String>), Scalar::None);
		assert_eq!(Scalar::from_str_ref("lalala"), Scalar::Str("lalala"));
		assert_eq!(Scalar::from("lelele"), Scalar::StrStatic("lelele"));
		assert_eq!(Scalar::from(String::from("lilili")), Scalar::String("lilili".into()));
		assert_eq!(Scalar::from(&String::from("lololo")), Scalar::StringRef(&"lololo".into()));
		assert_eq!(Scalar::from("declaró\nen\tcontra"), Scalar::StrStatic("declaró\nen\tcontra"));
		assert_eq!(Scalar::from(String::from("declaró\nen\tcontra")), Scalar::String("declaró\nen\tcontra".into()));
		assert_eq!(Scalar::from(&String::from("declaró\nen\tcontra")), Scalar::StringRef(&"declaró\nen\tcontra".into()));
	}

	#[test]
	fn from_base_type() {
		assert_eq!(Scalar::from(None::<bool>), Scalar::None);
		assert_eq!(Scalar::from(true), Scalar::Bool(true));
		assert_eq!(Scalar::from(&true), Scalar::Bool(true));

		assert_eq!(Scalar::from(None::<i8>), Scalar::None);
		assert_eq!(Scalar::from(-12_i8), Scalar::Int(-12));
		assert_eq!(Scalar::from(&(-12_i8)), Scalar::Int(-12));

		assert_eq!(Scalar::from(None::<i16>), Scalar::None);
		assert_eq!(Scalar::from(345_i16), Scalar::Int(345));
		assert_eq!(Scalar::from(&(345_i16)), Scalar::Int(345));

		assert_eq!(Scalar::from(None::<i32>), Scalar::None);
		assert_eq!(Scalar::from(-678_i32), Scalar::Int(-678));
		assert_eq!(Scalar::from(&(-678_i32)), Scalar::Int(-678));

		assert_eq!(Scalar::from(None::<i64>), Scalar::None);
		assert_eq!(Scalar::from(9012_i64), Scalar::Int(9012));
		assert_eq!(Scalar::from(&(9012_i64)), Scalar::Int(9012));

		assert_eq!(Scalar::from(None::<i128>), Scalar::None);
		assert_eq!(Scalar::from(-3456_i128), Scalar::LongInt(-3456));
		assert_eq!(Scalar::from(&(-3456_i128)), Scalar::LongInt(-3456));

		assert_eq!(Scalar::from(None::<isize>), Scalar::None);
		assert_eq!(Scalar::from(7890_isize), Scalar::Size(7890));
		assert_eq!(Scalar::from(&(7890_isize)), Scalar::Size(7890));

		assert_eq!(Scalar::from(None::<u8>), Scalar::None);
		assert_eq!(Scalar::from(12_u8), Scalar::Uint(12));
		assert_eq!(Scalar::from(&(12_u8)), Scalar::Uint(12));

		assert_eq!(Scalar::from(None::<u16>), Scalar::None);
		assert_eq!(Scalar::from(345_u16), Scalar::Uint(345));
		assert_eq!(Scalar::from(&(345_u16)), Scalar::Uint(345));

		assert_eq!(Scalar::from(None::<u32>), Scalar::None);
		assert_eq!(Scalar::from(678_u32), Scalar::Uint(678));
		assert_eq!(Scalar::from(&(678_u32)), Scalar::Uint(678));

		assert_eq!(Scalar::from(None::<u64>), Scalar::None);
		assert_eq!(Scalar::from(9012_u64), Scalar::Uint(9012));
		assert_eq!(Scalar::from(&(9012_u64)), Scalar::Uint(9012));

		assert_eq!(Scalar::from(None::<u128>), Scalar::None);
		assert_eq!(Scalar::from(3456_u128), Scalar::LongUint(3456));
		assert_eq!(Scalar::from(&(3456_u128)), Scalar::LongUint(3456));

		assert_eq!(Scalar::from(None::<usize>), Scalar::None);
		assert_eq!(Scalar::from(7890_usize), Scalar::Usize(7890));
		assert_eq!(Scalar::from(&(7890_usize)), Scalar::Usize(7890));

		assert_eq!(Scalar::from(None::<f32>), Scalar::None);
		// yaay precision!
		assert_eq!(Scalar::from(-123.456_f32), Scalar::Float(-123.45600128173828));
		assert_eq!(Scalar::from(&(-123.456_f32)), Scalar::Float(-123.45600128173828));

		assert_eq!(Scalar::from(None::<f64>), Scalar::None);
		assert_eq!(Scalar::from(789.012_f64), Scalar::Float(789.012));
		assert_eq!(Scalar::from(&(789.012_f64)), Scalar::Float(789.012));

		assert_eq!(Scalar::from(None::<char>), Scalar::None);
		assert_eq!(Scalar::from('💯'), Scalar::Char('💯'));
		assert_eq!(Scalar::from(&'💯'), Scalar::Char('💯'));

		assert_eq!(Scalar::from(None::<&str>), Scalar::None);
		assert_eq!(Scalar::from("lalala"), Scalar::StrStatic("lalala"));
	}

	#[test]
	fn from_option() {
		assert_eq!(Scalar::from(None::<bool>), Scalar::None);
		assert_eq!(Scalar::from(&None::<u32>), Scalar::None);
		assert_eq!(Scalar::from(Some("abcd 1234")), Scalar::StrStatic("abcd 1234"));
		assert_eq!(Scalar::from(&Some(true)), Scalar::Bool(true));
	}

	#[test]
	fn from_ntime() {
		assert_eq!(Scalar::from(None::<Duration>), Scalar::None);
		assert_eq!(Scalar::from(None::<&Duration>), Scalar::None);
		assert_eq!(Scalar::from(Duration::from_millis(12345)), Scalar::Uint(12));
		assert_eq!(Scalar::from(&Duration::from_millis(67890)), Scalar::Uint(67));
		assert_eq!(Scalar::from(Timestamp::from_millis(12345)), Scalar::Uint(12));
		assert_eq!(Scalar::from(&Timestamp::from_millis(67890)), Scalar::Uint(67));
	}

	#[test]
	fn from_net() {
		let ip4 = net::Ipv4Addr::new(12, 34, 56, 78);
		let ip6 = net::Ipv6Addr::new(0x1020, 0x3040, 0x5060, 0x7080, 0x90A0, 0xB0C0, 0xD0E0, 0xF00D);

		assert_eq!(Scalar::from(None::<&net::Ipv4Addr>), Scalar::None);
		assert_eq!(Scalar::from(&ip4), Scalar::String("12.34.56.78".into()));
		assert_eq!(Scalar::from(None::<&net::Ipv6Addr>), Scalar::None);
		assert_eq!(Scalar::from(&ip6), Scalar::String("1020:3040:5060:7080:90a0:b0c0:d0e0:f00d".into()));
		assert_eq!(Scalar::from(None::<&net::IpAddr>), Scalar::None);
		assert_eq!(Scalar::from(&net::IpAddr::V4(ip4)), Scalar::String("12.34.56.78".into()));
		assert_eq!(Scalar::from(&net::IpAddr::V6(ip6)), Scalar::String("1020:3040:5060:7080:90a0:b0c0:d0e0:f00d".into()));
		assert_eq!(Scalar::from(ip4), Scalar::String("12.34.56.78".into()));
		assert_eq!(Scalar::from(ip6), Scalar::String("1020:3040:5060:7080:90a0:b0c0:d0e0:f00d".into()));

		let addr4 = net::SocketAddrV4::new(net::Ipv4Addr::new(12, 34, 56, 78), 7777);
		let addr6 = net::SocketAddrV6::new(net::Ipv6Addr::new(0x1020, 0x3040, 0x5060, 0x7080, 0x90A0, 0xB0C0, 0xD0E0, 0xF00D), 8888, 1, 2);

		assert_eq!(Scalar::from(None::<&net::SocketAddrV4>), Scalar::None);
		assert_eq!(Scalar::from(&addr4), Scalar::String("12.34.56.78:7777".into()));
		assert_eq!(Scalar::from(None::<&net::SocketAddrV4>), Scalar::None);
		assert_eq!(Scalar::from(&addr6), Scalar::String("[1020:3040:5060:7080:90a0:b0c0:d0e0:f00d%2]:8888".into()));
		assert_eq!(Scalar::from(None::<&net::SocketAddr>), Scalar::None);
		assert_eq!(Scalar::from(&net::SocketAddr::V4(addr4)), Scalar::String("12.34.56.78:7777".into()));
		assert_eq!(Scalar::from(&net::SocketAddr::V6(addr6)), Scalar::String("[1020:3040:5060:7080:90a0:b0c0:d0e0:f00d%2]:8888".into()));
		assert_eq!(Scalar::from(addr4), Scalar::String("12.34.56.78:7777".into()));
		assert_eq!(Scalar::from(addr6), Scalar::String("[1020:3040:5060:7080:90a0:b0c0:d0e0:f00d%2]:8888".into()));
	}

	#[test]
	fn from_os_string() {
		assert_eq!(Scalar::from(None::<&ffi::OsStr>), Scalar::None);
		assert_eq!(Scalar::from(ffi::OsStr::new("a OS string ref")), Scalar::String("a OS string ref".into()));
		assert_eq!(Scalar::from(None::<&ffi::OsString>), Scalar::None);
		assert_eq!(Scalar::from(&ffi::OsString::from("an owned OS string")), Scalar::String("an owned OS string".into()));
	}

	#[test]
	fn from_path() {
		assert_eq!(Scalar::from(None::<&path::Path>), Scalar::None);
		assert_eq!(Scalar::from(path::Path::new("/random/path")), Scalar::String("/random/path".into()));
		assert_eq!(Scalar::from(None::<&path::PathBuf>), Scalar::None);
		assert_eq!(Scalar::from(&path::PathBuf::from("/random/path/buf")), Scalar::String("/random/path/buf".into()));
	}

	#[test]
	fn to_string() {
		for tc in [
			(Scalar::None, "<none>"),
			(Scalar::Bool(true), "true"),
			(Scalar::Bool(false), "false"),
			(Scalar::String("".into()), "\"\""),
			(Scalar::String("abcd 1234".into()), "\"abcd 1234\""),
			(Scalar::String("declaró\nen\tcontra".into()), "\"declar\\u{f3}\\nen\\tcontra\""),
			(Scalar::StringRef(&"".into()), "\"\""),
			(Scalar::StringRef(&"abcd 1234".into()), "\"abcd 1234\""),
			(Scalar::StringRef(&"declaró\nen\tcontra".into()), "\"declar\\u{f3}\\nen\\tcontra\""),
			(Scalar::Str(""), "\"\""),
			(Scalar::Str("abcd 1234"), "\"abcd 1234\""),
			(Scalar::Str("declaró\nen\tcontra"), "\"declar\\u{f3}\\nen\\tcontra\""),
			(Scalar::StrStatic(""), "\"\""),
			(Scalar::StrStatic("abcd 1234"), "\"abcd 1234\""),
			(Scalar::StrStatic("declaró\nen\tcontra"), "\"declar\\u{f3}\\nen\\tcontra\""),
			(Scalar::Int(-123), "-123"),
			(Scalar::Int(456), "456"),
			(Scalar::LongInt(-12345678901234567), "-0x2bdc545d6b4b87"),
			(Scalar::LongInt(89801234567890123), "0x13f09bf3ecf84cb"),
			(Scalar::Size(-12345678901234567), "-0x2bdc545d6b4b87"),
			(Scalar::Size(89801234567890123), "0x13f09bf3ecf84cb"),
			(Scalar::Uint(123456), "123456"),
			(Scalar::LongUint(12345678901234567), "0x2bdc545d6b4b87"),
			(Scalar::Usize(89801234567890123), "0x13f09bf3ecf84cb"),
			(Scalar::Float(-1.2345), "-1.2345"),
			(Scalar::Float(6.78901), "6.78901"),
		] {
			let (s, want): (Scalar, &str) = tc;

			assert_eq!(s.to_string(), want);
		}
	}

	#[test]
	fn into_string() {
		for tc in [
			(Scalar::None, "<none>", "<none>"),
			(Scalar::Bool(true), "true", "true"),
			(Scalar::Bool(false), "false", "false"),
			(Scalar::String("".into()), "\"\"", ""),
			(Scalar::String("abcd 1234".into()), "\"abcd 1234\"", "abcd 1234"),
			(Scalar::String("declaró\nen\tcontra".into()), "\"declar\\u{f3}\\nen\\tcontra\"", "declar\\u{f3}\\nen\\tcontra"),
			(Scalar::StringRef(&"".into()), "\"\"", ""),
			(Scalar::StringRef(&"abcd 1234".into()), "\"abcd 1234\"", "abcd 1234"),
			(Scalar::StringRef(&"declaró\nen\tcontra".into()), "\"declar\\u{f3}\\nen\\tcontra\"", "declar\\u{f3}\\nen\\tcontra"),
			(Scalar::Str(""), "\"\"", ""),
			(Scalar::Str("abcd 1234"), "\"abcd 1234\"", "abcd 1234"),
			(Scalar::Str("declaró\nen\tcontra"), "\"declar\\u{f3}\\nen\\tcontra\"", "declar\\u{f3}\\nen\\tcontra"),
			(Scalar::StrStatic(""), "\"\"", ""),
			(Scalar::StrStatic("abcd 1234"), "\"abcd 1234\"", "abcd 1234"),
			(Scalar::StrStatic("declaró\nen\tcontra"), "\"declar\\u{f3}\\nen\\tcontra\"", "declar\\u{f3}\\nen\\tcontra"),
			(Scalar::Int(-123), "-123", "-123"),
			(Scalar::Int(456), "456", "456"),
			(Scalar::LongInt(-12345678901234567), "-0x2bdc545d6b4b87", "-0x2bdc545d6b4b87"),
			(Scalar::LongInt(89801234567890123), "0x13f09bf3ecf84cb", "0x13f09bf3ecf84cb"),
			(Scalar::Size(-12345678901234567), "-0x2bdc545d6b4b87", "-0x2bdc545d6b4b87"),
			(Scalar::Size(89801234567890123), "0x13f09bf3ecf84cb", "0x13f09bf3ecf84cb"),
			(Scalar::Uint(123456), "123456", "123456"),
			(Scalar::LongUint(12345678901234567), "0x2bdc545d6b4b87", "0x2bdc545d6b4b87"),
			(Scalar::Usize(89801234567890123), "0x13f09bf3ecf84cb", "0x13f09bf3ecf84cb"),
			(Scalar::Float(-1.2345), "-1.2345", "-1.2345"),
			(Scalar::Float(6.78901), "6.78901", "6.78901"),
		] {
			let (s, want, want_raw): (Scalar, &str, &str) = tc;

			let mut out = String::from("lalalala!");
			let mut out_raw = String::from("lalalala!");

			s.into_string(&mut out);
			s.into_raw_string(&mut out_raw);
			assert_eq!(out, want);
			assert_eq!(out_raw, want_raw);
		}
	}
}
