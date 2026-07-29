//! The command surface the front-ends drive the editor through.

use code_rs_text::Position;

use crate::editor::Editor;
use crate::motion::Motion;

/// Everything a key binding can ask the editor to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorCommand {
	Move { motion: Motion, extend: bool },
	MoveTo { position: Position, extend: bool },
	AddCursorAbove,
	AddCursorBelow,
	SelectAll,
	SelectLine,
	SelectNextOccurrence,
	CollapseSelection,

	InsertText(String),
	InsertNewline,
	IndentOrTab,
	Outdent,

	DeleteBackward,
	DeleteForward,
	DeleteWordBackward,
	DeleteWordForward,
	DeleteLines,

	DuplicateLineUp,
	DuplicateLineDown,
	MoveLineUp,
	MoveLineDown,
	ToggleLineComment,

	Undo,
	Redo,
	Cut,
	Copy,
	Paste(String),

	GoToLine(usize),
	FindNext,
	FindPrevious,
	ReplaceCurrent,
	ReplaceAll,
	ScrollLines(isize),
}

/// What running a command produced.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandOutcome {
	/// The document or the cursors changed and the view needs repainting.
	pub changed: bool,
	/// Text the front-end should place on the system clipboard.
	pub clipboard: Option<String>,
}

impl CommandOutcome {
	fn changed(changed: bool) -> Self {
		Self {
			changed,
			clipboard: None,
		}
	}

	fn with_clipboard(text: String) -> Self {
		Self {
			changed: true,
			clipboard: Some(text),
		}
	}
}

impl Editor {
	pub fn execute(&mut self, command: EditorCommand) -> CommandOutcome {
		use EditorCommand::*;
		match command {
			Move { motion, extend } => CommandOutcome::changed(self.move_cursors(motion, extend)),
			MoveTo { position, extend } => {
				self.move_to(position, extend);
				CommandOutcome::changed(true)
			}
			AddCursorAbove => CommandOutcome::changed(self.add_cursor_vertically(false)),
			AddCursorBelow => CommandOutcome::changed(self.add_cursor_vertically(true)),
			SelectAll => {
				self.select_all();
				CommandOutcome::changed(true)
			}
			SelectLine => CommandOutcome::changed(self.select_lines()),
			SelectNextOccurrence => CommandOutcome::changed(self.select_next_occurrence()),
			CollapseSelection => CommandOutcome::changed(self.collapse_to_primary()),

			InsertText(text) => {
				let changed = self.insert_text(&text);
				self.reveal_caret();
				CommandOutcome::changed(changed)
			}
			InsertNewline => {
				let changed = self.insert_newline();
				self.reveal_caret();
				CommandOutcome::changed(changed)
			}
			IndentOrTab => {
				let changed = self.indent_or_insert_tab();
				self.reveal_caret();
				CommandOutcome::changed(changed)
			}
			Outdent => CommandOutcome::changed(self.outdent_lines()),

			DeleteBackward => {
				let changed = self.delete_backward();
				self.reveal_caret();
				CommandOutcome::changed(changed)
			}
			DeleteForward => CommandOutcome::changed(self.delete_forward()),
			DeleteWordBackward => CommandOutcome::changed(self.delete_word_backward()),
			DeleteWordForward => CommandOutcome::changed(self.delete_word_forward()),
			DeleteLines => CommandOutcome::changed(self.delete_lines()),

			DuplicateLineUp => CommandOutcome::changed(self.duplicate_lines(false)),
			DuplicateLineDown => CommandOutcome::changed(self.duplicate_lines(true)),
			MoveLineUp => {
				let changed = self.move_lines(true);
				self.reveal_caret();
				CommandOutcome::changed(changed)
			}
			MoveLineDown => {
				let changed = self.move_lines(false);
				self.reveal_caret();
				CommandOutcome::changed(changed)
			}
			ToggleLineComment => CommandOutcome::changed(self.toggle_line_comment()),

			Undo => {
				let changed = self.undo();
				self.reveal_caret();
				CommandOutcome::changed(changed)
			}
			Redo => {
				let changed = self.redo();
				self.reveal_caret();
				CommandOutcome::changed(changed)
			}
			Cut => {
				let text = self.cut();
				self.reveal_caret();
				CommandOutcome::with_clipboard(text)
			}
			Copy => CommandOutcome::with_clipboard(self.selected_text()),
			Paste(text) => {
				let changed = self.paste(&text);
				self.reveal_caret();
				CommandOutcome::changed(changed)
			}

			GoToLine(line) => {
				self.go_to_line(line);
				CommandOutcome::changed(true)
			}
			FindNext => CommandOutcome::changed(self.find_next()),
			FindPrevious => CommandOutcome::changed(self.find_previous()),
			ReplaceCurrent => CommandOutcome::changed(self.replace_current()),
			ReplaceAll => CommandOutcome::changed(self.replace_all() > 0),
			ScrollLines(delta) => {
				self.view.scroll_lines(delta, &self.buffer);
				CommandOutcome::changed(true)
			}
		}
	}

