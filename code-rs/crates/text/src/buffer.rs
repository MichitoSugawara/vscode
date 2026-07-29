//! The document model.

use std::borrow::Cow;

use ropey::Rope;

use crate::edit::TextEdit;
use crate::position::{Position, Range};

pub const UTF8_BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndOfLine {
	Lf,
	Crlf,
}

impl EndOfLine {
	pub fn as_str(self) -> &'static str {
		match self {
			EndOfLine::Lf => "\n",
			EndOfLine::Crlf => "\r\n",
		}
	}

	pub fn label(self) -> &'static str {
		match self {
			EndOfLine::Lf => "LF",
			EndOfLine::Crlf => "CRLF",
		}
	}

	/// What a brand new file gets on this platform.
	pub fn platform_default() -> Self {
		if cfg!(windows) {
			EndOfLine::Crlf
		} else {
			EndOfLine::Lf
		}
	}

	/// Detects the sequence used by `text`, based on the first line break found
	/// (the same heuristic VS Code applies when opening a file).
	pub fn detect(text: &str) -> Option<Self> {
		let bytes = text.as_bytes();
		for (i, b) in bytes.iter().enumerate() {
			if *b == b'\n' {
				return Some(if i > 0 && bytes[i - 1] == b'\r' {
					EndOfLine::Crlf
				} else {
					EndOfLine::Lf
				});
			}
		}
		None
	}
}

impl Default for EndOfLine {
	fn default() -> Self {
		EndOfLine::platform_default()
	}
}

/// A set of byte values, tested in constant time.
///
/// Used for the tokenizer's "can this line change my state?" pre-check, where a
/// linear scan over a handful of needles would cost more than the check saves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ByteSet([u64; 4]);

impl ByteSet {
	pub const EMPTY: ByteSet = ByteSet([0; 4]);

	pub const fn from_bytes(bytes: &[u8]) -> Self {
		let mut bits = [0u64; 4];
		let mut index = 0;
		while index < bytes.len() {
			let byte = bytes[index];
			bits[(byte >> 6) as usize] |= 1u64 << (byte & 63);
			index += 1;
		}
		ByteSet(bits)
	}

	/// Adds the first byte of `text`, which is what decides whether a delimiter
	/// could start on a line.
	pub const fn with_first_byte_of(mut self, text: &str) -> Self {
		let bytes = text.as_bytes();
		if !bytes.is_empty() {
			let byte = bytes[0];
			self.0[(byte >> 6) as usize] |= 1u64 << (byte & 63);
		}
		self
	}

	#[inline]
	pub const fn contains(&self, byte: u8) -> bool {
		self.0[(byte >> 6) as usize] & (1u64 << (byte & 63)) != 0
	}

	pub const fn is_empty(&self) -> bool {
		self.0[0] == 0 && self.0[1] == 0 && self.0[2] == 0 && self.0[3] == 0
	}
}

/// Result of decoding raw file bytes.
#[derive(Clone, Debug)]
pub struct DecodedText {
	pub buffer: TextBuffer,
	/// True when the bytes were not valid UTF-8 and replacement characters were
	/// substituted. Callers should refuse to save such a buffer silently.
	pub had_invalid_utf8: bool,
}

/// A text document: a rope plus the metadata needed to write it back verbatim.
#[derive(Clone, Debug)]
pub struct TextBuffer {
	rope: Rope,
	eol: EndOfLine,
	bom: bool,
	version: u64,
}

impl Default for TextBuffer {
	fn default() -> Self {
		Self::new()
	}
}

impl TextBuffer {
	pub fn new() -> Self {
		Self {
			rope: Rope::new(),
			eol: EndOfLine::platform_default(),
			bom: false,
			version: 0,
		}
	}

	/// Creates a buffer from a string, normalising CRLF to LF and remembering
	/// which sequence was used.
	///
	/// Deliberately not `FromStr`: this conversion cannot fail, so a `Result`
	/// would be noise at every call site.
	#[allow(clippy::should_implement_trait)]
	pub fn from_str(text: &str) -> Self {
		let eol = EndOfLine::detect(text).unwrap_or_default();
		// Only pay for a copy when there is something to rewrite. Building the
		// rope straight from the borrowed text keeps peak memory at one copy of
		// the file instead of two, which matters on a 50 MB document.
		let rope = if text.contains('\r') {
			Rope::from_str(&text.replace("\r\n", "\n").replace('\r', "\n"))
		} else {
			Rope::from_str(text)
		};
		Self {
			rope,
			eol,
			bom: false,
			version: 0,
		}
	}

