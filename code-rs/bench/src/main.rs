//! Reproducible benchmarks for the operations that decide whether the editor
//! feels fast.
//!
//! Every number here is wall-clock time for work the editor really does on a
//! keystroke or a frame. Run it before and after any change that claims to be
//! an optimisation:
//!
//! ```text
//! cargo run --release -p code-rs-bench
//! cargo run --release -p code-rs-bench -- --json > after.json
//! ```
//!
//! There is no criterion dependency on purpose: the suite has to be cheap
//! enough to run on every CI build.

use std::time::{Duration, Instant};

use code_rs_editor::{Editor, EditorCommand, Motion};
use code_rs_syntax::{language_by_id, LanguageId, TokenCache};
use code_rs_text::{Position, TextBuffer};

/// A frame budget at 60 Hz. Anything a keystroke triggers must fit inside it.
const FRAME_BUDGET: Duration = Duration::from_micros(16_667);

/// How far over the frame budget `--check` tolerates before failing. CI runners
/// are shared and several times slower than a developer machine; this catches a
/// real regression without flaking on a busy builder.
const CI_TOLERANCE: u32 = 6;

/// Deterministic pseudo-random source, so runs are comparable.
struct Rng(u64);

impl Rng {
	fn next(&mut self) -> u64 {
		// xorshift64*
		self.0 ^= self.0 >> 12;
		self.0 ^= self.0 << 25;
		self.0 ^= self.0 >> 27;
		self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
	}

	fn below(&mut self, limit: usize) -> usize {
		(self.next() % limit.max(1) as u64) as usize
	}
}

/// Generates a Rust-looking document of `lines` lines.
fn synthetic_source(lines: usize) -> String {
	let words = [
		"value", "buffer", "state", "handler", "result", "config", "index", "cursor",
	];
	let mut rng = Rng(0x1234_5678_9abc_def0);
	let mut out = String::with_capacity(lines * 48);
	for line in 0..lines {
		match line % 11 {
			0 => out.push_str("/// Documentation for the item below.\n"),
			3 => out.push_str("    // a short trailing note\n"),
			7 => out.push_str(&format!(
				"    let text = \"a string with {} escapes\\n\";\n",
				words[rng.below(words.len())]
			)),
			_ => out.push_str(&format!(
				"    let {}_{} = compute({}, {:#x});\n",
				words[rng.below(words.len())],
				line % 97,
				line,
				line * 31
			)),
		}
	}
	out
}

struct Report {
	name: &'static str,
	unit: &'static str,
	iterations: u64,
	elapsed: Duration,
	/// Set when the operation is on the keystroke path and must fit a frame.
	interactive: bool,
}

impl Report {
	fn per_op(&self) -> Duration {
		self.elapsed / self.iterations.max(1) as u32
	}

	fn print(&self) {
		let per = self.per_op();
		let per_text = if per < Duration::from_micros(1) {
			format!("{:>9.0} ns", per.as_nanos())
		} else if per < Duration::from_millis(1) {
			format!("{:>9.1} µs", per.as_nanos() as f64 / 1_000.0)
		} else {
			format!("{:>9.2} ms", per.as_secs_f64() * 1_000.0)
		};
		let verdict = if !self.interactive {
			String::new()
		} else if per <= FRAME_BUDGET {
			format!(
				"  ✓ {:.0}× frame budget headroom",
				FRAME_BUDGET.as_secs_f64() / per.as_secs_f64().max(1e-12)
			)
		} else {
			format!(
				"  ✗ {:.1}× OVER frame budget",
				per.as_secs_f64() / FRAME_BUDGET.as_secs_f64()
			)
		};
		println!("  {:<34} {} / {:<14}{}", self.name, per_text, self.unit, verdict);
	}

	fn json(&self) -> String {
		format!(
			"{{\"name\":\"{}\",\"unit\":\"{}\",\"iterations\":{},\"nanos_per_op\":{}}}",
			self.name,
			self.unit,
			self.iterations,
			self.per_op().as_nanos()
		)
	}
}

