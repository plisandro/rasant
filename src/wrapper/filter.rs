//! Wrapper for [`Filter`]s, tracking policies and status.

use std::any::Any;
use std::panic;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::attributes::value::Value;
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
		self.1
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
		self.1
	}
}

/// A [`Filter`] wrapper.
pub struct WrappedFilter {
	name: String,
	filter: Mutex<Result<Box<dyn Filter + Send>, FilterError>>,
	policy: FilterFailurePolicy,
	disabled: AtomicBool,
	reported: AtomicBool,
}

impl WrappedFilter {
	/// Attempts to initialize a new [`WrappedFilter`] from a [`FilterSource`].
	pub fn new<T: Filter + Send + 'static>(src: impl FilterSource<T>) -> Result<Self, FilterError> {
		let policy = src.policy();

		match src.into_filter_result() {
			Ok(f) => Ok(Self {
				name: f.name().into(),
				filter: Mutex::new(Ok(Box::new(f))),
				policy,
				disabled: AtomicBool::new(false),
				reported: AtomicBool::new(false),
			}),
			Err(e) => match policy {
				FilterFailurePolicy::Disable => Ok(Self {
					name: "[disabled Filter]".into(),
					filter: Mutex::new(Err(e)),
					policy,
					disabled: AtomicBool::new(true),
					reported: AtomicBool::new(false),
				}),
				_ => Err(e),
			},
		}
	}

	/// Updates the error state for a [`WrappedFilter`] as reported.
	/// Returns the previous state for the reported flag.
	#[inline(always)]
	pub fn set_reported(&self) -> bool {
		self.reported.swap(true, Ordering::AcqRel)
	}

	/// Checks whether the error state for a [`WrappedFilter`] was reported.
	#[inline(always)]
	pub fn reported(&self) -> bool {
		self.disabled.load(Ordering::Relaxed) && self.reported.load(Ordering::Relaxed)
	}

	/// Returns whether the [`WrappedFilter`] is disabled.
	#[inline(always)]
	pub fn disabled(&self) -> bool {
		self.disabled.load(Ordering::Relaxed)
	}

	/// Returns the error state for a [`WrappedFilter`] as a [`Value`].
	#[inline(always)]
	pub fn error_value<'f>(&'f self) -> Value<'f> {
		match *self.filter.lock().unwrap() {
			Ok(_) => None,
			Err(ref e) => Some(e.to_string()),
		}
		.into()
	}

	/// Returns the [`FilterFailurePolicy`] associated with a [`WrappedFilter`]
	#[inline(always)]
	pub fn failure_policy(&self) -> FilterFailurePolicy {
		self.policy
	}

	/// Returns the name for the underlying [`Filter`].
	#[inline(always)]
	pub fn name(&self) -> &str {
		self.name.as_str()
	}

	/// Applies [`Filter`::skip()`] failure policies for a in-[`Filter`] panic.
	#[inline(always)]
	fn apply_skip_policy_panic<C>(&self, panic_payload: &Box<dyn Any + Send>, mut disable_callback: C) -> Result<WrappedFilterResult, FilterError>
	where
		C: FnMut(FilterError),
	{
		let panic_str = if let Some(s) = panic_payload.downcast_ref::<&str>() {
			s
		} else if let Some(s) = panic_payload.downcast_ref::<String>() {
			s.as_str()
		} else {
			"[unknown]"
		};

		disable_callback(FilterError::from(format!("Filter poisoned by panic: {panic_str}")));

		match self.policy {
			FilterFailurePolicy::Disable => Ok(WrappedFilterResult::Disabled),
			_ => Err(FilterError::from(format!("caught unwinding panic \"{panic_str}\""))),
		}
	}

	/// Applies [`Filter`::skip()`] failure policies for a [`FilterResult`].
	#[inline(always)]
	fn apply_skip_policy_error<C>(&self, res: FilterResult, mut disable_callback: C) -> Result<WrappedFilterResult, FilterError>
	where
		C: FnMut(FilterError),
	{
		match res {
			Ok(p) => Ok(if p { WrappedFilterResult::Skip } else { WrappedFilterResult::Pass }),
			Err(e) => match self.policy {
				// return the error as-is, and let the caller panic
				FilterFailurePolicy::Panic => Err(e),
				// disable the filter altogether
				FilterFailurePolicy::Disable => {
					disable_callback(e);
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
	pub fn skip(&self, update: &crate::LogUpdate) -> Result<WrappedFilterResult, FilterError> {
		let mut filter = self.filter.lock().unwrap();
		match *filter {
			Ok(ref mut f) => {
				let cres = panic::catch_unwind(panic::AssertUnwindSafe(|| f.skip(update)));
				let mut disable_callback = |e| {
					*filter = Err(e);
					self.disabled.store(true, Ordering::SeqCst);
				};

				match cres {
					Ok(res) => self.apply_skip_policy_error(res, &mut disable_callback),
					Err(perr) => self.apply_skip_policy_panic(&perr, &mut disable_callback),
				}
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
	use crate::attributes::map::Map;
	use crate::level::Level;
	use crate::test_helpers::filter::{MockFilter, MockFilterResult};

	#[test]
	fn error_at_init() {
		for (policy, want_err, want_disabled) in &[
			(FilterFailurePolicy::Panic, true, false),
			(FilterFailurePolicy::Disable, false, true),
			(FilterFailurePolicy::Pass, true, false),
			(FilterFailurePolicy::Skip, true, false),
		] {
			let filter_init: Result<MockFilter, FilterError> = Err(FilterError::from("oh no"));
			let got = WrappedFilter::new((filter_init, *policy));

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
			// non-errors
			(MockFilter::new(MockFilterResult::Skip), FilterFailurePolicy::Panic, Ok(WrappedFilterResult::Skip), false),
			(MockFilter::new(MockFilterResult::Pass), FilterFailurePolicy::Disable, Ok(WrappedFilterResult::Pass), false),
			(MockFilter::new(MockFilterResult::Skip), FilterFailurePolicy::Pass, Ok(WrappedFilterResult::Skip), false),
			(MockFilter::new(MockFilterResult::Pass), FilterFailurePolicy::Skip, Ok(WrappedFilterResult::Pass), false),
			// filter errors
			(
				MockFilter::new(MockFilterResult::Error),
				FilterFailurePolicy::Panic,
				Err(FilterError::from("MockFilter is broken")),
				false,
			),
			(MockFilter::new(MockFilterResult::Error), FilterFailurePolicy::Disable, Ok(WrappedFilterResult::Disabled), true),
			(MockFilter::new(MockFilterResult::Error), FilterFailurePolicy::Pass, Ok(WrappedFilterResult::Pass), false),
			(MockFilter::new(MockFilterResult::Error), FilterFailurePolicy::Skip, Ok(WrappedFilterResult::Skip), false),
			// filter panics
			(
				MockFilter::new(MockFilterResult::Panic),
				FilterFailurePolicy::Panic,
				Err(FilterError::from("caught unwinding panic \"MockFilter panic\"")),
				true,
			),
			(MockFilter::new(MockFilterResult::Panic), FilterFailurePolicy::Disable, Ok(WrappedFilterResult::Disabled), true),
			(
				MockFilter::new(MockFilterResult::Panic),
				FilterFailurePolicy::Pass,
				Err(FilterError::from("caught unwinding panic \"MockFilter panic\"")),
				true,
			),
			(
				MockFilter::new(MockFilterResult::Panic),
				FilterFailurePolicy::Skip,
				Err(FilterError::from("caught unwinding panic \"MockFilter panic\"")),
				true,
			),
		] {
			let when = Timestamp::now();
			let attrs = Map::new();
			let update = LogUpdate::from((&when, Level::Info, 0, "this is a test log", &attrs));

			let wf = WrappedFilter::new((filter.clone(), *policy)).unwrap();
			let got = wf.skip(&update);

			assert_eq!(wf.disabled(), *want_disabled, "expected WrappedFilter::disabled() = {want_disabled:?} for {filter:?} + {policy:?}");
			if want.is_err() {
				assert_eq!(
					got.unwrap_err().to_string(),
					want.as_ref().unwrap_err().to_string(),
					"expected {want:?} error for {filter:?} + {policy:?}"
				);
			} else {
				assert_eq!(got.unwrap(), *want.as_ref().unwrap(), "expected {want:?} for {filter:?} + {policy:?}");
			}
		}
	}
}
