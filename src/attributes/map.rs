mod scalar;
mod value;

pub use scalar::MapScalar;
pub use value::MapValue;

use std::fmt;
use std::slice;

use crate::constant::DEFAULT_CAPACITY;

use crate::attributes::container::StringPoolContainer;
use crate::attributes::key;
use crate::attributes::{Scalar, Value};

/// A store for a ordered map of (key -> [`Value`])
#[derive(Debug, Clone)]
pub struct Map {
	/// A container for all strings in this map (keys and [`MapScalar`]s)
	string_pool: String,
	/// Name string indexes and metadata for all keys: [start, end) + [`key::Metadata`]
	keys: Vec<(usize, usize, key::Metadata)>,
	/// A container for all [`MapScalar`]s used by [`MapValues`] in this store.
	scalar_pool: Vec<MapScalar>,
	/// Indexes for 1st and 2nd set of [`MapScalar`]'s associated with each key, as
	/// [1_start, end), [2_start, 2_end). (0, 0) indicates no 2nd set present.
	scalar_idxs: Vec<(usize, usize, usize, usize)>,
}

impl Default for Map {
	fn default() -> Self {
		Self::new()
	}
}

impl Map {
	/// Initializes a new empty [`Map`].
	pub fn new() -> Self {
		Self {
			string_pool: String::with_capacity(DEFAULT_CAPACITY),
			keys: Vec::with_capacity(DEFAULT_CAPACITY),
			scalar_pool: Vec::with_capacity(DEFAULT_CAPACITY),
			scalar_idxs: Vec::with_capacity(DEFAULT_CAPACITY),
		}
	}

	/// Blanks all [`Map`] contents.
	pub fn clear(&mut self) {
		self.string_pool.clear();
		self.keys.clear();
		self.scalar_pool.clear();
		self.scalar_idxs.clear();
	}

	/// Copies all contents from a [`Map`] into this one.
	pub fn copy_from(&mut self, other: &Self) {
		self.string_pool.clear();
		self.keys.clear();
		self.scalar_pool.clear();
		self.scalar_idxs.clear();

		if !other.is_empty() {
			self.string_pool.push_str(&other.string_pool);
			self.keys.extend(&other.keys);
			self.scalar_pool.extend(&other.scalar_pool);
			self.scalar_idxs.extend(&other.scalar_idxs);
		}
	}

	/// Returns the number of attributes in the [`Map`].
	#[inline(always)]
	pub fn len(&self) -> usize {
		self.keys.len()
	}

	#[inline(always)]
	/// Evaluates whether the [`Map`] has any attributes defined.
	pub fn is_empty(&self) -> bool {
		self.keys.is_empty()
	}

	#[cfg(test)]
	fn store_size(&self) -> usize {
		self.scalar_pool.len()
	}

