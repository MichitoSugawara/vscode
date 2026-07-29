//! Incremental tokenization state for a document.
//!
//! The cache remembers the tokenizer state at the start of every line. Editing
//! line *n* only invalidates lines from *n* onwards, and the viewport is
//! tokenized on demand, so opening a 100k-line file costs nothing until it is
//! scrolled.

use code_rs_text::{ByteSet, Position, Range, TextBuffer};

use crate::language::{state_change_bytes, LanguageId};
use crate::token::{Token, TokenKind};
use crate::tokenizer::{next_line_state, tokenize_line, LineState};

/// How far bracket matching will scan before giving up.
const BRACKET_SCAN_LINE_LIMIT: usize = 10_000;

#[derive(Clone, Debug)]
pub struct TokenCache {
	language: LanguageId,
	/// State at the beginning of each line; index 0 is always `Normal`.
	start_states: Vec<LineState>,
	/// Number of leading entries in `start_states` known to be correct.
	valid_lines: usize,
	/// Bytes that could make a line change the tokenizer state; a line holding
	/// none of them is skipped without being lexed.
	state_bytes: ByteSet,
}

impl TokenCache {
	pub fn new(language: LanguageId) -> Self {
		Self {
			language,
			start_states: vec![LineState::Normal],
			valid_lines: 1,
			state_bytes: state_change_bytes(language),
		}
	}

	pub fn language(&self) -> LanguageId {
		self.language
	}

	pub fn set_language(&mut self, language: LanguageId) {
		if self.language != language {
			self.language = language;
			self.state_bytes = state_change_bytes(language);
			self.reset();
		}
	}

	pub fn reset(&mut self) {
		self.start_states.truncate(1);
		self.start_states[0] = LineState::Normal;
		self.valid_lines = 1;
	}

	/// Marks everything from `line` onwards as needing re-tokenization. Call
	/// this after every edit with the first line the edit touched.
	pub fn invalidate_from(&mut self, line: usize) {
		self.valid_lines = self.valid_lines.min(line + 1);
	}

	/// Number of lines whose start state is currently cached.
	pub fn valid_lines(&self) -> usize {
		self.valid_lines
	}

	fn ensure(&mut self, buffer: &TextBuffer, upto_line: usize) {
		let line_count = buffer.line_count();
		if self.start_states.len() < line_count {
			self.start_states.resize(line_count, LineState::Normal);
		} else if self.start_states.len() > line_count {
			self.start_states.truncate(line_count.max(1));
		}
		self.valid_lines = self.valid_lines.min(self.start_states.len());

		let target = (upto_line + 1).min(line_count);
		if self.valid_lines >= target {
			return;
		}

		// Jumping deep into a large file means learning the state at every line
		// in between. Three things make that cheap: the lines are walked with
		// one sequential pass instead of a tree descent each, a line holding
		// none of the state bytes cannot change the state and is skipped
		// outright, and the few that remain are scanned for state only — never
		// tokenized into vectors that would be thrown away.
		let language = self.language;
		let needles = self.state_bytes;
		let first = self.valid_lines - 1;
		let count = target - self.valid_lines;
		let mut state = self.start_states[first];
		let mut cursor = self.valid_lines;
		let states = &mut self.start_states;

		// The trailing newline is irrelevant to every state scanner, so the lines
		// come through untrimmed and the rope is spared a measure-and-reslice per
		// line.
		buffer.for_each_line_with_terminator(first, count, |text| {
			if text.bytes().any(|byte| needles.contains(byte)) {
				state = next_line_state(language, text, state);
			}
			states[cursor] = state;
			cursor += 1;
		});
		self.valid_lines = cursor;
	}

	/// Tokenizer state at the start of `line`.
	pub fn state_at(&mut self, buffer: &TextBuffer, line: usize) -> LineState {
		if line == 0 {
			return LineState::Normal;
		}
		self.ensure(buffer, line);
		self.start_states.get(line).copied().unwrap_or_default()
	}

	/// Tokens for a single line.
	pub fn tokens(&mut self, buffer: &TextBuffer, line: usize) -> Vec<Token> {
		if line >= buffer.line_count() {
			return Vec::new();
		}
		let state = self.state_at(buffer, line);
		let chars = buffer.line_chars(line);
		tokenize_line(self.language, &chars, state).0
	}

	/// Tokens for an inclusive range of lines, tokenizing the prefix only once.
	pub fn tokens_for_lines(&mut self, buffer: &TextBuffer, first: usize, last: usize) -> Vec<Vec<Token>> {
		let last = last.min(buffer.last_line());
		if first > last {
			return Vec::new();
		}
		self.ensure(buffer, first);
		let mut state = if first == 0 {
			LineState::Normal
		} else {
			self.start_states.get(first).copied().unwrap_or_default()
		};

		let mut out = Vec::with_capacity(last - first + 1);
		for line in first..=last {
			let chars = buffer.line_chars(line);
			let (tokens, next) = tokenize_line(self.language, &chars, state);
			// Opportunistically extend the cache while we are here.
			if line + 1 < self.start_states.len() && self.valid_lines == line + 1 {
				self.start_states[line + 1] = next;
				self.valid_lines = line + 2;
			}
			out.push(tokens);
			state = next;
		}
		out
	}

