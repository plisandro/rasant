//! Wrapper for [`Sink`]s, tracking policies and status.

use std::any::Any;
use std::panic;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::attributes::value::Value;
use crate::policy::SinkFailurePolicy;
use crate::sink::{Sink, SinkError, SinkResult};
use crate::types::CachePadded;

// Possible return values for a pass/skip [`WrappedSink`] inquiry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WrappedSinkResult {
	Ok,
	Disabled,
}

// [`SinkSource`] defines all types which can be casted to a [`WrappedSink`].
pub trait SinkSource<T: Sink> {
	fn into_sink_result(self) -> Result<T, SinkError>;

	fn policy(&self) -> SinkFailurePolicy {
		SinkFailurePolicy::default()
	}
}

/// Single [`Sink`] source for [`WrappedSink`].
impl<T: Sink> SinkSource<T> for T {
	fn into_sink_result(self) -> Result<T, SinkError> {
		Ok(self)
	}
}

/// [`Sink`] + [`SinkFailurePolicy`] source for [`WrappedSink`].
impl<T: Sink> SinkSource<T> for (T, SinkFailurePolicy) {
	fn into_sink_result(self) -> Result<T, SinkError> {
		Ok(self.0)
	}

	fn policy(&self) -> SinkFailurePolicy {
		self.1
	}
}

/// [`Result<Sink, SinkError>`] source for [`WrappedSink`].
impl<T: Sink> SinkSource<T> for Result<T, SinkError> {
	fn into_sink_result(self) -> Result<T, SinkError> {
		self
	}
}

/// [`Result<Sink, SinkError>`] + [`SinkFailurePolicy`] source for [`WrappedSink`].
impl<T: Sink> SinkSource<T> for (Result<T, SinkError>, SinkFailurePolicy) {
	fn into_sink_result(self) -> Result<T, SinkError> {
		self.0
	}

	fn policy(&self) -> SinkFailurePolicy {
		self.1
	}
}

/// A [`Sink`] wrapper.
pub struct WrappedSink {
	name: String,
	sink: Mutex<Result<Box<dyn Sink + Send>, SinkError>>,
	policy: SinkFailurePolicy,
	disabled: CachePadded<AtomicBool>,
	reported: CachePadded<AtomicBool>,
}

impl WrappedSink {
	/// Attempts to initialize a new [`WrappedSink`] from a [`SinkSource`].
	pub fn new<T: Sink + Send + 'static>(src: impl SinkSource<T>) -> Result<Self, SinkError> {
		let policy = src.policy();

		match src.into_sink_result() {
			Ok(f) => Ok(Self {
				name: f.name().into(),
				sink: Mutex::new(Ok(Box::new(f))),
				policy,
				disabled: CachePadded::new(AtomicBool::new(false)),
				reported: CachePadded::new(AtomicBool::new(false)),
			}),
			Err(e) => match policy {
				SinkFailurePolicy::Disable => Ok(Self {
					name: "[disabled Sink]".into(),
					sink: Mutex::new(Err(e)),
					policy,
					disabled: CachePadded::new(AtomicBool::new(true)),
					reported: CachePadded::new(AtomicBool::new(false)),
				}),
				_ => Err(e),
			},
		}
	}

	/// Updates the error state for a [`WrappedSink`] as reported.
	/// Returns the previous state for the reported flag.
	#[inline(always)]
	pub fn set_reported(&self) -> bool {
		self.reported.swap(true, Ordering::AcqRel)
	}

	/// Checks whether the error state for a [`WrappedSink`] was reported.
	#[inline(always)]
	pub fn reported(&self) -> bool {
		self.disabled.load(Ordering::Relaxed) && self.reported.load(Ordering::Relaxed)
	}

	/// Returns whether the [`WrappedSink`] is disabled.
	#[inline(always)]
	pub fn disabled(&self) -> bool {
		self.disabled.load(Ordering::Relaxed)
	}

	/// Returns the error state for a [`WrappedSink`] as a [`Value`].
	#[inline(always)]
	pub fn error_value<'f>(&'f self) -> Value<'f> {
		match *self.sink.lock().unwrap() {
			Ok(_) => None,
			Err(ref e) => Some(e.to_string()),
		}
		.into()
	}

	/// Returns the [`SinkFailurePolicy`] associated with a [`WrappedSink`]
	#[inline(always)]
	pub fn failure_policy(&self) -> SinkFailurePolicy {
		self.policy
	}

	/// Returns the name for the underlying [`Sink`].
	#[inline(always)]
	pub fn name(&self) -> &str {
		self.name.as_str()
	}

	/// Applies failure policies for a in-[`Sink`] panic.
	#[inline(always)]
	fn apply_policy_panic<C>(&self, panic_payload: &Box<dyn Any + Send>, mut disable_callback: C) -> Result<WrappedSinkResult, SinkError>
	where
		C: FnMut(SinkError),
	{
		let panic_str = if let Some(s) = panic_payload.downcast_ref::<&str>() {
			s
		} else if let Some(s) = panic_payload.downcast_ref::<String>() {
			s.as_str()
		} else {
			"[unknown]"
		};

		disable_callback(SinkError::from(format!("Sink poisoned by panic: {panic_str}")));

		match self.policy {
			SinkFailurePolicy::Disable => Ok(WrappedSinkResult::Disabled),
			_ => Err(SinkError::from(format!("caught unwinding panic \"{panic_str}\""))),
		}
	}

	/// Applies failure policies for a [`SinkResult`].
	#[inline(always)]
	fn apply_policy_error<C>(&self, res: SinkResult, mut disable_callback: C) -> Result<WrappedSinkResult, SinkError>
	where
		C: FnMut(SinkError),
	{
		match res {
			Ok(_) => Ok(WrappedSinkResult::Ok),
			Err(e) => match self.policy {
				// return the error as-is, and let the caller panic
				SinkFailurePolicy::Panic => Err(e),
				// disable the Sink altogether
				SinkFailurePolicy::Disable => {
					disable_callback(e);
					Ok(WrappedSinkResult::Disabled)
				}
				// ignore the error
				SinkFailurePolicy::Ignore => Ok(WrappedSinkResult::Ok),
			},
		}
	}

	/// Write a [`LogUpdate`][log_update::LogUpdate] into the underlying [`Sink`].
	#[inline(always)]
	pub fn log(&self, update: &crate::LogUpdate) -> Result<WrappedSinkResult, SinkError> {
		let mut sink = self.sink.lock().unwrap();
		match *sink {
			Ok(ref mut s) => {
				let cres = panic::catch_unwind(panic::AssertUnwindSafe(|| s.log(update)));
				let mut disable_callback = |e| {
					*sink = Err(e);
					self.disabled.store(true, Ordering::SeqCst);
				};

				match cres {
					Ok(res) => self.apply_policy_error(res, &mut disable_callback),
					Err(perr) => self.apply_policy_panic(&perr, &mut disable_callback),
				}
			}
			Err(_) => Ok(WrappedSinkResult::Disabled),
		}
	}

	/// Flushes the underlying [`Sink`].
	#[inline(always)]
	pub fn flush(&self) -> Result<WrappedSinkResult, SinkError> {
		let mut sink = self.sink.lock().unwrap();
		match *sink {
			Ok(ref mut s) => {
				let cres = panic::catch_unwind(panic::AssertUnwindSafe(|| s.flush()));
				let mut disable_callback = |e| {
					*sink = Err(e);
					self.disabled.store(true, Ordering::SeqCst);
				};

				match cres {
					Ok(res) => self.apply_policy_error(res, &mut disable_callback),
					Err(perr) => self.apply_policy_panic(&perr, &mut disable_callback),
				}
			}
			Err(_) => Ok(WrappedSinkResult::Disabled),
		}
	}
}

