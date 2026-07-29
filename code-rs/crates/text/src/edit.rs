//! A single replace operation over a range of the document.

use crate::position::{Position, Range};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEdit {
	pub range: Range,
	pub new_text: String,
}

impl TextEdit {
	pub fn replace(range: Range, new_text: impl Into<String>) -> Self {
		Self {
			range,
			new_text: new_text.into(),
		}
	}

	pub fn insert(at: Position, text: impl Into<String>) -> Self {
		Self {
			range: Range::empty(at),
			new_text: text.into(),
		}
	}

	pub fn delete(range: Range) -> Self {
		Self {
			range,
			new_text: String::new(),
		}
	}

	pub fn is_insertion(&self) -> bool {
		self.range.is_empty() && !self.new_text.is_empty()
	}

	pub fn is_deletion(&self) -> bool {
		!self.range.is_empty() && self.new_text.is_empty()
	}

	/// Where the caret ends up after this edit has been applied.
	pub fn end_position(&self) -> Position {
		let mut lines = self.new_text.split('\n');
		let first = lines.next().unwrap_or("");
		match lines.next_back() {
			// Multi-line insertion: the caret lands on a brand new line.
			Some(last) => Position::new(
				self.range.start.line + self.new_text.matches('\n').count(),
				last.chars().count(),
			),
			None => Position::new(
				self.range.start.line,
				self.range.start.column + first.chars().count(),
			),
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn end_position_of_single_line_insert() {
		let edit = TextEdit::insert(Position::new(2, 4), "hello");
		assert_eq!(edit.end_position(), Position::new(2, 9));
	}

	#[test]
	fn end_position_of_multi_line_insert() {
		let edit = TextEdit::insert(Position::new(2, 4), "a\nbb\nccc");
		assert_eq!(edit.end_position(), Position::new(4, 3));
	}

	#[test]
	fn end_position_of_deletion_is_range_start() {
		let edit = TextEdit::delete(Range::line_span(1, 2, 8));
		assert_eq!(edit.end_position(), Position::new(1, 2));
	}
}
