mod encoding;
pub use encoding::Mode as Encoding;

use std::io;
use std::io::Write;
use std::mem;
#[cfg(test)]
use std::str;

use ntime::TIMESTAMP_WRITE_BUFFER_MIN_SIZE;

use crate::constant::{DEFAULT_CAPACITY, IO_WRITER_BUFFER_SIZE};

const STR_B10_SINGLE_DIGIT: &[u8; 10] = b"0123456789";
const STR_B10_DOUBLE_DIGIT: &[&[u8; 2]; 100] = &[
	b"00", b"01", b"02", b"03", b"04", b"05", b"06", b"07", b"08", b"09", b"10", b"11", b"12", b"13", b"14", b"15", b"16", b"17", b"18", b"19", b"20", b"21", b"22", b"23", b"24", b"25", b"26", b"27",
	b"28", b"29", b"30", b"31", b"32", b"33", b"34", b"35", b"36", b"37", b"38", b"39", b"40", b"41", b"42", b"43", b"44", b"45", b"46", b"47", b"48", b"49", b"50", b"51", b"52", b"53", b"54", b"55",
	b"56", b"57", b"58", b"59", b"60", b"61", b"62", b"63", b"64", b"65", b"66", b"67", b"68", b"69", b"70", b"71", b"72", b"73", b"74", b"75", b"76", b"77", b"78", b"79", b"80", b"81", b"82", b"83",
	b"84", b"85", b"86", b"87", b"88", b"89", b"90", b"91", b"92", b"93", b"94", b"95", b"96", b"97", b"98", b"99",
];

const STR_B16_HEADER: &[u8; 2] = b"0x";
const STR_B16_SINGLE_DIGIT: &[u8; 16] = b"0123456789abcdef";
const STR_B16_DOUBLE_DIGIT: &[&[u8; 2]; 256] = &[
	b"00", b"01", b"02", b"03", b"04", b"05", b"06", b"07", b"08", b"09", b"0a", b"0b", b"0c", b"0d", b"0e", b"0f", b"10", b"11", b"12", b"13", b"14", b"15", b"16", b"17", b"18", b"19", b"1a", b"1b",
	b"1c", b"1d", b"1e", b"1f", b"20", b"21", b"22", b"23", b"24", b"25", b"26", b"27", b"28", b"29", b"2a", b"2b", b"2c", b"2d", b"2e", b"2f", b"30", b"31", b"32", b"33", b"34", b"35", b"36", b"37",
	b"38", b"39", b"3a", b"3b", b"3c", b"3d", b"3e", b"3f", b"40", b"41", b"42", b"43", b"44", b"45", b"46", b"47", b"48", b"49", b"4a", b"4b", b"4c", b"4d", b"4e", b"4f", b"50", b"51", b"52", b"53",
	b"54", b"55", b"56", b"57", b"58", b"59", b"5a", b"5b", b"5c", b"5d", b"5e", b"5f", b"60", b"61", b"62", b"63", b"64", b"65", b"66", b"67", b"68", b"69", b"6a", b"6b", b"6c", b"6d", b"6e", b"6f",
	b"70", b"71", b"72", b"73", b"74", b"75", b"76", b"77", b"78", b"79", b"7a", b"7b", b"7c", b"7d", b"7e", b"7f", b"80", b"81", b"82", b"83", b"84", b"85", b"86", b"87", b"88", b"89", b"8a", b"8b",
	b"8c", b"8d", b"8e", b"8f", b"90", b"91", b"92", b"93", b"94", b"95", b"96", b"97", b"98", b"99", b"9a", b"9b", b"9c", b"9d", b"9e", b"9f", b"a0", b"a1", b"a2", b"a3", b"a4", b"a5", b"a6", b"a7",
	b"a8", b"a9", b"aa", b"ab", b"ac", b"ad", b"ae", b"af", b"b0", b"b1", b"b2", b"b3", b"b4", b"b5", b"b6", b"b7", b"b8", b"b9", b"ba", b"bb", b"bc", b"bd", b"be", b"bf", b"c0", b"c1", b"c2", b"c3",
	b"c4", b"c5", b"c6", b"c7", b"c8", b"c9", b"ca", b"cb", b"cc", b"cd", b"ce", b"cf", b"d0", b"d1", b"d2", b"d3", b"d4", b"d5", b"d6", b"d7", b"d8", b"d9", b"da", b"db", b"dc", b"dd", b"de", b"df",
	b"e0", b"e1", b"e2", b"e3", b"e4", b"e5", b"e6", b"e7", b"e8", b"e9", b"ea", b"eb", b"ec", b"ed", b"ee", b"ef", b"f0", b"f1", b"f2", b"f3", b"f4", b"f5", b"f6", b"f7", b"f8", b"f9", b"fa", b"fb",
	b"fc", b"fd", b"fe", b"ff",
];

/// A general trait supporting common buffered I/O write operations.
pub trait Writer {
	/// Clears the [`Writer`] buffer contents.
	fn clear(&mut self);

	/// Writes a single [`u8`] into the output.
	fn u8(&mut self, c: u8);

	/// Writes repeated number of [`u8`]s into the output.
	fn u8_repeated(&mut self, c: u8, count: usize);

	/// Writes a `&[u8]` into the output.
	fn bytes(&mut self, bytes: &[u8]);

	/// Writes a [&str] into the output.
	fn str(&mut self, s: &str);

	/// Writes a [u64] as a decimal string into the output.
	fn dec_u64(&mut self, n: &u64);

	/// Writes a [u128] as a decimal string into the output.
	fn dec_u128(&mut self, n: &u128);

	/// Writes a [u128] as a hexadecimal string into the output.
	fn hex_u128(&mut self, n: &u128);

	/// Writes a [f64] as a decimal string into the output.
	fn dec_f64(&mut self, n: &f64);

	/// Writes a [f64] as a decimal scientific notation string into the output.
	fn dec_f64_exp(&mut self, n: &f64);

