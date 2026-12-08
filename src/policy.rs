//! Failure policy definitions.

/// Controls how Rasant behaves upon erroring [`Filter`][crate::filter::Filter]s, at
/// either initialization or run time.
///
/// Note these policies apply only to [`FilterError`][crate::filter::FilterError]s,
/// as defined by the public filter API; panics within [`Filter`][crate::filter::Filter]s
/// are unhandled.
#[non_exhaustive]
#[derive(Clone, Debug)]
pub enum FilterFailurePolicy {
	/// _(Default)_ [`Filter`][crate::filter::Filter] failures at either
	/// initialization or run time trigger a panic.
	Panic,
	/// No-op failed [`Filter`][crate::filter::Filter]. Upon either initialization
	/// or run time failures, the filter is disabled; checks will unconditionally
	/// return "pass", without accessing its underlying logic.
	Disable,
	/// [`Filter`][crate::filter::Filter] runtime failures are ignored, and
	/// return "pass". Has no effect on initialization errors, which will panic.
	Pass,
	/// [`Filter`][crate::filter::Filter] runtime failures are ignored, and
	/// return "skip". Has no effect on initialization errors, which will panic.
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
