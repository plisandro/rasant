use ntime::Timestamp;
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock, TryLockError};
use std::sync::{Condvar, WaitTimeoutResult};
use std::thread;

use crate::attributes;
use crate::constant::{DEFAULT_CAPACITY, THREAD_FINALIZE_TIMEOUT};
use crate::level::Level;
use crate::log_update::{LogDepth, LogUpdate};
use crate::types::{CachePadded, WrappedSinkRef};

static GLOBAL_ASYNC_HANDLER: OnceLock<AsyncHandler> = OnceLock::new();

// Encapsulates all supported asynchronous operations, so they can be reused without heap reallocs.
pub struct AsyncSinkOp {
	// Target sink for this operation.
	sink: Option<WrappedSinkRef>,

	// Whether the operation is a log sink flush.
	flush: bool,

	// Whether the operation is a log write.
	when: Timestamp,
	level: Level,
	depth: LogDepth,
	msg: String,
	attrs: attributes::Map,
}

impl Default for AsyncSinkOp {
	fn default() -> Self {
		Self::new()
	}
}

impl<'i> AsyncSinkOp {
	#[inline]
	pub fn new() -> Self {
		Self {
			sink: None,
			flush: false,
			when: Timestamp::EPOCH,
			level: Level::Info,
			depth: 0,
			msg: String::from(""),
			attrs: attributes::Map::new(),
		}
	}

	pub fn unset(&mut self) {
		self.sink = None;
	}

	pub fn get_flush(&self) -> Option<WrappedSinkRef> {
		match self.sink {
			None => None,
			Some(ref sink) => match self.flush {
				false => None,
				true => Some(sink.clone()),
			},
		}
	}

	pub fn get_log_update<'f>(&'f self) -> Option<(WrappedSinkRef, LogUpdate<'f>)> {
		match self.sink {
			None => None,
			Some(ref sink) => match self.flush {
				true => None,
				false => Some((sink.clone(), LogUpdate::from((&self.when, self.level, self.depth, self.msg.as_str(), &self.attrs)))),
			},
		}
	}

	pub fn set_flush(&mut self, sink: &WrappedSinkRef) {
		self.flush = true;
		self.sink = Some(sink.clone());
	}

	pub fn set_log_update(&mut self, sink: &WrappedSinkRef, update: &'i LogUpdate<'i>) {
		self.sink = Some(sink.clone());
		self.flush = false;
		self.when.copy_from(update.when());
		self.level = *update.level();
		self.depth = *update.depth();
		self.msg.clear();
		self.msg.push_str(update.message());
		update.copy_attributes_into(&mut self.attrs);
	}
}

// Thread-safe, low-contention async operations MPSC queue, implemented as an vector of reusable data structs.
pub struct AsyncQueue {
	pool: RwLock<Vec<UnsafeCell<AsyncSinkOp>>>,
	size: CachePadded<AtomicUsize>,
	write_lock: CachePadded<RwLock<bool>>,
}

// SAFETY: AsyncQueue will never read/write the same UnsafeCell-ed pool slots
// concurrently, so it is safe to share between threads.
unsafe impl Sync for AsyncQueue {}

// A AsyncSinkOp iterator for AsyncQueues. Note this is *NOT* an Iterator implementation, as that
// trait would require self-borrows to work.
pub struct AsyncQueueIter<'s> {
	queue: &'s AsyncQueue,
	idx: usize,
}

impl<'i> AsyncQueueIter<'i> {
	pub fn new(queue: &'i AsyncQueue) -> Self {
		Self { queue, idx: 0 }
	}