	/// Returns a {key, [`Value`]} iterator for all attributes in the [`Map`].
	#[inline]
	pub fn iter(&self) -> MapIter<'_> {
		MapIter::new(self)
	}

	/// Returns a key iterator for all attributes in the [`Map`].
	#[inline]
	pub fn iter_key(&self) -> MapKeyIter<'_> {
		MapKeyIter::new(self)
	}

	/// Returns a {key, [`Value`], [`key::Metadata`]} iterator for all attributes in the [`Map`].
	#[inline]
	pub fn iter_full(&self) -> MapFullIter<'_> {
		MapFullIter::new(self)
	}

	/// Returns the index for a given [`Map`] key + hash, if present.
	fn idx_by_key_and_hash(&self, key: &str, hash: key::Hash) -> Option<usize> {
		for (i, (key_start, key_end, meta)) in self.keys.iter().enumerate() {
			if hash == meta.hash() && key == &self.string_pool[*key_start..*key_end] {
				return Some(i);
			}
		}
		None
	}

	/// Returns the index for a given [`Map`] key, if present.
	///
	/// For key strings (relatively short, and small in number), a linear
	/// search turns out to be the most efficient way to seek.
	#[inline]
	fn idx_by_key(&self, key: &str) -> Option<usize> {
		self.idx_by_key_and_hash(key, key::hash(key))
	}

	fn key_by_idx(&self, idx: usize) -> &str {
		let (start, end, _) = self.keys[idx];
		&self.string_pool[start..end]
	}

	fn meta_by_idx(&self, idx: usize) -> &key::Metadata {
		&self.keys[idx].2
	}

	fn set_meta_by_idx(&mut self, idx: usize, meta: key::Metadata) {
		self.keys[idx].2 = meta
	}

	fn value_by_idx(&self, idx: usize) -> MapValue<'_> {
		let (start_1, end_1, start_2, end_2) = self.scalar_idxs[idx];

		if start_2 != 0 || end_2 != 0 {
			// a 2nd set of scalars means we have a Map.
			return MapValue::Map(&self.scalar_pool[start_1..end_1], &self.scalar_pool[start_2..end_2]);
		}
		if end_1 - start_1 != 1 {
			// multiple items in the 1st set of scalars means we have a List.
			return MapValue::List(&self.scalar_pool[start_1..end_1]);
		}
		MapValue::Scalar(self.scalar_pool[start_1])
	}

	/// Evaluates whether a key is contained in the [`Map`].
	#[inline(always)]
	pub fn has(&self, key: &str) -> bool {
		self.idx_by_key(key).is_some()
	}

	#[inline(always)]
	fn string_pool_add(&mut self, s: &str) -> (usize, usize) {
		let start = self.string_pool.len();
		let end = start + s.len();

		self.string_pool.push_str(s);
		(start, end)
	}

	fn string_pool_remove(&mut self, del_start: usize, del_end: usize) {
		let del_size = del_end - del_start;
		if del_size == 0 {
			return;
		}
		self.string_pool.drain(del_start..del_end);

		// re-align all items referring to strings by idxs
		self.keys.iter_mut().for_each(|(start, end, _)| {
			if *start >= del_end {
				*start -= del_size;
				*end -= del_size;
			}
		});
		self.scalar_pool.iter_mut().for_each(|mut v| {
			if let MapScalar::StringIndex(start, end) = &mut v {
				if *start >= del_end {
					*start -= del_size;
					*end -= del_size;
				}
			}
		});
	}

	/// Converts [`Scalar`]s into [`MapScalar`]s for this [`Map`].
	#[inline(always)]
	fn scalar_to_mapscalar(&mut self, s: &Scalar) -> MapScalar {
		match s {
			Scalar::None => MapScalar::None,
			Scalar::Bool(b) => MapScalar::Bool(*b),
			Scalar::Char(c) => {
				// char::MAX_LEN_UTF8 is 4 bytes
				let mut buf: [u8; 4] = [0; 4];
				let (start, end) = self.string_pool_add(c.encode_utf8(&mut buf));
				MapScalar::StringIndex(start, end)
			}
			Scalar::String(s) => {
				let (start, end) = self.string_pool_add(s.as_str());
				MapScalar::StringIndex(start, end)
			}
			Scalar::StringRef(s) => {
				let (start, end) = self.string_pool_add(s.as_str());
				MapScalar::StringIndex(start, end)
			}
			Scalar::Str(s) => {
				let (start, end) = self.string_pool_add(s);
				MapScalar::StringIndex(start, end)
			}
			Scalar::StrStatic(s) => MapScalar::StringStatic(s),
			Scalar::Int(i) => MapScalar::Int(*i),
			Scalar::LongInt(li) => MapScalar::LongInt(*li),
			Scalar::Size(s) => MapScalar::Size(*s),
			Scalar::Uint(u) => MapScalar::Uint(*u),
			Scalar::LongUint(lu) => MapScalar::LongUint(*lu),
			Scalar::Usize(s) => MapScalar::Usize(*s),
			Scalar::Float(f) => MapScalar::Float(*f),
		}
	}

	fn scalar_pool_delete_strings(&mut self, start: usize, end: usize) {
		// rely on the fact that MapScalars in a given range (i.e. a MapValue)
		// are always inserted in sequence; this allows to cleanly delete
		// strings attached to them as a single block operation.
		let (mut del_start, mut del_end) = (0_usize, 0_usize);

		for s in self.scalar_pool.iter().take(end).skip(start) {
			if let MapScalar::StringIndex(start, end) = s {
				if start == end {
					// ignore empty strings
					continue;
				}
				if del_start == 0 && del_end == 0 {
					del_start = *start;
				}
				del_end = *end;
			}
		}

		self.string_pool_remove(del_start, del_end);
	}

	fn scalar_pool_extend(&mut self, ss: &[Scalar]) -> usize {
		let idx = self.scalar_pool.len();

		ss.iter().for_each(|s| {
			let ms = self.scalar_to_mapscalar(s);
			self.scalar_pool.push(ms);
		});

		idx
	}

	fn scalar_pool_remove(&mut self, start: usize, end: usize) {
		let size = end - start;

		self.scalar_pool_delete_strings(start, end);
		self.scalar_pool.drain(start..end);

		self.scalar_idxs.iter_mut().for_each(|(pool_start_1, pool_end_1, pool_start_2, pool_end_2)| {
			if *pool_start_1 >= size && *pool_start_1 > start {
				*pool_start_1 -= size;
				*pool_end_1 -= size;
			}
			if *pool_start_2 >= size && *pool_start_2 > start {
				*pool_start_2 -= size;
				*pool_end_2 -= size;
			}
		})
	}

	fn scalar_pool_overwrite(&mut self, start: usize, ss: &[Scalar]) {
		self.scalar_pool_delete_strings(start, start + ss.len());

		for (i, s) in ss.iter().enumerate() {
			let os = self.scalar_to_mapscalar(s);
			self.scalar_pool[start + i] = os;
		}
	}

	fn scalar_pool_add(&mut self, insert_first: bool, ss_1: &[Scalar], ss_2: &[Scalar]) {
		let start_1 = self.scalar_pool_extend(ss_1);
		let end_1 = start_1 + ss_1.len();

		let (mut start_2, mut end_2) = (0_usize, 0_usize);
		if !ss_2.is_empty() {
			start_2 = self.scalar_pool_extend(ss_2);
			end_2 = start_2 + ss_2.len();
		};

		match insert_first {
			true => self.scalar_idxs.insert(0, (start_1, end_1, start_2, end_2)),
			false => self.scalar_idxs.push((start_1, end_1, start_2, end_2)),
		}
	}

	fn scalar_pool_replace(&mut self, idx: usize, ss_1: &[Scalar], ss_2: &[Scalar]) {
		let (mut start_1, mut end_1, _, _) = self.scalar_idxs[idx];
		let pre_size_1 = end_1 - start_1;

		// delete slot for first slice
		if ss_1.len() == pre_size_1 {
			// yay, new scalars fit in the existing slot
			self.scalar_pool_overwrite(start_1, ss_1);
		} else {
			// we'll have to resize and extend :'(
			self.scalar_pool_remove(start_1, end_1);

			start_1 = self.scalar_pool_extend(ss_1);
			end_1 = start_1 + ss_1.len();

			self.scalar_idxs[idx].0 = start_1;
			self.scalar_idxs[idx].1 = end_1;
		}

		// delete slot for second slice, if present
		let (_, _, mut start_2, mut end_2) = self.scalar_idxs[idx];
		let pre_size_2 = end_2 - start_2;

		if ss_2.len() == pre_size_2 {
			self.scalar_pool_overwrite(start_2, ss_2);
		} else {
			self.scalar_pool_remove(start_2, end_2);

			if ss_2.is_empty() {
				start_2 = 0;
				end_2 = 0;
			} else {
				start_2 = self.scalar_pool_extend(ss_2);
				end_2 = start_2 + ss_2.len();
			};

			self.scalar_idxs[idx].2 = start_2;
			self.scalar_idxs[idx].3 = end_2;
		}
	}

	/// Returns a [`Map`]s [`MapValue`] and its [`key::Metadata`], by key.
	#[inline]
	pub fn get(&self, key: &str) -> Option<(MapValue<'_>, &key::Metadata)> {
		match self.idx_by_key(key) {
			Some(i) => {
				let meta = self.meta_by_idx(i);
				Some((self.value_by_idx(i), meta))
			}
			None => None,
		}
	}

	/// Returns a [`Map`] [`MapValue`], by key.
	#[inline]
	pub fn get_value(&self, key: &str) -> Option<MapValue<'_>> {
		self.idx_by_key(key).map(|i| self.value_by_idx(i))
	}

	/// Inserts/updates a generic [`Value`] into this [`Map`], by key.
	fn set(&mut self, key: &str, val: &Value, ephemeral: bool) {
		if key.is_empty() {
			panic!("empty log attribute key {{\"\" -> {val:?}}}");
		}
		if key.bytes().any(|b| b.is_ascii_control() || b.is_ascii_whitespace() || !b.is_ascii()) {
			panic!("invalid log attribute key {{\"{key}\" -> {val:?}}}");
		}

		let mut meta: key::Metadata;
		let mut overwrite_idx: Option<usize> = None;
		let hash = key::hash(key);
		if let Some(idx) = self.idx_by_key_and_hash(key, hash) {
			// don't recompute key Metadata on overwrites
			meta = *self.meta_by_idx(idx);
			overwrite_idx = Some(idx);
		} else {
			meta = key::Metadata::from_key_and_hash(key, hash);
			if meta.get_field(key::MetadataField::Restricted) {
				panic!("cannot use restricted log attribute key {{\"{key}\" -> {val:?}}}");
			}
		}
		meta.set_field(key::MetadataField::Ephemeral, ephemeral);

		let (ss_1, ss_2): (&[Scalar], &[Scalar]) = match val {
			Value::Scalar(s) => (slice::from_ref(s), &[]),
			Value::List(ss) => (*ss, &[]),
			Value::Map(keys, vals) => {
				if keys.len() != vals.len() {
					panic!("map scalars mismatch for attribute key {{{key} -> {val:?}}}");
				}
				// TODO: handling duplicate keys without a panic would be nice...
				for i in 0..keys.len() {
					let key_i = &keys[i];
					for j in i + 1..keys.len() {
						let key_j = &keys[j];
						if key_i == key_j {
							panic!("duplicate key for map {{{key_i} -> {val_i}}} vs {{{key_j} -> {val_j}}}", val_i = vals[i], val_j = vals[j]);
						}
					}
				}

				(*keys, *vals)
			}
		};
		if ss_1.is_empty() {
			panic!("no scalars for attribute key {{\"{key}\" -> {val:?}}}");
		}

		if let Some(idx) = overwrite_idx {
			// overwrite existing key
			self.set_meta_by_idx(idx, meta);
			self.scalar_pool_replace(idx, ss_1, ss_2);
			return;
		}

		// insert new key
		let (key_start, key_end) = self.string_pool_add(key);
		match meta.get_field(key::MetadataField::Priority) {
			true => {
				// priority keys are inserted first
				self.scalar_pool_add(true, ss_1, ss_2);
				self.keys.insert(0, (key_start, key_end, meta));
			}
			false => {
				// non-priority keys are inserted last
				self.scalar_pool_add(false, ss_1, ss_2);
				self.keys.push((key_start, key_end, meta));
			}
		}
	}

	/// Inserts a {key, [`Value`]} attribute pair into the [`Map`], by reference.
	#[inline(always)]
	pub fn insert_ref(&mut self, key: &str, val: &Value) {
		self.set(key, val, false);
	}

	/// Inserts a {key, [`Value`]} attribute pair into the [`Map`].
	#[inline(always)]
	pub fn insert(&mut self, key: &str, val: Value) {
		self.set(key, &val, false);
	}

	/// Inserts an ephemeral {key, [`Value`]} attribute pair into the [`Map`], by reference.
	#[inline(always)]
	pub fn insert_ref_ephemeral(&mut self, key: &str, val: &Value) {
		self.set(key, val, true);
	}

	/// Inserts an ephemeral {key, [`Value`]} attribute pair into the [`Map`].
	#[inline(always)]
	pub fn insert_ephemeral(&mut self, key: &str, val: Value) {
		self.set(key, &val, true);
	}
}

