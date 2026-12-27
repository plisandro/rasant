use core::panic;
use ntime::Timestamp;
use std::cell::RefCell;
use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::attributes;
use crate::attributes::Value;
use crate::constant::{ATTRIBUTE_KEY_DETAIL_FILENAME, ATTRIBUTE_KEY_DETAIL_LINE, ATTRIBUTE_KEY_ERROR, DEFAULT_CAPACITY, MAX_LOGGER_DEPTH};
use crate::filter::Filter;
use crate::format;
use crate::level::Level;
use crate::log_update::{LogDepth, LogUpdate};
use crate::queue;
use crate::sink::Sink;
use crate::types::{WrappedFilterRef, WrappedSinkRef};
use crate::wrapper::filter::{FilterSource, WrappedFilter, WrappedFilterResult};
use crate::wrapper::sink::{SinkSource, WrappedSink, WrappedSinkResult};

/// A global refcount of active [`Logger`]s.
pub static GLOBAL_ACTIVE_LOGGERS: AtomicUsize = AtomicUsize::new(0);

/// An empty list of log arguments for [`Logger`] methods.
const EMPTY_ARGS: &[(&str, Value)] = &[];

/// Base logger structure for Rasant.
pub struct Logger {
	enabled: bool,
	depth: LogDepth,
	level: Level,
	detail_level: Option<Level>,
	is_async: bool,
	attributes: attributes::Map,
	sinks: Vec<WrappedSinkRef>,
	filters: Vec<WrappedFilterRef>,
	tmp_attributes: RefCell<attributes::Map>,
}

impl Default for Logger {
	fn default() -> Self {
		Self::new()
	}
}