	/// Decodes raw file bytes: strips a UTF-8 BOM and normalises line endings.
	pub fn from_bytes(bytes: &[u8]) -> DecodedText {
		let (body, bom) = if bytes.starts_with(&UTF8_BOM) {
			(&bytes[UTF8_BOM.len()..], true)
		} else {
			(bytes, false)
		};
		// Valid UTF-8 — the overwhelmingly common case — is borrowed straight
		// from the caller's bytes; only malformed input needs a repaired copy.
		let (text, had_invalid_utf8): (Cow<'_, str>, bool) = match std::str::from_utf8(body) {
			Ok(text) => (Cow::Borrowed(text), false),
			Err(_) => (String::from_utf8_lossy(body), true),
		};
		let mut buffer = TextBuffer::from_str(&text);
		buffer.bom = bom;
		DecodedText {
			buffer,
			had_invalid_utf8,
		}
	}

	/// Serialises the buffer using its original BOM and end-of-line sequence.
	pub fn to_bytes(&self) -> Vec<u8> {
		let mut out = Vec::with_capacity(self.rope.len_bytes() + 8);
		if self.bom {
			out.extend_from_slice(&UTF8_BOM);
		}
		match self.eol {
			EndOfLine::Lf => {
				for chunk in self.rope.chunks() {
					out.extend_from_slice(chunk.as_bytes());
				}
			}
			EndOfLine::Crlf => {
				for chunk in self.rope.chunks() {
					for ch in chunk.bytes() {
						if ch == b'\n' {
							out.push(b'\r');
						}
						out.push(ch);
					}
				}
			}
		}
		out
	}

	/// The document contents with `\n` separators.
	pub fn text(&self) -> String {
		self.rope.to_string()
	}

	pub fn rope(&self) -> &Rope {
		&self.rope
	}

	pub fn eol(&self) -> EndOfLine {
		self.eol
	}

	pub fn set_eol(&mut self, eol: EndOfLine) {
		if self.eol != eol {
			self.eol = eol;
			self.version += 1;
		}
	}

	pub fn has_bom(&self) -> bool {
		self.bom
	}

	pub fn set_bom(&mut self, bom: bool) {
		if self.bom != bom {
			self.bom = bom;
			self.version += 1;
		}
	}

	/// Monotonic counter bumped on every mutation; used for cache invalidation.
	pub fn version(&self) -> u64 {
		self.version
	}

	pub fn len_chars(&self) -> usize {
		self.rope.len_chars()
	}

	pub fn len_bytes(&self) -> usize {
		self.rope.len_bytes()
	}

	pub fn is_empty(&self) -> bool {
		self.rope.len_chars() == 0
	}

	/// Number of lines. A trailing newline produces a final empty line, exactly
	/// like the TypeScript model.
	pub fn line_count(&self) -> usize {
		self.rope.len_lines()
	}

	pub fn last_line(&self) -> usize {
		self.line_count().saturating_sub(1)
	}

	/// Length of a line in `char`s, excluding its terminator.
	pub fn line_len(&self, line: usize) -> usize {
		if line >= self.line_count() {
			return 0;
		}
		let slice = self.rope.line(line);
		let len = slice.len_chars();
		if len > 0 && slice.char(len - 1) == '\n' {
			len - 1
		} else {
			len
		}
	}

	/// Contents of a line without its terminator.
	pub fn line_text(&self, line: usize) -> String {
		if line >= self.line_count() {
			return String::new();
		}
		let start = self.rope.line_to_char(line);
		let end = start + self.line_len(line);
		self.rope.slice(start..end).to_string()
	}

	pub fn line_chars(&self, line: usize) -> Vec<char> {
		self.line_text(line).chars().collect()
	}

	/// Runs `body` on a line's text, borrowing it from the rope where possible.
	///
	/// Lines almost always sit inside a single rope chunk, so this hands out a
	/// borrowed `&str` and allocates nothing; only a line straddling a chunk
	/// boundary falls back to a copy.
	pub fn with_line<R>(&self, line: usize, body: impl FnOnce(&str) -> R) -> R {
		if line >= self.line_count() {
			return body("");
		}
		let start = self.rope.line_to_char(line);
		let end = start + self.line_len(line);
		let slice = self.rope.slice(start..end);
		match slice.as_str() {
			Some(text) => body(text),
			None => body(&slice.to_string()),
		}
	}