impl<'i> StringPoolContainer<'i> for Map {
	fn str_pool(&'i self) -> &'i str {
		self.string_pool.as_str()
	}
}

/// A {key, [`Value`]} iterator for attribute maps.
pub struct MapIter<'s> {
	map: &'s Map,
	idx: usize,
}

impl<'i> MapIter<'i> {
	/// Initializes an attribute map {key, [`Value`]} iterator.
	pub fn new(map: &'i Map) -> Self {
		Self { map, idx: 0 }
	}
}

impl<'i> Iterator for MapIter<'i> {
	// {key: Value}
	type Item = (&'i str, MapValue<'i>);

	fn next(&mut self) -> Option<Self::Item> {
		if self.idx >= self.map.len() {
			return None;
		}

		let key = self.map.key_by_idx(self.idx);
		let val = self.map.value_by_idx(self.idx);

		self.idx += 1;
		Some((key, val))
	}
}

/// A key iterator for attribute maps.
pub struct MapKeyIter<'s> {
	map: &'s Map,
	idx: usize,
}

impl<'i> MapKeyIter<'i> {
	/// Initializes an attribute map key iterator.
	pub fn new(map: &'i Map) -> Self {
		Self { map, idx: 0 }
	}
}

impl<'i> Iterator for MapKeyIter<'i> {
	type Item = &'i str;

