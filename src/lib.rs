//! Rasant is a lightweight, high performance and flexible Rust library for structured logging,
//! inspired by the likes of [zap](https://github.com/uber-go/zap) and [zerolog](https://github.com/rs/zerolog).
//!
//! It offers nanosecond precision, stackable logging and outstanding performance: on modern
//! systems, Rasant can process and dispatch logs to multiple sinks in tens of nanoseconds, being
//! normally bottlenecked by I/O operations. Can't wait that long? There's built-in async support!
//!
//! # Main Features
//!
//!   - Minimal dependencies.
//!   - Thread safe.
//!   - *Blazing fast* performance, with zero allocations on most operations.
//!   - [Level]ed, [structured](#attributes) contextual logging with [nanosecond precision](https://crates.io/crates/ntime).
//!   - [Simple API](#basic-logging), with support for [stacked logging](#stacking).
//!   - [Log filters](#filtering), including log sampling, with configurable [failure policies](#failure-policies-filters)
//!     and support for [third-party implementations](#third-party-filters).
//!   - [Highly configurable log sinks](#configuring-sinks):
//!     - General I/O (files, stdout, stderr...) in text, JSON and [CBOR](https://cbor.io/) format.
//!     - [systemd](https://systemd.io/)'s journald.
//!     - syslog [RFC 3164](<https://datatracker.ietf.org/doc/html/rfc3164>) (classic BSD) and
//!       [RFC 5424](<https://datatracker.ietf.org/doc/html/rfc5424>) (2009) protocols.
//!     - Configurable [failure policies](#failure-policies-sinks).
//!     - Support for [third-party sink implementations](#third-party-sinks).
//!   - [Dynamic async logging](#asynchronous-logging) with constant lock time.
//!
//! # Examples
//!
//! ## Basic Logging
//!
//! [Logger]s can be easily initialized using sink defaults, and accessed via methods...
//!
//! ```rust,no_run
//! use rasant;
//! use rasant::Value;
//!
//! let mut log = rasant::Logger::new();
//! log.add_sink(rasant::sink::stderr::default()).set_level(rasant::Level::Info);
//!
//! log.set("program_name", "test");
//! log.info("hello world!");
//! log.warn_with("here's some context", [("line", Value::from(7))]);
//! log.debug("and i'm ignored :(");
//! ```
//!
//! ...or the _much_ nicer macro API:
//!
//! ```rust,no_run
//! use rasant as r;
//!
//! let mut log = r::Logger::new();
//! log.add_sink(r::sink::stderr::default()).set_level(r::Level::Info);
//!
//! r::set!(log, program_name = "test");
//! r::info!(log, "hello world!");
//! r::warn!(log, "here's some context", line = 7);
//! r::debug!(log, "and i'm ignored :(");
//! ```
//!
//! ```text
//! 2026-04-03 17:16:03.773 +0200 [INF] hello world! program_name="test"
//! 2026-04-03 17:16:03.773 +0200 [WRN] here's some context program_name="test" line=7
//! ```
//!
//! ## Attributes
//!
//! Rasant supports multiple attribute types (a.k.a [Value]s): single [Scalar]s,
//! lists and maps.
//!
//! ```rust,no_run
//! use rasant as r;
//!
//! let mut log = r::Logger::new();
//! log.add_sink(r::sink::stderr::default()).set_level(r::Level::Info);
//!
//! r::info!(log, "a single", value = 123.456);
//! let simple_list = [1, 2, 3, 4];
//! r::info!(log, "lists can be simple", list = r::list!(simple_list));
//! r::info!(log, "or have mixed types", list = r::list!("string!", 123.456, 789012 as usize));
//! r::info!(log, "and so can maps!", map = r::map!("key #1" => 123, 456 => 789.012));
//! ```
//!
//! ```text
//! 2026-05-04 03:58:41.189 +0200 [INF] a single value=123.456
//! 2026-05-04 03:58:41.189 +0200 [INF] lists can be simple list=[1, 2, 3, 4]
//! 2026-05-04 03:58:41.189 +0200 [INF] or have mixed types list=["string!", 123.456, 0xc0a14]
//! 2026-05-04 03:58:41.189 +0200 [INF] and so can maps! map={"key #1": 123, 456: 789.012}
//! ```
//!
//! ## Stacking
//!
//! All [Logger]s can be cheaply cloned, inheriting all settings from its
//! parents - including [level](Level)s, [sink]s, [filter]s
//! and fixed [attributes](#attributes), allowing for very flexible setups.
//!
//! For example, to have all errors (or higher) within a thread logged to
//! `stderr`:
//!
//! ```rust,no_run
//! use rasant as r;
//! use std::thread;
//!
//! let mut log = r::Logger::new();
//! log.add_sink(r::sink::stdout::default()).set_level(r::Level::Info);
//! r::info!(log, "main logs to stdout only");
//!
//! let mut thread_log = log.clone();
//! thread::spawn(move || {
//!     thread_log.add_sink(r::sink::stderr::default()).set_level(r::Level::Error);
//!     r::set!(thread_log, thread_id = thread::current().id());
//!
//!     r::info!(thread_log, "this will not log anything");
//!     r::fatal!(thread_log, "but this will log to both stdout and stderr");
//! });
//! ```
//!
//! ## Configuring Sinks
//!
//! [Sink](sink)s can be configured to tweak multiple parameters, including time and
//! overall output format.
//!
//! ```rust,no_run
//! use rasant as r;
//!
//! let mut log = r::Logger::new();
//! log.set_level(r::Level::Info).add_sink(
//!     r::sink::stdout::new(r::sink::stdout::StdoutConfig {
//!         formatter_cfg: r::FormatterConfig {
//!             format: r::OutputFormat::Json,
//!             time_format: r::TimeFormat::DateTime(r::TimeTimezone::Utc, r::TimePrecision::Nanoseconds),
//!             ..r::FormatterConfig::default()
//!         },
//!         ..r::sink::stdout::StdoutConfig::default()
//!     })
//! );
//!
//! r::info!(log, "hello!");
//! ```
//!
//! ```text
//! {"time":"2026-04-03 16:03:04.481888522","level":"info","message":"hello!"}
//! ```
//!
//! ## Asynchronous Logging
//!
//! [Logger]s can dynamically enable/disable async writes.
//!
//! When in async mode, log operations have a slightly longer (as details
//! are copied into a queue) _but fixed_ lock time, making it ideal f.ex.
//! for writing to slow storage without compromising overall performance.
//!
//! ```rust,no_run
//! use rasant as r;
//!
//! let mut log = r::Logger::new();
//! log.set_level(r::Level::Info).add_sink(r::sink::stdout::default());
//!
//! r::info!(log, "this is written synchronously");
//! log.set_async(true);
//! r::info!(log, "and these write");
//! r::warn!(log, "asynchronously, but");
//! r::info!(log, "in order!");
//! ```
//!
//! ## Filtering
//!
//! [Logger]s can apply configurable runtime [filter]s on log operations.
//! Supported filters include:
//!
//!   - [Multiple log levels][filter::level::In].
//!   - Log [message contents][filter::matches::Message].
//!   - Log [attributes presence][filter::matches::AttributeKey].
//!   - Log [attribute value contents][filter::matches::AttributeValue].
//!   - Several [log output sampling][filter::sample] criteria.
//!
//! Note that [filter]s are evaluated at logging time, and will
//! introduce (minimal) latency, regardless of [logger](Logger)s having
//! async mode enabled.
//!
//! ```rust,no_run
//! use rasant as r;
//! use std::time::Duration;
//!
//! // Log a maximum of 10 Debug, Warning and Fatal updates per second, to keep SREs happy.
//! let mut log = r::Logger::new();
//! log
//!     .add_sink(r::sink::stdout::default())
//!     .set_all_levels()
//!     .add_filter(
//!         r::filter::level::In::new(
//!             r::filter::level::InConfig {
//!                 levels: [r::Level::Debug, r::Level::Warning, r::Level::Fatal],
//!             }))
//!     .add_filter(
//!         r::filter::sample::Burst::new(
//!             r::filter::sample::BurstConfig {
//!                 period: Duration::from_millis(1000),
//!                 max_updates: 10,
//!             }));
//!
//! r::info!(log, "this will not log");
//! r::debug!(log, "but");
//! r::fatal!(log, "these");
//! r::warn!(log, "will");
//! ```
//!
//! ## Failure Policies
//!
//! Rasant [sink]s and [filter]s, both internal and third-party, can be configured with
//! different failure policy settings to cleanly handle initialization errors, and
//! run-time errors/panics.
//!
//! ```rust,no_run
//! use rasant as r;
//!
//! // Log to stdout, with a secondary output into a file. Storage routinely
//! // runs out of disk space, so let's be real lazy and ignore I/O errors.
//! let mut log = r::Logger::new();
//! log
//!     .add_sink(r::sink::stdout::default())
//!     .add_sink((r::sink::log_file::default(), r::SinkFailurePolicy::Ignore))
//!     .set_all_levels();
//!
//! r::info!(log, "hello world");
//! ```
//!
//! # Concepts
//!
//! Rasant is a structured logging library: it logs messages with a set of associated
//! key-[value](Value)  pairs, in formats (f.ex. [JSON](OutputFormat::Json`)) which
//! are intended to be easily machine-readable.
//!
//! ## Methodology
//!
//! Rasant is built around individual [logger](Logger)logging instances and [sink]s,
//! which are configurable destinations for log updates. When a log operation is
//! performed, its level is compared to the one defined for the [logger](Logger) and,
//! if applicable, the log is written to all of its [sink]s.
//!
//! Once a [sink] is added to a [logger](Logger), it cannot be removed nor modified.
//!
//! ## Sinks
//!
//! [Sink][sink]s are configurable destinations for log updates, of which [logger][Logger]s
//! can have an arbitrary number of instances associated with. When a log operation
//! is performed, [logger][Logger]s dispatch log writes to each of its [sink]s, in sequence.
//!
//! <a id="failure-policies-sinks"></a>
//! ### Failure Policies
//!
//! By default, Rasant will panic upon [sink] initialization and/or runtime failures.
//! [Sink][sink]s can however be configured with an optional [failure policy][SinkFailurePolicy],
//! controlling behavior upon [sink] runtime panics or errors.
//!
//! Supported modes are:
//!
//!   * [`SinkFailurePolicy::Panic`]: [Sink][`sink`] errors at initialization time, or
//!     errors/panics at run time, are surfaced as [panic][`std::panic!`]s. This
//!     is the default.
//!   * [`SinkFailurePolicy::Disable`]: No-op failures; [`sink`] errors at
//!     initialization time, or errors/panics at run time, cause the sink to be
//!     disabled and no longer accessed.
//!   * [`SinkFailurePolicy::Ignore`]: [Sink][`sink`] errors at run time are
//!     ignored. Initialization errors and [panic][`std::panic!`]s
//!     are re-surfaced as [panic][`std::panic!`]s by [logger](Logger)s.
//!
//! ### Third-Party Sinks
//!
//! If Rasant's built-in [sink]s don't fulfill your needs, these can be easily
//! constructed as external modules, by implementing the [`sink::Sink`] trait. See
//! `tests/` for examples.
//!
//! In general sinks are expected to be stateless and efficient. If your new sink code
//! fulfills these requirements, and don't introduce unnecessary dependencies, consider
//! [contributing it](#repository)!
//!
//! ## Attributes
//!
//! ### Types
//!
//! Attributes are the defining quality of a structured logging system, expressed
//! as key-value pairs. In Rasant, keys are [`&str`], and [value](Value)s are a
//! dedicated type, supporting different configuration of basic [scalar](Scalar)
//! types.
//!
//!   - [`Scalar`]s are the base unit for attribute values, mapping to basic data types:
//!     integers, floats and strings.
//!   - [`Value`] is a structured collection of [`Scalar`]s.
//!
//!  Rasant supports three basic [`Value`] types:
//!
//!   - [`Value::Scalar`] is a single [`Scalar`], and the most commonly used type.
//!   - [`Value::List`] is an ordered set of [`Scalar`]s.
//!   - [`Value::Map`] is an ordered set of key-value [`Scalar`]s.
//!
//! Commonly used types and structs are automatically converted to [scalar](Scalar)s
//! (and [value](Value)s, by extension), so most users will never have to deal
//! with instantiating attribute types.
//!
//! ### Third-Party [scalar](Scalar) definitions.
//!
//! If Rasant's built-in type casters don't cover the types you need, or you want
//! to serialize complex structures into a single attribute, converters can be
//! easily extended by implementing `From<your_type> for Scalar`. See
//! `tests/` for examples.
//!
//! ### Scope
//!
//! Attributes can be set for [logger](Logger)s as a whole, affecting all log operations,
//! or for individual log writes, which can optionally provide extra attributes with
//! additional information.
//!
//! Upon key collisions, attribute values for the log call take precedence and override
//! [logger](Logger) settings, but without modifying it.
//!
//! ## Memory Management
//!
//! Rasant keeps all items associated with a [logger](Logger) (keys, attribute values,
//! their [scalar](Scalar)s and all strings) in a group of owned vector arrays. No
//! other heap allocation is ever performed.
//!
//! These vectors will grow in size when needed - but never resize down. In practice,
//! this means that after just a few log calls vectors will grow to the size required
//! for normal operation, at which point all Rasant operations become effectively
//! zero-allocation.
//!
//! The vectored nature of [logger](Logger) storage also makes cloning and dropping
//! these extremely efficient.
//!
//! ## Cloning and Stacking
//!
//! [Logger]s can be cheaply cloned, extended and dropped. When a [logger](Logger) is
//! cloned, it inherits all settings from the original, including [level](Level)s,
//! [filter]s, [sink]s (owned + inherited) and attributes.
//!
//! This allows for very flexible logging setups. New [logger](Logger)s can just be
//! extensions of  an original with extra arguments, have newly defined sinks, log
//! levels, filters and/or async modes - or all of the above.
//!
//! In general, programs using Rasant will instantiate a single root logger via
//! [`Logger::new()`], and spawn nested clones as required.
//!
//! ## Asynchronous Operation
//!
//! By default, log operations lock until writes are propagated to all [sink]s
//! associated with a given [logger](Logger).
//!
//! To improve performance when slow and/or a high number of [sink]s is involved,
//! Rasant supports dynamic asynchronous logging.
//!
//! Loggers can be switched to asynchronous mode via [`Logger::set_async()`]. When
//! enabled, log operations defer writes by pushing them into a processing queue,
//! and return immediately.
//!
//! Rasant will spawn a single thread to handle all asynchronous write operations, and
//! close it automatically once no async [logger](Logger)s are present, and all their
//! deferred writes have flushed.
//!
//! ## Log Filters
//!
//! [Logger]s supports optional, configurable [filter]s for log updates. These are
//! evaluated, in order, on every log operation, blocking [sink] writes unless the
//! configured criteria for all filters is met. Multiple filters can be stacked to
//! combine their behavior.
//!
//! [Filter][filter]s are evaluated after normal level checks, so their output is affected
//! by each [logger](Logger)'s level. When using level-based filters (f.ex. [levels][crate::filter::level::In]),
//! consider enabling [`Logger::set_all_levels()`] to avoid unexpected interactions.
//!
//! Note that [filter]s are evaluated at logging time, even for [logger](Logger)s in
//! asynchronous mode; as a result, every [filter] will introduce additional latency
//! on **all** log operations for that [logger](Logger).
//!
//! <a id="failure-policies-filters"></a>
//! ### Failure Policies
//!
//! By default, Rasant will panic upon [filter] initialization and/or runtime failures.
//! [Filter][filter]s can however be configured with an optional
//! [failure policy][FilterFailurePolicy], controlling behavior upon [filter] runtime
//! panics or errors.
//!
//! Supported modes are:
//!
//!   * [`FilterFailurePolicy::Panic`]: [Filter][`filter`] errors at initialization
//!     time, or errors/panics at run time, are surfaced as [panic][`std::panic!`]s.
//!     This is the default.
//!   * [`FilterFailurePolicy::Disable`]: No-op failures; [`filter`] errors at
//!     initialization time, or errors/panics at run time, cause the [`filter`]
//!     to be disabled, and no longer accessed.
//!   * [`FilterFailurePolicy::Pass`]: [Filter][`filter`] errors at run time
//!     are treated as "pass". Initialization errors and [panic][`std::panic!`]s
//!     are re-surfaced as [panic][`std::panic!`]s by [logger](Logger)s.
//!   * [`FilterFailurePolicy::Skip`]: [Filter][`filter`] errors at run time
//!     are treated as "skip". Initialization errors and [panic][`std::panic!`]s
//!     are re-surfaced as [panic][`std::panic!`]s by [logger](Logger)s.
//!
//! ### Third-Party Filters
//!
//! If Rasant's built-in filters don't fulfill your needs, these can be easily
//! constructed as external modules, by implementing the [`filter::Filter`] trait. See
//! `tests/` for examples.
//!
//! In general filters are expected to be lightweight and efficient, given that they
//! are evaluated for every log update processed by [logger][Logger]s. If your new
//! filter code fulfills these requirements, and don't introduce unnecessary
//! dependencies, consider [contributing it](#repository)!
//!
//! ## Global Status
//!
//! Rasant's global status can be inspected via [`get_status()`], which returns a snapshot of
//! different metrics, including the number of active loggers and async queue size.
//!
//! Note that [`Status`] is, as the name implies, a _status_ snapshot and not internal _state_;
//! by design, Rasant is globally stateless.
//!
//! ## Error Handling
//!
//! All of Rasant's public API logging methods are deemed infallible, and will
//! [panic][`std::panic!`] upon failures - internal errors are essentially unrecoverable.
//!
//! Runtime [sink] and [filter] failures will also [panic][`std::panic!`] by default,
//! but these can optionally apply [configuration policies](#failure-policies) to
//! fine-tune behavior upon failures. For example, low-importance sinks can be
//! disabled on errors, or have errors ignored, instead of bringing the entire process
//! down with them.
//!
//! # Repository
//!
//! This project is currently hosted at [GitHub](https://github.com/plisandro/rasant).
//!
//! # License
//!
//! Rasant is distributed under the MIT or Apache 2.0 license, at your option.