	/// Writes a [`ntime::Timestamp`] as string into the output.
	fn timestamp(&mut self, ts: &ntime::Timestamp, format: &ntime::Format);

	/// Writes a space (` `) into the output.
	#[inline(always)]
	fn space(&mut self) {
		self.u8(b' ')
	}

	/// Writes a double quote (`"`) into the output.
	#[inline(always)]
	fn double_quote(&mut self) {
		self.u8(b'"')
	}

	/// Writes a newline (`\n') into the output.
	#[inline(always)]
	fn newline(&mut self) {
		self.u8(b'\n')
	}

	/// Writes a [bool] as string (`true`/`false`) into the output..
	#[inline(always)]
	fn bool(&mut self, b: &bool) {
		self.str(match *b {
			true => "true",
			false => "false",
		})
	}

	/// Writes a [`String`] into the output.
	#[inline(always)]
	fn string(&mut self, s: &String) {
		self.bytes(s.as_bytes())
	}

	/// Writes an [`&str`] into the output, within double quotes.
	#[inline(always)]
	fn str_quoted(&mut self, s: &str)
	where
		Self: Sized,
	{
		self.double_quote();
		self.str(s);
		self.double_quote();
	}

	/// Writes an escaped [`&str`] into the output.
	#[inline(always)]
	fn str_escaped(&mut self, s: &str, mode: &Encoding)
	where
		Self: Sized,
	{
		encoding::str_write(self, s, mode);
	}

	/// Writes an escaped [`&str`] into the output, within double quotes.
	#[inline(always)]
	fn str_escaped_quoted(&mut self, s: &str, mode: &Encoding)
	where
		Self: Sized,
	{
		self.double_quote();
		self.str_escaped(s, mode);
		self.double_quote();
	}

	/// Writes a right-padded [`&str`] into the output.
	#[inline]
	fn str_right_padded(&mut self, s: &str, pad: u8, width: usize) {
		self.bytes(s.as_bytes());

		if width > s.len() {
			self.u8_repeated(pad, width - s.len())
		}
	}

	/// Writes a [`i64`] as a decimal string into the output.
	#[inline(always)]
	fn dec_i64(&mut self, n: &i64) {
		if *n < 0 {
			self.u8(b'-');
		}
		self.dec_u64(&n.unsigned_abs());
	}

	/// Writes a [`i128`] as a decimal string into the output.
	#[inline(always)]
	fn dec_i128(&mut self, n: &i128) {
		if *n < 0 {
			self.u8(b'-');
		}
		self.dec_u128(&n.unsigned_abs());
	}

	/// Writes a [`i128`] as a hex string into the output.
	#[inline(always)]
	fn hex_i128(&mut self, n: &i128) {
		if *n < 0 {
			self.u8(b'-');
		}
		self.hex_u128(&n.unsigned_abs());
	}

	/// Writes a [`usize`] as a decimal string into the output.
	#[inline(always)]
	fn dec_usize(&mut self, n: &usize) {
		self.dec_u128(&(*n as u128));
	}

	/// Writes a [`isize`] as a decimal string into the output.
	#[inline(always)]
	fn dec_isize(&mut self, n: &isize) {
		self.dec_i128(&(*n as i128));
	}

	/// Writes a [`usize`] as a hex string into the output.
	#[inline(always)]
	fn hex_usize(&mut self, n: &usize) {
		self.hex_u128(&(*n as u128));
	}

	/// Writes a [`isize`] as a hex string into the output.
	#[inline(always)]
	fn hex_isize(&mut self, n: &isize) {
		self.hex_i128(&(*n as i128));
	}
}

/// An in-memory [`Writer`] intended for I/O usage.
#[derive(Clone)]
pub struct MemWriter {
	buf: Vec<u8>,
}

/// [`MemWriter`] implement the [`io::Write`] interface for convenience.
// TODO: remove me?
impl io::Write for MemWriter {
	// in-memory writes are infallible by design.
	fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
		self.bytes(bytes);
		Ok(bytes.len())
	}

	// in-memory flushes are no-op by design.
	fn flush(&mut self) -> io::Result<()> {
		Ok(())
	}
}

impl Writer for MemWriter {
	/// Clears the [`MemWriter`]'s buffer contents.
	#[inline]
	fn clear(&mut self) {
		self.buf.clear();
	}

	/// Writes a single [`u8`] into the output.
	#[inline]
	fn u8(&mut self, c: u8) {
		self.buf.push(c);
	}

	/// Writes repeated number of [`u8`]s into the output.
	#[inline]
	fn u8_repeated(&mut self, c: u8, count: usize) {
		for _ in 0..count {
			self.buf.push(c)
		}
	}

	/// Writes a [`&[u8]`] into the output.
	#[inline]
	fn bytes(&mut self, bytes: &[u8]) {
		self.buf.extend_from_slice(bytes);
	}

	/// Writes a [`&str`] into the output.
	#[inline]
	fn str(&mut self, s: &str) {
		self.bytes(s.as_bytes())
	}

	/// Writes a [u64] as a decimal string into the output.
	#[inline]
	fn dec_u64(&mut self, n: &u64) {
		let digits = Self::u64_dec_digits(n);

		match digits {
			1 => {
				// fast implementations for most commonly used number types; single digit...
				self.buf.push(STR_B10_SINGLE_DIGIT[*n as usize]);
			}
			2 => {
				// ...double-digit...
				self.buf.extend_from_slice(STR_B10_DOUBLE_DIGIT[*n as usize]);
			}
			3 => {
				// ...3 digits...
				let high = (n / 100) as usize;
				let low = (n % 100) as usize;
				self.buf.push(STR_B10_SINGLE_DIGIT[high]);
				self.buf.extend_from_slice(STR_B10_DOUBLE_DIGIT[low]);
			}
			4 => {
				// ...and 4 digits.
				let high = (n / 100) as usize;
				let low = (n % 100) as usize;
				self.buf.extend_from_slice(STR_B10_DOUBLE_DIGIT[high]);
				self.buf.extend_from_slice(STR_B10_DOUBLE_DIGIT[low]);
			}
			_ => {
				// iterative output for everything else
				let mut n = *n;
				let mut rev_idx = self.buf.len() + digits;
				self.buf.resize(rev_idx, 0);

				while n >= 100 {
					let pair = (n % 100) as usize;
					n /= 100;
					self.buf[rev_idx - 2..rev_idx].copy_from_slice(STR_B10_DOUBLE_DIGIT[pair]);
					rev_idx -= 2;
				}
				match n {
					0..10 => self.buf[rev_idx - 1] = STR_B10_SINGLE_DIGIT[n as usize],
					_ => self.buf[rev_idx - 2..rev_idx].copy_from_slice(STR_B10_DOUBLE_DIGIT[n as usize]),
				}
			}
		}
	}