	fn next(&mut self) -> Option<Self::Item> {
		if self.idx >= self.map.len() {
			return None;
		}

		let key = self.map.key_by_idx(self.idx);
		self.idx += 1;

		Some(key)
	}
}

/// A (key, [`Value`], [`key::Metadata`]) iterator for attribute maps.
pub struct MapFullIter<'s> {
	map: &'s Map,
	idx: usize,
}

impl<'i> MapFullIter<'i> {
	/// Initializes an attribute map key -> {key, [`Value`], [`key::Metadata`]} iterator.
	pub fn new(map: &'i Map) -> Self {
		Self { map, idx: 0 }
	}
}

impl<'i> Iterator for MapFullIter<'i> {
	type Item = (&'i str, MapValue<'i>, &'i key::Metadata);

	fn next(&mut self) -> Option<Self::Item> {
		if self.idx >= self.map.len() {
			return None;
		}

		let key = self.map.key_by_idx(self.idx);
		let val = self.map.value_by_idx(self.idx);
		let meta = self.map.meta_by_idx(self.idx);

		self.idx += 1;
		Some((key, val, meta))
	}
}

impl fmt::Display for Map {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		let mut first: bool = true;
		for (key, val, meta) in self.iter_full() {
			write!(
				f,
				"{spacer}{ephemeral}{key}=",
				spacer = if first { "" } else { " " },
				ephemeral = if meta.get_field(key::MetadataField::Ephemeral) { "*" } else { "" }
			)?;
			val.write_fmt(f, self)?;
			first = false;
		}

