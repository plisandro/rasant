use rasant as r;
use rasant::sink;

use std::io::{Error, ErrorKind};

#[test]
fn macro_logging() {
	let mem_sink = sink::memory::Memory::new(sink::memory::MemoryConfig {
		mock_time: true,
		mock_trace: true,
		..sink::memory::MemoryConfig::default()
	});
	let mem_sink_output = mem_sink.output();

	{
		let mut log = rasant::Logger::new();
		log.set_level(rasant::Level::Trace).add_sink(mem_sink);

		r::info!(log, "root test, info without args");
		r::info!(log, "root test, info with args", first = 1234, second = "lala");
		r::warn!(log, "root test, warn");
		r::debug!(log, "root test, debug", a_float = 7.1415926);

		let mut nlog = log.clone();
		r::set!(nlog, number = 1);
		r::info!(nlog, "first test info");
		r::warn!(nlog, "first test warn", warning = "fire!");
		r::debug!(nlog, "first test debug");
		r::error!(nlog, Error::new(ErrorKind::NotFound, "oh no"), "something failed");
		r::error!(nlog, Error::new(ErrorKind::InvalidInput, "again!"), "another error", with = "attributes");
	}

	let got = mem_sink_output.as_string();
	let want = "2026-03-04 15:10:15.000 [TRA] added new log sink name=\"default log sink\" failure_policy=\"panic\" total_sinks=1 caller_filename=\"src/some_file.rs\" caller_line=567\n\
	            2026-03-04 15:10:16.234 [INF] root test, info without args\n\
				2026-03-04 15:10:17.468 [INF] root test, info with args first=1234 second=\"lala\"\n\
				2026-03-04 15:10:18.702 [WRN] root test, warn\n\
				2026-03-04 15:10:19.936 [DBG] root test, debug a_float=7.1415926\n\
				2026-03-04 15:10:21.170 [INF] first test info number=1\n\
				2026-03-04 15:10:22.404 [WRN] first test warn number=1 warning=\"fire!\"\n\
				2026-03-04 15:10:23.638 [DBG] first test debug number=1\n\
				2026-03-04 15:10:24.872 [ERR] something failed error=\"oh no\" number=1\n\
				2026-03-04 15:10:26.106 [ERR] another error error=\"again!\" number=1 with=\"attributes\"";

	assert_eq!(got, want);
}

#[test]
#[should_panic]
#[allow(clippy::diverging_sub_expression)]
fn panic_logging() {
	let mut log = rasant::Logger::new();
	log.add_sink(sink::stdout::default()).set_level(rasant::Level::Info);

	r::info!(log, "this should work");
	r::panic!(log, "and this should panic!");
}