impl<'i> Logger {
	/// Creates a brand new [`Logger`] instance, with a default level of [`Level::Warning`]
	/// and no associated sinks.
	pub fn new() -> Self {
		GLOBAL_ACTIVE_LOGGERS.fetch_add(1, Ordering::AcqRel);

		Self {
			enabled: true,
			depth: 0,
			level: Level::Warning,
			detail_level: None,
			is_async: false,
			attributes: attributes::Map::new(),
			sinks: Vec::with_capacity(DEFAULT_CAPACITY),
			filters: Vec::with_capacity(DEFAULT_CAPACITY),
			tmp_attributes: RefCell::new(attributes::Map::new()),
		}
	}

	/// Returns whether this [`Logger`] is enabled or not. Disabled loggers will not write to
	/// any [`sink`][crate::sink], regardless of [`Level`].
	pub fn is_enabled(&self) -> bool {
		self.enabled
	}

	/// Enables this [`Logger`].
	pub fn enable(&mut self) {
		self.enabled = true;
	}

	/// Disables this [`Logger`].
	pub fn disable(&mut self) {
		self.enabled = false;
	}

	/// Returns `true` if this is a root [`Logger`] instance - i.e. it has no parents.
	pub fn is_root(&self) -> bool {
		self.depth == 0
	}

	fn has_sinks(&self) -> bool {
		!self.sinks.is_empty()
	}

	/// Returns the log [`Level`] for this [`Logger`] instance.
	pub fn level(&self) -> &Level {
		&self.level
	}

	/// Returns the detail log [`Level`] for this [`Logger`] instance, if any.
	pub fn detail_level(&self) -> &Option<Level> {
		&self.detail_level
	}

	/// Sets the log [`Level`] for this [`Logger`] instance.
	///
	/// Log updates below the given [`Level`] are ignored.
	pub fn set_level(&mut self, level: Level) -> &mut Self {
		if self.has_sinks() && self.level != level {
			self.trace_with("log level updated", [("new_level", level.into()), ("old_level", self.level.into())]);
		}
		self.level = level;

		self
	}

	/// Sets an optional detail log [`Level`] for this [`Logger`] instance.
	///
	/// Log updates at this [`Level`], or lower, get additional detail attributes
	/// such as source file name + line.
	pub fn set_detail_level(&mut self, level: Option<Level>) -> &mut Self {
		if self.has_sinks() && self.detail_level != level {
			self.trace_with("detail log level updated", [("new_detail_level", level.into()), ("old_detail_level", self.detail_level.into())]);
		}
		self.detail_level = level;

		self
	}

	/// Makes this [`Logger`] write all [`Level`]s, by setting the log level
	/// to minimum ([`Level::Trace`]).
	pub fn set_all_levels(&mut self) -> &mut Self {
		self.set_level(Level::Trace);

		self
	}

	/// Makes this [`Logger`] log all [`Level`]s with detail attributes, by setting
	/// the detail log level to maximum ([`Level::Panic`]).
	pub fn set_detail_all_levels(&mut self) -> &mut Self {
		self.set_detail_level(Some(Level::Panic));

		self
	}

	/// Evaluates whether this [`Logger`] is in async mode or not.
	pub fn is_async(&self) -> bool {
		self.is_async
	}

	/// Enables/disables async mode for this [`Logger`].
	///
	/// When async mode is enabled, log updates return immediately but are queued to
	/// write to the [`sink`][crate::sink]s associated to the [`Logger`] by a separate worker thread.
	/// Log updates for a given [`Logger`] are guaranteed to write in order.
	pub fn set_async(&mut self, async_writes: bool) -> &mut Self {
		if async_writes == self.is_async {
			// nothing to do
			return self;
		}

		match async_writes {
			true => {
				queue::inc_refcount();
				self.is_async = true;
			}
			false => {
				self.is_async = false;
				queue::dec_refcount();
			}
		};

		if self.has_sinks() {
			self.trace_with(
				if async_writes { "enabled async log updates" } else { "disabled async log updates" },
				// downcast loggers count to u64, just to ensure it's not logged as hex (usize)
				[("total_async_loggers", Value::from(u64::try_from(queue::refcount()).ok()))],
			);
		}

		self
	}

	/// Adds a new logging [`sink`][crate::sink] to the [`Logger`] instance.
	///
	/// [`sink`][crate::sink]s can be initialized from either fallible or
	/// infallible sources, with an optional [failure policy][crate::policy::SinkFailurePolicy]
	/// to configure behavior upon errors. Failed sinks will otherwise panic by default.
	///
	/// ```rust,ignore
	/// x.add_sink(Sink)
	/// x.add_sink((Sink, SinkFailurePolicy))
	/// x.add_sink(Result<Sink, SinkError>)
	/// x.add_sink((Result<Sink, SinkError>, SinkFailurePolicy))
	/// ```
	///
	/// At least one enabled [`sink`][crate::sink] is required for logging operations to succeed.
	pub fn add_sink<T: Sink + Send + 'static>(&mut self, source: impl SinkSource<T>) -> &mut Self {
		let wsink = match WrappedSink::new(source) {
			Ok(res) => res,
			Err(e) => panic!("failed to add logging sink: {e}"),
		};

		if wsink.disabled() {
			if self.has_sinks() {
				self.trace_with(
					"new log sink failed to initialize",
					[
						("failure_policy", wsink.failure_policy().to_str().into()),
						("error", wsink.error_value()),
						("total_sinks", (self.sinks.len() as u64).into()),
					],
				);
			}

			return self;
		}

		let name = wsink.name().to_owned();
		let failure_policy = wsink.failure_policy();
		self.sinks.push(Arc::new(wsink));

		self.trace_with(
			"added new log sink",
			[
				("name", Value::from(name)),
				("failure_policy", Value::from(failure_policy.to_str())),
				("total_sinks", Value::from(self.sinks.len() as u64)),
			],
		);

		self
	}

	/// Adds a new logging [`Filter`] to the [`Logger`] instance.
	///
	/// [`Filter`]s can be initialized from either fallible or infallible sources,
	/// with an optional [failure policy][crate::policy::FilterFailurePolicy] to
	/// configure behavior upon errors. Failed filters will otherwise panic by default.
	///
	/// ```rust,ignore
	/// x.add_filter(Filter)
	/// x.add_filter((Filter, FilterFailurePolicy))
	/// x.add_filter(Result<Filter, FilterError>)
	/// x.add_filter((Result<Filter, FilterError>, FilterFailurePolicy))
	/// ```
	///
	/// Note that [`Filter`]s are evaluated at logging time, and will introduce
	/// latency regardless of whether the [`Logger`] is async or not.
	pub fn add_filter<T: Filter + Send + 'static>(&mut self, source: impl FilterSource<T>) -> &mut Self {
		let wfilter = match WrappedFilter::new(source) {
			Ok(res) => res,
			Err(e) => panic!("failed to add logging filter: {e}"),
		};

		if wfilter.disabled() {
			if self.has_sinks() {
				self.trace_with(
					"new log filter failed to initialize",
					[
						("failure_policy", Value::from(wfilter.failure_policy().to_str())),
						("error", wfilter.error_value()),
						("total_filters", Value::from(self.filters.len() as u64)),
					],
				);
			}

			wfilter.set_reported();
			return self;
		}

		if self.has_sinks() {
			self.trace_with(
				"added new log filter",
				[
					("name", Value::from(String::from(wfilter.name()))),
					("failure_policy", Value::from(wfilter.failure_policy().to_str())),
					("total_filters", Value::from(self.filters.len() as u64 + 1)),
				],
			);
		}
		self.filters.push(Arc::new(wfilter));

		self
	}

	/// Sets an attribute value for a [`Logger`].
	///
	/// Attributes are key-value pairs of {attribute_name, [`Value`]}, and are attached
	/// to all log operations performed by the [`Logger`]. If the attribute already exists,
	/// it is overwritten.
	///
	/// The provided value must implement [`Into`] for [`Value`].
	pub fn set<T: Into<Value<'i>>>(&mut self, key: &'i str, v: T) -> &mut Self
	where
		Value<'i>: From<T>,
	{
		self.attributes.insert(key, Value::from(v));
		self
	}

	/// Normalizes user provided log op parameters and performs a log write.
	fn log_expanded<K: AsRef<str>>(
		&self,
		level: Level,
		msg: &'i str,
		attrs: impl AsRef<[(K, Value<'i>)]>,
		extra_attrs: impl AsRef<[(&'i str, Value<'i>)]>,
		loc: &'static panic::Location<'static>,
	) -> &Self {
		if !self.enabled {
			return self;
		}
		if !self.has_sinks() {
			panic!("tried to log without sinks configured at \"{file}\", line {line}", file = loc.file(), line = loc.line());
		}
		// bail out early on negative log requests
		if !self.level.covers(&level) {
			return self;
		}

		let when = Timestamp::now();

		// main logging logic
		let mut panic_msg: Option<String> = None;
		let mut do_log = |update: &LogUpdate, sinks_disabled: &mut bool, filters_disabled: &mut bool| {
			// if we're about to panic, parse the message before attempting to
			// deliver the log update - and losing ownership.
			if *update.level() == Level::Panic && panic_msg.is_none() {
				panic_msg = Some(format::as_panic_string(update));
			}

			// check update against filters
			let mut filter_skip = false;
			for wf in self.filters.iter() {
				match wf.skip(update) {
					Err(e) => {
						panic!(
							"failed to evaluate filter \"{name}\" at \"{file}\", line {line}: {e}",
							name = wf.name().to_owned(),
							file = loc.file(),
							line = loc.line()
						);
					}
					Ok(r) => match r {
						WrappedFilterResult::Pass => (),
						WrappedFilterResult::Skip => {
							filter_skip = true;
							break;
						}
						WrappedFilterResult::Disabled => *filters_disabled |= !wf.reported(),
					},
				}
			}
			if filter_skip {
				return;
			}

			// send log update to all sinks
			let mut did_log = false;
			for ws in self.sinks.iter() {
				if self.is_async {
					match ws.disabled() {
						true => *sinks_disabled |= !ws.reported(),
						false => {
							queue::log(ws, update);
							did_log = true;
						}
					}
					continue;
				}

				match ws.log(update) {
					Err(e) => {
						let loc = panic::Location::caller();
						panic!(
							"failed to log update {update:?} on sink {name} at \"{file}\", line {line}: {e}",
							name = ws.name().to_owned(),
							file = loc.file(),
							line = loc.line()
						);
					}
					Ok(r) => match r {
						WrappedSinkResult::Ok => did_log = true,
						WrappedSinkResult::Disabled => *sinks_disabled |= !ws.reported(),
					},
				}
			}
			if !did_log {
				panic!(
					"tried to log with {total}/{total} disabled sink(s) at \"{file}\", line {line}",
					total = self.sinks.len(),
					file = loc.file(),
					line = loc.line()
				);
			}
		};

		// flags whether any filters were disabled during the log process
		let mut filters_disabled = false;
		// flags whether any sinks were disabled during the log process
		let mut sinks_disabled = false;

		// resolve attributes, expanding them if necessary
		let attrs = attrs.as_ref();
		let extra_attrs = extra_attrs.as_ref();
		let with_details = self.detail_level.is_some_and(|dl| dl.includes(&level)) || level == Level::Panic;
		match !attrs.is_empty() || !extra_attrs.is_empty() || with_details {
			false => {
				// no argument expansion required
				let update = LogUpdate::from((&when, level, self.depth, msg, &self.attributes));
				do_log(&update, &mut sinks_disabled, &mut filters_disabled);
			}
			true => match self.tmp_attributes.try_borrow_mut() {
				Err(e) => panic!("failed to aqcquire temporary attributes::Map: {e}"),
				Ok(mut tmp_attrs) => {
					// straight up copying and extending ephemeral attributes is the most efficient
					// way to deal with potential collisions. trust me, i've tried everything else.
					tmp_attrs.copy_from(&self.attributes);
					attrs.iter().for_each(|(k, v)| tmp_attrs.insert_ref_ephemeral(k.as_ref(), v));
					extra_attrs.iter().for_each(|(k, v)| tmp_attrs.insert_ref_ephemeral(k, v));

					if with_details {
						tmp_attrs.insert_ephemeral(ATTRIBUTE_KEY_DETAIL_FILENAME, loc.file().into());
						tmp_attrs.insert_ephemeral(ATTRIBUTE_KEY_DETAIL_LINE, loc.line().into());
					}

					let update = LogUpdate::from((&when, level, self.depth, msg, &*tmp_attrs));
					do_log(&update, &mut sinks_disabled, &mut filters_disabled);
				}
			},
		};

		// log state for disabled sinks and filters, if any
		while filters_disabled || sinks_disabled {
			// performs a one-shot trace log write
			let mut do_trace_log = |msg: &str, attrs: &[(&'i str, Value)], sinks_disabled: &mut bool, filters_disabled: &mut bool| {
				if !self.level.covers(&Level::Trace) {
					return;
				}

				match self.tmp_attributes.try_borrow_mut() {
					Err(e) => panic!("failed to aqcquire temporary attributes::Map for internal trace: {e}"),
					Ok(mut tmp_attrs) => {
						tmp_attrs.clear();
						for (k, v) in attrs.iter() {
							tmp_attrs.insert_ref(k, v);
						}

						let when = Timestamp::now();
						let update = LogUpdate::from((&when, Level::Trace, self.depth, msg, &*tmp_attrs));
						do_log(&update, sinks_disabled, filters_disabled);
					}
				}
			};

			if filters_disabled {
				filters_disabled = false;
				for wf in self.filters.iter() {
					if !wf.disabled() || wf.set_reported() {
						continue;
					}

					do_trace_log(
						"log filter disabled",
						&[
							// TODO: rework once Errors are supported as Values.
							("error", wf.error_value()),
							("name", String::from(wf.name()).into()),
							("failure_policy", wf.failure_policy().to_str().into()),
							("total_filters", (self.filters.len() as u64).into()),
						],
						&mut sinks_disabled,
						&mut filters_disabled,
					);
				}
			}

			if sinks_disabled {
				sinks_disabled = false;
				for ws in self.sinks.iter() {
					if !ws.disabled() || ws.set_reported() {
						continue;
					}

					do_trace_log(
						"log sink disabled",
						&[
							// TODO: rework once Errors are supported as Values.
							("error", ws.error_value()),
							("name", String::from(ws.name()).into()),
							("failure_policy", ws.failure_policy().to_str().into()),
							("total_sinks", (self.sinks.len() as u64).into()),
						],
						&mut sinks_disabled,
						&mut filters_disabled,
					);
				}
			}
		}

		if let Some(msg) = panic_msg {
			// oh no :( log as best we can, then bail out
			self.flush();
			panic!("{}", msg);
		}

		self
	}

	/// Logs a message with a given level, and no additional attributes.
	#[inline]
	#[track_caller]
	pub fn log(&self, level: Level, msg: &'i str) -> &Self {
		self.log_expanded(level, msg, EMPTY_ARGS, EMPTY_ARGS, panic::Location::caller())
	}

	/// Logs a message with a given level and additional attribute [`Value`]s.
	#[inline]
	#[track_caller]
	pub fn log_with<K: AsRef<str>>(&self, level: Level, msg: &'i str, attrs: impl AsRef<[(K, Value<'i>)]>) -> &Self {
		self.log_expanded(level, msg, attrs, EMPTY_ARGS, panic::Location::caller())
	}

	/// Logs a [`Level::Trace`] message, with no additional attributes.
	#[inline]
	#[track_caller]
	pub fn trace(&self, msg: &'i str) -> &Self {
		self.log_expanded(Level::Trace, msg, EMPTY_ARGS, EMPTY_ARGS, panic::Location::caller())
	}

	/// Logs a [`Level::Trace`] message, with additional attribute [`Value`]s.
	#[inline]
	#[track_caller]
	pub fn trace_with<K: AsRef<str>>(&self, msg: &'i str, attrs: impl AsRef<[(K, Value<'i>)]>) -> &Self {
		self.log_expanded(Level::Trace, msg, attrs, EMPTY_ARGS, panic::Location::caller())
	}

	/// Logs a [`Level::Debug`] message, with no additional attributes.
	#[inline]
	pub fn debug(&self, msg: &'i str) -> &Self {
		self.log_expanded(Level::Debug, msg, EMPTY_ARGS, EMPTY_ARGS, panic::Location::caller())
	}

	/// Logs a [`Level::Debug`] message, with additional attribute [`Value`]s.
	#[inline]
	pub fn debug_with<K: AsRef<str>>(&self, msg: &'i str, attrs: impl AsRef<[(K, Value<'i>)]>) -> &Self {
		self.log_expanded(Level::Debug, msg, attrs, EMPTY_ARGS, panic::Location::caller())
	}

	/// Logs a [`Level::Info`] message, with no additional attributes.
	#[inline]
	pub fn info(&self, msg: &'i str) -> &Self {
		self.log_expanded(Level::Info, msg, EMPTY_ARGS, EMPTY_ARGS, panic::Location::caller())
	}

	/// Logs a [`Level::Info`] message, with additional attribute [`Value`]s.
	#[inline]
	pub fn info_with<K: AsRef<str>>(&self, msg: &'i str, attrs: impl AsRef<[(K, Value<'i>)]>) -> &Self {
		self.log_expanded(Level::Info, msg, attrs, EMPTY_ARGS, panic::Location::caller())
	}

	/// Logs a [`Level::Warning`] message, with no additional attributes.
	#[inline]
	pub fn warn(&self, msg: &'i str) -> &Self {
		self.log_expanded(Level::Warning, msg, EMPTY_ARGS, EMPTY_ARGS, panic::Location::caller())
	}

	/// Logs a [`Level::Warning`] message, with additional attribute [`Value`]s.
	#[inline]
	pub fn warn_with<K: AsRef<str>>(&self, msg: &'i str, attrs: impl AsRef<[(K, Value<'i>)]>) -> &Self {
		self.log_expanded(Level::Warning, msg, attrs, EMPTY_ARGS, panic::Location::caller())
	}

	/// Logs a [`Level::Error`] message, with no additional attributes.
	#[inline]
	pub fn err(&self, msg: &'i str) -> &Self {
		self.log_expanded(Level::Error, msg, EMPTY_ARGS, EMPTY_ARGS, panic::Location::caller())
	}

	/// Logs a [`Level::Error`] message, with additional attribute [`Value`]s.
	#[inline]
	pub fn err_with<K: AsRef<str>>(&self, msg: &'i str, attrs: impl AsRef<[(K, Value<'i>)]>) -> &Self {
		self.log_expanded(Level::Error, msg, attrs, EMPTY_ARGS, panic::Location::caller())
	}

	/// Logs a [`Level::Error`] message for a given [`Error`], with no additional attributes.
	#[inline]
	pub fn error<T: Error>(&self, error: T, msg: &'i str) -> &Self {
		self.log_expanded(Level::Error, msg, EMPTY_ARGS, [(ATTRIBUTE_KEY_ERROR, Value::from(error.to_string()))], panic::Location::caller())
	}

	/// Logs a [`Level::Error`] message for a given [`Error`], with additional attribute [`Value`]s.
	#[inline]
	pub fn error_with<T: Error, K: AsRef<str>>(&self, error: T, msg: &'i str, attrs: impl AsRef<[(K, Value<'i>)]>) -> &Self {
		self.log_expanded(Level::Error, msg, attrs, [(ATTRIBUTE_KEY_ERROR, Value::from(error.to_string()))], panic::Location::caller())
	}

	/// Logs a [`Level::Fatal`] message, with no additional attributes.
	#[inline]
	pub fn fatal(&self, msg: &'i str) -> &Self {
		self.log_expanded(Level::Fatal, msg, EMPTY_ARGS, EMPTY_ARGS, panic::Location::caller())
	}

	/// Logs a [`Level::Fatal`] message, with additional attribute [`Value`]s.
	#[inline]
	pub fn fatal_with<K: AsRef<str>>(&self, msg: &'i str, attrs: impl AsRef<[(K, Value<'i>)]>) -> &Self {
		self.log_expanded(Level::Fatal, msg, attrs, EMPTY_ARGS, panic::Location::caller())
	}

	/// Logs a [`Level::Panic`] message, with no additional attributes, and panics the current process.
	#[inline]
	pub fn panic(&self, msg: &'i str) -> ! {
		_ = self.log_expanded(Level::Panic, msg, EMPTY_ARGS, EMPTY_ARGS, panic::Location::caller());
		panic!(r"rasant::logger::Logger::panic() didn't panic properly ¯\_(ツ)_/¯")
	}

	/// Logs a [`Level::Panic`] message, with additional attribute [`Value`]s, and panics the current process.
	#[inline]
	pub fn panic_with<K: AsRef<str>>(&self, msg: &'i str, attrs: impl AsRef<[(K, Value<'i>)]>) -> ! {
		_ = self.log_expanded(Level::Panic, msg, attrs, EMPTY_ARGS, panic::Location::caller());
		panic!(r"rasant::logger::Logger::panic_with() didn't panic properly ¯\_(ツ)_/¯")
	}

	/// Flushes all pending writes on [`sink`][crate::sink]s for this [`Logger`].
	///
	/// If async mode is enabled, flushing is deferred via the same queue used to write
	/// log messages. The method will not lock, and return immediately, but actual flushes
	/// will materialize later.
	pub fn flush(&self) -> &Self {
		for ws in self.sinks.iter() {
			if self.is_async {
				queue::flush(ws);
				continue;
			}
			if ws.disabled() {
				continue;
			}

			// ignore sink results upon success. any disabled sinks are (intentionally) reported
			// later at log write time, best-effort, instead of in the middle of a logger flush.
			if let Err(e) = ws.flush() {
				let loc = panic::Location::caller();
				panic!(
					"failed to flush sink {name} at \"{file}\", line {line}: {e}",
					name = ws.name().to_owned(),
					file = loc.file(),
					line = loc.line()
				);
			}
		}

		self
	}
}