	/// Visits `count` lines starting at `from`, in order, without a tree descent
	/// per line.
	///
	/// Random-accessing `line(i)` costs a walk down the rope every time, which
	/// dominates any sequential pass over a large document. Walking with the
	/// rope's own iterator turns that back into a linear scan.
	pub fn for_each_line(&self, from: usize, count: usize, mut body: impl FnMut(&str)) {
		self.for_each_line_while(from, count, |text| {
			body(text);
			true
		});
	}

	/// Visits lines including their terminator, skipping the work of trimming it.
	///
	/// Only for scanners that do not care about the trailing newline — the
	/// tokenizer's state pass, for instance. Trimming means measuring the slice
	/// and re-slicing it for every line, which is pure overhead there.
	pub fn for_each_line_with_terminator(&self, from: usize, count: usize, mut body: impl FnMut(&str)) {
		if from >= self.line_count() || count == 0 {
			return;
		}
		for slice in self.rope.lines_at(from).take(count) {
			match slice.as_str() {
				Some(text) => body(text),
				None => body(&slice.to_string()),
			}
		}
	}

	/// Like [`TextBuffer::for_each_line`], but stops as soon as `body` returns
	/// `false` — for scans that can finish before the end of the document.
	pub fn for_each_line_while(&self, from: usize, count: usize, mut body: impl FnMut(&str) -> bool) {
		if from >= self.line_count() || count == 0 {
			return;
		}
		for slice in self.rope.lines_at(from).take(count) {
			let len = slice.len_chars();
			let trimmed = if len > 0 && slice.char(len - 1) == '\n' {
				slice.slice(..len - 1)
			} else {
				slice
			};
			let keep_going = match trimmed.as_str() {
				Some(text) => body(text),
				None => body(&trimmed.to_string()),
			};
			if !keep_going {
				return;
			}
		}
	}

	/// Whether a line contains any of `needles`, without copying the line.
	///
	/// This is the cheap pre-check that lets the tokenizer skip lines which
	/// cannot possibly change its state — the overwhelming majority of them.
	pub fn line_has_any(&self, line: usize, needles: &ByteSet) -> bool {
		if line >= self.line_count() {
			return false;
		}
		self.rope
			.line(line)
			.chunks()
			.any(|chunk| chunk.bytes().any(|byte| needles.contains(byte)))
	}

	/// Converts a position into a character offset, clamping out-of-range input.
	pub fn offset_of(&self, pos: Position) -> usize {
		let pos = self.clamp(pos);
		self.rope.line_to_char(pos.line) + pos.column
	}

	pub fn position_of(&self, offset: usize) -> Position {
		let offset = offset.min(self.rope.len_chars());
		let line = self.rope.char_to_line(offset);
		Position::new(line, offset - self.rope.line_to_char(line))
	}

	/// Moves a position inside the document bounds.
	pub fn clamp(&self, pos: Position) -> Position {
		let line = pos.line.min(self.last_line());
		Position::new(line, pos.column.min(self.line_len(line)))
	}

	pub fn clamp_range(&self, range: Range) -> Range {
		Range::new(self.clamp(range.start), self.clamp(range.end))
	}

	pub fn char_at(&self, pos: Position) -> Option<char> {
		let offset = self.offset_of(pos);
		if offset < self.rope.len_chars() {
			Some(self.rope.char(offset))
		} else {
			None
		}
	}

	pub fn text_in(&self, range: Range) -> String {
		let range = self.clamp_range(range);
		let start = self.offset_of(range.start);
		let end = self.offset_of(range.end);
		self.rope.slice(start..end).to_string()
	}

	pub fn full_range(&self) -> Range {
		let last = self.last_line();
		Range::new(Position::ZERO, Position::new(last, self.line_len(last)))
	}

	/// Applies a single edit and returns the edit that undoes it.
	pub fn replace(&mut self, range: Range, new_text: &str) -> TextEdit {
		let range = self.clamp_range(range);
		let start = self.offset_of(range.start);
		let end = self.offset_of(range.end);
		let removed = self.rope.slice(start..end).to_string();

		if end > start {
			self.rope.remove(start..end);
		}
		if !new_text.is_empty() {
			self.rope.insert(start, new_text);
		}
		self.version += 1;

		let inserted_end = TextEdit::replace(range, new_text).end_position();
		TextEdit::replace(Range::new(range.start, inserted_end), removed)
	}

