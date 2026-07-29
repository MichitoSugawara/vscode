//! Undo / redo history.
//!
//! An entry records the edits needed to move the document forwards (`redo`) and
//! backwards (`undo`), plus the cursor state on both sides so undoing restores
//! where the user was working.

use crate::edit::TextEdit;
use crate::position::{Position, Range, Selection};

/// What produced an edit. Only consecutive edits of the same *mergeable* source
/// are folded into one undo step, so a single Ctrl+Z undoes a whole typed word
/// rather than one character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditSource {
	Typing,
	Deleting,
	/// Commands, paste, formatting — never merged.
	Command,
}

impl EditSource {
	fn mergeable(self) -> bool {
		matches!(self, EditSource::Typing | EditSource::Deleting)
	}
}

#[derive(Clone, Debug)]
pub struct UndoEntry {
	/// Applied (via `TextBuffer::apply_edits`) to go back one step.
	pub undo_edits: Vec<TextEdit>,
	/// Applied to go forward one step.
	pub redo_edits: Vec<TextEdit>,
	pub selections_before: Vec<Selection>,
	pub selections_after: Vec<Selection>,
	pub source: EditSource,
}

#[derive(Clone, Debug)]
pub struct UndoStack {
	undo: Vec<UndoEntry>,
	redo: Vec<UndoEntry>,
	limit: usize,
	/// Set by [`UndoStack::break_group`]; prevents the next push from merging.
	barrier: bool,
	/// Version of the buffer the last time it was saved, for dirty tracking.
	saved_at: Option<usize>,
}

impl Default for UndoStack {
	fn default() -> Self {
		Self::new(2000)
	}
}

impl UndoStack {
	pub fn new(limit: usize) -> Self {
		Self {
			undo: Vec::new(),
			redo: Vec::new(),
			limit,
			barrier: false,
			saved_at: Some(0),
		}
	}

	pub fn can_undo(&self) -> bool {
		!self.undo.is_empty()
	}

	pub fn can_redo(&self) -> bool {
		!self.redo.is_empty()
	}

	pub fn depth(&self) -> usize {
		self.undo.len()
	}

	/// Forces the next edit to start a new undo step. Called when the cursor
	/// moves, the file is saved, or focus changes.
	pub fn break_group(&mut self) {
		self.barrier = true;
	}

	pub fn mark_saved(&mut self) {
		self.saved_at = Some(self.undo.len());
		self.barrier = true;
	}

	/// True when the document differs from its last saved state.
	pub fn is_dirty(&self) -> bool {
		self.saved_at != Some(self.undo.len())
	}

	pub fn push(&mut self, entry: UndoEntry) {
		self.redo.clear();

		if !self.barrier && entry.source.mergeable() {
			if let Some(previous) = self.undo.last_mut() {
				if previous.source == entry.source {
					if let Some(merged) = merge(previous, &entry) {
						*previous = merged;
						return;
					}
				}
			}
		}
		self.barrier = false;

		// Merging can never resurrect a saved state that has been popped past,
		// so only a plain push needs to invalidate the marker.
		if let Some(saved) = self.saved_at {
			if saved > self.undo.len() {
				self.saved_at = None;
			}
		}

		self.undo.push(entry);
		if self.undo.len() > self.limit {
			let overflow = self.undo.len() - self.limit;
			self.undo.drain(0..overflow);
			self.saved_at = match self.saved_at {
				Some(saved) if saved >= overflow => Some(saved - overflow),
				Some(_) => None,
				None => None,
			};
		}
	}

	/// The most recent undo step, so a command can refine the cursor state it
	/// recorded (line moves, for example, adjust the selection after the fact).
	pub fn last_entry_mut(&mut self) -> Option<&mut UndoEntry> {
		self.undo.last_mut()
	}

	pub fn pop_undo(&mut self) -> Option<UndoEntry> {
		let entry = self.undo.pop()?;
		self.redo.push(entry.clone());
		self.barrier = true;
		Some(entry)
	}

	pub fn pop_redo(&mut self) -> Option<UndoEntry> {
		let entry = self.redo.pop()?;
		self.undo.push(entry.clone());
		self.barrier = true;
		Some(entry)
	}

	pub fn clear(&mut self) {
		self.undo.clear();
		self.redo.clear();
		self.saved_at = Some(0);
		self.barrier = false;
	}
}