impl Clone for Logger {
	fn clone(&self) -> Self {
		if self.depth >= MAX_LOGGER_DEPTH {
			let loc = panic::Location::caller();
			panic!(
				"cannot clone logger with maximum log depth of {max_depth} at \"{file}\", line {line}",
				max_depth = MAX_LOGGER_DEPTH,
				file = loc.file(),
				line = loc.line()
			);
		}

		let mut clone = Self {
			enabled: self.enabled,
			depth: self.depth + 1,
			level: self.level,
			detail_level: self.detail_level,
			// is_async state is modified via set_async()
			is_async: false,
			attributes: self.attributes.clone(),
			sinks: self.sinks.clone(),
			filters: self.filters.clone(),
			tmp_attributes: RefCell::new(attributes::Map::new()),
		};
		clone.set_async(self.is_async());

		GLOBAL_ACTIVE_LOGGERS.fetch_add(1, Ordering::AcqRel);

		clone
	}
}

impl Drop for Logger {
	fn drop(&mut self) {
		self.flush();
		self.set_async(false);
		GLOBAL_ACTIVE_LOGGERS.fetch_sub(1, Ordering::AcqRel);
	}
}

/* ----------------------- Tests ----------------------- */

#[cfg(test)]
mod basic {
	use super::*;

	use crate::constant::MAX_LOGGER_DEPTH;
	use crate::policy::SinkFailurePolicy;
	use crate::sink;
	use crate::test_helpers::sink::{MockSink, MockSinkResult};