	pub fn next(&mut self) -> Option<&mut AsyncSinkOp> {
		if self.idx >= self.queue.len() {
			return None;
		}

		// SAFETY: Neither AsyncQueue nor AsyncQueueIter will ever read/write the same
		// UnsafeCell-ed pool slots concurrently, so it is safe to cast them as mutable.
		let slot = unsafe { &mut *self.queue.pool.read().unwrap()[self.idx].get() };

		self.idx += 1;
		Some(slot)
	}
}
impl AsyncQueue {
	pub fn new() -> Self {
		let mut pool: Vec<UnsafeCell<AsyncSinkOp>> = Vec::with_capacity(DEFAULT_CAPACITY);
		for _ in 0..DEFAULT_CAPACITY {
			pool.push(UnsafeCell::new(AsyncSinkOp::new()));
		}

		AsyncQueue {
			pool: RwLock::new(pool),
			size: CachePadded::new(AtomicUsize::new(0)),
			write_lock: CachePadded::new(RwLock::new(false)),
		}
	}

	#[inline]
	pub fn iter<'f>(&'f self) -> AsyncQueueIter<'f> {
		AsyncQueueIter::new(self)
	}

	#[inline]
	pub fn is_empty(&self) -> bool {
		self.size.load(Ordering::Relaxed) == 0
	}

	#[inline]
	pub fn len(&self) -> usize {
		self.size.load(Ordering::Relaxed)
	}

	#[inline]
	pub fn capacity(&self) -> usize {
		self.pool.read().unwrap().len()
	}

	#[inline]
	fn lock_writes(&self) {
		*self.write_lock.write().unwrap() = true;
	}

	#[inline]
	fn unlock_writes(&self) {
		*self.write_lock.write().unwrap() = false;
	}

	#[inline]
	pub fn clear(&self) {
		self.size.store(0, Ordering::SeqCst);
	}

	fn push<C>(&self, mut op_callback: C) -> bool
	where
		C: FnMut(&mut AsyncSinkOp),
	{
		match self.write_lock.try_read() {
			Err(e) => match e {
				// handle poisoned locks that would otherwise deadlock pushes forever
				TryLockError::Poisoned(e) => panic!("AsyncQueue write lock poisoned! {e}"),
				TryLockError::WouldBlock => false,
			},
			Ok(locked) => match *locked {
				true => false,
				false => {
					let idx = self.size.fetch_add(1, Ordering::AcqRel);

					if idx >= self.capacity() {
						// buffer is full, extend it (accounting for concurrent writes)
						let mut pool = self.pool.write().unwrap();
						while idx >= pool.len() {
							pool.reserve(DEFAULT_CAPACITY);
							for _ in 0..DEFAULT_CAPACITY {
								pool.push(UnsafeCell::new(AsyncSinkOp::new()));
							}
						}
					}

					// SAFETY: AsyncQueue will never read/write the same UnsafeCell-ed pool slots
					// concurrently, so it is safe to cast them as mutable.
					unsafe { op_callback(&mut *self.pool.read().unwrap()[idx].get()) }

					true
				}
			},
		}
	}

	pub fn push_flush(&self, sink: &WrappedSinkRef) -> bool {
		self.push(|op| op.set_flush(sink))
	}

	pub fn push_log_update(&self, sink: &WrappedSinkRef, update: &LogUpdate) -> bool {
		self.push(|op| op.set_log_update(sink, update))
	}
}

// A double-queue, low contention async handler for log operations.
struct AsyncHandler {
	queues: Arc<(AsyncQueue, AsyncQueue)>,
	queue_push_b: Arc<AtomicBool>,
	actuator: RwLock<Option<thread::JoinHandle<()>>>,
	closed: Arc<AtomicBool>,
	finished: Arc<(Mutex<bool>, Condvar)>,
	refcount: AtomicUsize,
	// in-handler errors are stored as Strings, as these are only surfaced via panics
	error: Arc<OnceLock<String>>,
}

impl AsyncHandler {
	fn new() -> Self {
		Self {
			queues: Arc::new((AsyncQueue::new(), AsyncQueue::new())),
			queue_push_b: Arc::new(AtomicBool::new(false)),
			actuator: RwLock::new(None),
			closed: Arc::new(AtomicBool::new(false)),
			finished: Arc::new((Mutex::new(false), Condvar::new())),
			refcount: AtomicUsize::new(0),
			error: Arc::new(OnceLock::new()),
		}
	}