	/// Convenience for front-ends: run a batch of commands in order.
	pub fn execute_all(&mut self, commands: impl IntoIterator<Item = EditorCommand>) -> CommandOutcome {
		let mut outcome = CommandOutcome::default();
		for command in commands {
			let result = self.execute(command);
			outcome.changed |= result.changed;
			if result.clipboard.is_some() {
				outcome.clipboard = result.clipboard;
			}
		}
		outcome
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use code_rs_text::Range;

	fn editor(text: &str) -> Editor {
		let mut editor = Editor::from_text(text);
		editor.view.resize(10, 40);
		editor
	}

	#[test]
	fn commands_drive_the_editor() {
		let mut editor = editor("hello");
		editor.execute(EditorCommand::Move {
			motion: Motion::LineEnd,
			extend: false,
		});
		editor.execute(EditorCommand::InsertText("!".into()));
		assert_eq!(editor.buffer.text(), "hello!");
		editor.execute(EditorCommand::Undo);
		assert_eq!(editor.buffer.text(), "hello");
	}

	#[test]
	fn copy_and_cut_report_clipboard_text() {
		let mut editor = editor("hello world");
		editor.select(Range::line_span(0, 0, 5));
		let outcome = editor.execute(EditorCommand::Copy);
		assert_eq!(outcome.clipboard.as_deref(), Some("hello"));
		assert_eq!(editor.buffer.text(), "hello world");

		let outcome = editor.execute(EditorCommand::Cut);
		assert_eq!(outcome.clipboard.as_deref(), Some("hello"));
		assert_eq!(editor.buffer.text(), " world");
	}

	#[test]
	fn paste_round_trips_through_the_clipboard() {
		let mut editor = editor("abc");
		editor.select(Range::line_span(0, 0, 3));
		let outcome = editor.execute(EditorCommand::Cut);
		let clipboard = outcome.clipboard.unwrap();
		editor.execute(EditorCommand::Paste(clipboard));
		assert_eq!(editor.buffer.text(), "abc");
	}

	#[test]
	fn execute_all_reports_the_last_clipboard_value() {
		let mut editor = editor("abc\ndef");
		let outcome = editor.execute_all([
			EditorCommand::SelectAll,
			EditorCommand::Copy,
			EditorCommand::CollapseSelection,
		]);
		assert!(outcome.changed);
		assert_eq!(outcome.clipboard.as_deref(), Some("abc\ndef"));
	}

	#[test]
	fn a_no_op_command_reports_no_change() {
		let mut editor = editor("abc");
		let outcome = editor.execute(EditorCommand::Undo);
		assert!(!outcome.changed);
	}

	#[test]
	fn scrolling_moves_the_viewport_only() {
		let text: String = (0..50).map(|i| format!("line {i}\n")).collect();
		let mut editor = editor(&text);
		editor.execute(EditorCommand::ScrollLines(5));
		assert_eq!(editor.view.first_line, 5);
		assert_eq!(editor.caret(), Position::ZERO);
	}
}