/* ----------------------- Tests ----------------------- */

#[cfg(test)]
mod sink_wrapper {
	use super::*;

	use ntime::Timestamp;

	use crate::LogUpdate;
	use crate::attributes::map::Map;
	use crate::level::Level;
	use crate::test_helpers::sink::{MockSink, MockSinkResult};

	#[test]
	fn error_at_init() {
		for (policy, want_err, want_disabled) in &[
			(SinkFailurePolicy::Panic, true, false),
			(SinkFailurePolicy::Disable, false, true),
			(SinkFailurePolicy::Ignore, true, false),
		] {
			let sink_init: Result<MockSink, SinkError> = Err(SinkError::from("oh no"));
			let got = WrappedSink::new((sink_init, *policy));

			if *want_err {
				assert!(got.is_err(), "expected WrappedSink error for {policy:?}, got none");
			} else {
				assert_eq!(got.unwrap().disabled(), *want_disabled, "unexpected disabled() WrappedSink state for {policy:?}");
			}
		}
	}

	#[test]
	fn policy_handling() {
		for (sink, policy, want, want_disabled) in &[
			// non-errors
			(MockSink::new(MockSinkResult::Ok), SinkFailurePolicy::Panic, Ok(WrappedSinkResult::Ok), false),
			(MockSink::new(MockSinkResult::Ok), SinkFailurePolicy::Disable, Ok(WrappedSinkResult::Ok), false),
			(MockSink::new(MockSinkResult::Ok), SinkFailurePolicy::Ignore, Ok(WrappedSinkResult::Ok), false),
			// sink errors
			(MockSink::new(MockSinkResult::Error), SinkFailurePolicy::Panic, Err(SinkError::from("MockSink is broken")), false),
			(MockSink::new(MockSinkResult::Error), SinkFailurePolicy::Disable, Ok(WrappedSinkResult::Disabled), true),
			(MockSink::new(MockSinkResult::Error), SinkFailurePolicy::Ignore, Ok(WrappedSinkResult::Ok), false),
			// sink panics
			(
				MockSink::new(MockSinkResult::Panic),
				SinkFailurePolicy::Panic,
				Err(SinkError::from("caught unwinding panic \"MockSink panic\"")),
				true,
			),
			(MockSink::new(MockSinkResult::Panic), SinkFailurePolicy::Disable, Ok(WrappedSinkResult::Disabled), true),
			(
				MockSink::new(MockSinkResult::Panic),
				SinkFailurePolicy::Ignore,
				Err(SinkError::from("caught unwinding panic \"MockSink panic\"")),
				true,
			),
		] {
			let when = Timestamp::now();
			let attrs = Map::new();
			let update = LogUpdate::from((&when, Level::Info, 0, "this is a test log", &attrs));

			let ws = WrappedSink::new((sink.clone(), *policy)).unwrap();
			let got = ws.log(&update);

			assert_eq!(ws.disabled(), *want_disabled, "expected WrappedSink::disabled() = {want_disabled:?} for {sink:?} + {policy:?}");
			if want.is_err() {
				assert_eq!(
					got.unwrap_err().to_string(),
					want.as_ref().unwrap_err().to_string(),
					"expected {want:?} error for {sink:?} + {policy:?}"
				);
			} else {
				assert_eq!(got.unwrap(), *want.as_ref().unwrap(), "expected {want:?} for {sink:?} + {policy:?}");
			}
		}
	}
}
