//! Wrapper for [`Filter`]s, tracking policies and status.

use crate::filter::{Filter, FilterError, FilterResult};
use crate::policy::FilterFailurePolicy;

// Possible return values for a pass/skip [`WrappedFilter`] inquiry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WrappedFilterResult {
	Pass,
	Skip,
	Disabled,
}

// [`FilterSource`] defines all types which can be casted to a [`WrappedFilter`].
pub trait FilterSource<T: Filter> {
	fn into_filter_result(self) -> Result<T, FilterError>;

	fn policy(&self) -> FilterFailurePolicy {
		FilterFailurePolicy::default()
	}
}

/// Single [`Filter`] source for [`WrappedFilter`].
impl<T: Filter> FilterSource<T> for T {
	fn into_filter_result(self) -> Result<T, FilterError> {
		Ok(self)
	}
}

/// [`Filter`] + [`FilterFailurePolicy`] source for [`WrappedFilter`].
impl<T: Filter> FilterSource<T> for (T, FilterFailurePolicy) {
	fn into_filter_result(self) -> Result<T, FilterError> {
		Ok(self.0)
	}

	fn policy(&self) -> FilterFailurePolicy {
		self.1.clone()
	}
}

/// [`Result<Filter, FilterError>`] source for [`WrappedFilter`].
impl<T: Filter> FilterSource<T> for Result<T, FilterError> {
	fn into_filter_result(self) -> Result<T, FilterError> {
		self
	}
}

/// [`Result<Filter, FilterError>`] + [`FilterFailurePolicy`] source for [`WrappedFilter`].
impl<T: Filter> FilterSource<T> for (Result<T, FilterError>, FilterFailurePolicy) {
	fn into_filter_result(self) -> Result<T, FilterError> {
		self.0
	}

	fn policy(&self) -> FilterFailurePolicy {
		self.1.clone()
	}
}

/// A [`Filter`] wrapper.
pub struct WrappedFilter {
	filter: Result<Box<dyn Filter + Send>, FilterError>,
	policy: FilterFailurePolicy,
}

impl WrappedFilter {
	/// Attempts to initialize a new [`WrappedFilter`] from a [`FilterSource`].
	pub fn new<T: Filter + Send + 'static>(src: impl FilterSource<T>) -> Result<Self, FilterError> {
		let policy = src.policy();

		match src.into_filter_result() {
			Ok(f) => Ok(Self { filter: Ok(Box::new(f)), policy }),
			Err(e) => match policy {
				FilterFailurePolicy::Disable => Ok(Self { filter: Err(e), policy }),
				_ => Err(e),
			},
		}
	}

	/// Returns whether the [`WrappedFilter`] is disabled.
	#[inline(always)]
	pub fn disabled(&self) -> bool {
		self.filter.is_err()
	}

	/// Returns the error state for a [`WrappedFilter`].
	#[inline(always)]
	pub fn error(&self) -> Option<&FilterError> {
		match self.filter {
			Ok(_) => None,
			Err(ref e) => Some(e),
		}
	}

	/// Returns the [`FilterFailurePolicy`] associated with a [`WrappedFilter`]
	#[inline(always)]
	pub fn failure_policy(&self) -> FilterFailurePolicy {
		self.policy.clone()
	}

	/// Returns the name for the underlying [`Filter`].
	#[inline(always)]
	pub fn name(&self) -> &str {
		match &self.filter {
			Ok(f) => f.name(),
			Err(_) => "[disabled Filter]",
		}
	}

	/// Applies failure policies for a given [`Filter::skip()`] [`FilterResult`].
	#[inline(always)]
	fn apply_skip_policy(&mut self, res: FilterResult) -> Result<WrappedFilterResult, FilterError> {
		match res {
			Ok(p) => Ok(if p { WrappedFilterResult::Skip } else { WrappedFilterResult::Pass }),
			Err(e) => match self.policy {
				// return the error as-is, and let the caller panic
				FilterFailurePolicy::Panic => Err(e),
				// disable the filter altogether
				FilterFailurePolicy::Disable => {
					self.filter = Err(e);
					Ok(WrappedFilterResult::Disabled)
				}
				// ignore the error, return "pass"
				FilterFailurePolicy::Pass => Ok(WrappedFilterResult::Pass),
				// ignore the error, return "skip"
				FilterFailurePolicy::Skip => Ok(WrappedFilterResult::Skip),
			},
		}
	}

	/// Evaluates whether a [`LogUpdate`] is skipped by the underlying [`Filter`].
	#[inline(always)]
	pub fn skip(&mut self, update: &crate::LogUpdate) -> Result<WrappedFilterResult, FilterError> {
		match self.filter {
			Ok(ref mut f) => {
				let res = f.skip(update);
				self.apply_skip_policy(res)
			}
			Err(_) => Ok(WrappedFilterResult::Disabled),
		}
	}
}