/// Folds `next` into `previous` when the two form a continuous typing or
/// deleting run on a single line.
///
/// Only single-line, single-edit runs are merged: a newline, a multi-cursor
/// edit or a jump elsewhere in the document all start a fresh undo step, which
/// is what makes the merge safe to express as plain range arithmetic.
fn merge(previous: &UndoEntry, next: &UndoEntry) -> Option<UndoEntry> {
	let prev_redo = single(&previous.redo_edits)?;
	let next_redo = single(&next.redo_edits)?;
	let prev_undo = single(&previous.undo_edits)?;
	let next_undo = single(&next.undo_edits)?;

	match previous.source {
		EditSource::Typing => {
			// Both are pure insertions and the second one starts exactly where
			// the first one ended.
			if !prev_redo.is_insertion() || !next_redo.is_insertion() {
				return None;
			}
			if prev_redo.new_text.contains('\n') || next_redo.new_text.contains('\n') {
				return None;
			}
			let start = prev_redo.range.start;
			let joint = Position::new(start.line, start.column + prev_redo.new_text.chars().count());
			if next_redo.range.start != joint {
				return None;
			}
			let text = format!("{}{}", prev_redo.new_text, next_redo.new_text);
			let end = Position::new(start.line, start.column + text.chars().count());
			Some(UndoEntry {
				redo_edits: vec![TextEdit::insert(start, text)],
				undo_edits: vec![TextEdit::delete(Range::new(start, end))],
				selections_before: previous.selections_before.clone(),
				selections_after: next.selections_after.clone(),
				source: EditSource::Typing,
			})
		}
		EditSource::Deleting => {
			// Backspace run: each deletion ends where the previous one started.
			if !prev_redo.is_deletion() || !next_redo.is_deletion() {
				return None;
			}
			if !prev_redo.range.is_single_line() || !next_redo.range.is_single_line() {
				return None;
			}
			if next_redo.range.end != prev_redo.range.start {
				return None;
			}
			let range = Range::new(next_redo.range.start, prev_redo.range.end);
			let removed = format!("{}{}", next_undo.new_text, prev_undo.new_text);
			Some(UndoEntry {
				redo_edits: vec![TextEdit::delete(range)],
				undo_edits: vec![TextEdit::insert(range.start, removed)],
				selections_before: previous.selections_before.clone(),
				selections_after: next.selections_after.clone(),
				source: EditSource::Deleting,
			})
		}
		EditSource::Command => None,
	}
}