		Ok(())
	}
}

/* ----------------------- Tests ----------------------- */

#[cfg(test)]
mod map_test {
	use super::*;

	#[test]
	fn indexed_keys_order() {
		let mut attr = Map::new();

		attr.set("key_a", &Value::from(123), true);
		attr.set("key_b", &Value::from(456), false);
		attr.set("key_c", &Value::from(&[Scalar::from(789), Scalar::from("abc")]), true);
		attr.set("key_b", &Value::from("overwrites should not change key order"), true);
		attr.set("error", &Value::from("priority keys should go first"), false);

		assert_eq!(attr.len(), 4);
		assert_eq!(attr.store_size(), 5);
		assert_eq!(attr.idx_by_key("error"), Some(0));
		assert_eq!(attr.idx_by_key("key_a"), Some(1));
		assert_eq!(attr.idx_by_key("key_b"), Some(2));
		assert_eq!(attr.idx_by_key("key_c"), Some(3));
		assert_eq!(attr.idx_by_key("bad_key"), None);
	}

	#[test]
	fn basic_operations() {
		let mut attr = Map::new();

		assert_eq!(attr.len(), 0);
		assert_eq!(attr.store_size(), 0);

		attr.set("c", &Value::from(-5678), true);
		attr.set("d", &Value::from(9012.3456), false);
		attr.set("b", &Value::from(1234), true);
		assert_eq!(attr.len(), 3);
		assert_eq!(attr.store_size(), 3);
		assert_eq!(attr.to_string(), "*c=-5678 d=9012.3456 *b=1234");

		// overwrite existing key
		attr.set("d", &Value::from(7890.1234), true);
		attr.set("error", &Value::from("first!"), false);
		attr.set("e", &Value::from(&[Scalar::from(7788_usize), Scalar::from(9900)]), true);
		attr.set("a", &Value::Scalar(Scalar::from("lalala")), false);
		assert_eq!(attr.len(), 6);
		assert_eq!(attr.store_size(), 7);
		assert_eq!(attr.to_string(), "error=\"first!\" *c=-5678 *d=7890.1234 *b=1234 *e=[0x1e6c, 9900] a=\"lalala\"");
	}

