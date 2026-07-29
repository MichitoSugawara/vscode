//! The editor model: a document, its cursors and the machinery that keeps the
//! two consistent when text changes.

use code_rs_syntax::{language_for_path, LanguageId, TokenCache};
use code_rs_text::position::normalize_selections;
use code_rs_text::{
	indent::guess_indent, EditSource, IndentStyle, Position, Range, Selection, TextBuffer, TextEdit,
	UndoEntry, UndoStack,
};

use crate::find::FindState;
use crate::options::EditorOptions;
use crate::view::ViewState;

/// Where the cursors end up after an edit is applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionAfter {
	/// One collapsed caret at the end of each edit — typing, paste, deletion.
	AtEditEnd,
	/// The current selections are moved through the edits — indent, comment
	/// toggle, replace-all: operations that should keep the user's selection.
	Mapped,
}

pub struct Editor {
	pub buffer: TextBuffer,
	pub options: EditorOptions,
	pub view: ViewState,
	pub find: FindState,
	pub tokens: TokenCache,
	selections: Vec<Selection>,
	history: UndoStack,
	language: LanguageId,
}

impl Editor {
	pub fn new(buffer: TextBuffer, language: LanguageId) -> Self {
		let mut options = EditorOptions::default();
		options.indent = guess_indent(&buffer, options.indent);
		Self {
			buffer,
			options,
			view: ViewState::new(0, 0),
			find: FindState::default(),
			tokens: TokenCache::new(language),
			selections: vec![Selection::caret(Position::ZERO)],
			history: UndoStack::default(),
			language,
		}
	}

	pub fn empty() -> Self {
		Self::new(TextBuffer::new(), LanguageId::PLAIN_TEXT)
	}

	pub fn from_text(text: &str) -> Self {
		Self::new(TextBuffer::from_str(text), LanguageId::PLAIN_TEXT)
	}

	/// Opens text as if it came from `path`, picking the language from the
	/// file name and the indent style from the contents.
	pub fn from_file(text: &str, path: &std::path::Path) -> Self {
		let buffer = TextBuffer::from_str(text);
		Self::new(buffer, language_for_path(path))
	}

	// -- accessors ---------------------------------------------------------

	pub fn language(&self) -> LanguageId {
		self.language
	}

	pub fn set_language(&mut self, language: LanguageId) {
		self.language = language;
		self.tokens.set_language(language);
	}

	pub fn selections(&self) -> &[Selection] {
		&self.selections
	}

	/// The cursor the viewport follows and that single-cursor commands act on.
	pub fn primary(&self) -> Selection {
		*self.selections.last().expect("there is always one cursor")
	}

	pub fn caret(&self) -> Position {
		self.primary().active
	}

	pub fn is_dirty(&self) -> bool {
		self.history.is_dirty()
	}

	pub fn mark_saved(&mut self) {
		self.history.mark_saved();
	}

	pub fn can_undo(&self) -> bool {
		self.history.can_undo()
	}

	pub fn can_redo(&self) -> bool {
		self.history.can_redo()
	}

	pub fn indent_style(&self) -> IndentStyle {
		self.options.indent
	}

	/// Text of every selection, joined with newlines — what Copy puts on the
	/// clipboard. An empty selection yields the whole line, like VS Code.
	pub fn selected_text(&self) -> String {
		let mut parts = Vec::new();
		for selection in &self.selections {
			if selection.is_empty() {
				parts.push(format!("{}\n", self.buffer.line_text(selection.active.line)));
			} else {
				parts.push(self.buffer.text_in(selection.range()));
			}
		}
		parts.join("\n")
	}

	pub fn has_selection(&self) -> bool {
		self.selections.iter().any(|s| !s.is_empty())
	}

	// -- cursor management -------------------------------------------------

	pub fn set_selections(&mut self, selections: Vec<Selection>) {
		let clamped = selections
			.into_iter()
			.map(|selection| Selection {
				anchor: self.buffer.clamp(selection.anchor),
				active: self.buffer.clamp(selection.active),
				goal_column: selection.goal_column,
			})
			.collect();
		self.selections = normalize_selections(clamped);
		self.history.break_group();
	}

