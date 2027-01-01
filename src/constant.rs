use ntime::Duration;
use std::env;
use std::process;
use std::sync::LazyLock;

use crate::attributes::key;
use crate::c_bindings;
use crate::log_update::LogDepth;

/// Environment variable to detect the presence of ANSI color-capable terminals.
pub static ENV_VAR_COLORTERM: &str = "COLORTERM";

/// Process ID running this module.
pub static PROCESS_ID: LazyLock<u32> = LazyLock::new(process::id);

/// Name of the process running this module.
pub static PROCESS_NAME: LazyLock<String> = LazyLock::new(|| {
	let current_exe = env::current_exe();
	match &current_exe {
		Ok(ce) => match ce.file_name() {
			Some(n) => match n.to_str() {
				Some(s) => String::from(s),
				None => String::from("process_invalid_name"),
			},
			_ => String::from("process_no_name"),
		},
		_ => String::from("process"),
	}
});

/// System hostname
// TODO: Replace with std::net::hostname(), once no longer experimental.
pub static HOSTNAME: LazyLock<String> = LazyLock::new(|| match c_bindings::c_get_hostname() {
	Some(s) => s,
	None => String::from("localhost"),
});

// Default capacity for all heap storage structures.
pub const DEFAULT_CAPACITY: usize = 32;

/// UTF-8 byte-order-mark
pub const UTF8_BOM: [u8; 3] = [0xef, 0xbb, 0xbf];
/// Maximum size of a UTF-8 encoded char, in bytes.
pub const UTF_8_CHAR_MAX_SIZE: usize = 4;

/// String length for a short [`crate::level::Level`] name (f.ex. `INF`).
#[cfg(test)]
pub const LEVEL_SHORT_NAME_LENGTH: usize = 3;
/// Maximum string length for a long [`crate::level::Level`] name (f.ex. `WARNING`).
pub const LEVEL_LONG_NAME_MAX_LENGTH: usize = 7;

/// Attribute key for error details + hash.
pub const ATTRIBUTE_KEY_ERROR: (&str, key::Hash) = ("error", 0x21918751);
/// Attribute key for log level + hash.
pub const ATTRIBUTE_KEY_LEVEL: (&str, key::Hash) = ("level", 0x9b99e7dd);
/// Attribute key for log messages.
pub const ATTRIBUTE_KEY_MESSAGE: (&str, key::Hash) = ("message", 0x24f208e4);
/// Attribute key for timestamps, as string.
pub const ATTRIBUTE_KEY_TIME: (&str, key::Hash) = ("time", 0x5d3c9be4);
/// Attribute key for numeric timestamps;
pub const ATTRIBUTE_KEY_TIMESTAMP: (&str, key::Hash) = ("timestamp", 0xb283d523);

/// Attribute key for caller filename log on updates with details.
pub const ATTRIBUTE_KEY_DETAIL_FILENAME: &str = "caller_filename";
/// Attribute key for caller line on log updates with details.
pub const ATTRIBUTE_KEY_DETAIL_LINE: &str = "caller_line";

/// Restricted attribute keys; these cannot be set by end users.
pub const ATTRIBUTE_KEYS_RESTRICTED: [(&str, key::Hash); 3] = [ATTRIBUTE_KEY_LEVEL, ATTRIBUTE_KEY_TIME, ATTRIBUTE_KEY_TIMESTAMP];
/// Priority attribute keys. These are always returned first when iterating through attributes.
pub const ATTRIBUTE_KEYS_PRIORITY: [(&str, key::Hash); 2] = [ATTRIBUTE_KEY_MESSAGE, ATTRIBUTE_KEY_ERROR];

/// Maximum allowed [`crate::logger::Logger`] depth.
pub const MAX_LOGGER_DEPTH: u16 = 4096;

/// Default log separator for binary format outputs.
pub const DEFAULT_LOG_DELIMITER_BINARY: &[u8] = "".as_bytes();

/// Default log separator for string format outputs.
#[cfg(not(target_os = "windows"))]
pub const DEFAULT_LOG_DELIMITER_STRING: &[u8] = "\n".as_bytes();
#[cfg(target_os = "windows")]
pub const DEFAULT_LOG_DELIMITER_STRING: &[u8] = "\r\n".as_bytes();

/// How long to wait for open threads to finalize.
pub const THREAD_FINALIZE_TIMEOUT: Duration = Duration::from_secs(30);

/// Timeout for network operations.
pub const NETWORK_TIMEOUT: Duration = Duration::from_secs(30);
/// Default journald *NIX socket for writes
#[cfg(unix)]
pub const DEFAULT_JOURNALD_SOCKET: &str = "/run/systemd/journal/socket";
/// Default local *NIX syslog sockets.
#[cfg(unix)]
pub const DEFAULT_LOCAL_SYSLOG_SOCKETS: [&str; 3] = ["/dev/log", "/var/run/log", "/var/run/syslog"];

/// Maximum rendered log depth for [`Format::Full`][crate::format::Format::Full] and [`Format::ColorFull`][crate::format::Format::ColorFull] outputs.
pub const FORMAT_FULL_MAX_DEPTH: LogDepth = 5;
/// Log depth separator for [`Format::Full`][crate::format::Format::Full] and [`Format::ColorFull`][crate::format::Format::ColorFull] outputs.
pub const FORMAT_FULL_DEPTH_SEPARATOR: &str = "   ";
/// [`Format::Full`][crate::format::Format::Full] and [`Format::ColorFull`][crate::format::Format::ColorFull] log depth separator length.
pub const FORMAT_FULL_DEPTH_SEPARATOR_LENGTH: usize = 3;
/// Ellipsis when log depth exceeds [`FORMAT_FULL_MAX_DEPTH`] on [`Format::Full`][crate::format::Format::Full] and [`Format::ColorFull`][crate::format::Format::ColorFull] outputs.
pub const FORMAT_FULL_DEPTH_ELLIPSIS: &str = "...";
/// [`Format::Full`][crate::format::Format::Full] and [`Format::ColorFull`][crate::format::Format::ColorFull] log depth ellipsis length.
pub const FORMAT_FULL_DEPTH_ELLIPSIS_LENGTH: usize = 3;

// Default [`write::IoWriter`] buffer size, intended to minimize I/O operations while logging.
// Should be big enough to contain decimal/hex representations for all types.
pub const IO_WRITER_BUFFER_SIZE: usize = 8192;