	#[test]
	fn key_overwrite() {
		let mut attr = Map::new();

		attr.set("a", &Value::from(&[Scalar::from(1234), Scalar::from(-5678)]), false);
		attr.set("b", &Value::from("lalala"), true);
		attr.set("c", &Value::from(&[Scalar::from(true), Scalar::from(false), Scalar::from(true)]), false);
		attr.set("d", &Value::from(false), true);
		assert_eq!(attr.len(), 4);
		assert_eq!(attr.store_size(), 7);
		assert_eq!(attr.to_string(), "a=[1234, -5678] *b=\"lalala\" c=[true, false, true] *d=false");

		// same size overwrite
		attr.set("b", &Value::from(123.456), false);
		assert_eq!(attr.len(), 4);
		assert_eq!(attr.store_size(), 7);
		assert_eq!(attr.to_string(), "a=[1234, -5678] b=123.456 c=[true, false, true] *d=false");

		// overwrite with size increase
		attr.set("b", &Value::from(&[Scalar::from(1), Scalar::from(2), Scalar::from(3), Scalar::from(4)]), true);
		assert_eq!(attr.len(), 4);
		assert_eq!(attr.store_size(), 10);
		assert_eq!(attr.to_string(), "a=[1234, -5678] *b=[1, 2, 3, 4] c=[true, false, true] *d=false");

		// overwrite with size decrease
		attr.set("c", &Value::from("lololo"), true);
		assert_eq!(attr.len(), 4);
		assert_eq!(attr.store_size(), 8);
		assert_eq!(attr.to_string(), "a=[1234, -5678] *b=[1, 2, 3, 4] *c=\"lololo\" *d=false");

		// modify the first and last attribute sizes to check edge handling
		attr.set("a", &Value::from(1234), true);
		assert_eq!(attr.len(), 4);
		assert_eq!(attr.store_size(), 7);
		assert_eq!(attr.to_string(), "*a=1234 *b=[1, 2, 3, 4] *c=\"lololo\" *d=false");

		attr.set("d", &Value::from((&[Scalar::from("sub_a"), Scalar::from("sub_b")], &[Scalar::from(true), Scalar::from(false)])), false);
		assert_eq!(attr.len(), 4);
		assert_eq!(attr.store_size(), 10);
		assert_eq!(attr.to_string(), "*a=1234 *b=[1, 2, 3, 4] *c=\"lololo\" d={\"sub_a\": true, \"sub_b\": false}");
	}

