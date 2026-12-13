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

		fn skip(&mut self, _update: &crate::LogUpdate) -> FilterResult {
			match self.skip_res {
				MockFilterResult::Pass => Ok(false),
				MockFilterResult::Skip => Ok(true),
				MockFilterResult::Error => Err(FilterError::from("MockFilter is broken")),
				MockFilterResult::Panic => panic!("MockFilter panic"),
			}
		}

		fn pass(&mut self, _update: &crate::LogUpdate) -> FilterResult {
			match self.skip_res {
				MockFilterResult::Pass => Ok(true),
				MockFilterResult::Skip => Ok(false),
				MockFilterResult::Error => Err(FilterError::from("MockFilter is broken")),
				MockFilterResult::Panic => panic!("MockFilter panic"),
			}
		}
	}
}
