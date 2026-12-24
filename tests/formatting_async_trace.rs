use std::io::{Error, ErrorKind};
use std::thread;
use std::time;

use rasant::sink;
use rasant::{Level, Value};

fn sleep_millis(millis: u64) {
	thread::sleep(time::Duration::from_millis(millis));
}

#[test]
fn async_trace_details() {
	let mem_sink = sink::memory::Memory::new(sink::memory::MemoryConfig {
		mock_time: true,
		mock_details: true,
		..sink::memory::MemoryConfig::default()
	});
	let mem_sink_output = mem_sink.output();

	{
		let mut log = rasant::Logger::new();
		log.set_level(Level::Trace).add_sink(mem_sink);
		log.set_detail_level(Some(Level::Trace)).set_async(true);
		log.info("root test info")
			.warn("root test warn")
			.trace("a random trace")
			.fatal_with("oh no something horrible happened", [("why", Value::from("fire!"))]);

		let mut nlog = log.clone();
		nlog.set("number", 1);
		nlog.info("first test info").warn("first test warn").error(Error::new(ErrorKind::NotFound, "oh no"), "something failed");

		// give a little time for all logs to flush before we drop loggers, which produce traces
		sleep_millis(10);
	}

	// collect result only after all loggers are dropped, as we'll race the output otherwise
	let got = mem_sink_output.as_string();
	let want = "2026-03-04 15:10:15.000 [TRA] added new log sink name=\"default log sink\" failure_policy=\"panic\" total_sinks=1\n\
	    2026-03-04 15:10:16.234 [TRA] detail log level updated new_detail_level=\"trace\" old_detail_level=<none>\n\
		2026-03-04 15:10:17.468 [TRA] enabled async log updates total_async_loggers=1 caller_filename=\"src/some_file.rs\" caller_line=567\n\
		2026-03-04 15:10:18.702 [INF] root test info\n\
		2026-03-04 15:10:19.936 [WRN] root test warn\n\
		2026-03-04 15:10:21.170 [TRA] a random trace caller_filename=\"src/some_file.rs\" caller_line=577\n\
		2026-03-04 15:10:22.404 [FAT] oh no something horrible happened why=\"fire!\"\n\
		2026-03-04 15:10:23.638 [TRA] enabled async log updates total_async_loggers=2 caller_filename=\"src/some_file.rs\" caller_line=587\n\
		2026-03-04 15:10:24.872 [INF] first test info number=1\n\
		2026-03-04 15:10:26.106 [WRN] first test warn number=1\n\
		2026-03-04 15:10:27.340 [ERR] something failed error=\"oh no\" number=1\n\
		2026-03-04 15:10:28.574 [TRA] disabled async log updates number=1 total_async_loggers=1 caller_filename=\"src/some_file.rs\" caller_line=597\n\
		2026-03-04 15:10:29.808 [TRA] disabled async log updates total_async_loggers=0 caller_filename=\"src/some_file.rs\" caller_line=607";

	assert_eq!(got, want);
}