	#[test]
	#[should_panic(expected = "tried to log without sinks configured")]
	fn panic_no_sinks() {
		let mut log = Logger::new();
		log.set_level(Level::Info).info("this should explode");
	}

	#[test]
	#[should_panic(expected = "tried to log with 1/1 disabled sink(s)")]
	fn panic_no_enabled_sinks() {
		let mut log = Logger::new();
		log.add_sink((MockSink::new(MockSinkResult::Panic), SinkFailurePolicy::Disable));
		log.set_level(Level::Info).info("this should explode");
	}

	#[test]
	#[should_panic(expected = "and this should explode")]
	fn panic_log_panics() {
		let mut log = Logger::new();
		log.add_sink(sink::stdout::default()).set_level(Level::Info);

		log.info("this should log fine");
		log.panic("and this should explode");
	}

	#[test]
	fn set_async_before_sinks() {
		let mut log = Logger::new();
		log.set_async(true).add_sink(sink::stdout::default());
		log.info("this should log fine");
	}

	#[test]
	#[should_panic(expected = "cannot clone logger with maximum log depth")]
	fn max_depth_exceeded() {
		let mut log = Logger::new();
		for _ in 0..MAX_LOGGER_DEPTH + 1 {
			log = log.clone();
		}
	}
}

#[cfg(test)]
mod log_disabling {
	use super::*;