	pub fn set_caret(&mut self, position: Position) {
		self.set_selections(vec![Selection::caret(position)]);
	}

	pub fn select(&mut self, range: Range) {
		self.set_selections(vec![Selection::from_range(range)]);
	}

	pub fn select_all(&mut self) {
		self.set_selections(vec![Selection::from_range(self.buffer.full_range())]);
	}

	/// Adds a cursor, merging it with an existing one if they overlap.
	pub fn add_selection(&mut self, selection: Selection) {
		let mut selections = self.selections.clone();
		selections.push(Selection {
			anchor: self.buffer.clamp(selection.anchor),
			active: self.buffer.clamp(selection.active),
			goal_column: selection.goal_column,
		});
		self.selections = normalize_selections(selections);
		self.history.break_group();
	}

	/// Drops every cursor but the primary one and collapses its selection.
	pub fn collapse_to_primary(&mut self) -> bool {
		let primary = self.primary();
		let changed = self.selections.len() > 1 || !primary.is_empty();
		self.selections = vec![primary.collapsed()];
		self.history.break_group();
		changed
	}

	// -- applying edits ----------------------------------------------------

	/// Applies a batch of edits as a single undoable step and moves the cursors.
	///
	/// Edits may be given in any order; overlapping edits are dropped, keeping
	/// the earlier one. Returns `false` when there was nothing to do.
	pub fn apply(&mut self, edits: Vec<TextEdit>, after: SelectionAfter, source: EditSource) -> bool {
		let mut edits: Vec<TextEdit> = edits
			.into_iter()
			.map(|edit| TextEdit::replace(self.buffer.clamp_range(edit.range), edit.new_text))
			.filter(|edit| !(edit.range.is_empty() && edit.new_text.is_empty()))
			.collect();
		if edits.is_empty() {
			return false;
		}
		edits.sort_by(|a, b| a.range.start.cmp(&b.range.start));

		let mut normalized: Vec<TextEdit> = Vec::with_capacity(edits.len());
		for edit in edits {
			if let Some(previous) = normalized.last() {
				if edit.range.start < previous.range.end {
					continue;
				}
			}
			normalized.push(edit);
		}

		// Everything is computed in character offsets so multi-line edits and
		// multiple cursors on one line shift each other correctly.
		let spans: Vec<EditSpan> = normalized
			.iter()
			.map(|edit| EditSpan {
				start: self.buffer.offset_of(edit.range.start),
				end: self.buffer.offset_of(edit.range.end),
				new_len: edit.new_text.chars().count(),
			})
			.collect();

		let selections_before = self.selections.clone();
		let first_line = normalized[0].range.start.line;

		let targets: Vec<(usize, usize)> = match after {
			SelectionAfter::AtEditEnd => {
				let mut delta: isize = 0;
				let mut carets = Vec::with_capacity(spans.len());
				for span in &spans {
					let start = (span.start as isize + delta).max(0) as usize;
					carets.push((start + span.new_len, start + span.new_len));
					delta += span.new_len as isize - (span.end - span.start) as isize;
				}
				carets
			}
			SelectionAfter::Mapped => self
				.selections
				.iter()
				.map(|selection| {
					(
						map_offset(self.buffer.offset_of(selection.anchor), &spans),
						map_offset(self.buffer.offset_of(selection.active), &spans),
					)
				})
				.collect(),
		};

		let inverse = self.buffer.apply_edits(&normalized);

		let selections = targets
			.into_iter()
			.map(|(anchor, active)| {
				Selection::new(self.buffer.position_of(anchor), self.buffer.position_of(active))
			})
			.collect();
		self.selections = normalize_selections(selections);

		self.history.push(UndoEntry {
			undo_edits: inverse,
			redo_edits: normalized,
			selections_before,
			selections_after: self.selections.clone(),
			source,
		});
		self.tokens.invalidate_from(first_line);
		self.find.invalidate();
		true
	}

