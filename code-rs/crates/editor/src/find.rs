//! Find and replace.

use code_rs_text::{EditSource, Position, Range, Selection, TextBuffer, TextEdit};
use regex::{Regex, RegexBuilder};

use crate::editor::{Editor, SelectionAfter};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FindOptions {
	pub query: String,
	pub replace: String,
	pub regex: bool,
	pub case_sensitive: bool,
	pub whole_word: bool,
}

/// Upper bound on collected matches. A query like `e` over a large file has
/// hundreds of thousands of hits and nobody can use them; the count stops here
/// and the widget says so.
pub const MAX_MATCHES: usize = 20_000;

#[derive(Clone, Debug, Default)]
pub struct FindState {
	pub options: FindOptions,
	matches: Vec<Range>,
	current: Option<usize>,
	/// Cleared whenever the document or the query changes.
	valid: bool,
	/// `MAX_MATCHES` was reached and the scan stopped early.
	truncated: bool,
	error: Option<String>,
}

impl FindState {
	pub fn invalidate(&mut self) {
		self.valid = false;
	}

	pub fn set_query(&mut self, query: impl Into<String>) {
		let query = query.into();
		if self.options.query != query {
			self.options.query = query;
			self.current = None;
			self.invalidate();
		}
	}

	pub fn set_replace(&mut self, replace: impl Into<String>) {
		self.options.replace = replace.into();
	}

	pub fn toggle_regex(&mut self) {
		self.options.regex = !self.options.regex;
		self.invalidate();
	}

	pub fn toggle_case_sensitive(&mut self) {
		self.options.case_sensitive = !self.options.case_sensitive;
		self.invalidate();
	}

	pub fn toggle_whole_word(&mut self) {
		self.options.whole_word = !self.options.whole_word;
		self.invalidate();
	}

	pub fn is_active(&self) -> bool {
		!self.options.query.is_empty()
	}

	/// Compilation error of the current pattern, if any.
	pub fn error(&self) -> Option<&str> {
		self.error.as_deref()
	}

	pub fn current_index(&self) -> Option<usize> {
		self.current
	}

	pub fn set_current_index(&mut self, index: Option<usize>) {
		self.current = index;
	}

	/// All matches in the document, recomputing them if needed.
	pub fn matches(&mut self, buffer: &TextBuffer) -> &[Range] {
		if !self.valid {
			self.recompute(buffer);
		}
		&self.matches
	}

	pub fn count(&mut self, buffer: &TextBuffer) -> usize {
		self.matches(buffer).len()
	}

	/// Whether the match list stopped at [`MAX_MATCHES`].
	pub fn is_truncated(&self) -> bool {
		self.truncated
	}

	fn recompute(&mut self, buffer: &TextBuffer) {
		self.valid = true;
		self.matches.clear();
		self.truncated = false;
		self.error = None;
		if self.options.query.is_empty() {
			self.current = None;
			return;
		}
		let regex = match build_regex(&self.options) {
			Ok(regex) => regex,
			Err(message) => {
				self.error = Some(message);
				self.current = None;
				return;
			}
		};

		if self.pattern_may_span_lines() {
			self.recompute_across_lines(buffer, &regex);
		} else {
			self.recompute_by_line(buffer, &regex);
		}

		if let Some(current) = self.current {
			if current >= self.matches.len() {
				self.current = None;
			}
		}
	}

	/// Whether the pattern could match text containing a line break.
	///
	/// Almost no real query does, and the answer decides whether the document
	/// has to be flattened into one string or can be scanned line by line. When
	/// in doubt this says yes, so an exotic pattern is slow rather than wrong.
	fn pattern_may_span_lines(&self) -> bool {
		if !self.options.regex {
			return self.options.query.contains('\n');
		}
		// `.` does not match a newline unless `(?s)` is set, but these all can.
		const HINTS: [&str; 9] = [r"\n", r"\r", "(?s", r"\s", r"\D", r"\W", r"\v", "[^", r"\p"];
		HINTS.iter().any(|hint| self.options.query.contains(hint))
	}