	/// Writes a [u128] as a decimal string into the output.
	fn dec_u128(&mut self, n: &u128) {
		match u64::try_from(*n) {
			Ok(n) => self.dec_u64(&n),
			Err(_) => {
				// yikes, an actual 128-bit uint :'( split the number every 15
				// digits (max 39 for a decimal u128), and serialize in chunks.
				const DIGITS_SPLIT: usize = 15;
				const TEN_15: u128 = 1_000_000_000_000_000;

				let (high, low) = (n / TEN_15, n % TEN_15);
				let (high, mid) = (high / TEN_15, high % TEN_15);

				if high != 0 {
					self.dec_u64(&(high as u64));
					self.dec_u64_padded(&(mid as u64), DIGITS_SPLIT);
					self.dec_u64_padded(&(low as u64), DIGITS_SPLIT);
				} else if mid != 0 {
					self.dec_u64(&(mid as u64));
					self.dec_u64_padded(&(low as u64), DIGITS_SPLIT);
				} else {
					self.dec_u64(&(low as u64));
				}
			}
		}
	}

	/// Writes a [u128] as a hex string into the output.
	#[inline]
	fn hex_u128(&mut self, n: &u128) {
		let digits = Self::u128_hex_digits(n);
		self.bytes(STR_B16_HEADER);

		match digits {
			1 => {
				// fast implementations for most commonly used number types; single digit...
				self.buf.push(STR_B16_SINGLE_DIGIT[*n as usize]);
			}
			2 => {
				// ...double-digit...
				self.buf.extend_from_slice(STR_B16_DOUBLE_DIGIT[*n as usize]);
			}
			3 => {
				// ...3 digits...
				self.buf.push(STR_B16_SINGLE_DIGIT[(n >> 8) as usize]);
				self.buf.extend_from_slice(STR_B16_DOUBLE_DIGIT[(n & 0xff) as usize]);
			}
			4 => {
				// ...and 4 digits.
				self.buf.extend_from_slice(STR_B16_DOUBLE_DIGIT[(n >> 8) as usize]);
				self.buf.extend_from_slice(STR_B16_DOUBLE_DIGIT[(n & 0xff) as usize]);
			}
			_ => {
				// iterative output for everything else
				let mut n = *n;
				let idx = self.buf.len();
				let mut rev_idx = idx + digits;
				self.buf.resize(rev_idx, 0);

				while n > 0xff {
					self.buf[rev_idx - 2..rev_idx].copy_from_slice(STR_B16_DOUBLE_DIGIT[(n & 0xff) as usize]);
					n >>= 8;
					rev_idx -= 2;
				}
				match rev_idx - idx {
					1 => self.buf[rev_idx - 1] = STR_B16_SINGLE_DIGIT[n as usize],
					2 => self.buf[rev_idx - 2..rev_idx].copy_from_slice(STR_B16_DOUBLE_DIGIT[n as usize]),
					_ => (),
				}
			}
		}
	}

	/// Writes a [f64] as a decimal string into the output.
	// TODO: optimize me!
	#[inline]
	fn dec_f64(&mut self, n: &f64) {
		write!(self.buf, "{}", n).expect("failed to serialize f64 (dec) into MemWriter");
	}

	/// Writes a [f64] as a decimal scientific notation string into the output.
	// TODO: optimize me!
	#[inline]
	fn dec_f64_exp(&mut self, n: &f64) {
		write!(self.buf, "{0:e}", n).expect("failed to serialize f64 (exp) into MemWriter");
	}

	/// Writes a [`ntime::Timestamp`] as string into the output.
	/// TODO: fix me!
	#[inline]
	fn timestamp(&mut self, ts: &ntime::Timestamp, format: &ntime::Format) {
		let idx = self.buf.len();
		self.buf.resize(idx + TIMESTAMP_WRITE_BUFFER_MIN_SIZE, 0);

		let len = ts.write_to_slice(&mut self.buf[idx..], format).expect("failed to serialize Timestamp into MemWriter");
		self.buf.resize(idx + len, 0);
	}
}

// Allow methods currently used only on Unix-specific sinks (journald/syslog), which would
// otherwise break non-Windows builds.
#[allow(dead_code)]
impl MemWriter {
	/// Initializes a [`MemWriter`].
	pub fn new() -> Self {
		Self {
			buf: Vec::with_capacity(DEFAULT_CAPACITY),
		}
	}

	/// Consumes a [`MemWriter`] and returns a [`Vec<u8>`] with its contents.
	pub fn into_vec(self) -> Vec<u8> {
		self.buf
	}

	/// Returns the current [`MemWriter`] contents as a (`&[u8]`).
	pub fn as_slice(&self) -> &[u8] {
		self.buf.as_slice()
	}

	/// Inserts a [`&[u8]`] at the given index in the [`MemWriter`].
	pub fn insert_bytes(&mut self, index: usize, bytes: &[u8]) {
		self.buf.splice(index..index, bytes.iter().copied());
	}

	/// Returns the current [`MemWriter`] buffer size.
	pub fn len(&self) -> usize {
		self.buf.len()
	}

	/// Computes the number of decimal digits for a [`u64`].
	#[inline(always)]
	fn u64_dec_digits(n: &u64) -> usize {
		(*n | 1).ilog10() as usize + 1
	}

