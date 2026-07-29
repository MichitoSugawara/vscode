//! Cursor movement.

use code_rs_text::indent::{column_from_visual, visual_column};
use code_rs_text::word::{next_word_boundary, prev_word_boundary};
use code_rs_text::{Position, Selection};

use crate::editor::Editor;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
	Left,
	Right,
	Up,
	Down,
	WordLeft,
	WordRight,
	/// Smart home: first non-whitespace character, then column zero.
	LineStart,
	LineEnd,
	DocumentStart,
	DocumentEnd,
	PageUp,
	PageDown,
}

impl Motion {
	/// Vertical motions keep the caret's goal column so walking through short
	/// lines returns to the original column.
	pub fn is_vertical(self) -> bool {
		matches!(
			self,
			Motion::Up | Motion::Down | Motion::PageUp | Motion::PageDown
		)
	}
}

impl Editor {
	/// Moves every cursor. With `extend` the anchors stay put, growing the
	/// selections.
	pub fn move_cursors(&mut self, motion: Motion, extend: bool) -> bool {
		let before = self.selections().to_vec();
		let page = self.view.height.max(1);
		let tab_size = self.options.tab_size();
		let smart_home = self.options.smart_home;

		let mut next = Vec::with_capacity(before.len());
		for selection in &before {
			// Collapsing a selection with a plain arrow key moves to its edge
			// rather than one character further, like every other editor.
			if !extend && !selection.is_empty() && matches!(motion, Motion::Left | Motion::Right) {
				let range = selection.range();
				let target = if motion == Motion::Left {
					range.start
				} else {
					range.end
				};
				next.push(Selection::caret(target));
				continue;
			}

			let (active, goal) = self.target_of(*selection, motion, page, tab_size, smart_home);
			next.push(Selection {
				anchor: if extend { selection.anchor } else { active },
				active,
				goal_column: goal,
			});
		}

		self.set_selections(next);
		self.reveal_caret();
		self.selections() != before
	}

	/// Moves the primary cursor to an absolute position — mouse clicks and
	/// go-to-line.
	pub fn move_to(&mut self, position: Position, extend: bool) {
		let position = self.buffer.clamp(position);
		if extend {
			let anchor = self.primary().anchor;
			self.set_selections(vec![Selection::new(anchor, position)]);
		} else {
			self.set_caret(position);
		}
		self.reveal_caret();
	}

	fn target_of(
		&self,
		selection: Selection,
		motion: Motion,
		page: usize,
		tab_size: usize,
		smart_home: bool,
	) -> (Position, Option<usize>) {
		let active = selection.active;
		let plain = |position: Position| (position, None);

		match motion {
			Motion::Left => plain(self.buffer.position_before(active)),
			Motion::Right => plain(self.buffer.position_after(active)),
			Motion::Up => self.vertical(selection, -1, tab_size),
			Motion::Down => self.vertical(selection, 1, tab_size),
			Motion::PageUp => self.vertical(selection, -(page as isize), tab_size),
			Motion::PageDown => self.vertical(selection, page as isize, tab_size),
			Motion::WordLeft => {
				if active.column == 0 {
					if active.line == 0 {
						plain(Position::ZERO)
					} else {
						let line = active.line - 1;
						plain(Position::new(line, self.buffer.line_len(line)))
					}
				} else {
					let chars = self.buffer.line_chars(active.line);
					plain(Position::new(
						active.line,
						prev_word_boundary(&chars, active.column),
					))
				}
			}
			Motion::WordRight => {
				let len = self.buffer.line_len(active.line);
				if active.column >= len {
					if active.line + 1 < self.buffer.line_count() {
						plain(Position::new(active.line + 1, 0))
					} else {
						plain(Position::new(active.line, len))
					}
				} else {
					let chars = self.buffer.line_chars(active.line);
					plain(Position::new(
						active.line,
						next_word_boundary(&chars, active.column),
					))
				}
			}
			Motion::LineStart => {
				let chars = self.buffer.line_chars(active.line);
				let first = chars.iter().position(|c| !c.is_whitespace()).unwrap_or(0);
				let target = if smart_home && active.column != first {
					first
				} else {
					0
				};
				plain(Position::new(active.line, target))
			}
			Motion::LineEnd => plain(Position::new(active.line, self.buffer.line_len(active.line))),
			Motion::DocumentStart => plain(Position::ZERO),
			Motion::DocumentEnd => {
				let last = self.buffer.last_line();
				plain(Position::new(last, self.buffer.line_len(last)))
			}
		}
	}

