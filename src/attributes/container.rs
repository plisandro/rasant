/// A trait for a container of indexed [&str]s, intended for use with [Scalar::StringIndex].
pub trait StringIndexContainer<'t> {
	fn str_by_idx(&'t self, idx: usize) -> &'t str;
}

/// A [`StringIndexContainer`] with fixed contents - useful mostly for testing.
#[cfg(test)]
#[derive(Debug)]
pub struct FixedStringContainer {
	strs: Vec<String>,
}

#[cfg(test)]
impl FixedStringContainer {
	pub fn new<S: AsRef<str>>(ss: impl AsRef<[S]>) -> Self {
		let mut strs: Vec<String> = Vec::new();
		for s in ss.as_ref() {
			strs.push(String::from(s.as_ref()))
		}

		Self { strs }
	}
}

#[cfg(test)]
impl<'i> StringIndexContainer<'i> for FixedStringContainer {
	fn str_by_idx(&'i self, idx: usize) -> &'i str {
		if idx >= self.strs.len() {
			panic!("requested invalid index {idx} for FixedStringContainer {self:?}");
		}

		self.strs[idx].as_str()
	}
}
