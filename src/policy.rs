//! Failure policy definitions.

/// Controls how Rasant behaves upon erroring [`Filter`][crate::filter::Filter]s, at
/// either initialization or run time.
///
/// All policies will handle [`FilterError`][crate::filter::FilterError]s, as defined
/// by the public filter API, but unwinding panics can only be handled by policies
/// disabling the [`Filter`][crate::filter::Filter] altogether, or panicking the
/// current thread.
#[non_exhaustive]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FilterFailurePolicy {
	/// _(Default)_ [`Filter`][crate::filter::Filter] errors at initialization time,
	/// and errors/panics at run time, trigger a panic.
	Panic,
	/// No-op failed [`Filter`][crate::filter::Filter]. Upon either initialization
	/// errors, or run time errors/panics, the filter is disabled, and its
	/// underlying logic no longer accessed.
	Disable,
	/// [`Filter`][crate::filter::Filter] runtime errors are ignored, and
	/// return "pass"; panics are unhandled. Has no effect on initialization
	/// errors, which will panic.
	Pass,
	/// [`Filter`][crate::filter::Filter] runtime errors are ignored, and
	/// return "skip"; panics are unhandled. Has no effect on initialization
	/// errors, which will panic.
	Skip,
}

impl Default for FilterFailurePolicy {
	/// Returns the default [`FilterFailurePolicy`].
	fn default() -> Self {
		Self::Panic
	}
}

impl FilterFailurePolicy {
	/// Returns a name for the [`FilterFailurePolicy`].
	pub fn to_str(&self) -> &'static str {
		match *self {
			Self::Panic => "panic",
			Self::Disable => "disable",
			Self::Pass => "pass",
			Self::Skip => "skip",
		}
	}
}
