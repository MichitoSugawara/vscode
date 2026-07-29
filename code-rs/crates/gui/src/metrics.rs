//! Text layout arithmetic for the GUI editor surface.
//!
//! Kept free of egui types so the mapping between pixels and document
//! positions can be tested without a window.

use code_rs_editor::Editor;
use code_rs_text::indent::{column_from_visual, visual_column};
use code_rs_text::Position;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
	/// Advance width of one monospace character.
	pub char_width: f32,
	pub row_height: f32,
	/// Number of characters reserved for line numbers, including the padding.
	pub gutter_chars: usize,
}

impl Metrics {
	pub fn new(char_width: f32, row_height: f32, line_count: usize) -> Self {
		Self {
			char_width: char_width.max(1.0),
			row_height: row_height.max(1.0),
			gutter_chars: line_count.to_string().len() + 2,
		}
	}

	pub fn gutter_width(&self) -> f32 {
		self.gutter_chars as f32 * self.char_width
	}

	/// How many document lines fit in `height` pixels.
	pub fn rows(&self, height: f32) -> usize {
		(height / self.row_height).floor().max(0.0) as usize
	}

	/// How many characters fit next to the gutter in `width` pixels.
	pub fn columns(&self, width: f32) -> usize {
		((width - self.gutter_width()) / self.char_width).floor().max(0.0) as usize
	}

	/// X offset of a visual column, relative to the editor rectangle.
	pub fn x_of_column(&self, visual_column: usize, first_column: usize) -> f32 {
		self.gutter_width() + (visual_column.saturating_sub(first_column)) as f32 * self.char_width
	}

	pub fn y_of_line(&self, line: usize, first_line: usize) -> f32 {
		(line.saturating_sub(first_line)) as f32 * self.row_height
	}

	/// The document position under a point given in editor-local pixels.
	pub fn position_at(&self, editor: &Editor, local_x: f32, local_y: f32) -> Position {
		let row = (local_y / self.row_height).floor().max(0.0) as usize;
		let line = (editor.view.first_line + row).min(editor.buffer.last_line());
		let text_x = (local_x - self.gutter_width()).max(0.0);
		let visual = editor.view.first_column + (text_x / self.char_width).round().max(0.0) as usize;
		let chars = editor.buffer.line_chars(line);
		let column = column_from_visual(&chars, visual, editor.options.tab_size());
		Position::new(line, column)
	}

	/// Screen offset of the caret, relative to the editor rectangle.
	pub fn caret_offset(&self, editor: &Editor, caret: Position) -> (f32, f32) {
		let chars = editor.buffer.line_chars(caret.line);
		let visual = visual_column(&chars, caret.column, editor.options.tab_size());
		(
			self.x_of_column(visual, editor.view.first_column),
			self.y_of_line(caret.line, editor.view.first_line),
		)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn editor(text: &str) -> Editor {
		let mut editor = Editor::from_text(text);
		editor.view.resize(20, 80);
		editor
	}

	fn metrics() -> Metrics {
		Metrics::new(8.0, 16.0, 120)
	}

	#[test]
	fn the_gutter_grows_with_the_line_count() {
		assert_eq!(Metrics::new(8.0, 16.0, 9).gutter_chars, 3);
		assert_eq!(Metrics::new(8.0, 16.0, 120).gutter_chars, 5);
		assert_eq!(Metrics::new(8.0, 16.0, 100_000).gutter_chars, 8);
	}

	#[test]
	fn viewport_size_is_derived_from_pixels() {
		let metrics = metrics();
		assert_eq!(metrics.rows(160.0), 10);
		assert_eq!(metrics.rows(0.0), 0);
		// 200px minus a 40px gutter leaves 20 characters.
		assert_eq!(metrics.columns(200.0), 20);
		assert_eq!(metrics.columns(10.0), 0);
	}

	#[test]
	fn degenerate_metrics_do_not_divide_by_zero() {
		let metrics = Metrics::new(0.0, 0.0, 1);
		assert!(metrics.rows(100.0) > 0);
		assert!(metrics.columns(100.0) < 1000);
	}

	#[test]
	fn clicking_maps_to_a_document_position() {
		let editor = editor("hello world\nsecond line\nthird");
		let metrics = metrics();
		let position = metrics.position_at(&editor, metrics.gutter_width() + 8.0 * 6.0, 16.0);
		assert_eq!(position, Position::new(1, 6));
	}

	#[test]
	fn clicking_past_the_end_of_a_line_clamps() {
		let editor = editor("ab\ncd");
		let metrics = metrics();
		let position = metrics.position_at(&editor, metrics.gutter_width() + 8.0 * 50.0, 0.0);
		assert_eq!(position, Position::new(0, 2));
	}

	#[test]
	fn clicking_below_the_last_line_clamps() {
		let editor = editor("only line");
		let metrics = metrics();
		let position = metrics.position_at(&editor, metrics.gutter_width(), 999.0);
		assert_eq!(position.line, 0);
	}

	#[test]
	fn clicking_in_the_gutter_lands_at_column_zero() {
		let editor = editor("indented text");
		let metrics = metrics();
		let position = metrics.position_at(&editor, 2.0, 0.0);
		assert_eq!(position.column, 0);
	}

	#[test]
	fn tabs_are_accounted_for_in_both_directions() {
		let mut editor = editor("\t\tvalue");
		editor.options.indent = code_rs_text::IndentStyle::tabs(4);
		let metrics = metrics();

		// Column 2 is the first `v`, which renders at visual column 8.
		let (x, _) = metrics.caret_offset(&editor, Position::new(0, 2));
		assert_eq!(x, metrics.gutter_width() + 8.0 * 8.0);

		let position = metrics.position_at(&editor, x, 0.0);
		assert_eq!(position, Position::new(0, 2));
	}

	#[test]
	fn the_caret_follows_the_scrolled_viewport() {
		let text: String = (0..100).map(|index| format!("line {index}\n")).collect();
		let mut editor = editor(&text);
		editor.view.first_line = 40;
		let metrics = metrics();
		let (_, y) = metrics.caret_offset(&editor, Position::new(42, 0));
		assert_eq!(y, 2.0 * 16.0);

		let position = metrics.position_at(&editor, metrics.gutter_width(), y);
		assert_eq!(position.line, 42);
	}

	#[test]
	fn horizontal_scrolling_shifts_the_caret() {
		let editor = editor(&"x".repeat(200));
		let mut editor = editor;
		editor.view.first_column = 50;
		let metrics = metrics();
		let (x, _) = metrics.caret_offset(&editor, Position::new(0, 60));
		assert_eq!(x, metrics.gutter_width() + 10.0 * 8.0);
	}
}
