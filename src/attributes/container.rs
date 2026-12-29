/// A trait for a [`&str`] string pool container, intended for use with [`crate::attributes::map::MapScalar::StringIndex`].
pub trait StringPoolContainer<'t> {
	/// Returns the string pool contents, as a [`&str`].
	fn str_pool(&'t self) -> &'t str;

	/// Returns a string from the pool, given its start and end indexes.
	#[inline(always)]
	fn str_by_idx(&'t self, start: usize, end: usize) -> &'t str {
		&self.str_pool()[start..end]
	}

	/// Returns a string from the pool, given its start and end indexes refs.
	#[inline(always)]
	fn str_by_idx_refs(&'t self, start: &usize, end: &usize) -> &'t str {
		self.str_by_idx(*start, *end)
	}
}

/// A [`StringPoolContainer`] with fixed contents - useful mostly for testing.
#[cfg(test)]
#[derive(Debug)]
pub struct FixedStringPool {
	pool: String,
}

#[cfg(test)]
impl FixedStringPool {
	pub fn new() -> Self {
		Self { pool: String::new() }
	}

	pub fn add(&mut self, s: impl AsRef<str>) -> (usize, usize) {
		let start = self.pool.len();
		let end = start + s.as_ref().len();

		self.pool.push_str(s.as_ref());
		(start, end)
	}
}

#[cfg(test)]
impl<'i> StringPoolContainer<'i> for FixedStringPool {
	#[inline]
	fn str_pool(&'i self) -> &'i str {
		self.pool.as_str()
	}
}