	pub fn undo(&mut self) -> bool {
		let Some(entry) = self.history.pop_undo() else {
			return false;
		};
		self.buffer.apply_edits(&entry.undo_edits);
		self.selections = normalize_selections(clamp_all(&self.buffer, entry.selections_before));
		self.invalidate_from_edits(&entry.undo_edits);
		true
	}

	pub fn redo(&mut self) -> bool {
		let Some(entry) = self.history.pop_redo() else {
			return false;
		};
		self.buffer.apply_edits(&entry.redo_edits);
		self.selections = normalize_selections(clamp_all(&self.buffer, entry.selections_after));
		self.invalidate_from_edits(&entry.redo_edits);
		true
	}

	fn invalidate_from_edits(&mut self, edits: &[TextEdit]) {
		let first = edits.iter().map(|edit| edit.range.start.line).min().unwrap_or(0);
		self.tokens.invalidate_from(first);
		self.find.invalidate();
	}

	/// Replaces the whole document, resetting history — used when a file is
	/// reloaded from disk.
	pub fn reset(&mut self, buffer: TextBuffer, language: LanguageId) {
		self.buffer = buffer;
		self.language = language;
		self.tokens = TokenCache::new(language);
		self.history.clear();
		self.find.invalidate();
		self.selections = vec![Selection::caret(Position::ZERO)];
		self.options.indent = guess_indent(&self.buffer, self.options.indent);
	}

	/// Applies the on-save formatting options. Returns `true` if it changed the
	/// document.
	pub fn apply_save_formatting(&mut self) -> bool {
		let mut edits = Vec::new();
		if self.options.trim_trailing_whitespace {
			for line in 0..self.buffer.line_count() {
				let text = self.buffer.line_text(line);
				let trimmed = text.trim_end_matches([' ', '\t']);
				if trimmed.len() < text.len() {
					let start = trimmed.chars().count();
					let end = text.chars().count();
					edits.push(TextEdit::delete(Range::line_span(line, start, end)));
				}
			}
		}
		if self.options.insert_final_newline && !self.buffer.is_empty() {
			let last = self.buffer.last_line();
			if self.buffer.line_len(last) > 0 {
				edits.push(TextEdit::insert(
					Position::new(last, self.buffer.line_len(last)),
					"\n",
				));
			}
		}
		if edits.is_empty() {
			return false;
		}
		self.apply(edits, SelectionAfter::Mapped, EditSource::Command)
	}

	/// Sets the cursors and records them as the state the last edit produced, so
	/// redo restores exactly what the command left behind.
	pub(crate) fn finish_with_selections(&mut self, selections: Vec<Selection>) {
		self.set_selections(selections);
		let current = self.selections.clone();
		if let Some(entry) = self.history.last_entry_mut() {
			entry.selections_after = current;
		}
	}

	/// Scrolls the viewport to the primary caret.
	pub fn reveal_caret(&mut self) {
		let caret = self.caret();
		let surrounding = self.options.cursor_surrounding_lines;
		let tab_size = self.options.tab_size();
		self.view.reveal(&self.buffer, caret, surrounding, tab_size);
	}
}

#[derive(Clone, Copy, Debug)]
struct EditSpan {
	start: usize,
	end: usize,
	new_len: usize,
}

/// Moves a character offset through a sorted, non-overlapping list of edits.
fn map_offset(offset: usize, spans: &[EditSpan]) -> usize {
	let mut result = offset as isize;
	for span in spans {
		if offset >= span.end {
			result += span.new_len as isize - (span.end - span.start) as isize;
		} else if offset > span.start {
			// The offset was inside replaced text: park it at the end of the
			// replacement. Later edits start after this one, so we are done.
			return span.start + span.new_len;
		} else {
			break;
		}
	}
	result.max(0) as usize
}

