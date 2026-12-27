use std::io::Write;
use std::sync::Mutex;

use rasant as r;
use rasant::sink::{Sink, SinkResult};
use rasant::{AttributeMetadataField, AttributeMetadataImpl};
use rasant::{Level, LogUpdate};

static SINK_OUTPUT: Mutex<Vec<u8>> = Mutex::new(Vec::new());

struct DummySink {}

impl Sink for DummySink {
	fn name(&self) -> &str {
		"a dumb test sink"
	}

	fn log(&mut self, update: &LogUpdate) -> SinkResult {
		let mut out = SINK_OUTPUT.lock().unwrap();

		write!(out, "level: {:?}, msg: {}, attrs:", update.level(), update.message())?;
		for (key, value, meta) in update.attribute_full_iter() {
			write!(
				out,
				" <{key}{eph} -> {value}>",
				eph = if meta.get(AttributeMetadataField::Ephemeral) { " (ephemeral)" } else { "" },
				value = update.value_as_string(&value)
			)?;
		}
		out.push(b'\n');

		Ok(())
	}

	fn flush(&mut self) -> SinkResult {
		Ok(())
	}
}

#[test]
fn external_sink() {
	let sink = DummySink {};
	let mut log = rasant::Logger::new();
	log.set_level(Level::Info).add_sink(sink);
	r::set!(log, name = "test");

	r::info!(log, "single value", result_a = 1234);
	r::info!(log, "a list", result_b = r::list!([1, 2, 3, 4]));
	r::debug!(log, "i'm not logged at all :(");

	let got = String::from_utf8(SINK_OUTPUT.lock().unwrap().clone()).expect("invalid UTF-8 contents for dummy sink");
	let want = "level: Info, msg: single value, attrs: <name -> \"test\"> <result_a (ephemeral) -> 1234>\n\
	            level: Info, msg: a list, attrs: <name -> \"test\"> <result_b (ephemeral) -> [1, 2, 3, 4]>\n";

	assert_eq!(got, want);
}