	use crate::sink;

	#[test]
	fn basic() {
		let mem_sink = sink::memory::Memory::new(sink::memory::MemoryConfig {
			mock_time: true,
			formatter_cfg: format::FormatterConfig {
				time_format: ntime::Format::DateTime(ntime::Timezone::Utc, ntime::Precision::Milliseconds),
				delimiter: vec![b'\n'],
				..format::FormatterConfig::default()
			},
			..sink::memory::MemoryConfig::default()
		});
		let mem_sink_output = mem_sink.output();

		let mut log = Logger::new();
		log.add_sink(mem_sink).set_level(Level::Info);

		let got: String;
		{
			log.disable();
			assert!(!log.is_enabled());
			log.info("these should not");
			log.warn("log anything");
			log.enable();
			assert!(log.is_enabled());
			log.info("but these");
			log.warn("should");

			got = mem_sink_output.as_string();
		}

		let want = "2026-03-04 15:10:15.000 [INF] but these\n\
		            2026-03-04 15:10:16.234 [WRN] should";
		assert_eq!(got, want);
	}

	#[test]
	fn disabled_without_sink() {
		let mut log = Logger::new();
		log.disable();

		log.info("disabled loggers without sinks should not panic");
	}
}

#[cfg(test)]
mod attribute_handling {
	use super::*;

	use crate::attributes::Scalar;
	use crate::sink;

	#[test]
	fn attribute_sources() {
		let mem_sink = sink::memory::Memory::new(sink::memory::MemoryConfig {
			mock_time: true,
			..sink::memory::MemoryConfig::default()
		});
		let mem_sink_output = mem_sink.output();

		let mut log = Logger::new();
		log.set_level(Level::Info).add_sink(mem_sink);

		log.info_with("array parameters", [("int", 123_u64.into()), ("bool", true.into())]);
		log.info_with("slice parameters", &[("string", "hello!".into()), ("float", (1.23456_f64).into())]);

		let attrs: Vec<(&str, Value)> = vec![("optional", Option::<bool>::None.into()), ("pointer", 3483934_usize.into())];
		log.info_with("Vec ref parameters", &attrs);
		log.info_with("Vec parameters", attrs);

		let want = "2026-03-04 15:10:15.000 [INF] array parameters int=123 bool=true\n\
		    2026-03-04 15:10:16.234 [INF] slice parameters string=\"hello!\" float=1.23456\n\
			2026-03-04 15:10:17.468 [INF] Vec ref parameters optional=<none> pointer=0x35291e\n\
			2026-03-04 15:10:18.702 [INF] Vec parameters optional=<none> pointer=0x35291e";

		assert_eq!(mem_sink_output.as_string(), want);
	}

	#[test]
	fn set_casting() {
		let mut log = Logger::new();
		log.set("scalar", 12345);
		log.set("value_scalar", "hello!");
		log.set("casted_value_scalar", Value::from("hello!"));
		log.set("value_list", &[Scalar::from(12345_u32), Scalar::from("hello!")]);
		log.set("value_map", (&[Scalar::from("key_a"), Scalar::from("key_b")], &[Scalar::from(12345_u32), Scalar::from("hello!")]));
	}

