//! Failure policy definitions.

/// Controls how Rasant behaves upon erroring [`Filter`][crate::filter::Filter]s, at
/// either initialization or run time.
#[non_exhaustive]
#[derive(Clone)]
pub enum FilterFailurePolicy {
	/// _(Default)_ [`Filter`][crate::filter::Filter] failures at either
	/// initialization or run time trigger a process-wide panic.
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