	/// Applies a set of edits as one atomic change and returns the edits that
	/// undo it.
	///
	/// Overlapping edits are dropped, keeping the earlier one. The text is
	/// rewritten from the end of the document backwards so earlier positions
	/// stay valid, but the inverse edits are expressed in *final* coordinates —
	/// feeding them straight back into `apply_edits` restores the previous
	/// contents exactly, including when several edits share a line.
	pub fn apply_edits(&mut self, edits: &[TextEdit]) -> Vec<TextEdit> {
		let mut ordered: Vec<TextEdit> = edits
			.iter()
			.map(|edit| TextEdit::replace(self.clamp_range(edit.range), edit.new_text.clone()))
			.collect();
		ordered.sort_by(|a, b| {
			a.range
				.start
				.cmp(&b.range.start)
				.then(a.range.end.cmp(&b.range.end))
		});
		ordered.dedup_by(|later, earlier| later.range.start < earlier.range.end);
		if ordered.is_empty() {
			return Vec::new();
		}

		// Snapshot everything in the coordinates of the current document …
		let spans: Vec<(usize, usize, usize)> = ordered
			.iter()
			.map(|edit| {
				(
					self.offset_of(edit.range.start),
					self.offset_of(edit.range.end),
					edit.new_text.chars().count(),
				)
			})
			.collect();
		let removed: Vec<String> = ordered.iter().map(|edit| self.text_in(edit.range)).collect();

		// … rewrite back to front so untouched offsets stay valid …
		for (index, edit) in ordered.iter().enumerate().rev() {
			let (start, end, _) = spans[index];
			if end > start {
				self.rope.remove(start..end);
			}
			if !edit.new_text.is_empty() {
				self.rope.insert(start, &edit.new_text);
			}
		}
		self.version += 1;

		// … then describe the inverse in the coordinates of the new document.
		let mut delta: isize = 0;
		let mut inverse = Vec::with_capacity(ordered.len());
		for (index, (start, end, new_len)) in spans.iter().enumerate() {
			let new_start = (*start as isize + delta).max(0) as usize;
			let new_end = new_start + new_len;
			delta += *new_len as isize - (*end - *start) as isize;
			inverse.push(TextEdit::replace(
				Range::new(self.position_of(new_start), self.position_of(new_end)),
				removed[index].clone(),
			));
		}
		inverse
	}

	/// Position immediately before `pos`, crossing line boundaries.
	pub fn position_before(&self, pos: Position) -> Position {
		let pos = self.clamp(pos);
		if pos.column > 0 {
			Position::new(pos.line, pos.column - 1)
		} else if pos.line > 0 {
			Position::new(pos.line - 1, self.line_len(pos.line - 1))
		} else {
			Position::ZERO
		}
	}

	/// Position immediately after `pos`, crossing line boundaries.
	pub fn position_after(&self, pos: Position) -> Position {
		let pos = self.clamp(pos);
		if pos.column < self.line_len(pos.line) {
			Position::new(pos.line, pos.column + 1)
		} else if pos.line + 1 < self.line_count() {
			Position::new(pos.line + 1, 0)
		} else {
			pos
		}
	}