	/// Kind of the token covering `position`, or `Plain` past the end of a line.
	pub fn kind_at(&mut self, buffer: &TextBuffer, position: Position) -> TokenKind {
		self.tokens(buffer, position.line)
			.into_iter()
			.find(|token| token.contains(position.column))
			.map(|token| token.kind)
			.unwrap_or(TokenKind::Plain)
	}

	fn is_code(&mut self, buffer: &TextBuffer, position: Position) -> bool {
		!self.kind_at(buffer, position).is_literal()
	}

	/// Finds the bracket pair around the caret.
	///
	/// A bracket immediately after the caret is preferred, matching the
	/// behaviour of VS Code; brackets inside strings and comments are ignored on
	/// both sides.
	pub fn matching_bracket(&mut self, buffer: &TextBuffer, caret: Position) -> Option<(Range, Range)> {
		let caret = buffer.clamp(caret);
		let brackets = self.language.get().brackets;

		let candidates = [caret, buffer.position_before(caret)];
		for candidate in candidates {
			if candidate == caret && caret.column >= buffer.line_len(caret.line) {
				continue;
			}
			let Some(ch) = buffer.char_at(candidate) else {
				continue;
			};
			if !self.is_code(buffer, candidate) {
				continue;
			}
			if let Some((open, close)) = brackets.iter().find(|(open, _)| *open == ch) {
				if let Some(found) = self.scan_forward(buffer, candidate, *open, *close) {
					return Some((single_char_range(candidate), found));
				}
				return None;
			}
			if let Some((open, close)) = brackets.iter().find(|(_, close)| *close == ch) {
				if let Some(found) = self.scan_backward(buffer, candidate, *open, *close) {
					return Some((single_char_range(candidate), found));
				}
				return None;
			}
		}
		None
	}

	fn scan_forward(
		&mut self,
		buffer: &TextBuffer,
		from: Position,
		open: char,
		close: char,
	) -> Option<Range> {
		let mut depth = 0i32;
		let last_line = buffer.last_line().min(from.line + BRACKET_SCAN_LINE_LIMIT);
		for line in from.line..=last_line {
			let tokens = self.tokens(buffer, line);
			let chars = buffer.line_chars(line);
			let start_column = if line == from.line { from.column } else { 0 };
			for (column, ch) in chars.iter().enumerate().skip(start_column) {
				let ch = *ch;
				if ch != open && ch != close {
					continue;
				}
				if token_kind_at(&tokens, column).is_literal() {
					continue;
				}
				if ch == open {
					depth += 1;
				} else {
					depth -= 1;
					if depth == 0 {
						return Some(single_char_range(Position::new(line, column)));
					}
				}
			}
		}
		None
	}

	fn scan_backward(
		&mut self,
		buffer: &TextBuffer,
		from: Position,
		open: char,
		close: char,
	) -> Option<Range> {
		let mut depth = 0i32;
		let first_line = from.line.saturating_sub(BRACKET_SCAN_LINE_LIMIT);
		for line in (first_line..=from.line).rev() {
			let tokens = self.tokens(buffer, line);
			let chars = buffer.line_chars(line);
			let end_column = if line == from.line {
				(from.column + 1).min(chars.len())
			} else {
				chars.len()
			};
			for column in (0..end_column).rev() {
				let ch = chars[column];
				if ch != open && ch != close {
					continue;
				}
				if token_kind_at(&tokens, column).is_literal() {
					continue;
				}
				if ch == close {
					depth += 1;
				} else {
					depth -= 1;
					if depth == 0 {
						return Some(single_char_range(Position::new(line, column)));
					}
				}
			}
		}
		None
	}
}

fn single_char_range(at: Position) -> Range {
	Range::new(at, Position::new(at.line, at.column + 1))
}

