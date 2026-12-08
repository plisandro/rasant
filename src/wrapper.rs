//use std::mem;

use crate::filter::{Filter, FilterError, FilterResult};
use crate::policy::FilterFailurePolicy;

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
	/// Attempts to initialize a new [`Filter`] from a [`FilterSource`].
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

	/// Applies failure policies for a given [`FilterResult`].
	#[inline]
	pub fn apply_policy(&mut self, res: FilterResult) -> FilterResult {
		match res {
			Ok(p) => Ok(p),
			Err(e) => match self.policy {
				// return the error as-is, and let the caller panic
				FilterFailurePolicy::Panic => Err(e),
				// disable the filter altogether, and return a "pass" signal
				FilterFailurePolicy::Disable => {
					self.filter = Err(e);
					Ok(true)
				}
				// ignore the error, return "pass"
				FilterFailurePolicy::Pass => Ok(true),
				// ignore the error, return "skip"
				FilterFailurePolicy::Skip => Ok(false),
			},
		}
	}
}

impl Filter for WrappedFilter {
	#[inline(always)]
	fn name(&self) -> &str {
		match &self.filter {
			Ok(f) => f.name(),
			Err(_) => "[disabled Filter]",
		}
	}

	#[inline(always)]
	fn pass(&mut self, update: &crate::LogUpdate) -> crate::filter::FilterResult {
		match self.filter {
			Ok(ref mut f) => {
				let res = f.pass(update);
				match res {
					// fast path for non-failures
					Ok(p) => Ok(p),
					Err(_) => self.apply_policy(res),
				}
			}
			Err(_) => Ok(true),
			/*
			Err(ref mut e) => match self.policy {
				FilterFailurePolicy::Disable => Ok(true),
				_ => {
					let mut err = FilterError::from("disabled Filter");
					mem::swap(&mut err, e);
					Err(err)
				}
			},
			*/
		}
	}
}
