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

	/// A dummy testing [`Filter`]
	#[derive(Clone, Debug)]
	pub struct DummyFilter {
		/// Non-error result for [`DummyFilter::skip()`].
		pub skip_res: bool,
		/// Whether [`DummyFilter::skip()`] returns an error or not.
		pub skip_err: bool,
	}

	impl Filter for DummyFilter {
		fn name(&self) -> &str {
			"dummy test filter"
		}

		fn skip(&mut self, _update: &crate::LogUpdate) -> FilterResult {
			match self.skip_err {
				true => Err(FilterError::from("DummyFilter is broken")),
				false => Ok(self.skip_res),
			}
		}

		// wrapped [`Filter`]s doesn't care about `pass()`... yet.
		fn pass(&mut self, _update: &crate::LogUpdate) -> FilterResult {
			unimplemented!("DummyFilter::pass() is currently unimplemented");
		}
	}
}