	/// The fast path: one sequential pass, positions built from the line index.
	fn recompute_by_line(&mut self, buffer: &TextBuffer, regex: &Regex) {
		let matches = &mut self.matches;
		let truncated = &mut self.truncated;
		let mut line = 0usize;
		buffer.for_each_line_while(0, buffer.line_count(), |text| {
			for found in regex.find_iter(text) {
				if found.start() == found.end() {
					continue;
				}
				let start = text[..found.start()].chars().count();
				let end = start + text[found.start()..found.end()].chars().count();
				matches.push(Range::line_span(line, start, end));
				if matches.len() >= MAX_MATCHES {
					*truncated = true;
					return false;
				}
			}
			line += 1;
			true
		});
	}

	/// The general path, used when a match could contain a line break.
	fn recompute_across_lines(&mut self, buffer: &TextBuffer, regex: &Regex) {
		let text = buffer.text();
		let mut char_offset = 0usize;
		let mut byte_cursor = 0usize;
		for found in regex.find_iter(&text) {
			if found.start() == found.end() {
				continue;
			}
			char_offset += text[byte_cursor..found.start()].chars().count();
			let start = char_offset;
			char_offset += text[found.start()..found.end()].chars().count();
			byte_cursor = found.end();
			self.matches.push(Range::new(
				buffer.position_of(start),
				buffer.position_of(char_offset),
			));
			if self.matches.len() >= MAX_MATCHES {
				self.truncated = true;
				break;
			}
		}
	}
}

fn build_regex(options: &FindOptions) -> Result<Regex, String> {
	let mut pattern = if options.regex {
		options.query.clone()
	} else {
		regex::escape(&options.query)
	};
	if options.whole_word {
		pattern = format!(r"\b(?:{pattern})\b");
	}
	RegexBuilder::new(&pattern)
		.case_insensitive(!options.case_sensitive)
		.multi_line(true)
		.build()
		.map_err(|error| error.to_string())
}

impl Editor {
	/// Moves the primary cursor to the first match at or after the caret.
	pub fn find_next(&mut self) -> bool {
		self.step_match(true)
	}

	pub fn find_previous(&mut self) -> bool {
		self.step_match(false)
	}

	fn step_match(&mut self, forward: bool) -> bool {
		let from = if forward {
			self.primary().range().end
		} else {
			self.primary().range().start
		};
		let matches = self.find.matches(&self.buffer).to_vec();
		if matches.is_empty() {
			return false;
		}

		let index = if forward {
			matches.iter().position(|range| range.start >= from).unwrap_or(0)
		} else {
			matches
				.iter()
				.rposition(|range| range.end <= from)
				.unwrap_or(matches.len() - 1)
		};

		self.find.set_current_index(Some(index));
		self.select(matches[index]);
		self.reveal_caret();
		true
	}

	/// Highlights the match nearest the caret without moving it — used when the
	/// find widget opens.
	pub fn sync_find_highlight(&mut self) {
		let caret = self.caret();
		let matches = self.find.matches(&self.buffer).to_vec();
		let index = matches.iter().position(|range| range.end > caret);
		self.find
			.set_current_index(index.or(if matches.is_empty() { None } else { Some(0) }));
	}

	/// Replaces the current match and advances to the next one.
	pub fn replace_current(&mut self) -> bool {
		let matches = self.find.matches(&self.buffer).to_vec();
		let Some(index) = self.find.current_index().filter(|i| *i < matches.len()) else {
			return self.find_next();
		};
		let replacement = self.expand_replacement(matches[index]);
		let applied = self.apply(
			vec![TextEdit::replace(matches[index], replacement)],
			SelectionAfter::AtEditEnd,
			EditSource::Command,
		);
		if applied {
			self.find.set_current_index(None);
			self.find_next();
		}
		applied
	}

	pub fn replace_all(&mut self) -> usize {
		let matches = self.find.matches(&self.buffer).to_vec();
		if matches.is_empty() {
			return 0;
		}
		let edits: Vec<TextEdit> = matches
			.iter()
			.map(|range| TextEdit::replace(*range, self.expand_replacement(*range)))
			.collect();
		let count = edits.len();
		if self.apply(edits, SelectionAfter::Mapped, EditSource::Command) {
			self.find.set_current_index(None);
			count
		} else {
			0
		}
	}