	fn closed(&self) -> bool {
		self.closed.load(Ordering::Relaxed)
	}

	pub fn queue_len(&self) -> usize {
		self.queues.0.len() + self.queues.1.len()
	}

	pub fn queue_capacity(&self) -> usize {
		self.queues.0.capacity() + self.queues.1.capacity()
	}

	fn start_actuator(&self) {
		if let Some(e) = self.error.get() {
			panic!("unable to start AsyncHandler actuator due to error state: {e}")
		}

		let mut actuator_lock = self.actuator.write().unwrap();
		if actuator_lock.is_some() {
			return;
		}
		if self.refcount.load(Ordering::Acquire) == 0 {
			return;
		}

		self.closed.store(false, Ordering::SeqCst);
		*self.finished.0.lock().unwrap() = false;

		let queues = self.queues.clone();
		let queue_push_b = self.queue_push_b.clone();
		let closed_ref = self.closed.clone();
		let finished_ref = self.finished.clone();
		let error_ref = self.error.clone();

		let actuator = thread::spawn(move || {
			'main: loop {
				let (pop_queue, push_queue) = match queue_push_b.load(Ordering::Acquire) {
					false => (&queues.0, &queues.1),
					true => (&queues.1, &queues.0),
				};
				if pop_queue.is_empty() {
					match closed_ref.load(Ordering::Relaxed) {
						true => break,
						false => thread::park(),
					};
				};

				// flip the push/pop queues, and process
				push_queue.unlock_writes();
				queue_push_b.fetch_xor(true, Ordering::Release);
				pop_queue.lock_writes();

				let mut ops = pop_queue.iter();
				while let Some(op) = ops.next() {
					if let Some(ws) = op.get_flush() {
						// re-check disabled status; this might have changed sine the op was queued
						if ws.disabled() {
							continue;
						}

						// ignore sink results upon success; disabled sinks are fully handled within Loggers.
						if let Err(e) = ws.flush() {
							// error state tracking is best-effort; pre-existing errors are not overwritten
							_ = error_ref.set(format!("async flush for sink {name} failed: {e}", name = ws.name()));
							break 'main;
						}
					} else if let Some((ws, update)) = op.get_log_update() {
						if ws.disabled() {
							continue;
						}

						if let Err(e) = ws.log(&update) {
							_ = error_ref.set(format!("async log update on sink {name} failed: {e}", name = ws.name()));
							break 'main;
						}
					} else {
						_ = error_ref.set("unhandled async operation".into());
						break 'main;
					}

					// drop any lingering references in the async op - notably, Sink's.
					op.unset();
				}

				pop_queue.clear();
			}

			// once out of the main loop, the actuator has finished
			*finished_ref.0.lock().unwrap() = true;
			finished_ref.1.notify_all();
		});