	/// Vertical movement preserves the visual column, so walking past short
	/// lines and lines with tabs returns to the original column.
	fn vertical(&self, selection: Selection, delta: isize, tab_size: usize) -> (Position, Option<usize>) {
		let active = selection.active;
		let chars = self.buffer.line_chars(active.line);
		let goal = selection
			.goal_column
			.unwrap_or_else(|| visual_column(&chars, active.column, tab_size));

		let last = self.buffer.last_line() as isize;
		let target = active.line as isize + delta;
		if target < 0 {
			return (Position::ZERO, Some(goal));
		}
		if target > last {
			let line = last as usize;
			return (Position::new(line, self.buffer.line_len(line)), Some(goal));
		}
		let line = target as usize;
		let target_chars = self.buffer.line_chars(line);
		let column = column_from_visual(&target_chars, goal, tab_size);
		(Position::new(line, column), Some(goal))
	}

	/// Adds a cursor one line above or below every existing one.
	pub fn add_cursor_vertically(&mut self, down: bool) -> bool {
		let tab_size = self.options.tab_size();
		let mut added = Vec::new();
		for selection in self.selections() {
			let line = selection.active.line;
			let target = if down {
				if line + 1 >= self.buffer.line_count() {
					continue;
				}
				line + 1
			} else {
				if line == 0 {
					continue;
				}
				line - 1
			};
			let chars = self.buffer.line_chars(line);
			let goal = selection
				.goal_column
				.unwrap_or_else(|| visual_column(&chars, selection.active.column, tab_size));
			let target_chars = self.buffer.line_chars(target);
			let column = column_from_visual(&target_chars, goal, tab_size);
			added.push(Selection {
				anchor: Position::new(target, column),
				active: Position::new(target, column),
				goal_column: Some(goal),
			});
		}
		if added.is_empty() {
			return false;
		}
		let mut all = self.selections().to_vec();
		all.extend(added);
		self.set_selections(all);
		self.reveal_caret();
		true
	}