	/// Expands `$1` style capture references when the query is a regex.
	fn expand_replacement(&self, range: Range) -> String {
		if !self.find.options.regex {
			return self.find.options.replace.clone();
		}
		let Ok(regex) = build_regex(&self.find.options) else {
			return self.find.options.replace.clone();
		};
		let matched = self.buffer.text_in(range);
		let Some(captures) = regex.captures(&matched) else {
			return self.find.options.replace.clone();
		};
		let mut out = String::new();
		captures.expand(&self.find.options.replace, &mut out);
		out
	}

	/// Ctrl+D: select the word under the caret, or add a cursor at the next
	/// occurrence of the current selection.
	pub fn select_next_occurrence(&mut self) -> bool {
		let primary = self.primary();
		if primary.is_empty() {
			let chars = self.buffer.line_chars(primary.active.line);
			let (start, end) = code_rs_text::word::word_at(&chars, primary.active.column);
			if start == end {
				return false;
			}
			self.select(Range::line_span(primary.active.line, start, end));
			return true;
		}

		let needle = self.buffer.text_in(primary.range());
		if needle.is_empty() || needle.contains('\n') {
			return false;
		}
		let existing: Vec<Range> = self.selections().iter().map(|s| s.range()).collect();
		let Some(next) = self.next_occurrence(&needle, primary.range().end, &existing) else {
			return false;
		};
		self.add_selection(Selection::from_range(next));
		self.reveal_caret();
		true
	}