	#[test]
	fn string_pool_behavior() {
		let mut attr = Map::new();

		attr.insert(
			"key_a",
			Value::from(&[
				Scalar::from(String::from("string #1")),
				Scalar::from(String::from("then string #2")),
				Scalar::from(String::from("finally string #3")),
			]),
		);
		attr.insert(
			"key_b",
			Value::from((
				&[
					Scalar::from(String::from("sub key 1")),
					Scalar::from(String::from("sub key #2")),
					Scalar::from(String::from("and sub key 3")),
				],
				&[Scalar::from(String::from("lala")), Scalar::from(String::from("lelele")), Scalar::from(String::from("lolololo"))],
			)),
		);
		attr.insert("key_c", Value::from("static_string"));
		attr.insert("key_d", Value::from(String::from("heap string")));

		assert_eq!(
			attr.to_string(),
			"key_a=[\"string #1\", \"then string #2\", \"finally string #3\"] key_b={\"sub key 1\": \"lala\", \"sub key #2\": \"lelele\", \"and sub key 3\": \"lolololo\"} key_c=\"static_string\" key_d=\"heap string\"",
		);
		assert_eq!(
			attr.string_pool,
			"key_astring #1then string #2finally string #3key_bsub key 1sub key #2and sub key 3lalalelelelolololokey_ckey_dheap string",
		);

		// replace pooled string list with a static list of the same size.
		attr.insert("key_a", Value::from(&[Scalar::from(123), Scalar::from("boo"), Scalar::from(456)]));
		assert_eq!(
			attr.to_string(),
			"key_a=[123, \"boo\", 456] key_b={\"sub key 1\": \"lala\", \"sub key #2\": \"lelele\", \"and sub key 3\": \"lolololo\"} key_c=\"static_string\" key_d=\"heap string\""
		);
		assert_eq!(attr.string_pool, "key_akey_bsub key 1sub key #2and sub key 3lalalelelelolololokey_ckey_dheap string");

		// replace string list with different size map
		attr.insert(
			"key_a",
			Value::from((
				&[Scalar::from(String::from("new sub key 1")), Scalar::from(String::from("with sub key 2"))],
				&[Scalar::from(2.14159), Scalar::from("i'm static!")],
			)),
		);
		assert_eq!(
			attr.to_string(),
			"key_a={\"new sub key 1\": 2.14159, \"with sub key 2\": \"i\\'m static!\"} key_b={\"sub key 1\": \"lala\", \"sub key #2\": \"lelele\", \"and sub key 3\": \"lolololo\"} key_c=\"static_string\" key_d=\"heap string\""
		);
		assert_eq!(
			attr.string_pool,
			"key_akey_bsub key 1sub key #2and sub key 3lalalelelelolololokey_ckey_dheap stringnew sub key 1with sub key 2",
		);

		// replace map with different sized list
		attr.insert("key_b", Value::from(&[Scalar::from(String::from("new string")), Scalar::from(12345)]));
		assert_eq!(
			attr.to_string(),
			"key_a={\"new sub key 1\": 2.14159, \"with sub key 2\": \"i\\'m static!\"} key_b=[\"new string\", 12345] key_c=\"static_string\" key_d=\"heap string\""
		);
		assert_eq!(attr.string_pool, "key_akey_bkey_ckey_dheap stringnew sub key 1with sub key 2new string");

		attr.insert("key_a", Value::from(1111));
		attr.insert("key_b", Value::from(2222));
		assert_eq!(attr.to_string(), "key_a=1111 key_b=2222 key_c=\"static_string\" key_d=\"heap string\"");
		assert_eq!(attr.string_pool, "key_akey_bkey_ckey_dheap string");
	}

	#[test]
	#[should_panic(expected = "empty log attribute key")]
	fn insert_empty_key() {
		Map::new().set("", &Value::from("oh no"), false);
	}

	#[test]
	#[should_panic(expected = "invalid log attribute key")]
	fn insert_whitespaces_key() {
		Map::new().set("no whitespace\tin\tkeys", &Value::from("please!"), true);
	}

	#[test]
	#[should_panic(expected = "invalid log attribute key")]
	fn insert_ascii_control_code() {
		Map::new().set("oh_no_\x0b", &Value::from(1234), false);
	}

	#[test]
	#[should_panic(expected = "invalid log attribute key")]
	fn insert_non_ascii() {
		Map::new().set("como_estás", &Value::from(1234), false);
	}

	#[test]
	#[should_panic(expected = "invalid log attribute key")]
	fn insert_unicode_key() {
		Map::new().set("oh❤pretty!", &Value::from(5678), true);
	}

	#[test]
	#[should_panic(expected = "cannot use restricted log attribute key")]
	fn insert_restricted_key() {
		Map::new().set("level", &Value::from(55555), false);
	}

	#[test]
	#[should_panic(expected = "no scalars for attribute key")]
	fn insert_empty_list() {
		Map::new().set("a_key", &Value::from(&[]), true);
	}

	#[test]
	#[should_panic(expected = "no scalars for attribute key")]
	fn invalid_empty_map() {
		Map::new().set("wrong_map", &Value::from((&[], &[])), false);
	}

	#[test]
	#[should_panic(expected = "map scalars mismatch for attribute key")]
	fn insert_invalid_map() {
		Map::new().set(
			"wrong_map",
			&Value::Map(
				[Scalar::from("key_a"), Scalar::from("key_b"), Scalar::from("key_c")].as_slice(),
				[Scalar::from(123), Scalar::from("oh no")].as_slice(),
			),
			true,
		);
	}

	#[test]
	#[should_panic(expected = "duplicate key for map")]
	fn insert_duplicate_key_map() {
		Map::new().set(
			"wrong_map",
			&Value::Map(
				[Scalar::from("key_a"), Scalar::from("key_b"), Scalar::from("key_a")].as_slice(),
				[Scalar::from(123), Scalar::from(456.789), Scalar::from("oh no")].as_slice(),
			),
			false,
		);
	}

