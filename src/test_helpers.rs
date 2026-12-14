#[cfg(test)]
pub mod sleep {
	use std::thread;
	use std::time;

	#[inline]
	/// Sleeps the working thread for a number of milliseconds.
	pub fn millis(millis: u64) {
		thread::sleep(time::Duration::from_millis(millis));
	}
}

#[cfg(test)]
pub mod filter {
	use crate::filter::{Filter, FilterError, FilterResult};
	use crate::log_update::LogUpdate;

	#[derive(Debug, Clone)]
	pub enum MockFilterResult {
		Skip,
		Pass,
		Error,
		Panic,
	}

	/// A dummy testing [`Filter`]
	#[derive(Clone, Debug)]
	pub struct MockFilter {
		/// What to return on [`MockFilter::skip()`].
		pub skip_res: MockFilterResult,
	}

	impl MockFilter {
		pub fn new(skip_res: MockFilterResult) -> Self {
			MockFilter { skip_res }
		}
	}

	impl Filter for MockFilter {
		fn name(&self) -> &str {
			"dummy test filter"
		}

		fn skip(&mut self, _update: &LogUpdate) -> FilterResult {
			match self.skip_res {
				MockFilterResult::Pass => Ok(false),
				MockFilterResult::Skip => Ok(true),
				MockFilterResult::Error => Err(FilterError::from("MockFilter is broken")),
				MockFilterResult::Panic => panic!("MockFilter panic"),
			}
		}

		fn pass(&mut self, _update: &LogUpdate) -> FilterResult {
			match self.skip_res {
				MockFilterResult::Pass => Ok(true),
				MockFilterResult::Skip => Ok(false),
				MockFilterResult::Error => Err(FilterError::from("MockFilter is broken")),
				MockFilterResult::Panic => panic!("MockFilter panic"),
			}
		}
	}
}

#[cfg(test)]
pub mod sink {
	use crate::log_update::LogUpdate;
	use crate::sink::{Sink, SinkError, SinkResult};

	#[derive(Debug, Clone)]
	pub enum MockSinkResult {
		Ok,
		Error,
		Panic,
	}

	/// A dummy testing [`Sink`]
	#[derive(Clone, Debug)]
	pub struct MockSink {
		/// What to return on [`MockSink::log()`] and [`MockSink::flush()`].
		pub skip_res: MockSinkResult,
	}

	impl MockSink {
		pub fn new(skip_res: MockSinkResult) -> Self {
			MockSink { skip_res }
		}

		fn res(&mut self) -> SinkResult {
			match self.skip_res {
				MockSinkResult::Ok => Ok(()),
				MockSinkResult::Error => Err(SinkError::from("MockSink is broken")),
				MockSinkResult::Panic => panic!("MockSink panic"),
			}
		}
	}

	impl Sink for MockSink {
		fn name(&self) -> &str {
			"dummy test sink"
		}

		fn flush(&mut self) -> SinkResult {
			self.res()
		}

		fn log(&mut self, _update: &LogUpdate) -> SinkResult {
			self.res()
		}
	}
}