fn token_kind_at(tokens: &[Token], column: usize) -> TokenKind {
	tokens
		.iter()
		.find(|token| token.contains(column))
		.map(|token| token.kind)
		.unwrap_or(TokenKind::Plain)
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::language::language_by_id;

	fn rust_cache() -> TokenCache {
		TokenCache::new(language_by_id("rust").unwrap())
	}

	#[test]
	fn tokenizes_a_line_in_the_middle_of_a_document() {
		let buffer = TextBuffer::from_str("fn a() {}\nfn b() {}\nfn c() {}\n");
		let mut cache = rust_cache();
		let tokens = cache.tokens(&buffer, 2);
		assert_eq!(tokens[0].kind, TokenKind::Keyword);
	}

	#[test]
	fn block_comment_state_propagates_across_lines() {
		let buffer = TextBuffer::from_str("/* one\ntwo\nthree */\nfn x() {}\n");
		let mut cache = rust_cache();
		assert_eq!(cache.tokens(&buffer, 1)[0].kind, TokenKind::Comment);
		assert_eq!(cache.tokens(&buffer, 3)[0].kind, TokenKind::Keyword);
	}

	#[test]
	fn invalidation_recomputes_downstream_lines() {
		let mut buffer = TextBuffer::from_str("let a = 1;\nlet b = 2;\nlet c = 3;\n");
		let mut cache = rust_cache();
		assert_eq!(cache.tokens(&buffer, 2)[0].kind, TokenKind::Keyword);

		// Open a block comment on the first line; line 2 must become a comment.
		buffer.replace(Range::empty(Position::new(0, 0)), "/*");
		cache.invalidate_from(0);
		assert_eq!(cache.tokens(&buffer, 2)[0].kind, TokenKind::Comment);
	}

	#[test]
	fn cache_grows_and_shrinks_with_the_document() {
		let mut buffer = TextBuffer::from_str("a\nb\nc\nd\ne\n");
		let mut cache = rust_cache();
		cache.tokens(&buffer, 4);
		assert!(cache.valid_lines() >= 5);

		buffer.replace(buffer.full_range(), "x");
		cache.invalidate_from(0);
		assert_eq!(cache.tokens(&buffer, 0).len(), 1);
		// Asking for a line past the end is not an error.
		assert!(cache.tokens(&buffer, 99).is_empty());
	}

	#[test]
	fn tokens_for_lines_returns_one_entry_per_line() {
		let buffer = TextBuffer::from_str("fn a() {}\n/* c\nc */\nfn b() {}\n");
		let mut cache = rust_cache();
		let rows = cache.tokens_for_lines(&buffer, 1, 3);
		assert_eq!(rows.len(), 3);
		assert_eq!(rows[1][0].kind, TokenKind::Comment);
		assert_eq!(rows[2][0].kind, TokenKind::Keyword);
	}

	#[test]
	fn switching_language_resets_the_cache() {
		let buffer = TextBuffer::from_str("# not a comment in rust\n");
		let mut cache = rust_cache();
		assert_ne!(cache.tokens(&buffer, 0)[0].kind, TokenKind::Comment);
		cache.set_language(language_by_id("python").unwrap());
		assert_eq!(cache.tokens(&buffer, 0)[0].kind, TokenKind::Comment);
	}

	#[test]
	fn matches_brackets_on_the_same_line() {
		let buffer = TextBuffer::from_str("fn main() { let x = (1 + 2); }");
		let mut cache = rust_cache();
		let (from, to) = cache.matching_bracket(&buffer, Position::new(0, 10)).unwrap();
		assert_eq!(from.start, Position::new(0, 10));
		assert_eq!(to.start, Position::new(0, 29));
	}

	#[test]
	fn matches_brackets_across_lines_in_both_directions() {
		let buffer = TextBuffer::from_str("fn main() {\n\tif x {\n\t\ty();\n\t}\n}\n");
		let mut cache = rust_cache();
		let (_, to) = cache.matching_bracket(&buffer, Position::new(0, 10)).unwrap();
		assert_eq!(to.start, Position::new(4, 0));

		let (_, back) = cache.matching_bracket(&buffer, Position::new(4, 0)).unwrap();
		assert_eq!(back.start, Position::new(0, 10));
	}

	#[test]
	fn caret_after_a_bracket_still_matches() {
		let buffer = TextBuffer::from_str("(abc)");
		let mut cache = rust_cache();
		// Caret sits at the very end, just past ')'.
		let (from, to) = cache.matching_bracket(&buffer, Position::new(0, 5)).unwrap();
		assert_eq!(from.start, Position::new(0, 4));
		assert_eq!(to.start, Position::new(0, 0));
	}

	#[test]
	fn brackets_in_strings_and_comments_are_ignored() {
		let buffer = TextBuffer::from_str("fn f() { let s = \"}\"; /* } */ }");
		let mut cache = rust_cache();
		let (_, to) = cache.matching_bracket(&buffer, Position::new(0, 7)).unwrap();
		assert_eq!(to.start, Position::new(0, 30));
	}

	#[test]
	fn unbalanced_brackets_report_no_match() {
		let buffer = TextBuffer::from_str("fn f() { \n");
		let mut cache = rust_cache();
		assert!(cache.matching_bracket(&buffer, Position::new(0, 7)).is_none());
	}

	#[test]
	fn no_bracket_under_the_caret() {
		let buffer = TextBuffer::from_str("let value = 1;");
		let mut cache = rust_cache();
		assert!(cache.matching_bracket(&buffer, Position::new(0, 5)).is_none());
	}
}