	/// Computes the number of hex digits for a [`u128`].
	#[inline(always)]
	fn u128_hex_digits(n: &u128) -> usize {
		((*n | 1).ilog2() / 4) as usize + 1
	}

	/// Writes a [u64] as a decimal string into the output, with configurable padding.
	#[inline]
	pub fn dec_u64_padded(&mut self, n: &u64, pad_width: usize) {
		let digits = Self::u64_dec_digits(n);
		if pad_width > digits {
			self.u8_repeated(b'0', pad_width - digits);
		}
		self.dec_u64(n);
	}
}

/// An [`io::Write`] wrapper [`Writer`], with buffering and delayed error handling.
pub struct IoWriter {
	out: Box<dyn io::Write + Send>,
	buf: Box<[u8]>,
	buf_idx: usize,
	err: io::Result<()>,
}

impl Writer for IoWriter {
	/// Clears the [`IoWriter`]'s buffer contents.
	#[inline]
	fn clear(&mut self) {
		self.buf_idx = 0;
	}

	/// Writes a single [`u8`] into the output.
	#[inline]
	fn u8(&mut self, c: u8) {
		if self.buffer_full() {
			self.write_buffer();
		}
		self.buf[self.buf_idx] = c;
		self.buf_idx += 1;
	}

	/// Writes repeated number of [`u8`]s into the output.
	#[inline]
	fn u8_repeated(&mut self, c: u8, count: usize) {
		let mut count = count;

		while count > 0 {
			if self.buffer_full() {
				self.write_buffer();
			}
			let n = count.min(self.buffer_available());
			self.buf[self.buf_idx..self.buf_idx + n].fill(c);
			self.buf_idx += n;
			count -= n;
		}
	}

	/// Writes a `&[u8]` into the output.
	#[inline]
	fn bytes(&mut self, bytes: &[u8]) {
		if self.is_err() {
			return;
		}

		// does the byte slice fit into the remaining buffer?
		let bytes_len = bytes.len();
		if bytes_len <= self.buffer_available() {
			self.buf[self.buf_idx..self.buf_idx + bytes_len].copy_from_slice(bytes);
			self.buf_idx += bytes_len;
			return;
		}

		self.write_buffer();
		match bytes_len <= self.buffer_size() {
			true => {
				self.buf[0..bytes_len].copy_from_slice(bytes);
				self.buf_idx += bytes_len;
			}
			false => {
				// if the bytes slice still overruns the buffer, write it in a single operation.
				// this turns out to be measurably faster than trying to sub-slice it.
				if self.is_ok() {
					self.err = self.out.write_all(bytes);
				}
			}
		}
	}

	/// Writes a [&str] into the output.
	#[inline]
	fn str(&mut self, s: &str) {
		self.bytes(s.as_bytes())
	}

	/// Writes a [u64] as a decimal string into the output.
	#[inline]
	fn dec_u64(&mut self, n: &u64) {
		let digits = Self::u64_dec_digits(n);
		if digits > self.buffer_available() {
			self.write_buffer()
		}

		match digits {
			1 => {
				// fast implementations for most commonly used number types; single digit...
				self.buf[self.buf_idx] = STR_B10_SINGLE_DIGIT[*n as usize];
				self.buf_idx += 1;
			}
			2 => {
				// ...double-digit...
				self.buf[self.buf_idx..self.buf_idx + 2].copy_from_slice(STR_B10_DOUBLE_DIGIT[*n as usize]);
				self.buf_idx += 2;
			}
			3 => {
				// ...3 digits...
				let high = (n / 100) as usize;
				let low = (n % 100) as usize;
				self.buf[self.buf_idx] = STR_B10_SINGLE_DIGIT[high];
				self.buf[self.buf_idx + 1..self.buf_idx + 3].copy_from_slice(STR_B10_DOUBLE_DIGIT[low]);
				self.buf_idx += 3;
			}
			4 => {
				// ...and 4 digits.
				let high = (n / 100) as usize;
				let low = (n % 100) as usize;
				self.buf[self.buf_idx..self.buf_idx + 2].copy_from_slice(STR_B10_DOUBLE_DIGIT[high]);
				self.buf[self.buf_idx + 2..self.buf_idx + 4].copy_from_slice(STR_B10_DOUBLE_DIGIT[low]);
				self.buf_idx += 4;
			}
			_ => {
				// iterative output for everything else
				let mut n = *n;
				let mut rev_idx = self.buf_idx + digits;

				while n >= 100 {
					let pair = (n % 100) as usize;
					n /= 100;
					self.buf[rev_idx - 2..rev_idx].copy_from_slice(STR_B10_DOUBLE_DIGIT[pair]);
					rev_idx -= 2;
				}
				match n {
					0..10 => self.buf[rev_idx - 1] = STR_B10_SINGLE_DIGIT[n as usize],
					_ => self.buf[rev_idx - 2..rev_idx].copy_from_slice(STR_B10_DOUBLE_DIGIT[n as usize]),
				}

				self.buf_idx += digits;
			}
		}
	}

	/// Writes a [u128] as a decimal string into the output.
	fn dec_u128(&mut self, n: &u128) {
		match u64::try_from(*n) {
			Ok(n) => self.dec_u64(&n),
			Err(_) => {
				// yikes, an actual 128-bit uint :'( split the number every 15
				// digits (max 39 for a decimal u128), and serialize in chunks.
				const DIGITS_SPLIT: usize = 15;
				const TEN_15: u128 = 1_000_000_000_000_000;

				let (high, low) = (n / TEN_15, n % TEN_15);
				let (high, mid) = (high / TEN_15, high % TEN_15);

				if high != 0 {
					self.dec_u64(&(high as u64));
					self.dec_u64_padded(&(mid as u64), DIGITS_SPLIT);
					self.dec_u64_padded(&(low as u64), DIGITS_SPLIT);
				} else if mid != 0 {
					self.dec_u64(&(mid as u64));
					self.dec_u64_padded(&(low as u64), DIGITS_SPLIT);
				} else {
					self.dec_u64(&(low as u64));
				}
			}
		}
	}