	#[test]
	fn iterator() {
		let mut attrs = Map::new();

		attrs.insert("key_a", Value::from(123));
		attrs.insert("key_b", Value::from(&[Scalar::from(456), Scalar::from(true)]));
		attrs.insert("key_c", Value::from(&[Scalar::from(789), Scalar::from(false)]));
		attrs.insert("error", Value::from("an error"));
		attrs.insert(
			"key_d",
			Value::from((&[Scalar::from(String::from("new")), Scalar::from(String::from("key"))], &[Scalar::from(1), Scalar::from(2)])),
		);

		assert_eq!(attrs.to_string(), "error=\"an error\" key_a=123 key_b=[456, true] key_c=[789, false] key_d={\"new\": 1, \"key\": 2}");

		let mut got: Vec<(&str, MapValue)> = Vec::new();
		for kvs in attrs.iter() {
			got.push((kvs.0, kvs.1));
		}

		assert_eq!(
			got,
			&[
				("error", MapValue::Scalar(MapScalar::StringStatic("an error"))),
				("key_a", MapValue::Scalar(MapScalar::Int(123))),
				// TODO: fix me to support From<>.
				("key_b", MapValue::List(&[MapScalar::Int(456), MapScalar::Bool(true)])),
				("key_c", MapValue::List(&[MapScalar::Int(789), MapScalar::Bool(false)])),
				(
					"key_d",
					MapValue::Map(&[MapScalar::StringIndex(25, 28), MapScalar::StringIndex(28, 31)], &[MapScalar::Int(1), MapScalar::Int(2)])
				),
			]
		);
	}

	#[test]
	fn key_iterator() {
		let mut attrs = Map::new();

		attrs.insert("key_a", Value::from(123));
		attrs.insert("key_b", Value::from(&[Scalar::from(456), Scalar::from(true)]));
		attrs.insert("error", Value::from("first error"));
		attrs.insert("key_c", Value::from(&[Scalar::from(789), Scalar::from(false)]));
		attrs.insert("key_d", Value::from(std::f32::consts::PI));

		assert_eq!(attrs.to_string(), "error=\"first error\" key_a=123 key_b=[456, true] key_c=[789, false] key_d=3.1415927410125732");

		let mut got_keys: Vec<&str> = Vec::new();
		for key in attrs.iter_key() {
			got_keys.push(key);
		}

		assert_eq!(got_keys, &["error", "key_a", "key_b", "key_c", "key_d"]);
	}

	#[test]
	fn full_iterator() {
		let mut attrs = Map::new();

		attrs.insert("key_a", Value::from(123));
		attrs.insert("key_b", Value::from(&[Scalar::from(456), Scalar::from(true)]));
		attrs.insert("key_c", Value::from(&[Scalar::from(789), Scalar::from(false)]));
		attrs.insert("error", Value::from("an error"));
		attrs.insert("key_d", Value::from(&[Scalar::from(String::from("new")), Scalar::from(String::from("key"))]));

		assert_eq!(attrs.to_string(), "error=\"an error\" key_a=123 key_b=[456, true] key_c=[789, false] key_d=[\"new\", \"key\"]");

		let mut got: Vec<(&str, MapValue, &key::Metadata)> = Vec::new();
		for kvs in attrs.iter_full() {
			got.push(kvs);
		}

		assert_eq!(
			got,
			&[
				("error", MapValue::Scalar(MapScalar::StringStatic("an error")), &key::Metadata::from_key("error")),
				("key_a", MapValue::Scalar(MapScalar::Int(123)), &key::Metadata::from_key("key_a")),
				("key_b", MapValue::List(&[MapScalar::Int(456), MapScalar::Bool(true)]), &key::Metadata::from_key("key_b")),
				("key_c", MapValue::List(&[MapScalar::Int(789), MapScalar::Bool(false)]), &key::Metadata::from_key("key_c")),
				(
					"key_d",
					MapValue::List(&[MapScalar::StringIndex(25, 28), MapScalar::StringIndex(28, 31)]),
					&key::Metadata::from_key("key_d")
				),
			],
		);
	}
}