/// Times `body`, reporting the best of three runs to damp scheduler noise.
///
/// `setup` runs outside the timed region on every repeat. Getting this wrong is
/// how a benchmark ends up measuring its own fixtures: an earlier version of
/// this file timed the buffer construction along with the operation and made a
/// 20 µs keystroke look like a 40 ms one.
fn bench<T>(
	name: &'static str,
	unit: &'static str,
	interactive: bool,
	mut setup: impl FnMut() -> T,
	mut body: impl FnMut(&mut T) -> u64,
) -> Report {
	let mut best = Duration::MAX;
	let mut iterations = 1;
	for _ in 0..3 {
		let mut state = setup();
		let start = Instant::now();
		iterations = body(&mut state);
		let elapsed = start.elapsed();
		best = best.min(elapsed);
	}
	Report {
		name,
		unit,
		iterations,
		elapsed: best,
		interactive,
	}
}

/// A benchmark whose operation needs no per-run fixture.
fn bench_plain(
	name: &'static str,
	unit: &'static str,
	interactive: bool,
	mut body: impl FnMut() -> u64,
) -> Report {
	bench(name, unit, interactive, || (), move |()| body())
}

fn rust_language() -> LanguageId {
	language_by_id("rust").expect("the rust language is built in")
}

fn main() {
	let json = std::env::args().any(|arg| arg == "--json");
	let big_lines = 200_000usize;
	let source = synthetic_source(big_lines);
	let bytes = source.len();

	if !json {
		println!(
			"\nCode-OSS Rust — performance suite\n\
			 document: {} lines / {:.1} MB   frame budget: 16.67 ms\n",
			big_lines,
			bytes as f64 / 1_048_576.0
		);
		println!("── document ──────────────────────────────────────────────────────────────");
	}

	let mut reports = Vec::new();

	// Loading a file: decode, normalise, build the rope.
	reports.push(bench_plain(
		"open (decode + rope build)",
		"document",
		false,
		|| {
			let decoded = TextBuffer::from_bytes(source.as_bytes());
			std::hint::black_box(decoded.buffer.len_chars());
			1
		},
	));

	let buffer = TextBuffer::from_str(&source);

	// Random line access — the renderer does this once per visible row.
	reports.push(bench_plain("line_text (random access)", "line", false, || {
		let mut rng = Rng(7);
		let count = 100_000;
		for _ in 0..count {
			std::hint::black_box(buffer.line_text(rng.below(big_lines)));
		}
		count
	}));

	reports.push(bench_plain("line_chars (random access)", "line", false, || {
		let mut rng = Rng(7);
		let count = 100_000;
		for _ in 0..count {
			std::hint::black_box(buffer.line_chars(rng.below(big_lines)));
		}
		count
	}));

	// Position/offset conversion, used by every edit.
	reports.push(bench_plain(
		"offset_of + position_of",
		"round trip",
		false,
		|| {
			let mut rng = Rng(11);
			let count = 200_000;
			for _ in 0..count {
				let line = rng.below(big_lines);
				let offset = buffer.offset_of(Position::new(line, 3));
				std::hint::black_box(buffer.position_of(offset));
			}
			count
		},
	));

	if !json {
		println!("\n── syntax ────────────────────────────────────────────────────────────────");
	}

	// Tokenising one screenful deep inside the document — the cold-scroll case.
	reports.push(bench(
		"tokenize viewport (cold jump)",
		"frame",
		true,
		|| TokenCache::new(rust_language()),
		|cache| {
			let first = big_lines / 2;
			std::hint::black_box(cache.tokens_for_lines(&buffer, first, first + 49));
			1
		},
	));

	// The same after the cache is warm, which is what scrolling really costs.
	reports.push(bench(
		"tokenize viewport (warm scroll)",
		"frame",
		true,
		|| {
			let mut cache = TokenCache::new(rust_language());
			let first = big_lines / 2;
			cache.tokens_for_lines(&buffer, first, first + 49);
			cache
		},
		|cache| {
			let first = big_lines / 2;
			let count = 200;
			for step in 0..count {
				let line = first + step as usize;
				std::hint::black_box(cache.tokens_for_lines(&buffer, line, line + 49));
			}
			count
		},
	));

	reports.push(bench(
		"tokenize whole document",
		"document",
		false,
		|| TokenCache::new(rust_language()),
		|cache| {
			std::hint::black_box(cache.tokens_for_lines(&buffer, 0, big_lines - 1));
			1
		},
	));

	reports.push(bench(
		"bracket match",
		"lookup",
		true,
		|| {
			let mut cache = TokenCache::new(rust_language());
			cache.tokens_for_lines(&buffer, 0, big_lines / 2);
			cache
		},
		|cache| {
			let count = 200;
			for step in 0..count {
				let line = (big_lines / 2) + step as usize;
				std::hint::black_box(cache.matching_bracket(&buffer, Position::new(line, 20)));
			}
			count
		},
	));

	if !json {
		println!("\n── editing ───────────────────────────────────────────────────────────────");
	}

	// A typing run in the middle of a large document.
	reports.push(bench(
		"type character",
		"keystroke",
		true,
		|| {
			let mut editor = Editor::new(TextBuffer::from_str(&source), rust_language());
			editor.view.resize(50, 120);
			editor.set_caret(Position::new(big_lines / 2, 8));
			editor
		},
		|editor| {
			let count = 2_000;
			for _ in 0..count {
				editor.execute(EditorCommand::InsertText("x".into()));
			}
			count
		},
	));

	// The same with a hundred cursors, which multiplies the edit work.
	reports.push(bench(
		"type character (100 cursors)",
		"keystroke",
		true,
		|| {
			let mut editor = Editor::new(TextBuffer::from_str(&source), rust_language());
			editor.view.resize(50, 120);
			let cursors: Vec<_> = (0..100)
				.map(|index| code_rs_text::Selection::caret(Position::new(big_lines / 2 + index * 3, 8)))
				.collect();
			editor.set_selections(cursors);
			editor
		},
		|editor| {
			let count = 500;
			for _ in 0..count {
				editor.execute(EditorCommand::InsertText("x".into()));
			}
			count
		},
	));

	reports.push(bench(
		"cursor down",
		"keystroke",
		true,
		|| {
			let mut editor = Editor::new(TextBuffer::from_str(&source), rust_language());
			editor.view.resize(50, 120);
			editor.set_caret(Position::new(0, 4));
			editor
		},
		|editor| {
			let count = 20_000;
			for _ in 0..count {
				editor.execute(EditorCommand::Move {
					motion: Motion::Down,
					extend: false,
				});
			}
			count
		},
	));

	reports.push(bench(
		"undo a 2000-character typing run",
		"undo",
		true,
		|| {
			let mut editor = Editor::new(TextBuffer::from_str(&source), rust_language());
			editor.view.resize(50, 120);
			editor.set_caret(Position::new(big_lines / 2, 8));
			for _ in 0..2_000 {
				editor.execute(EditorCommand::InsertText("x".into()));
			}
			editor
		},
		|editor| {
			let mut count = 0;
			while editor.undo() {
				count += 1;
			}
			count.max(1)
		},
	));

	reports.push(bench(
		"select all + replace",
		"operation",
		false,
		|| Editor::new(TextBuffer::from_str(&source), rust_language()),
		|editor| {
			editor.select_all();
			editor.execute(EditorCommand::InsertText("replaced".into()));
			1
		},
	));

	if !json {
		println!("\n── search ────────────────────────────────────────────────────────────────");
	}

	reports.push(bench(
		"find all (literal)",
		"document",
		false,
		|| Editor::new(TextBuffer::from_str(&source), rust_language()),
		|editor| {
			editor.find.set_query("compute");
			std::hint::black_box(editor.find.count(&editor.buffer));
			1
		},
	));

	reports.push(bench(
		"find all (regex)",
		"document",
		false,
		|| Editor::new(TextBuffer::from_str(&source), rust_language()),
		|editor| {
			editor.find.toggle_regex();
			editor.find.set_query(r"let \w+_\d+");
			std::hint::black_box(editor.find.count(&editor.buffer));
			1
		},
	));

	reports.push(bench(
		"find next (warm)",
		"keystroke",
		true,
		|| {
			let mut editor = Editor::new(TextBuffer::from_str(&source), rust_language());
			editor.view.resize(50, 120);
			editor.find.set_query("compute");
			editor.find.count(&editor.buffer);
			editor
		},
		|editor| {
			let count = 500;
			for _ in 0..count {
				editor.find_next();
			}
			count
		},
	));

	if !json {
		println!("\n── memory ────────────────────────────────────────────────────────────────");
		let overhead = buffer.len_bytes() as f64 / bytes as f64;
		println!(
			"  {:<34} {:>9.2}× source bytes held in the rope",
			"buffer footprint", overhead
		);
		println!();
	}

	if json {
		let body: Vec<String> = reports.iter().map(Report::json).collect();
		println!("[{}]", body.join(","));
	} else {
		for report in &reports {
			report.print();
		}
		let over: Vec<&Report> = reports
			.iter()
			.filter(|report| report.interactive && report.per_op() > FRAME_BUDGET)
			.collect();
		println!();
		if over.is_empty() {
			println!("  All interactive operations fit inside a 60 Hz frame.");
		} else {
			println!("  {} interactive operation(s) miss the frame budget:", over.len());
			for report in over {
				println!("    - {}", report.name);
			}
		}

		// `--check` is for CI, where the machine is shared and timings are noisy.
		// The tolerance is deliberately loose: it exists to catch a regression
		// that costs an order of magnitude, not to police a slow runner.
		if std::env::args().any(|arg| arg == "--check") {
			let ceiling = FRAME_BUDGET * CI_TOLERANCE;
			let failures: Vec<&Report> = reports
				.iter()
				.filter(|report| report.interactive && report.per_op() > ceiling)
				.collect();
			if failures.is_empty() {
				println!(
					"\n  Regression check passed (ceiling {} ms per interactive operation).",
					ceiling.as_millis()
				);
			} else {
				println!("\n  REGRESSION: over {} ms per operation:", ceiling.as_millis());
				for report in &failures {
					println!("    - {} at {:?}", report.name, report.per_op());
				}
				std::process::exit(1);
			}
		}
		println!();
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_generator_produces_plausible_source() {
		let text = synthetic_source(100);
		assert_eq!(text.lines().count(), 100);
		assert!(text.contains("let "));
		assert!(text.contains("///"));
	}

	#[test]
	fn the_generator_is_deterministic() {
		assert_eq!(synthetic_source(50), synthetic_source(50));
	}

	#[test]
	fn the_rng_is_deterministic_and_bounded() {
		let mut a = Rng(1);
		let mut b = Rng(1);
		for _ in 0..100 {
			let value = a.below(10);
			assert_eq!(value, b.below(10));
			assert!(value < 10);
		}
		// A zero limit must not divide by zero.
		assert_eq!(Rng(1).below(0), 0);
	}

	#[test]
	fn a_report_formats_and_serialises() {
		let report = Report {
			name: "example",
			unit: "op",
			iterations: 10,
			elapsed: Duration::from_millis(10),
			interactive: true,
		};
		assert_eq!(report.per_op(), Duration::from_millis(1));
		assert!(report.json().contains("\"nanos_per_op\":1000000"));
	}

	#[test]
	fn bench_runs_the_body_and_keeps_the_iteration_count() {
		let mut runs = 0;
		let report = bench_plain("t", "op", false, || {
			runs += 1;
			42
		});
		assert_eq!(report.iterations, 42);
		assert_eq!(runs, 3, "best-of-three");
	}

	#[test]
	fn setup_runs_once_per_repeat_and_is_not_timed() {
		let mut setups = 0;
		let mut bodies = 0;
		let report = bench(
			"t",
			"op",
			false,
			|| {
				setups += 1;
				std::thread::sleep(Duration::from_millis(20));
				7u32
			},
			|state| {
				bodies += 1;
				assert_eq!(*state, 7);
				1
			},
		);
		assert_eq!(setups, 3);
		assert_eq!(bodies, 3);
		// The 20 ms of setup must not appear in the measurement.
		assert!(
			report.elapsed < Duration::from_millis(10),
			"setup leaked into the timed region: {:?}",
			report.elapsed
		);
	}
}