	#[test]
	fn detail_attributes() {
		for (detail_level, want) in [
			(
				None,
				"2026-03-04 15:10:15.000 [TRA] trace log lalala=123\n\
				2026-03-04 15:10:16.234 [DBG] debug log lalala=123\n\
				2026-03-04 15:10:17.468 [INF] info log lalala=123\n\
				2026-03-04 15:10:18.702 [WRN] warning log lalala=123",
			),
			(
				Some(Level::Trace),
				"2026-03-04 15:10:15.000 [TRA] detail log level updated new_detail_level=\"trace\" old_detail_level=<none>\n\
				2026-03-04 15:10:16.234 [TRA] trace log lalala=123 caller_filename=\"src/some_file.rs\" caller_line=567\n\
				2026-03-04 15:10:17.468 [DBG] debug log lalala=123\n\
				2026-03-04 15:10:18.702 [INF] info log lalala=123\n\
				2026-03-04 15:10:19.936 [WRN] warning log lalala=123",
			),
			(
				Some(Level::Debug),
				"2026-03-04 15:10:15.000 [TRA] detail log level updated new_detail_level=\"debug\" old_detail_level=<none>\n\
				2026-03-04 15:10:16.234 [TRA] trace log lalala=123 caller_filename=\"src/some_file.rs\" caller_line=567\n\
				2026-03-04 15:10:17.468 [DBG] debug log lalala=123 caller_filename=\"src/some_file.rs\" caller_line=577\n\
				2026-03-04 15:10:18.702 [INF] info log lalala=123\n\
				2026-03-04 15:10:19.936 [WRN] warning log lalala=123",
			),
			(
				Some(Level::Info),
				"2026-03-04 15:10:15.000 [TRA] detail log level updated new_detail_level=\"info\" old_detail_level=<none>\n\
				2026-03-04 15:10:16.234 [TRA] trace log lalala=123 caller_filename=\"src/some_file.rs\" caller_line=567\n\
				2026-03-04 15:10:17.468 [DBG] debug log lalala=123 caller_filename=\"src/some_file.rs\" caller_line=577\n\
				2026-03-04 15:10:18.702 [INF] info log lalala=123 caller_filename=\"src/some_file.rs\" caller_line=587\n\
				2026-03-04 15:10:19.936 [WRN] warning log lalala=123",
			),
			(
				Some(Level::Warning),
				"2026-03-04 15:10:15.000 [TRA] detail log level updated new_detail_level=\"warning\" old_detail_level=<none>\n\
				2026-03-04 15:10:16.234 [TRA] trace log lalala=123 caller_filename=\"src/some_file.rs\" caller_line=567\n\
				2026-03-04 15:10:17.468 [DBG] debug log lalala=123 caller_filename=\"src/some_file.rs\" caller_line=577\n\
				2026-03-04 15:10:18.702 [INF] info log lalala=123 caller_filename=\"src/some_file.rs\" caller_line=587\n\
				2026-03-04 15:10:19.936 [WRN] warning log lalala=123 caller_filename=\"src/some_file.rs\" caller_line=597",
			),
		] {
			let mem_sink = sink::memory::Memory::new(sink::memory::MemoryConfig {
				mock_time: true,
				mock_details: true,
				formatter_cfg: format::FormatterConfig {
					time_format: ntime::Format::DateTime(ntime::Timezone::Utc, ntime::Precision::Milliseconds),
					delimiter: vec![b'\n'],
					..format::FormatterConfig::default()
				},
				..sink::memory::MemoryConfig::default()
			});

			let mem_sink_output = mem_sink.output();

			let got: String;
			{
				let mut log = Logger::new();
				log.add_sink(mem_sink);
				log.set_all_levels().set_detail_level(detail_level);
				log.set("lalala", 123);

				log.trace("trace log").debug("debug log").info("info log").warn("warning log");

				got = mem_sink_output.as_string();
			}

			assert_eq!(got, want, "detail level = {detail_level:?}");
		}
	}

	#[test]
	// TODO: Windows imposes a different filename format in caller_filename; figure out a clean solution for these.
	#[cfg(not(target_env = "msvc"))]
	// note the output check deliberately ignores non-deterministic details such as timestamp and caller line.
	#[should_panic(expected = "[PNC] oh no string=\"lala\" caller_filename=\"src/logger.rs\" caller_line=")]
	fn panic_detail_attributes() {
		let mut log = Logger::new();
		log.add_sink(sink::black_hole::default());
		log.panic_with("oh no", [("string", "lala".into())]);
	}
}

#[cfg(test)]
mod formatting {
	use super::*;
	use std::io::{Error, ErrorKind};

	use crate::console;
	use crate::sink;

	#[test]
	fn color_formatted_output() {
		struct TestCase<'t> {
			name: &'t str,
			out_format: format::OutputFormat,
			time_format: ntime::Format,
			colorterm: bool,
			want: &'t str,
		}