		*actuator_lock = Some(actuator);
	}

	#[inline]
	fn wake_actuator(&self) {
		match &*self.actuator.read().unwrap() {
			None => (),
			Some(t) => t.thread().unpark(),
		};
	}

	fn stop_actuator(&self) {
		let mut actuator_lock = self.actuator.write().unwrap();
		let actuator = match &*actuator_lock {
			Some(a) => a,
			None => return,
		};
		if self.refcount.load(Ordering::Acquire) != 0 {
			return;
		}

		// close this handler...
		self.closed.store(true, Ordering::SeqCst);
		actuator.thread().unpark();

		// ...and wait for the async queue actuator to complete, with a timeout. this
		// prevents potential sink write issues from locking shutdown requesters forever.
		let (finished_mutex, finished_cvar) = &*self.finished;
		let mut finished = finished_mutex.lock().unwrap();
		loop {
			if *finished {
				break;
			}

			let res: WaitTimeoutResult;
			(finished, res) = finished_cvar.wait_timeout(finished, THREAD_FINALIZE_TIMEOUT).unwrap();
			if res.timed_out() {
				break;
			}
		}

		if !*finished {
			panic!(
				"failed to shut down AsyncHandler queue after {wait:?} with {len}/{capacity} ops left",
				wait = THREAD_FINALIZE_TIMEOUT,
				len = self.queue_len(),
				capacity = self.queue_capacity(),
			);
		};
		if let Some(e) = self.error.get() {
			panic!("AsyncHandler shut down with error state: {e}")
		}

		*actuator_lock = None;
	}

	pub fn is_active(&self) -> bool {
		self.actuator.read().unwrap().is_some()
	}

	pub fn refcount(&self) -> usize {
		self.refcount.load(Ordering::Relaxed)
	}

	pub fn inc_refcount(&self) {
		if self.refcount.fetch_add(1, Ordering::AcqRel) == 0 {
			self.start_actuator();
		}
	}

	pub fn dec_refcount(&self) {
		if self.refcount.fetch_sub(1, Ordering::AcqRel) == 1 {
			self.stop_actuator();
		}
	}

	/// Wraps async queue operations with a state check - which may cause that operation
	/// to become no-op, or panic.
	#[inline]
	fn with_state_check<C>(&self, mut callback: C)
	where
		C: FnMut(),
	{
		if let Some(e) = self.error.get() {
			// don't bother any ongoing panics
			if thread::panicking() {
				return;
			}
			panic!("attempted to push into AsyncHandler with error state: {e}")
		}

		if self.closed() {
			if thread::panicking() {
				return;
			}
			panic!(
				"attempted to push into closed AsyncHandler with {len}/{capacity} elements",
				len = self.queue_len(),
				capacity = self.queue_capacity(),
			);
		}

		callback();
		self.wake_actuator();
	}

	#[inline]
	fn push_queue(&self) -> &AsyncQueue {
		match self.queue_push_b.load(Ordering::SeqCst) {
			false => &self.queues.0,
			true => &self.queues.1,
		}
	}

	fn log(&self, sink: &WrappedSinkRef, update: &LogUpdate) {
		self.with_state_check(|| while !self.push_queue().push_log_update(sink, update) {});
	}

	fn flush(&self, sink: &WrappedSinkRef) {
		self.with_state_check(|| while !self.push_queue().push_flush(sink) {});
	}
}

impl Default for AsyncHandler {
	fn default() -> Self {
		Self::new()
	}
}

impl Drop for AsyncHandler {
	fn drop(&mut self) {
		self.stop_actuator()
	}
}

/// Returns the number of log operations queued for processing by the global async handler.
pub fn len() -> usize {
	match GLOBAL_ASYNC_HANDLER.get() {
		None => 0,
		Some(h) => h.queue_len(),
	}
}

/// Returns the current total operations capacity for the global async handler.
pub fn capacity() -> usize {
	match GLOBAL_ASYNC_HANDLER.get() {
		None => 0,
		Some(h) => h.queue_capacity(),
	}
}

/// Evaluates whether the global async handler is active.
pub fn is_active() -> bool {
	match GLOBAL_ASYNC_HANDLER.get() {
		None => false,
		Some(h) => h.is_active(),
	}
}

/// Returns the number of active loggers referencing the global async handler.
pub fn refcount() -> usize {
	match GLOBAL_ASYNC_HANDLER.get() {
		None => 0,
		Some(h) => h.refcount(),
	}
}

/// Returns an initialized global [`AsyncHandler`] reference.
#[inline(always)]
fn spawn_handler() -> &'static AsyncHandler {
	GLOBAL_ASYNC_HANDLER.get_or_init(AsyncHandler::new)
}

/// Increments the count of active loggers referencing the global async handler.
pub fn inc_refcount() {
	spawn_handler().inc_refcount()
}

/// Decrements the count of active loggers referencing the global async handler.
pub fn dec_refcount() {
	spawn_handler().dec_refcount()
}

/// Queues a log operation for the async handler.
pub fn log(sink: &WrappedSinkRef, update: &LogUpdate) {
	spawn_handler().log(sink, update)
}

/// Queues a sink flush operation for the async handler.
pub fn flush(sink: &WrappedSinkRef) {
	spawn_handler().flush(sink)
}