	/// The full range of a line including its trailing newline, used by line
	/// delete / move operations.
	pub fn line_range_with_terminator(&self, line: usize) -> Range {
		let last = self.last_line();
		if line >= last {
			// Last line: swallow the preceding newline instead so deleting it
			// does not leave a dangling blank line.
			if line == 0 {
				return Range::new(Position::ZERO, Position::new(0, self.line_len(0)));
			}
			return Range::new(
				Position::new(line - 1, self.line_len(line - 1)),
				Position::new(line, self.line_len(line)),
			);
		}
		Range::new(Position::new(line, 0), Position::new(line + 1, 0))
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn byte_sets_answer_membership() {
		let set = ByteSet::from_bytes(b"/*");
		assert!(set.contains(b'/'));
		assert!(set.contains(b'*'));
		assert!(!set.contains(b'x'));
		assert!(!ByteSet::EMPTY.contains(b'/'));
		assert!(ByteSet::EMPTY.is_empty());
		assert!(!set.is_empty());
	}

	#[test]
	fn byte_sets_take_the_first_byte_of_a_delimiter() {
		let set = ByteSet::EMPTY
			.with_first_byte_of("\"\"\"")
			.with_first_byte_of("`");
		assert!(set.contains(b'"'));
		assert!(set.contains(b'`'));
		assert!(!set.contains(b'\''));
		// An empty delimiter adds nothing.
		assert!(ByteSet::EMPTY.with_first_byte_of("").is_empty());
	}

	#[test]
	fn with_line_matches_line_text() {
		let buffer = TextBuffer::from_str("first\nsecond 日本語\n\nlast");
		for line in 0..buffer.line_count() {
			assert_eq!(
				buffer.with_line(line, |text| text.to_owned()),
				buffer.line_text(line)
			);
		}
		assert_eq!(buffer.with_line(99, |text| text.to_owned()), "");
	}

	#[test]
	fn with_line_handles_lines_larger_than_a_rope_chunk() {
		// Well past ropey's chunk size, so the slice cannot be contiguous and the
		// copying fallback is exercised.
		let long = "x".repeat(100_000);
		let buffer = TextBuffer::from_str(&format!("a\n{long}\nb"));
		assert_eq!(buffer.with_line(1, |text| text.len()), long.len());
		assert_eq!(buffer.with_line(1, |text| text.to_owned()), long);
	}

	#[test]
	fn line_membership_avoids_copying_the_line() {
		let buffer = TextBuffer::from_str("plain line\nhas /* a comment\nlast");
		let set = ByteSet::from_bytes(b"/*");
		assert!(!buffer.line_has_any(0, &set));
		assert!(buffer.line_has_any(1, &set));
		assert!(!buffer.line_has_any(2, &set));
		// Out of range is simply "no".
		assert!(!buffer.line_has_any(99, &set));
	}

	#[test]
	fn line_membership_sees_multibyte_content() {
		let buffer = TextBuffer::from_str("日本語 `code`\nplain 日本語");
		let set = ByteSet::from_bytes(b"`");
		assert!(buffer.line_has_any(0, &set));
		assert!(!buffer.line_has_any(1, &set));
	}

	#[test]
	fn detects_and_preserves_crlf() {
		let decoded = TextBuffer::from_bytes(b"one\r\ntwo\r\n");
		let buffer = decoded.buffer;
		assert!(!decoded.had_invalid_utf8);
		assert_eq!(buffer.eol(), EndOfLine::Crlf);
		assert_eq!(buffer.line_count(), 3);
		assert_eq!(buffer.line_text(1), "two");
		assert_eq!(buffer.text(), "one\ntwo\n");
		assert_eq!(buffer.to_bytes(), b"one\r\ntwo\r\n");
	}

	#[test]
	fn preserves_bom() {
		let mut raw = super::UTF8_BOM.to_vec();
		raw.extend_from_slice("héllo\n".as_bytes());
		let buffer = TextBuffer::from_bytes(&raw).buffer;
		assert!(buffer.has_bom());
		assert_eq!(buffer.line_text(0), "héllo");
		assert_eq!(buffer.to_bytes(), raw);
	}

	#[test]
	fn invalid_utf8_is_flagged() {
		let decoded = TextBuffer::from_bytes(&[0x66, 0x6f, 0xff, 0x6f]);
		assert!(decoded.had_invalid_utf8);
		assert_eq!(decoded.buffer.line_count(), 1);
	}

	#[test]
	fn lone_cr_is_normalized() {
		let buffer = TextBuffer::from_str("a\rb");
		assert_eq!(buffer.line_count(), 2);
		assert_eq!(buffer.line_text(1), "b");
	}

	#[test]
	fn columns_count_chars_not_bytes() {
		let buffer = TextBuffer::from_str("héllo wörld");
		assert_eq!(buffer.line_len(0), 11);
		assert_eq!(buffer.offset_of(Position::new(0, 5)), 5);
		assert_eq!(buffer.char_at(Position::new(0, 1)), Some('é'));
	}

	#[test]
	fn multibyte_edits_keep_columns_consistent() {
		let mut buffer = TextBuffer::from_str("日本語テキスト");
		buffer.replace(Range::line_span(0, 2, 3), "");
		assert_eq!(buffer.line_text(0), "日本テキスト");
		assert_eq!(buffer.line_len(0), 6);
	}

	#[test]
	fn replace_returns_inverse_edit() {
		let mut buffer = TextBuffer::from_str("hello world");
		let inverse = buffer.replace(Range::line_span(0, 6, 11), "there");
		assert_eq!(buffer.text(), "hello there");
		buffer.replace(inverse.range, &inverse.new_text);
		assert_eq!(buffer.text(), "hello world");
	}

	#[test]
	fn apply_edits_is_atomic_and_reversible() {
		let mut buffer = TextBuffer::from_str("aaa\nbbb\nccc");
		let edits = vec![
			TextEdit::replace(Range::line_span(0, 0, 3), "111"),
			TextEdit::replace(Range::line_span(2, 0, 3), "333"),
		];
		let inverse = buffer.apply_edits(&edits);
		assert_eq!(buffer.text(), "111\nbbb\n333");
		buffer.apply_edits(&inverse);
		assert_eq!(buffer.text(), "aaa\nbbb\nccc");
	}

	#[test]
	fn several_edits_on_one_line_reverse_exactly() {
		// Regression: inverse edits must be expressed in the coordinates of the
		// document *after* the whole batch, not the intermediate states.
		let original = "one two three\ntwo TWO\nthree two";
		let mut buffer = TextBuffer::from_str(original);
		let edits = vec![
			TextEdit::replace(Range::line_span(0, 4, 7), "2"),
			TextEdit::replace(Range::line_span(1, 0, 3), "2"),
			TextEdit::replace(Range::line_span(1, 4, 7), "2"),
			TextEdit::replace(Range::line_span(2, 6, 9), "2"),
		];
		let inverse = buffer.apply_edits(&edits);
		assert_eq!(buffer.text(), "one 2 three\n2 2\nthree 2");
		buffer.apply_edits(&inverse);
		assert_eq!(buffer.text(), original);
	}

	#[test]
	fn growing_edits_on_one_line_reverse_exactly() {
		let original = "a b c";
		let mut buffer = TextBuffer::from_str(original);
		let edits = vec![
			TextEdit::replace(Range::line_span(0, 0, 1), "AAAA"),
			TextEdit::replace(Range::line_span(0, 2, 3), "BB"),
			TextEdit::replace(Range::line_span(0, 4, 5), "CCCCCC"),
		];
		let inverse = buffer.apply_edits(&edits);
		assert_eq!(buffer.text(), "AAAA BB CCCCCC");
		buffer.apply_edits(&inverse);
		assert_eq!(buffer.text(), original);
	}

	#[test]
	fn overlapping_edits_are_dropped() {
		let mut buffer = TextBuffer::from_str("abcdef");
		let edits = vec![
			TextEdit::replace(Range::line_span(0, 0, 3), "X"),
			TextEdit::replace(Range::line_span(0, 2, 5), "Y"),
		];
		buffer.apply_edits(&edits);
		assert_eq!(buffer.text(), "Xdef");
	}

	#[test]
	fn multi_line_replacement_reverses() {
		let mut buffer = TextBuffer::from_str("one\ntwo\nthree\nfour");
		let edits = vec![TextEdit::replace(
			Range::new(Position::new(0, 1), Position::new(2, 2)),
			"X\nY\nZ",
		)];
		let inverse = buffer.apply_edits(&edits);
		assert_eq!(buffer.text(), "oX\nY\nZree\nfour");
		buffer.apply_edits(&inverse);
		assert_eq!(buffer.text(), "one\ntwo\nthree\nfour");
	}

	#[test]
	fn clamping_moves_positions_in_range() {
		let buffer = TextBuffer::from_str("ab\ncd");
		assert_eq!(buffer.clamp(Position::new(9, 9)), Position::new(1, 2));
		assert_eq!(buffer.clamp(Position::new(0, 40)), Position::new(0, 2));
	}

	#[test]
	fn position_navigation_crosses_lines() {
		let buffer = TextBuffer::from_str("ab\ncd");
		assert_eq!(buffer.position_after(Position::new(0, 2)), Position::new(1, 0));
		assert_eq!(buffer.position_before(Position::new(1, 0)), Position::new(0, 2));
		assert_eq!(buffer.position_before(Position::ZERO), Position::ZERO);
		assert_eq!(buffer.position_after(Position::new(1, 2)), Position::new(1, 2));
	}

	#[test]
	fn version_advances_on_mutation() {
		let mut buffer = TextBuffer::from_str("a");
		let before = buffer.version();
		buffer.replace(Range::empty(Position::new(0, 1)), "b");
		assert!(buffer.version() > before);
	}

	#[test]
	fn line_range_with_terminator_handles_last_line() {
		let buffer = TextBuffer::from_str("a\nb\nc");
		assert_eq!(
			buffer.line_range_with_terminator(0),
			Range::new(Position::new(0, 0), Position::new(1, 0))
		);
		assert_eq!(
			buffer.line_range_with_terminator(2),
			Range::new(Position::new(1, 1), Position::new(2, 1))
		);
	}
}