/* ----------------------- Tests ----------------------- */

#[cfg(test)]
mod filter_wrapper {
	use super::*;

	use ntime::Timestamp;

	use crate::LogUpdate;
	use crate::attributes::Map;
	use crate::level::Level;
	use crate::test_helpers::filter::DummyFilter;

	#[test]
	fn error_at_init() {
		for (policy, want_err, want_disabled) in &[
			(FilterFailurePolicy::Panic, true, false),
			(FilterFailurePolicy::Disable, false, true),
			(FilterFailurePolicy::Pass, true, false),
			(FilterFailurePolicy::Skip, true, false),
		] {
			let filter_init: Result<DummyFilter, FilterError> = Err(FilterError::from("oh no"));
			let got = WrappedFilter::new((filter_init, policy.clone()));

			if *want_err {
				assert!(got.is_err(), "expected WrappedFilter error for {policy:?}, got none");
			} else {
				assert_eq!(got.unwrap().disabled(), *want_disabled, "unexpected disabled() WrappedFilter state for {policy:?}");
			}
		}
	}

	#[test]
	fn policy_handling() {
		for (filter, policy, want, want_disabled) in &[
			(DummyFilter { skip_res: true, skip_err: false }, FilterFailurePolicy::Panic, Ok(WrappedFilterResult::Skip), false),
			(DummyFilter { skip_res: false, skip_err: false }, FilterFailurePolicy::Disable, Ok(WrappedFilterResult::Pass), false),
			(DummyFilter { skip_res: true, skip_err: false }, FilterFailurePolicy::Pass, Ok(WrappedFilterResult::Skip), false),
			(DummyFilter { skip_res: false, skip_err: false }, FilterFailurePolicy::Skip, Ok(WrappedFilterResult::Pass), false),
			(
				DummyFilter { skip_res: false, skip_err: true },
				FilterFailurePolicy::Panic,
				Err(FilterError::from("DummyFilter is broken")),
				false,
			),
			(DummyFilter { skip_res: false, skip_err: true }, FilterFailurePolicy::Disable, Ok(WrappedFilterResult::Disabled), true),
			(DummyFilter { skip_res: false, skip_err: true }, FilterFailurePolicy::Pass, Ok(WrappedFilterResult::Pass), false),
			(DummyFilter { skip_res: false, skip_err: true }, FilterFailurePolicy::Skip, Ok(WrappedFilterResult::Skip), false),
		] {
			let when = Timestamp::now();
			let attrs = Map::new();
			let update = LogUpdate::from((&when, Level::Info, 0, "this is a test log", &attrs));

			let mut wf = WrappedFilter::new((filter.clone(), policy.clone())).unwrap();
			let got = wf.skip(&update);

			if want.is_err() {
				assert_eq!(
					got.unwrap_err().to_string(),
					want.as_ref().unwrap_err().to_string(),
					"expected {want:?} error for {filter:?} + {policy:?}"
				);
			} else {
				assert_eq!(got.unwrap(), *want.as_ref().unwrap(), "expected {want:?} for {filter:?} + {policy:?}");
				assert_eq!(wf.disabled(), *want_disabled, "expected WrappedFilter::disabled() = {want_disabled:?} for {filter:?} + {policy:?}");
			}
		}
	}
}