		let test_cases = [
			TestCase {
				name: "compact default",
				out_format: format::OutputFormat::Compact,
				time_format: ntime::Format::DateTime(ntime::Timezone::Utc, ntime::Precision::Milliseconds),
				colorterm: false,
				want: "2026-03-04 15:10:15.000 [INF] root test info\n\
				       2026-03-04 15:10:16.234 [WRN] root test warn\n\
					   2026-03-04 15:10:17.468 [INF] first test info number=1\n\
					   2026-03-04 15:10:18.702 [WRN] first test warn number=1\n\
					   2026-03-04 15:10:19.936 [DBG] first test debug number=1\n\
					   2026-03-04 15:10:21.170 [ERR] something failed error=\"oh no\"",
			},
			TestCase {
				name: "compact color, ANSI console",
				out_format: format::OutputFormat::ColorCompact,
				time_format: ntime::Format::DateTime(ntime::Timezone::Utc, ntime::Precision::Milliseconds),
				colorterm: true,
				want: "\u{1b}[37m2026-03-04 15:10:15.000 \u{1b}[32mINF \u{1b}[97mroot test info\u{1b}[0m\n\
				       \u{1b}[37m2026-03-04 15:10:16.234 \u{1b}[33mWRN \u{1b}[97mroot test warn\u{1b}[0m\n\
				       \u{1b}[37m2026-03-04 15:10:17.468 \u{1b}[32mINF \u{1b}[97mfirst test info \u{1b}[96mnumber=\u{1b}[37m1\u{1b}[0m\n\
				       \u{1b}[37m2026-03-04 15:10:18.702 \u{1b}[33mWRN \u{1b}[97mfirst test warn \u{1b}[96mnumber=\u{1b}[37m1\u{1b}[0m\n\
				       \u{1b}[37m2026-03-04 15:10:19.936 \u{1b}[94mDBG \u{1b}[37mfirst test debug \u{1b}[96mnumber=\u{1b}[37m1\u{1b}[0m\n\
				       \u{1b}[37m2026-03-04 15:10:21.170 \u{1b}[31mERR \u{1b}[97msomething failed \u{1b}[36merror=\u{1b}[91m\"oh no\"\u{1b}[0m",
			},
			TestCase {
				name: "compact color, non-ANSI console",
				out_format: format::OutputFormat::ColorCompact,
				time_format: ntime::Format::DateTime(ntime::Timezone::Utc, ntime::Precision::Milliseconds),
				colorterm: false,
				want: "2026-03-04 15:10:15.000 INF root test info\n\
				       2026-03-04 15:10:16.234 WRN root test warn\n\
					   2026-03-04 15:10:17.468 INF first test info number=1\n\
					   2026-03-04 15:10:18.702 WRN first test warn number=1\n\
					   2026-03-04 15:10:19.936 DBG first test debug number=1\n\
					   2026-03-04 15:10:21.170 ERR something failed error=\"oh no\"",
			},
			TestCase {
				name: "full color, ANSI console",
				out_format: format::OutputFormat::ColorFull,
				time_format: ntime::Format::DateTime(ntime::Timezone::Utc, ntime::Precision::Milliseconds),
				colorterm: true,
				want: "\u{1b}[37m2026-03-04 15:10:15.000 \u{1b}[32mINFO    \u{1b}[97mroot test info\u{1b}[0m
\u{1b}[37m2026-03-04 15:10:16.234 \u{1b}[33mWARNING \u{1b}[97mroot test warn\u{1b}[0m
\u{1b}[37m2026-03-04 15:10:17.468 \u{1b}[32mINFO       \u{1b}[96mnumber=\u{1b}[37m1
                                   \u{1b}[97mfirst test info\u{1b}[0m
\u{1b}[37m2026-03-04 15:10:18.702 \u{1b}[33mWARNING    \u{1b}[96mnumber=\u{1b}[37m1
                                   \u{1b}[97mfirst test warn\u{1b}[0m
\u{1b}[37m2026-03-04 15:10:19.936 \u{1b}[94mDEBUG      \u{1b}[96mnumber=\u{1b}[37m1
                                   \u{1b}[37mfirst test debug\u{1b}[0m
\u{1b}[37m2026-03-04 15:10:21.170 \u{1b}[31mERROR   \u{1b}[36merror=\u{1b}[91m\"oh no\"
                                \u{1b}[97msomething failed\u{1b}[0m",
			},
			TestCase {
				name: "full color, non-ANSI console",
				out_format: format::OutputFormat::ColorFull,
				time_format: ntime::Format::DateTime(ntime::Timezone::Utc, ntime::Precision::Milliseconds),
				colorterm: false,
				want: "2026-03-04 15:10:15.000 INFO    root test info
2026-03-04 15:10:16.234 WARNING root test warn
2026-03-04 15:10:17.468 INFO       number=1
                                   first test info
2026-03-04 15:10:18.702 WARNING    number=1
                                   first test warn
2026-03-04 15:10:19.936 DEBUG      number=1
                                   first test debug
2026-03-04 15:10:21.170 ERROR   error=\"oh no\"
                                something failed",
			},
		];

		for tc in test_cases {
			console::mocks::with_colorterm(tc.colorterm, || {
				let mem_sink = sink::memory::Memory::new(sink::memory::MemoryConfig {
					mock_time: true,
					formatter_cfg: format::FormatterConfig {
						format: tc.out_format,
						time_format: tc.time_format,
						delimiter: vec![b'\n'],
					},
					..sink::memory::MemoryConfig::default()
				});
				let mem_sink_output = mem_sink.output();

				let mut log = Logger::new();
				log.add_sink(mem_sink).set_level(Level::Info);

				log.info("root test info").warn("root test warn").debug("root test debug");

				let mut nlog = log.clone();
				nlog.set_level(Level::Debug).set("number", 1);
				nlog.info("first test info").warn("first test warn").debug("first test debug").trace("trace log to be ignored");
				log.error(Error::new(ErrorKind::NotFound, "oh no"), "something failed");

				let got = mem_sink_output.as_string();
				assert_eq!(got, tc.want, "{}", tc.name);
			});
		}
	}
}

#[cfg(test)]
mod sinks {
	use super::*;

	use crate::policy::SinkFailurePolicy;
	#[cfg(not(target_env = "msvc"))]
	use crate::sink;
	use crate::sink::SinkError;
	use crate::test_helpers::sink::{MockSink, MockSinkResult};

	#[test]
	fn add_ok() {
		let mut log = Logger::new();
		log.add_sink(MockSink::new(MockSinkResult::Ok));
		assert_eq!(log.sinks.len(), 1);
	}

	#[test]
	#[should_panic(expected = "failed to add logging sink: oh no!")]
	fn add_broken() {
		let mut log = Logger::new();
		log.add_sink(Err::<MockSink, SinkError>(SinkError::from("oh no!")));
	}

	#[test]
	fn add_broken_disabled() {
		let mut log = Logger::new();
		log.add_sink((Err::<MockSink, SinkError>(SinkError::from("oh no a broken Sink")), SinkFailurePolicy::Disable));
		assert_eq!(log.sinks.len(), 0);
	}

	#[test]
	#[should_panic(expected = "MockSink is broken")]
	fn panic_sink_error() {
		let mut log = Logger::new();
		log.add_sink((MockSink::new(MockSinkResult::Error), SinkFailurePolicy::Panic));
	}

	#[test]
	#[should_panic(expected = "caught unwinding panic \"MockSink panic\"")]
	fn panic_sink_panic() {
		let mut log = Logger::new();
		log.add_sink((MockSink::new(MockSinkResult::Panic), SinkFailurePolicy::Panic));
	}

	#[test]
	#[cfg(not(target_env = "msvc"))]
	fn broken_sink_non_panic() {
		for (policy, level, want_out) in &[
			// SinkFailurePolicy::Panic is tested by panic_sink_error()
			(SinkFailurePolicy::Disable, Level::Info, "2026-03-04 15:10:15.000 [INF] testing 123"),
			(
				SinkFailurePolicy::Disable,
				Level::Trace,
				"2026-03-04 15:10:15.000 [TRA] added new log sink name=\"default log sink\" failure_policy=\"panic\" total_sinks=1\n\
				2026-03-04 15:10:16.234 [TRA] added new log sink name=\"dummy test sink\" failure_policy=\"disable\" total_sinks=2\n\
				2026-03-04 15:10:17.468 [TRA] log sink disabled error=\"MockSink is broken\" name=\"dummy test sink\" failure_policy=\"disable\" total_sinks=2\n\
				2026-03-04 15:10:18.702 [INF] testing 123",
			),
			(SinkFailurePolicy::Ignore, Level::Info, "2026-03-04 15:10:15.000 [INF] testing 123"),
			(
				SinkFailurePolicy::Ignore,
				Level::Trace,
				"2026-03-04 15:10:15.000 [TRA] added new log sink name=\"default log sink\" failure_policy=\"panic\" total_sinks=1\n\
				2026-03-04 15:10:16.234 [TRA] added new log sink name=\"dummy test sink\" failure_policy=\"ignore\" total_sinks=2\n\
				2026-03-04 15:10:17.468 [INF] testing 123",
			),
		] {
			let mem_sink = sink::memory::Memory::new(sink::memory::MemoryConfig {
				mock_time: true,
				..sink::memory::MemoryConfig::default()
			});
			let mem_sink_output = mem_sink.output();

			let mut log = Logger::new();
			log.set_level(*level).add_sink(mem_sink);
			log.add_sink((MockSink::new(MockSinkResult::Error), *policy));
			log.info("testing 123");

			assert_eq!(&mem_sink_output.as_string(), *want_out, "expected {want_out:?} for {policy:?}/{level:?}");
		}
	}
}

#[cfg(test)]
mod filters {
	use super::*;

	use crate::filter::FilterError;
	use crate::policy::FilterFailurePolicy;
	use crate::sink;
	use crate::test_helpers::filter::{MockFilter, MockFilterResult};

	#[test]
	fn add_ok() {
		let mut log = Logger::new();
		log.add_filter(MockFilter::new(MockFilterResult::Skip));
		assert_eq!(log.filters.len(), 1);
	}

	#[test]
	#[should_panic(expected = "failed to add logging filter: oh no!")]
	fn add_broken() {
		let mut log = Logger::new();
		log.add_filter(Err::<MockFilter, FilterError>(FilterError::from("oh no!")));
	}

	#[test]
	fn add_broken_disabled() {
		let mut log = Logger::new();
		log.add_filter((Err::<MockFilter, FilterError>(FilterError::from("oh no a broken Filter")), FilterFailurePolicy::Disable));
		assert_eq!(log.filters.len(), 0);
	}

	#[test]
	#[should_panic(expected = "MockFilter is broken")]
	fn panic_filter_error() {
		let mut log = Logger::new();
		log.set_all_levels().add_sink(sink::black_hole::default());
		log.add_filter((MockFilter::new(MockFilterResult::Error), FilterFailurePolicy::Panic));

		log.info("oh no");
	}

	#[test]
	#[should_panic(expected = "caught unwinding panic \"MockFilter panic\"")]
	fn panic_filter_panic() {
		let mut log = Logger::new();
		log.set_all_levels().add_sink(sink::black_hole::default());
		log.add_filter((MockFilter::new(MockFilterResult::Panic), FilterFailurePolicy::Panic));

		log.info("oh no");
	}

	#[test]
	fn broken_filter_non_panic() {
		for (policy, level, want_out) in &[
			// FilterFailurePolicy::Panic is tested by panic_filter_error()
			(FilterFailurePolicy::Disable, Level::Info, "2026-03-04 15:10:15.000 [INF] testing 123"),
			(
				FilterFailurePolicy::Disable,
				Level::Trace,
				"2026-03-04 15:10:15.000 [TRA] added new log sink name=\"default log sink\" failure_policy=\"panic\" total_sinks=1\n\
				2026-03-04 15:10:16.234 [TRA] added new log filter name=\"dummy test filter\" failure_policy=\"disable\" total_filters=1\n\
				2026-03-04 15:10:17.468 [INF] testing 123\n\
				2026-03-04 15:10:18.702 [TRA] log filter disabled error=\"MockFilter is broken\" name=\"dummy test filter\" failure_policy=\"disable\" total_filters=1",
			),
			(FilterFailurePolicy::Pass, Level::Info, "2026-03-04 15:10:15.000 [INF] testing 123"),
			(
				FilterFailurePolicy::Pass,
				Level::Trace,
				"2026-03-04 15:10:15.000 [TRA] added new log sink name=\"default log sink\" failure_policy=\"panic\" total_sinks=1\n\
				2026-03-04 15:10:16.234 [TRA] added new log filter name=\"dummy test filter\" failure_policy=\"pass\" total_filters=1\n\
				2026-03-04 15:10:17.468 [INF] testing 123",
			),
			(FilterFailurePolicy::Skip, Level::Info, ""),
			(
				FilterFailurePolicy::Skip,
				Level::Trace,
				"2026-03-04 15:10:15.000 [TRA] added new log sink name=\"default log sink\" failure_policy=\"panic\" total_sinks=1\n\
				2026-03-04 15:10:16.234 [TRA] added new log filter name=\"dummy test filter\" failure_policy=\"skip\" total_filters=1",
			),
		] {
			let mem_sink = sink::memory::Memory::new(sink::memory::MemoryConfig {
				mock_time: true,
				..sink::memory::MemoryConfig::default()
			});
			let mem_sink_output = mem_sink.output();

			let mut log = Logger::new();
			log.set_level(*level).add_sink(mem_sink);
			log.add_filter((MockFilter::new(MockFilterResult::Error), *policy));
			log.info("testing 123");

			assert_eq!(&mem_sink_output.as_string(), *want_out, "expected {want_out:?} for {policy:?}/{level:?}");
		}
	}
}