	/// Writes a [u128] as a hex string into the output.
	#[inline]
	fn hex_u128(&mut self, n: &u128) {
		let digits = Self::u128_hex_digits(n);
		if digits + STR_B16_HEADER.len() > self.buffer_available() {
			self.write_buffer();
		}

		self.bytes(STR_B16_HEADER);

		match digits {
			1 => {
				// fast implementations for most commonly used number types; single digit...
				self.buf[self.buf_idx] = STR_B16_SINGLE_DIGIT[*n as usize];
				self.buf_idx += 1;
			}
			2 => {
				// ...double-digit...
				self.buf[self.buf_idx..self.buf_idx + 2].copy_from_slice(STR_B16_DOUBLE_DIGIT[*n as usize]);
				self.buf_idx += 2;
			}
			3 => {
				// ...3 digits...
				self.buf[self.buf_idx + 1..self.buf_idx + 3].copy_from_slice(STR_B16_DOUBLE_DIGIT[(n & 0xff) as usize]);
				self.buf[self.buf_idx] = STR_B16_SINGLE_DIGIT[(n >> 8) as usize];
				self.buf_idx += 3;
			}
			4 => {
				// ...and 4 digits.
				self.buf[self.buf_idx + 2..self.buf_idx + 4].copy_from_slice(STR_B16_DOUBLE_DIGIT[(n & 0xff) as usize]);
				self.buf[self.buf_idx..self.buf_idx + 2].copy_from_slice(STR_B16_DOUBLE_DIGIT[(n >> 8) as usize]);
				self.buf_idx += 4;
			}
			_ => {
				// iterative output for everything else
				let mut n = *n;
				let mut rev_idx = self.buf_idx + digits;

				while n > 0xff {
					self.buf[rev_idx - 2..rev_idx].copy_from_slice(STR_B16_DOUBLE_DIGIT[(n & 0xff) as usize]);
					n >>= 8;
					rev_idx -= 2;
				}
				match rev_idx - self.buf_idx {
					1 => self.buf[rev_idx - 1] = STR_B16_SINGLE_DIGIT[n as usize],
					2 => self.buf[rev_idx - 2..rev_idx].copy_from_slice(STR_B16_DOUBLE_DIGIT[n as usize]),
					_ => (),
				}

				self.buf_idx += digits;
			}
		}
	}

	/// Writes a [f64] as a decimal string into the output.
	// TODO: optimize me!
	#[inline]
	fn dec_f64(&mut self, n: &f64) {
		write!(self, "{}", n).expect("failed to serialize f64 (dec) into IoWriter");
	}

	/// Writes a [f64] as a decimal scientific notation string into the output.
	// TODO: optimize me!
	#[inline]
	fn dec_f64_exp(&mut self, n: &f64) {
		write!(self, "{0:e}", n).expect("failed to serialize f64 (exp) into IoWriter");
	}

	/// Writes a [`ntime::Timestamp`] as string into the output.
	#[inline]
	fn timestamp(&mut self, ts: &ntime::Timestamp, format: &ntime::Format) {
		if self.buffer_available() < ntime::TIMESTAMP_WRITE_BUFFER_MIN_SIZE {
			self.write_buffer();
		}

		if self.is_ok() {
			match ts.write_to_slice(&mut self.buf[self.buf_idx..], format) {
				Ok(l) => self.buf_idx += l,
				Err(e) => self.err = Err(e),
			}
		}
	}
}

/// [`IoWriter`] implement the [`io::Write`] interface for convenience.
// TODO: remove me?
impl io::Write for IoWriter {
	// I/O writes are infallible; errors (if any) are surfaced at flush.
	fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
		self.bytes(bytes);
		Ok(bytes.len())
	}

	fn flush(&mut self) -> io::Result<()> {
		IoWriter::flush(self)
	}
}

impl IoWriter {
	/// Initializes a [`IoWriter`] from a generic [`io::Write`].
	pub fn new<T: io::Write + Send + 'static>(out: T) -> Self {
		Self {
			out: Box::new(out),
			buf: vec![0_u8; IO_WRITER_BUFFER_SIZE].into_boxed_slice(),
			buf_idx: 0,
			err: io::Result::Ok(()),
		}
	}

	/// Verifies whether the [`IoWriter`] is not in error state.
	#[inline]
	pub fn is_ok(&self) -> bool {
		self.err.is_ok()
	}

	/// Verifies whether the [`IoWriter`] is in error state.
	#[inline]
	pub fn is_err(&self) -> bool {
		self.err.is_err()
	}

	/// Returns the current error status for the [`IoWriter`].
	#[inline]
	pub fn status(&mut self) -> io::Result<()> {
		if self.err.is_ok() {
			return Ok(());
		}

		let mut err = Err(io::Error::other("poisoned IoWriter"));
		mem::swap(&mut err, &mut self.err);
		err
	}

	/// Writes buffer contents into the output sink, updating error state.
	#[inline(always)]
	fn write_buffer(&mut self) {
		if self.err.is_err() {
			self.buf_idx = 0;
			return;
		}

		self.err = self.out.write_all(&self.buf[0..self.buf_idx]);
		self.buf_idx = 0;
	}

	/// Flushes all buffer pending contents.
	pub fn flush_buffer(&mut self) -> io::Result<()> {
		if self.err.is_err() {
			return self.status();
		}

		self.write_buffer();
		self.status()
	}

	/// Flushes all pending writes into the output sink.
	pub fn flush(&mut self) -> io::Result<()> {
		// flush_buffer() kindly does error checking for us
		self.flush_buffer()?;

		self.err = self.out.flush();
		self.status()
	}

	/// Returns the total buffer size.
	#[inline(always)]
	fn buffer_size(&mut self) -> usize {
		self.buf.len()
	}

	/// Returns the remaining buffer capacity.
	#[inline(always)]
	fn buffer_available(&mut self) -> usize {
		self.buf.len() - self.buf_idx
	}

	/// Checks if the buffer is full.
	#[inline(always)]
	fn buffer_full(&mut self) -> bool {
		self.buf_idx >= self.buf.len()
	}

	/// Computes the number of decimal digits for a [`u64`].
	#[inline(always)]
	fn u64_dec_digits(n: &u64) -> usize {
		(*n | 1).ilog10() as usize + 1
	}

	/// Computes the number of hex digits for a [`u128`].
	#[inline(always)]
	fn u128_hex_digits(n: &u128) -> usize {
		((*n | 1).ilog2() / 4) as usize + 1
	}

	/// Writes a [u64] as a decimal string into the output, with configurable padding.
	#[inline]
	pub fn dec_u64_padded(&mut self, n: &u64, pad_width: usize) {
		let digits = Self::u64_dec_digits(n);
		if pad_width > digits {
			self.u8_repeated(b'0', pad_width - digits);
		}
		self.dec_u64(n);
	}
}

