//! Viewport bookkeeping shared by the terminal and GUI front-ends.

use code_rs_text::{indent::visual_column, Position, TextBuffer};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ViewState {
	/// First document line drawn at the top of the viewport.
	pub first_line: usize,
	/// First visual column drawn at the left edge (horizontal scroll).
	pub first_column: usize,
	/// Viewport size in text cells.
	pub height: usize,
	pub width: usize,
}

impl ViewState {
	pub fn new(height: usize, width: usize) -> Self {
		Self {
			first_line: 0,
			first_column: 0,
			height,
			width,
		}
	}

	pub fn last_visible_line(&self) -> usize {
		self.first_line + self.height.saturating_sub(1)
	}

	pub fn is_line_visible(&self, line: usize) -> bool {
		line >= self.first_line && line <= self.last_visible_line()
	}

	pub fn resize(&mut self, height: usize, width: usize) {
		self.height = height;
		self.width = width;
	}

	/// Scrolls the viewport so `caret` is visible, keeping `surrounding` lines
	/// of context where the document allows it.
	pub fn reveal(&mut self, buffer: &TextBuffer, caret: Position, surrounding: usize, tab_size: usize) {
		if self.height == 0 {
			self.first_line = caret.line;
		} else {
			let margin = surrounding.min(self.height.saturating_sub(1) / 2);
			let top = caret.line.saturating_sub(margin);
			let bottom = (caret.line + margin).min(buffer.last_line());

			if top < self.first_line {
				self.first_line = top;
			} else if bottom > self.last_visible_line() {
				self.first_line = bottom + 1 - self.height;
			}
			let max_first = buffer.line_count().saturating_sub(1);
			self.first_line = self.first_line.min(max_first);
		}

		if self.width == 0 {
			self.first_column = 0;
			return;
		}
		let chars = buffer.line_chars(caret.line);
		let visual = visual_column(&chars, caret.column, tab_size);
		if visual < self.first_column {
			self.first_column = visual;
		} else if visual >= self.first_column + self.width {
			self.first_column = visual + 1 - self.width;
		}
	}

	/// Scrolls by whole lines without moving the caret.
	pub fn scroll_lines(&mut self, delta: isize, buffer: &TextBuffer) {
		let max_first = buffer.last_line();
		let next = self.first_line as isize + delta;
		self.first_line = next.clamp(0, max_first as isize) as usize;
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn buffer(lines: usize) -> TextBuffer {
		let text: String = (0..lines).map(|i| format!("line {i}\n")).collect();
		TextBuffer::from_str(&text)
	}

	#[test]
	fn reveal_scrolls_down_to_follow_the_caret() {
		let buffer = buffer(100);
		let mut view = ViewState::new(10, 40);
		view.reveal(&buffer, Position::new(30, 0), 2, 4);
		assert!(view.is_line_visible(30));
		assert!(view.first_line <= 30);
	}

	#[test]
	fn reveal_scrolls_up_and_keeps_margin() {
		let buffer = buffer(100);
		let mut view = ViewState::new(10, 40);
		view.first_line = 50;
		view.reveal(&buffer, Position::new(45, 0), 2, 4);
		assert_eq!(view.first_line, 43);
	}

	#[test]
	fn reveal_does_nothing_when_already_visible() {
		let buffer = buffer(100);
		let mut view = ViewState::new(20, 40);
		view.first_line = 10;
		view.reveal(&buffer, Position::new(15, 0), 2, 4);
		assert_eq!(view.first_line, 10);
	}

	#[test]
	fn horizontal_scrolling_accounts_for_tabs() {
		let buffer = TextBuffer::from_str("\t\t\tlong line of text here");
		let mut view = ViewState::new(5, 10);
		view.reveal(&buffer, Position::new(0, 4), 0, 4);
		// Three tabs render as 12 columns, so column 4 sits at visual 13.
		assert_eq!(view.first_column, 4);
	}

	#[test]
	fn scrolling_is_clamped_to_the_document() {
		let buffer = buffer(20);
		let mut view = ViewState::new(10, 40);
		view.scroll_lines(-5, &buffer);
		assert_eq!(view.first_line, 0);
		view.scroll_lines(1000, &buffer);
		assert_eq!(view.first_line, buffer.last_line());
	}

	#[test]
	fn zero_sized_viewport_is_safe() {
		let buffer = buffer(10);
		let mut view = ViewState::new(0, 0);
		view.reveal(&buffer, Position::new(5, 3), 2, 4);
		assert_eq!(view.first_line, 5);
		assert_eq!(view.first_column, 0);
	}
}