fn clamp_all(buffer: &TextBuffer, selections: Vec<Selection>) -> Vec<Selection> {
	selections
		.into_iter()
		.map(|selection| Selection {
			anchor: buffer.clamp(selection.anchor),
			active: buffer.clamp(selection.active),
			goal_column: None,
		})
		.collect()
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn new_editor_has_one_caret_at_the_origin() {
		let editor = Editor::from_text("hello");
		assert_eq!(editor.selections().len(), 1);
		assert_eq!(editor.caret(), Position::ZERO);
		assert!(!editor.is_dirty());
	}

	#[test]
	fn indent_style_is_detected_from_the_document() {
		let editor = Editor::from_text("fn a() {\n  b();\n  c();\n}\n");
		assert!(editor.indent_style().use_spaces);
		assert_eq!(editor.indent_style().size, 2);
	}

	#[test]
	fn language_is_detected_from_the_path() {
		let editor = Editor::from_file("fn main() {}", std::path::Path::new("src/main.rs"));
		assert_eq!(editor.language().get().id, "rust");
	}

	#[test]
	fn applying_an_edit_moves_the_caret_and_marks_dirty() {
		let mut editor = Editor::from_text("hello");
		editor.apply(
			vec![TextEdit::insert(Position::new(0, 5), " world")],
			SelectionAfter::AtEditEnd,
			EditSource::Typing,
		);
		assert_eq!(editor.buffer.text(), "hello world");
		assert_eq!(editor.caret(), Position::new(0, 11));
		assert!(editor.is_dirty());
	}

	#[test]
	fn multiple_cursors_on_one_line_shift_each_other() {
		let mut editor = Editor::from_text("ab");
		editor.set_selections(vec![
			Selection::caret(Position::new(0, 0)),
			Selection::caret(Position::new(0, 1)),
		]);
		editor.apply(
			vec![
				TextEdit::insert(Position::new(0, 0), "X"),
				TextEdit::insert(Position::new(0, 1), "X"),
			],
			SelectionAfter::AtEditEnd,
			EditSource::Typing,
		);
		assert_eq!(editor.buffer.text(), "XaXb");
		let carets: Vec<usize> = editor.selections().iter().map(|s| s.active.column).collect();
		assert_eq!(carets, vec![1, 3]);
	}

	#[test]
	fn multi_line_edits_move_later_cursors_by_whole_lines() {
		let mut editor = Editor::from_text("one\ntwo\nthree");
		editor.set_selections(vec![
			Selection::caret(Position::new(0, 3)),
			Selection::caret(Position::new(2, 0)),
		]);
		editor.apply(
			vec![
				TextEdit::insert(Position::new(0, 3), "\nX"),
				TextEdit::insert(Position::new(2, 0), "Y"),
			],
			SelectionAfter::AtEditEnd,
			EditSource::Command,
		);
		assert_eq!(editor.buffer.text(), "one\nX\ntwo\nYthree");
		let carets: Vec<Position> = editor.selections().iter().map(|s| s.active).collect();
		assert_eq!(carets, vec![Position::new(1, 1), Position::new(3, 1)]);
	}

	#[test]
	fn mapped_selections_survive_edits_before_them() {
		let mut editor = Editor::from_text("aaa\nbbb\nccc");
		editor.set_selections(vec![Selection::new(Position::new(2, 0), Position::new(2, 3))]);
		editor.apply(
			vec![TextEdit::insert(Position::new(0, 0), "// ")],
			SelectionAfter::Mapped,
			EditSource::Command,
		);
		assert_eq!(editor.buffer.text(), "// aaa\nbbb\nccc");
		assert_eq!(editor.selections()[0].range(), Range::line_span(2, 0, 3));
	}

	#[test]
	fn overlapping_edits_are_dropped_instead_of_corrupting_the_document() {
		let mut editor = Editor::from_text("abcdef");
		let applied = editor.apply(
			vec![
				TextEdit::replace(Range::line_span(0, 0, 3), "X"),
				TextEdit::replace(Range::line_span(0, 2, 5), "Y"),
			],
			SelectionAfter::AtEditEnd,
			EditSource::Command,
		);
		assert!(applied);
		assert_eq!(editor.buffer.text(), "Xdef");
	}

	#[test]
	fn empty_edit_lists_are_a_no_op() {
		let mut editor = Editor::from_text("abc");
		assert!(!editor.apply(vec![], SelectionAfter::AtEditEnd, EditSource::Command));
		assert!(!editor.apply(
			vec![TextEdit::insert(Position::new(0, 0), "")],
			SelectionAfter::AtEditEnd,
			EditSource::Command
		));
		assert!(!editor.is_dirty());
	}

	#[test]
	fn undo_restores_text_and_cursors() {
		let mut editor = Editor::from_text("hello");
		editor.set_caret(Position::new(0, 5));
		editor.apply(
			vec![TextEdit::insert(Position::new(0, 5), "!")],
			SelectionAfter::AtEditEnd,
			EditSource::Typing,
		);
		assert!(editor.undo());
		assert_eq!(editor.buffer.text(), "hello");
		assert_eq!(editor.caret(), Position::new(0, 5));
		assert!(editor.redo());
		assert_eq!(editor.buffer.text(), "hello!");
		assert_eq!(editor.caret(), Position::new(0, 6));
	}

	#[test]
	fn undo_on_empty_history_is_a_no_op() {
		let mut editor = Editor::from_text("x");
		assert!(!editor.undo());
		assert!(!editor.redo());
	}

	#[test]
	fn cursors_are_clamped_and_merged() {
		let mut editor = Editor::from_text("ab\ncd");
		editor.set_selections(vec![
			Selection::caret(Position::new(99, 99)),
			Selection::caret(Position::new(1, 2)),
		]);
		assert_eq!(editor.selections().len(), 1);
		assert_eq!(editor.caret(), Position::new(1, 2));
	}

	#[test]
	fn selected_text_falls_back_to_whole_lines() {
		let mut editor = Editor::from_text("alpha\nbeta");
		editor.set_caret(Position::new(1, 2));
		assert_eq!(editor.selected_text(), "beta\n");
		editor.select(Range::line_span(0, 1, 4));
		assert_eq!(editor.selected_text(), "lph");
	}

	#[test]
	fn save_formatting_trims_and_adds_final_newline() {
		let mut editor = Editor::from_text("a   \nb\t\nc");
		editor.options.trim_trailing_whitespace = true;
		editor.options.insert_final_newline = true;
		assert!(editor.apply_save_formatting());
		assert_eq!(editor.buffer.text(), "a\nb\nc\n");
		assert!(!editor.apply_save_formatting());
	}

	#[test]
	fn reset_clears_history_and_relanguages() {
		let mut editor = Editor::from_text("old");
		editor.apply(
			vec![TextEdit::insert(Position::new(0, 0), "x")],
			SelectionAfter::AtEditEnd,
			EditSource::Typing,
		);
		let rust = code_rs_syntax::language_by_id("rust").unwrap();
		editor.reset(TextBuffer::from_str("fn main() {}"), rust);
		assert!(!editor.can_undo());
		assert!(!editor.is_dirty());
		assert_eq!(editor.language().get().id, "rust");
		assert_eq!(editor.caret(), Position::ZERO);
	}

	#[test]
	fn offset_mapping_handles_all_three_cases() {
		let spans = [
			EditSpan {
				start: 2,
				end: 4,
				new_len: 1,
			},
			EditSpan {
				start: 8,
				end: 8,
				new_len: 3,
			},
		];
		// Before every edit.
		assert_eq!(map_offset(1, &spans), 1);
		// Inside the first edit.
		assert_eq!(map_offset(3, &spans), 3);
		// Between the two edits: shifted by -1.
		assert_eq!(map_offset(6, &spans), 5);
		// After both: shifted by -1 then +3.
		assert_eq!(map_offset(10, &spans), 12);
	}
}