/* ----------------------- Tests ----------------------- */

#[cfg(test)]
mod test_mem_writer {
	use super::*;

	#[test]
	fn basic() {
		let mut buf = MemWriter::new();

		buf.u8(b'a');
		buf.u8(b'B');
		buf.u8(b'c');
		buf.u8(b'D');
		buf.space();
		buf.str("lalalala");
		buf.space();
		buf.u8_repeated(b'X', 5);
		buf.space();
		buf.bool(&false);
		buf.space();
		buf.bool(&true);

		assert_eq!(buf.as_slice(), b"aBcD lalalala XXXXX false true");
	}

	#[test]
	fn string() {
		let mut buf = MemWriter::new();

		buf.str("lalala");
		buf.space();
		buf.str("lololo");
		buf.space();
		buf.str_right_padded("right_pad_ok", b'_', 16);
		buf.space();
		buf.str_right_padded("right_pad_nok", b' ', 5);
		buf.space();
		buf.str_right_padded("right_pad_exact", b'X', 15);

		assert_eq!(buf.as_slice(), b"lalala lololo right_pad_ok____ right_pad_nok right_pad_exact");
	}

	#[test]
	fn dec_u64() {
		for (n, want) in [
			(0, "0"),
			(9, "9"),
			(10, "10"),
			(999, "999"),
			(1000, "1000"),
			(2026, "2026"),
			(9999, "9999"),
			(10000, "10000"),
			(9383766512304, "9383766512304"),
			(u64::MAX, "18446744073709551615"),
		] {
			let mut buf = MemWriter::new();

			buf.dec_u64(&n);
			assert_eq!(buf.as_slice(), want.as_bytes());
		}
	}

	#[test]
	fn dec_i64() {
		for (n, want) in [
			(0, "0"),
			(-9, "-9"),
			(10, "10"),
			(-999, "-999"),
			(1000, "1000"),
			(-2026, "-2026"),
			(9999, "9999"),
			(-10000, "-10000"),
			(i64::MAX, "9223372036854775807"),
			(i64::MIN, "-9223372036854775808"),
		] {
			let mut buf = MemWriter::new();

			buf.dec_i64(&n);
			assert_eq!(buf.as_slice(), want.as_bytes());
		}
	}

	#[test]
	fn dec_u64_padded() {
		for (n, pad_width, want) in [
			(0, 0, "0"),
			(0, 1, "0"),
			(0, 2, "00"),
			(5, 2, "05"),
			(5, 6, "000005"),
			(99, 1, "99"),
			(99, 2, "99"),
			(99, 3, "099"),
			(9383766512304, 5, "9383766512304"),
			(9383766512304, 13, "9383766512304"),
			(9383766512304, 16, "0009383766512304"),
		] {
			let mut buf = MemWriter::new();

			buf.dec_u64_padded(&n, pad_width);
			assert_eq!(buf.as_slice(), want.as_bytes());
		}
	}

	#[test]
	fn dec_u128() {
		for (n, want) in [
			(0, "0"),
			(9, "9"),
			(999, "999"),
			(2026, "2026"),
			(9383766512304, "9383766512304"),
			(u64::MAX as u128, "18446744073709551615"),
			(u128::MAX, "340282366920938463463374607431768211455"),
		] {
			let mut buf = MemWriter::new();

			buf.dec_u128(&n);
			assert_eq!(buf.as_slice(), want.as_bytes());
		}
	}

	#[test]
	fn dec_i128() {
		for (n, want) in [
			(0, "0"),
			(-9, "-9"),
			(999, "999"),
			(-2026, "-2026"),
			(9383766512304, "9383766512304"),
			(i64::MAX as i128, "9223372036854775807"),
			(i64::MIN as i128, "-9223372036854775808"),
			(i128::MAX, "170141183460469231731687303715884105727"),
			(i128::MIN, "-170141183460469231731687303715884105728"),
		] {
			let mut buf = MemWriter::new();

			buf.dec_i128(&n);
			assert_eq!(buf.as_slice(), want.as_bytes());
		}
	}

	#[test]
	fn hex_u128() {
		for (n, want) in [
			(0, "0x0"),
			(9, "0x9"),
			(10, "0xa"),
			(11, "0xb"),
			(999, "0x3e7"),
			(2026, "0x7ea"),
			(10000, "0x2710"),
			(9383766512304, "0x888d411d2b0"),
			(u64::MAX as u128, "0xffffffffffffffff"),
			(u128::MAX, "0xffffffffffffffffffffffffffffffff"),
		] {
			let mut buf = MemWriter::new();

			buf.hex_u128(&n);
			assert_eq!(buf.as_slice(), want.as_bytes());
		}
	}

	#[test]
	fn hex_i128() {
		for (n, want) in [
			(0, "0x0"),
			(-9, "-0x9"),
			(10, "0xa"),
			(-14, "-0xe"),
			(999, "0x3e7"),
			(-2026, "-0x7ea"),
			(9383766512304, "0x888d411d2b0"),
			(i64::MAX as i128, "0x7fffffffffffffff"),
			(i64::MIN as i128, "-0x8000000000000000"),
			(i128::MAX, "0x7fffffffffffffffffffffffffffffff"),
			(i128::MIN, "-0x80000000000000000000000000000000"),
		] {
			let mut buf = MemWriter::new();

			buf.hex_i128(&n);
			assert_eq!(buf.as_slice(), want.as_bytes());
		}
	}