	/// Jumps to a one-based line number, as typed in the go-to-line box.
	pub fn go_to_line(&mut self, one_based_line: usize) {
		let line = one_based_line.saturating_sub(1).min(self.buffer.last_line());
		let chars = self.buffer.line_chars(line);
		let column = chars.iter().position(|c| !c.is_whitespace()).unwrap_or(0);
		self.set_caret(Position::new(line, column));
		self.reveal_caret();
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
	fn horizontal_movement_crosses_line_boundaries() {
		let mut editor = editor("ab\ncd");
		editor.set_caret(Position::new(0, 2));
		editor.move_cursors(Motion::Right, false);
		assert_eq!(editor.caret(), Position::new(1, 0));
		editor.move_cursors(Motion::Left, false);
		assert_eq!(editor.caret(), Position::new(0, 2));
	}

	#[test]
	fn movement_stops_at_the_document_edges() {
		let mut editor = editor("ab");
		editor.move_cursors(Motion::Left, false);
		assert_eq!(editor.caret(), Position::ZERO);
		editor.set_caret(Position::new(0, 2));
		editor.move_cursors(Motion::Right, false);
		assert_eq!(editor.caret(), Position::new(0, 2));
	}

	#[test]
	fn arrow_keys_collapse_a_selection_to_its_edge() {
		let mut editor = editor("hello world");
		editor.select(Range::line_span(0, 2, 7));
		editor.move_cursors(Motion::Left, false);
		assert_eq!(editor.caret(), Position::new(0, 2));

		editor.select(Range::line_span(0, 2, 7));
		editor.move_cursors(Motion::Right, false);
		assert_eq!(editor.caret(), Position::new(0, 7));
	}

	#[test]
	fn shift_arrow_extends_the_selection() {
		let mut editor = editor("hello");
		editor.set_caret(Position::new(0, 1));
		editor.move_cursors(Motion::Right, true);
		editor.move_cursors(Motion::Right, true);
		assert_eq!(editor.primary().anchor, Position::new(0, 1));
		assert_eq!(editor.primary().active, Position::new(0, 3));
	}

	#[test]
	fn vertical_movement_remembers_the_goal_column() {
		let mut editor = editor("long line here\nsh\nanother long line");
		editor.set_caret(Position::new(0, 12));
		editor.move_cursors(Motion::Down, false);
		assert_eq!(editor.caret(), Position::new(1, 2));
		editor.move_cursors(Motion::Down, false);
		assert_eq!(editor.caret(), Position::new(2, 12));
	}

	#[test]
	fn vertical_movement_accounts_for_tabs() {
		let mut editor = editor("\t\tvalue\n        value");
		editor.set_caret(Position::new(0, 3));
		editor.move_cursors(Motion::Down, false);
		// Two tabs are eight columns wide, so the caret lands after the spaces.
		assert_eq!(editor.caret(), Position::new(1, 9));
	}

	#[test]
	fn vertical_movement_clamps_at_the_edges() {
		let mut editor = editor("one\ntwo");
		editor.set_caret(Position::new(0, 2));
		editor.move_cursors(Motion::Up, false);
		assert_eq!(editor.caret(), Position::ZERO);
		editor.set_caret(Position::new(1, 1));
		editor.move_cursors(Motion::Down, false);
		assert_eq!(editor.caret(), Position::new(1, 3));
	}

	#[test]
	fn word_movement() {
		let mut editor = editor("let value = compute(x);");
		editor.set_caret(Position::ZERO);
		editor.move_cursors(Motion::WordRight, false);
		assert_eq!(editor.caret(), Position::new(0, 3));
		editor.move_cursors(Motion::WordRight, false);
		assert_eq!(editor.caret(), Position::new(0, 9));
		editor.move_cursors(Motion::WordLeft, false);
		assert_eq!(editor.caret(), Position::new(0, 4));
	}

	#[test]
	fn word_movement_wraps_lines() {
		let mut editor = editor("one\ntwo");
		editor.set_caret(Position::new(0, 3));
		editor.move_cursors(Motion::WordRight, false);
		assert_eq!(editor.caret(), Position::new(1, 0));
		editor.move_cursors(Motion::WordLeft, false);
		assert_eq!(editor.caret(), Position::new(0, 3));
	}

	#[test]
	fn smart_home_toggles_between_indent_and_column_zero() {
		let mut editor = editor("    indented");
		editor.set_caret(Position::new(0, 8));
		editor.move_cursors(Motion::LineStart, false);
		assert_eq!(editor.caret(), Position::new(0, 4));
		editor.move_cursors(Motion::LineStart, false);
		assert_eq!(editor.caret(), Position::new(0, 0));
		editor.move_cursors(Motion::LineStart, false);
		assert_eq!(editor.caret(), Position::new(0, 4));
	}

	#[test]
	fn line_and_document_boundaries() {
		let mut editor = editor("alpha\nbeta\ngamma");
		editor.set_caret(Position::new(1, 2));
		editor.move_cursors(Motion::LineEnd, false);
		assert_eq!(editor.caret(), Position::new(1, 4));
		editor.move_cursors(Motion::DocumentEnd, false);
		assert_eq!(editor.caret(), Position::new(2, 5));
		editor.move_cursors(Motion::DocumentStart, false);
		assert_eq!(editor.caret(), Position::ZERO);
	}

	#[test]
	fn page_movement_uses_the_viewport_height() {
		let text: String = (0..100).map(|i| format!("line {i}\n")).collect();
		let mut editor = editor(&text);
		editor.set_caret(Position::new(50, 0));
		editor.move_cursors(Motion::PageUp, false);
		assert_eq!(editor.caret().line, 40);
		editor.move_cursors(Motion::PageDown, false);
		assert_eq!(editor.caret().line, 50);
	}

	#[test]
	fn every_cursor_moves() {
		let mut editor = editor("aaa\nbbb\nccc");
		editor.set_selections(vec![
			Selection::caret(Position::new(0, 0)),
			Selection::caret(Position::new(1, 0)),
		]);
		editor.move_cursors(Motion::Right, false);
		let carets: Vec<Position> = editor.selections().iter().map(|s| s.active).collect();
		assert_eq!(carets, vec![Position::new(0, 1), Position::new(1, 1)]);
	}

	#[test]
	fn add_cursor_below_and_above() {
		let mut editor = editor("aaa\nbbb\nccc");
		editor.set_caret(Position::new(1, 2));
		assert!(editor.add_cursor_vertically(true));
		assert_eq!(editor.selections().len(), 2);
		assert_eq!(editor.selections()[1].active, Position::new(2, 2));

		editor.set_caret(Position::new(0, 1));
		assert!(!editor.add_cursor_vertically(false));
	}

	#[test]
	fn go_to_line_lands_on_the_first_real_character() {
		let mut editor = editor("one\n    two\nthree");
		editor.go_to_line(2);
		assert_eq!(editor.caret(), Position::new(1, 4));
		editor.go_to_line(9999);
		assert_eq!(editor.caret().line, 2);
		editor.go_to_line(0);
		assert_eq!(editor.caret().line, 0);
	}

	#[test]
	fn moving_reports_whether_anything_changed() {
		let mut editor = editor("abc");
		editor.set_caret(Position::ZERO);
		assert!(editor.move_cursors(Motion::Right, false));
		editor.set_caret(Position::ZERO);
		assert!(!editor.move_cursors(Motion::Left, false));
	}
}