#![deny(missing_docs)]
#![deny(dead_code)]

mod attributes;
#[cfg_attr(target_env = "msvc", path = "c_bindings_win.rs")]
#[cfg_attr(not(target_env = "msvc"), path = "c_bindings_unix.rs")]
mod c_bindings;
mod console;
mod constant;
mod format;
mod global;
mod level;
mod log_update;
mod logger;
mod macros;
mod policy;
mod queue;
#[cfg(test)]
mod test_helpers;
mod types;
mod wrapper;
mod write;

// Public exported symbols
pub mod filter;
pub use global::{Status, get_status};
pub mod sink;
pub use attributes::map::{Map, MapScalar, MapValue};
pub use attributes::map::{MapFullIter as AttributeFullIter, MapIter as AttributeMapIter, MapKeyIter as AttributeMapKeyIter};
pub use attributes::metadata::{Metadata as AttributeMetadata, MetadataField as AttributeMetadataField, MetadataImpl as AttributeMetadataImpl};
pub use attributes::{Scalar, Value};
pub use format::{FormatterConfig, OutputFormat};
pub use level::Level;
pub use log_update::{LogDepth, LogUpdate};
pub use logger::Logger;
/// `ntime` formatting enums, re-exported for convenience.
pub use ntime::{Format as TimeFormat, Precision as TimePrecision, Timezone as TimeTimezone};
pub use policy::{FilterFailurePolicy, SinkFailurePolicy};