	#[test]
	fn dec_f64() {
		for (n, want) in [
			(f64::INFINITY, "inf"),
			(f64::NEG_INFINITY, "-inf"),
			(f64::NAN, "NaN"),
			(0f64, "0"),
			(-0f64, "-0"),
			(-9.439834, "-9.439834"),
			(10.111, "10.111"),
			(-14.439834, "-14.439834"),
			(999.111, "999.111"),
			(-2026.007, "-2026.007"),
			(9383766512304f64, "9383766512304"),
			(i32::MAX as f64, "2147483647"),
			(i32::MIN as f64, "-2147483648"),
			(
				f64::MAX,
				"1797693134862315700000000000000000000000000000000000000000000000\
				00000000000000000000000000000000000000000000000000000000000000000\
				00000000000000000000000000000000000000000000000000000000000000000\
				00000000000000000000000000000000000000000000000000000000000000000\
				00000000000000000000000000000000000000000000000000",
			),
			(
				f64::MIN,
				"-17976931348623157000000000000000000000000000000000000000000000\
				0000000000000000000000000000000000000000000000000000000000000000\
				0000000000000000000000000000000000000000000000000000000000000000\
				0000000000000000000000000000000000000000000000000000000000000000\
				0000000000000000000000000000000000000000000000000000000",
			),
		] {
			let mut buf = MemWriter::new();

			buf.dec_f64(&n);
			assert_eq!(buf.as_slice(), want.as_bytes());
		}
	}

	#[test]
	fn dec_f64_exp() {
		for (n, want) in [
			(f64::INFINITY, "inf"),
			(f64::NEG_INFINITY, "-inf"),
			(f64::NAN, "NaN"),
			(0f64, "0e0"),
			(-0f64, "-0e0"),
			(-9.439834, "-9.439834e0"),
			(10.111, "1.0111e1"),
			(-14.439834, "-1.4439834e1"),
			(999.111, "9.99111e2"),
			(-2026.007, "-2.026007e3"),
			(9383766512304f64, "9.383766512304e12"),
			(i32::MAX as f64, "2.147483647e9"),
			(i32::MIN as f64, "-2.147483648e9"),
			(f64::MAX, "1.7976931348623157e308"),
			(f64::MIN, "-1.7976931348623157e308"),
		] {
			let mut buf = MemWriter::new();

			buf.dec_f64_exp(&n);
			assert_eq!(buf.as_slice(), want.as_bytes());
		}
	}
}

#[cfg(test)]
mod test_io_writer {
	use super::*;

	use std::sync::{Arc, Mutex};

	/// A cloneable [`Vec<u8>`] buffer implementing [`io::Write`], for testing purposes.
	#[derive(Clone)]
	struct Buf(Arc<Mutex<Vec<u8>>>);

	impl io::Write for Buf {
		fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
			self.0.lock().unwrap().extend_from_slice(bytes);
			Ok(bytes.len())
		}