fn single(edits: &[TextEdit]) -> Option<&TextEdit> {
	match edits {
		[only] => Some(only),
		_ => None,
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::buffer::TextBuffer;

	fn entry(buffer: &mut TextBuffer, edits: Vec<TextEdit>, source: EditSource) -> UndoEntry {
		let before = vec![Selection::caret(edits[0].range.start)];
		let undo_edits = buffer.apply_edits(&edits);
		let after = vec![Selection::caret(edits[0].end_position())];
		UndoEntry {
			undo_edits,
			redo_edits: edits,
			selections_before: before,
			selections_after: after,
			source,
		}
	}

	fn type_char(buffer: &mut TextBuffer, stack: &mut UndoStack, at: Position, ch: &str) {
		let e = entry(buffer, vec![TextEdit::insert(at, ch)], EditSource::Typing);
		stack.push(e);
	}

	#[test]
	fn typing_a_word_merges_into_one_step() {
		let mut buffer = TextBuffer::from_str("");
		let mut stack = UndoStack::default();
		for (i, ch) in ["h", "e", "l", "l", "o"].iter().enumerate() {
			type_char(&mut buffer, &mut stack, Position::new(0, i), ch);
		}
		assert_eq!(buffer.text(), "hello");
		assert_eq!(stack.depth(), 1);

		let step = stack.pop_undo().unwrap();
		buffer.apply_edits(&step.undo_edits);
		assert_eq!(buffer.text(), "");
	}

	#[test]
	fn redo_replays_a_merged_step() {
		let mut buffer = TextBuffer::from_str("");
		let mut stack = UndoStack::default();
		for (i, ch) in ["a", "b", "c"].iter().enumerate() {
			type_char(&mut buffer, &mut stack, Position::new(0, i), ch);
		}
		let step = stack.pop_undo().unwrap();
		buffer.apply_edits(&step.undo_edits);
		let step = stack.pop_redo().unwrap();
		buffer.apply_edits(&step.redo_edits);
		assert_eq!(buffer.text(), "abc");
	}

	#[test]
	fn backspace_run_merges() {
		let mut buffer = TextBuffer::from_str("abcdef");
		let mut stack = UndoStack::default();
		for col in [6usize, 5, 4] {
			let e = entry(
				&mut buffer,
				vec![TextEdit::delete(Range::line_span(0, col - 1, col))],
				EditSource::Deleting,
			);
			stack.push(e);
		}
		assert_eq!(buffer.text(), "abc");
		assert_eq!(stack.depth(), 1);

		let step = stack.pop_undo().unwrap();
		buffer.apply_edits(&step.undo_edits);
		assert_eq!(buffer.text(), "abcdef");
	}

	#[test]
	fn newline_breaks_the_merge_run() {
		let mut buffer = TextBuffer::from_str("");
		let mut stack = UndoStack::default();
		type_char(&mut buffer, &mut stack, Position::new(0, 0), "a");
		let e = entry(
			&mut buffer,
			vec![TextEdit::insert(Position::new(0, 1), "\n")],
			EditSource::Typing,
		);
		stack.push(e);
		type_char(&mut buffer, &mut stack, Position::new(1, 0), "b");
		assert_eq!(buffer.text(), "a\nb");
		assert_eq!(stack.depth(), 3);
	}

	#[test]
	fn explicit_barrier_prevents_merging() {
		let mut buffer = TextBuffer::from_str("");
		let mut stack = UndoStack::default();
		type_char(&mut buffer, &mut stack, Position::new(0, 0), "a");
		stack.break_group();
		type_char(&mut buffer, &mut stack, Position::new(0, 1), "b");
		assert_eq!(stack.depth(), 2);
	}

	#[test]
	fn commands_never_merge() {
		let mut buffer = TextBuffer::from_str("");
		let mut stack = UndoStack::default();
		for i in 0..3 {
			let e = entry(
				&mut buffer,
				vec![TextEdit::insert(Position::new(0, i), "x")],
				EditSource::Command,
			);
			stack.push(e);
		}
		assert_eq!(stack.depth(), 3);
	}

	#[test]
	fn non_adjacent_typing_does_not_merge() {
		let mut buffer = TextBuffer::from_str("hello world");
		let mut stack = UndoStack::default();
		type_char(&mut buffer, &mut stack, Position::new(0, 0), "a");
		type_char(&mut buffer, &mut stack, Position::new(0, 8), "b");
		assert_eq!(stack.depth(), 2);
	}

	#[test]
	fn dirty_tracking_follows_save_marker() {
		let mut buffer = TextBuffer::from_str("");
		let mut stack = UndoStack::default();
		assert!(!stack.is_dirty());
		type_char(&mut buffer, &mut stack, Position::new(0, 0), "a");
		assert!(stack.is_dirty());
		stack.mark_saved();
		assert!(!stack.is_dirty());
		type_char(&mut buffer, &mut stack, Position::new(0, 1), "b");
		assert!(stack.is_dirty());
		let step = stack.pop_undo().unwrap();
		buffer.apply_edits(&step.undo_edits);
		assert!(!stack.is_dirty());
	}

	#[test]
	fn history_is_bounded() {
		let mut buffer = TextBuffer::from_str("");
		let mut stack = UndoStack::new(4);
		for i in 0..10 {
			let e = entry(
				&mut buffer,
				vec![TextEdit::insert(Position::new(0, i), "x")],
				EditSource::Command,
			);
			stack.push(e);
		}
		assert_eq!(stack.depth(), 4);
	}

	#[test]
	fn redo_is_dropped_after_a_new_edit() {
		let mut buffer = TextBuffer::from_str("");
		let mut stack = UndoStack::default();
		type_char(&mut buffer, &mut stack, Position::new(0, 0), "a");
		let step = stack.pop_undo().unwrap();
		buffer.apply_edits(&step.undo_edits);
		assert!(stack.can_redo());
		type_char(&mut buffer, &mut stack, Position::new(0, 0), "z");
		assert!(!stack.can_redo());
	}
}
