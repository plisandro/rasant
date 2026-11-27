use std::env;
use std::fmt;
use std::io;
use std::sync::LazyLock;

use crate::constant::ENV_VAR_COLORTERM;
use crate::write::IoWriter;

pub enum Color {
	Default,
	Black,
	Red,
	Green,
	Yellow,
	Blue,
	Magenta,
	Cyan,
	White,
	BrightBlack,
	BrightRed,
	BrightGreen,
	BrightYellow,
	BrightBlue,
	BrightMagenta,
	BrightCyan,
	BrightWhite,
}

static COLORTERM_OK: LazyLock<bool> = LazyLock::new(|| env::var(ENV_VAR_COLORTERM).is_ok());

impl Color {
	#[cfg(not(test))]
	fn supported(&self) -> bool {
		*COLORTERM_OK
	}

	#[cfg(test)]
	// A mockable version of supported() to test formatters with different terminal settings.
	fn supported(&self) -> bool {
		match mocks::colorterm_ok_override() {
			None => *COLORTERM_OK,
			Some(ok) => ok,
		}
	}

	pub fn to_str(&self) -> &'static str {
		match *self {
			Self::Default => "default",
			Self::Black => "black",
			Self::Red => "red",
			Self::Green => "green",
			Self::Yellow => "yellow",
			Self::Blue => "blue",
			Self::Magenta => "magenta",
			Self::Cyan => "cyan",
			Self::White => "white",
			Self::BrightBlack => "bright black",
			Self::BrightRed => "bright red",
			Self::BrightGreen => "bright green",
			Self::BrightYellow => "bright yellow",
			Self::BrightBlue => "bright blue",
			Self::BrightMagenta => "bright magenta",
			Self::BrightCyan => "bright cyan",
			Self::BrightWhite => "bright white",
		}
	}

	pub fn to_escape_str(&self) -> &'static str {
		if !self.supported() {
			return "";
		}

		match *self {
			Self::Default => "\x1B[0m",
			Self::Black => "\x1B[30m",
			Self::Red => "\x1B[31m",
			Self::Green => "\x1B[32m",
			Self::Yellow => "\x1B[33m",
			Self::Blue => "\x1B[34m",
			Self::Magenta => "\x1B[35m",
			Self::Cyan => "\x1B[36m",
			Self::White => "\x1B[37m",
			Self::BrightBlack => "\x1B[90m",
			Self::BrightRed => "\x1B[91m",
			Self::BrightGreen => "\x1B[92m",
			Self::BrightYellow => "\x1B[93m",
			Self::BrightBlue => "\x1B[94m",
			Self::BrightMagenta => "\x1B[95m",
			Self::BrightCyan => "\x1B[96m",
			Self::BrightWhite => "\x1B[97m",
		}
	}

	pub fn to_bg_escape_str(&self) -> &'static str {
		if !self.supported() {
			return "";
		}

		match *self {
			Self::Default => "\x1B[0m",
			Self::Black => "\x1B[40m",
			Self::Red => "\x1B[41m",
			Self::Green => "\x1B[42m",
			Self::Yellow => "\x1B[43m",
			Self::Blue => "\x1B[44m",
			Self::Magenta => "\x1B[45m",
			Self::Cyan => "\x1B[46m",
			Self::White => "\x1B[47m",
			Self::BrightBlack => "\x1B[100m",
			Self::BrightRed => "\x1B[101m",
			Self::BrightGreen => "\x1B[102m",
			Self::BrightYellow => "\x1B[103m",
			Self::BrightBlue => "\x1B[104m",
			Self::BrightMagenta => "\x1B[105m",
			Self::BrightCyan => "\x1B[106m",
			Self::BrightWhite => "\x1B[107m",
		}
	}

	#[inline]
	pub fn write(&self, out: &mut IoWriter) -> io::Result<()> {
		out.str(self.to_escape_str())
	}

	#[inline]
	pub fn write_bg(&self, out: &mut IoWriter) -> io::Result<()> {
		out.str(self.to_bg_escape_str())
	}

	pub fn write_reset(out: &mut IoWriter) -> io::Result<()> {
		Self::Default.write(out)?;
		Self::Default.write_bg(out)
	}
}

impl fmt::Display for Color {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "{}", self.to_str())
	}
}

#[cfg(test)]
pub mod mocks {
	use std::any::Any;
	use std::panic;
	use std::sync::{Mutex, RwLock};

	// global lock for all mocked tests
	static MOCK_TEST_LOCK: Mutex<()> = Mutex::new(());
	// an optional COLORTERM_OK override for testing.
	static COLORTERM_OK_OVERRIDE: RwLock<Option<bool>> = RwLock::new(None);

	pub fn colorterm_ok_override() -> Option<bool> {
		*COLORTERM_OK_OVERRIDE.read().unwrap()
	}

	// runs a test closure with a mocked COLORTERM_OK setting
	pub fn with_colorterm(mock_colorterm_ok: bool, test_fn: impl FnOnce()) {
		let res: Result<(), Box<dyn Any + Send>>;

		match MOCK_TEST_LOCK.lock() {
			Err(_) => panic!("COLORTERM_OK mock is poisoned"),
			Ok(_) => {
				*COLORTERM_OK_OVERRIDE.write().unwrap() = Some(mock_colorterm_ok);
				res = panic::catch_unwind(panic::AssertUnwindSafe(test_fn));
				*COLORTERM_OK_OVERRIDE.write().unwrap() = None;
			}
		}

		match res {
			Ok(_) => (),
			Err(panic) => panic::resume_unwind(panic),
		}
	}
}