		fn flush(&mut self) -> io::Result<()> {
			Ok(())
		}
	}

	impl Buf {
		fn new() -> Self {
			Self(Arc::new(Mutex::new(Vec::<u8>::new())))
		}

		fn bytes(&self) -> Vec<u8> {
			self.0.lock().unwrap().clone()
		}
	}

	#[test]
	fn basic() {
		let buf = Buf::new();
		let mut out = IoWriter::new(buf.clone());

		out.u8(b'a');
		out.u8(b'B');
		out.u8(b'c');
		out.u8(b'D');
		out.space();
		out.str("lalalala");
		out.space();
		out.u8_repeated(b'X', 5);
		out.space();
		out.bool(&false);
		out.space();
		out.bool(&true);

		out.flush().unwrap();
		assert_eq!(buf.bytes(), "aBcD lalalala XXXXX false true".as_bytes());
	}

	#[test]
	fn string() {
		let buf = Buf::new();
		let mut out = IoWriter::new(buf.clone());

		out.str("lalala");
		out.space();
		out.str("lololo");
		out.space();
		out.str_right_padded("right_pad_ok", b'_', 16);
		out.space();
		out.str_right_padded("right_pad_nok", b' ', 5);
		out.space();
		out.str_right_padded("right_pad_exact", b'X', 15);

		out.flush().unwrap();
		assert_eq!(buf.bytes(), "lalala lololo right_pad_ok____ right_pad_nok right_pad_exact".as_bytes());
	}

	#[test]
	fn dec_u64() {
		for (n, want) in [
			(0, "0"),
			(9, "9"),
			(10, "10"),
			(999, "999"),
			(1000, "1000"),
			(2026, "2026"),
			(9999, "9999"),
			(10000, "10000"),
			(9383766512304, "9383766512304"),
			(u64::MAX, "18446744073709551615"),
		] {
			let buf = Buf::new();
			let mut out = IoWriter::new(buf.clone());

			out.dec_u64(&n);
			out.flush().unwrap();
			assert_eq!(buf.bytes(), want.as_bytes());
		}
	}

	#[test]
	fn dec_i64() {
		for (n, want) in [
			(0, "0"),
			(-9, "-9"),
			(10, "10"),
			(-999, "-999"),
			(1000, "1000"),
			(-2026, "-2026"),
			(9999, "9999"),
			(-10000, "-10000"),
			(i64::MAX, "9223372036854775807"),
			(i64::MIN, "-9223372036854775808"),
		] {
			let buf = Buf::new();
			let mut out = IoWriter::new(buf.clone());

			out.dec_i64(&n);
			out.flush().unwrap();
			assert_eq!(buf.bytes(), want.as_bytes());
		}
	}

	#[test]
	fn dec_u64_padded() {
		for (n, pad_width, want) in [
			(0, 0, "0"),
			(0, 1, "0"),
			(0, 2, "00"),
			(5, 2, "05"),
			(5, 6, "000005"),
			(99, 1, "99"),
			(99, 2, "99"),
			(99, 3, "099"),
			(9383766512304, 5, "9383766512304"),
			(9383766512304, 13, "9383766512304"),
			(9383766512304, 16, "0009383766512304"),
		] {
			let buf = Buf::new();
			let mut out = IoWriter::new(buf.clone());

			out.dec_u64_padded(&n, pad_width);
			out.flush().unwrap();
			assert_eq!(buf.bytes(), want.as_bytes());
		}
	}

	#[test]
	fn dec_u128() {
		for (n, want) in [
			(0, "0"),
			(9, "9"),
			(999, "999"),
			(2026, "2026"),
			(9383766512304, "9383766512304"),
			(u64::MAX as u128, "18446744073709551615"),
			(u128::MAX, "340282366920938463463374607431768211455"),
		] {
			let buf = Buf::new();
			let mut out = IoWriter::new(buf.clone());

			out.dec_u128(&n);
			out.flush().unwrap();
			assert_eq!(buf.bytes(), want.as_bytes());
		}
	}

	#[test]
	fn dec_i128() {
		for (n, want) in [
			(0, "0"),
			(-9, "-9"),
			(999, "999"),
			(-2026, "-2026"),
			(9383766512304, "9383766512304"),
			(i64::MAX as i128, "9223372036854775807"),
			(i64::MIN as i128, "-9223372036854775808"),
			(i128::MAX, "170141183460469231731687303715884105727"),
			(i128::MIN, "-170141183460469231731687303715884105728"),
		] {
			let buf = Buf::new();
			let mut out = IoWriter::new(buf.clone());

			out.dec_i128(&n);
			out.flush().unwrap();
			assert_eq!(buf.bytes(), want.as_bytes());
		}
	}

	#[test]
	fn hex_u128() {
		for (n, want) in [
			(0, "0x0"),
			(9, "0x9"),
			(10, "0xa"),
			(11, "0xb"),
			(999, "0x3e7"),
			(2026, "0x7ea"),
			(10000, "0x2710"),
			(9383766512304, "0x888d411d2b0"),
			(u64::MAX as u128, "0xffffffffffffffff"),
			(u128::MAX, "0xffffffffffffffffffffffffffffffff"),
		] {
			let buf = Buf::new();
			let mut out = IoWriter::new(buf.clone());

			out.hex_u128(&n);
			out.flush().unwrap();
			assert_eq!(buf.bytes(), want.as_bytes());
		}
	}

	#[test]
	fn hex_i128() {
		for (n, want) in [
			(0, "0x0"),
			(-9, "-0x9"),
			(10, "0xa"),
			(-14, "-0xe"),
			(999, "0x3e7"),
			(-2026, "-0x7ea"),
			(9383766512304, "0x888d411d2b0"),
			(i64::MAX as i128, "0x7fffffffffffffff"),
			(i64::MIN as i128, "-0x8000000000000000"),
			(i128::MAX, "0x7fffffffffffffffffffffffffffffff"),
			(i128::MIN, "-0x80000000000000000000000000000000"),
		] {
			let buf = Buf::new();
			let mut out = IoWriter::new(buf.clone());

			out.hex_i128(&n);
			out.flush().unwrap();
			assert_eq!(buf.bytes(), want.as_bytes());
		}
	}

	#[test]
	fn dec_f64() {
		for (n, want) in [
			(f64::INFINITY, "inf"),
			(f64::NEG_INFINITY, "-inf"),
			(f64::NAN, "NaN"),
			(0f64, "0"),
			(-0f64, "-0"),
			(-9.439834, "-9.439834"),
			(10.111, "10.111"),
			(-14.439834, "-14.439834"),
			(999.111, "999.111"),
			(-2026.007, "-2026.007"),
			(9383766512304f64, "9383766512304"),
			(i32::MAX as f64, "2147483647"),
			(i32::MIN as f64, "-2147483648"),
			(
				f64::MAX,
				"1797693134862315700000000000000000000000000000000000000000000000\
				00000000000000000000000000000000000000000000000000000000000000000\
				00000000000000000000000000000000000000000000000000000000000000000\
				00000000000000000000000000000000000000000000000000000000000000000\
				00000000000000000000000000000000000000000000000000",
			),
			(
				f64::MIN,
				"-17976931348623157000000000000000000000000000000000000000000000\
				0000000000000000000000000000000000000000000000000000000000000000\
				0000000000000000000000000000000000000000000000000000000000000000\
				0000000000000000000000000000000000000000000000000000000000000000\
				0000000000000000000000000000000000000000000000000000000",
			),
		] {
			let buf = Buf::new();
			let mut out = IoWriter::new(buf.clone());

			out.dec_f64(&n);
			out.flush().unwrap();
			assert_eq!(buf.bytes(), want.as_bytes());
		}
	}

	#[test]
	fn dec_f64_exp() {
		for (n, want) in [
			(f64::INFINITY, "inf"),
			(f64::NEG_INFINITY, "-inf"),
			(f64::NAN, "NaN"),
			(0f64, "0e0"),
			(-0f64, "-0e0"),
			(-9.439834, "-9.439834e0"),
			(10.111, "1.0111e1"),
			(-14.439834, "-1.4439834e1"),
			(999.111, "9.99111e2"),
			(-2026.007, "-2.026007e3"),
			(9383766512304f64, "9.383766512304e12"),
			(i32::MAX as f64, "2.147483647e9"),
			(i32::MIN as f64, "-2.147483648e9"),
			(f64::MAX, "1.7976931348623157e308"),
			(f64::MIN, "-1.7976931348623157e308"),
		] {
			let buf = Buf::new();
			let mut out = IoWriter::new(buf.clone());

			out.dec_f64_exp(&n);
			out.flush().unwrap();
			assert_eq!(buf.bytes(), want.as_bytes());
		}
	}
}
