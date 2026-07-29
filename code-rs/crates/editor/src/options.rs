//! Per-editor behaviour switches, mirroring the `editor.*` settings.

use code_rs_text::IndentStyle;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditorOptions {
	pub indent: IndentStyle,
	/// Insert the matching closing bracket / quote when one is typed.
	pub auto_closing_brackets: bool,
	/// Typing a closing bracket over an auto-inserted one just moves past it.
	pub auto_closing_overtype: bool,
	/// Keep the indentation of the previous line on Enter, and add one level
	/// after an opening bracket.
	pub auto_indent: bool,
	/// Backspace in leading whitespace removes a whole indent level.
	pub smart_backspace: bool,
	/// Strip trailing whitespace when saving.
	pub trim_trailing_whitespace: bool,
	/// Ensure the file ends with exactly one newline when saving.
	pub insert_final_newline: bool,
	/// Home jumps to the first non-whitespace character first.
	pub smart_home: bool,
	/// Lines kept visible above/below the caret when scrolling.
	pub cursor_surrounding_lines: usize,
}

impl Default for EditorOptions {
	fn default() -> Self {
		Self {
			indent: IndentStyle::default(),
			auto_closing_brackets: true,
			auto_closing_overtype: true,
			auto_indent: true,
			smart_backspace: true,
			trim_trailing_whitespace: false,
			insert_final_newline: false,
			smart_home: true,
			cursor_surrounding_lines: 2,
		}
	}
}

impl EditorOptions {
	pub fn tab_size(&self) -> usize {
		self.indent.tab_size.max(1)
	}
}