	fn next_occurrence(&self, needle: &str, from: Position, skip: &[Range]) -> Option<Range> {
		let text = self.buffer.text();
		let from_offset = self.buffer.offset_of(from);
		let mut candidates = Vec::new();
		let mut char_offset = 0usize;
		let mut byte_cursor = 0usize;
		while let Some(found) = text[byte_cursor..].find(needle) {
			let absolute = byte_cursor + found;
			char_offset += text[byte_cursor..absolute].chars().count();
			let start = char_offset;
			let end = start + needle.chars().count();
			byte_cursor = absolute + needle.len();
			char_offset = end;
			let range = Range::new(self.buffer.position_of(start), self.buffer.position_of(end));
			if !skip.contains(&range) {
				candidates.push((start, range));
			}
		}
		candidates
			.iter()
			.find(|(start, _)| *start >= from_offset)
			.or_else(|| candidates.first())
			.map(|(_, range)| *range)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn editor() -> Editor {
		Editor::from_text("one two three\ntwo TWO\nthree two")
	}

	#[test]
	fn finds_all_case_insensitive_matches_by_default() {
		let mut editor = editor();
		editor.find.set_query("two");
		assert_eq!(editor.find.count(&editor.buffer), 4);
	}

	#[test]
	fn case_sensitivity_narrows_results() {
		let mut editor = editor();
		editor.find.set_query("two");
		editor.find.toggle_case_sensitive();
		assert_eq!(editor.find.count(&editor.buffer), 3);
	}

	#[test]
	fn whole_word_matching() {
		let mut editor = Editor::from_text("in inside pin in");
		editor.find.set_query("in");
		assert_eq!(editor.find.count(&editor.buffer), 4);
		editor.find.toggle_whole_word();
		assert_eq!(editor.find.count(&editor.buffer), 2);
	}

	#[test]
	fn regex_mode_and_invalid_patterns() {
		let mut editor = Editor::from_text("a1 b22 c333");
		editor.find.toggle_regex();
		editor.find.set_query(r"[a-z]\d+");
		assert_eq!(editor.find.count(&editor.buffer), 3);

		editor.find.set_query("[unclosed");
		assert_eq!(editor.find.count(&editor.buffer), 0);
		assert!(editor.find.error().is_some());
	}

	#[test]
	fn find_next_wraps_around_the_document() {
		let mut editor = editor();
		editor.find.set_query("three");
		editor.set_caret(Position::ZERO);
		assert!(editor.find_next());
		assert_eq!(editor.primary().range().start, Position::new(0, 8));
		assert!(editor.find_next());
		assert_eq!(editor.primary().range().start, Position::new(2, 0));
		// Past the last match it wraps back to the first.
		assert!(editor.find_next());
		assert_eq!(editor.primary().range().start, Position::new(0, 8));
	}

	#[test]
	fn find_previous_walks_backwards() {
		let mut editor = editor();
		editor.find.set_query("three");
		editor.set_caret(Position::new(2, 9));
		assert!(editor.find_previous());
		assert_eq!(editor.primary().range().start, Position::new(2, 0));
		assert!(editor.find_previous());
		assert_eq!(editor.primary().range().start, Position::new(0, 8));
	}

	#[test]
	fn find_on_an_empty_query_does_nothing() {
		let mut editor = editor();
		assert!(!editor.find_next());
		assert!(!editor.find_previous());
	}

	#[test]
	fn replace_all_rewrites_every_match() {
		let mut editor = editor();
		editor.find.set_query("two");
		editor.find.set_replace("2");
		assert_eq!(editor.replace_all(), 4);
		assert_eq!(editor.buffer.text(), "one 2 three\n2 2\nthree 2");
	}

	#[test]
	fn replace_all_is_a_single_undo_step() {
		let mut editor = editor();
		let original = editor.buffer.text();
		editor.find.set_query("two");
		editor.find.set_replace("2");
		editor.replace_all();
		assert!(editor.undo());
		assert_eq!(editor.buffer.text(), original);
	}

	#[test]
	fn replace_current_advances_to_the_next_match() {
		let mut editor = Editor::from_text("aa aa aa");
		editor.find.set_query("aa");
		editor.find.set_replace("b");
		editor.set_caret(Position::ZERO);
		editor.find_next();
		editor.replace_current();
		assert_eq!(editor.buffer.text(), "b aa aa");
		editor.replace_current();
		assert_eq!(editor.buffer.text(), "b b aa");
	}

	#[test]
	fn regex_replacement_expands_captures() {
		let mut editor = Editor::from_text("name: alice\nname: bob");
		editor.find.toggle_regex();
		editor.find.set_query(r"name: (\w+)");
		editor.find.set_replace("user=$1");
		assert_eq!(editor.replace_all(), 2);
		assert_eq!(editor.buffer.text(), "user=alice\nuser=bob");
	}

	#[test]
	fn matches_are_recomputed_after_an_edit() {
		let mut editor = Editor::from_text("cat cat");
		editor.find.set_query("cat");
		assert_eq!(editor.find.count(&editor.buffer), 2);
		editor.apply(
			vec![TextEdit::insert(Position::new(0, 0), "cat ")],
			SelectionAfter::AtEditEnd,
			EditSource::Command,
		);
		assert_eq!(editor.find.count(&editor.buffer), 3);
	}

	#[test]
	fn select_next_occurrence_selects_the_word_then_adds_cursors() {
		let mut editor = Editor::from_text("value = value + value");
		editor.set_caret(Position::new(0, 2));
		assert!(editor.select_next_occurrence());
		assert_eq!(editor.selections().len(), 1);
		assert_eq!(editor.selected_text(), "value");

		assert!(editor.select_next_occurrence());
		assert_eq!(editor.selections().len(), 2);
		assert!(editor.select_next_occurrence());
		assert_eq!(editor.selections().len(), 3);
		// Nothing left to add.
		assert!(!editor.select_next_occurrence());
	}

	#[test]
	fn select_next_occurrence_needs_a_word() {
		let mut editor = Editor::from_text("   ");
		editor.set_caret(Position::new(0, 1));
		assert!(!editor.select_next_occurrence());
	}

	#[test]
	fn multibyte_matches_map_to_char_positions() {
		let mut editor = Editor::from_text("日本 code 日本");
		editor.find.set_query("日本");
		let matches = editor.find.matches(&editor.buffer).to_vec();
		assert_eq!(matches.len(), 2);
		assert_eq!(matches[0], Range::line_span(0, 0, 2));
		assert_eq!(matches[1], Range::line_span(0, 8, 10));
	}
}
