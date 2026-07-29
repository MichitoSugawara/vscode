//! Editing operations: typing, deleting, indenting and the line commands.

use code_rs_text::indent::{leading_whitespace, visual_column};
use code_rs_text::word::{next_word_boundary, prev_word_boundary};
use code_rs_text::{EditSource, Position, Range, Selection, TextEdit};

use crate::editor::{Editor, SelectionAfter};

impl Editor {
	/// One indentation level of literal text.
	pub fn indent_unit(&self) -> String {
		self.options.indent.unit()
	}

	/// Merged, sorted line ranges covered by the cursors. A selection that ends
	/// at column zero does not claim the line it stops on.
	pub fn line_blocks(&self) -> Vec<(usize, usize)> {
		let mut blocks: Vec<(usize, usize)> = Vec::new();
		for selection in self.selections() {
			let range = selection.range();
			let start = range.start.line;
			let end = if range.end.line > range.start.line && range.end.column == 0 {
				range.end.line - 1
			} else {
				range.end.line
			};
			match blocks.last_mut() {
				Some(last) if start <= last.1 + 1 => last.1 = last.1.max(end),
				_ => blocks.push((start, end)),
			}
		}
		blocks
	}

	// -- typing ------------------------------------------------------------

	/// Inserts text at every cursor, replacing any selection.
	pub fn insert_text(&mut self, text: &str) -> bool {
		if text.is_empty() {
			return false;
		}
		if self.options.auto_closing_brackets && text.chars().count() == 1 {
			let ch = text.chars().next().expect("one char");
			if let Some(handled) = self.try_auto_close(ch) {
				return handled;
			}
		}
		let source = if text.chars().count() == 1 && !self.has_selection() {
			EditSource::Typing
		} else {
			EditSource::Command
		};
		let edits = self
			.selections()
			.iter()
			.map(|selection| TextEdit::replace(selection.range(), text))
			.collect();
		self.apply(edits, SelectionAfter::AtEditEnd, source)
	}

	/// Handles the bracket and quote pairing rules. Returns `None` when the
	/// character should just be inserted normally.
	fn try_auto_close(&mut self, ch: char) -> Option<bool> {
		let pairs = self.language().get().auto_closing;
		if pairs.is_empty() {
			return None;
		}

		// Typing the closing character right before an identical one steps over
		// it instead of inserting a second one.
		if self.options.auto_closing_overtype
			&& pairs.iter().any(|(_, close)| *close == ch)
			&& self
				.selections()
				.iter()
				.all(|selection| selection.is_empty() && self.buffer.char_at(selection.active) == Some(ch))
		{
			let moved: Vec<Selection> = self
				.selections()
				.iter()
				.map(|selection| Selection::caret(self.buffer.position_after(selection.active)))
				.collect();
			self.set_selections(moved);
			self.reveal_caret();
			return Some(true);
		}

		let (open, close) = pairs.iter().copied().find(|(open, _)| *open == ch)?;

		if self.has_selection() {
			// Wrap each selection in the pair, keeping the original text
			// selected inside it.
			let edits: Vec<TextEdit> = self
				.selections()
				.iter()
				.map(|selection| {
					let inner = self.buffer.text_in(selection.range());
					TextEdit::replace(selection.range(), format!("{open}{inner}{close}"))
				})
				.collect();
			if !self.apply(edits, SelectionAfter::Mapped, EditSource::Command) {
				return Some(false);
			}
			let inner: Vec<Selection> = self
				.selections()
				.iter()
				.map(|selection| {
					let range = selection.range();
					Selection::new(
						self.buffer.position_after(range.start),
						self.buffer.position_before(range.end),
					)
				})
				.collect();
			self.finish_with_selections(inner);
			return Some(true);
		}

		// Only auto-close when the caret is at the end of the line or before
		// whitespace or a closing bracket; otherwise the user is editing
		// existing text and a stray bracket would be in the way.
		let should_close = self.selections().iter().all(|selection| {
			let caret = selection.active;
			match self.buffer.char_at(caret) {
				None => true,
				Some(next) => {
					next.is_whitespace() || pairs.iter().any(|(_, close)| *close == next) || next == ','
				}
			}
		});
		if !should_close {
			return None;
		}
		// `don't` — an apostrophe after a word character is not a quote.
		if open == close {
			let after_word = self.selections().iter().any(|selection| {
				let caret = selection.active;
				caret.column > 0
					&& self
						.buffer
						.char_at(Position::new(caret.line, caret.column - 1))
						.is_some_and(|c| c.is_alphanumeric())
			});
			if after_word {
				return None;
			}
		}

		let edits: Vec<TextEdit> = self
			.selections()
			.iter()
			.map(|selection| TextEdit::replace(selection.range(), format!("{open}{close}")))
			.collect();
		if !self.apply(edits, SelectionAfter::AtEditEnd, EditSource::Command) {
			return Some(false);
		}
		let between: Vec<Selection> = self
			.selections()
			.iter()
			.map(|selection| Selection::caret(self.buffer.position_before(selection.active)))
			.collect();
		self.finish_with_selections(between);
		Some(true)
	}

	/// Enter: keeps the current indentation, adds a level after an opening
	/// bracket, and opens a body when the caret sits between a pair.
	pub fn insert_newline(&mut self) -> bool {
		let unit = self.indent_unit();
		let mut edits = Vec::with_capacity(self.selections().len());
		let mut single_body: Option<(usize, usize)> = None;

		for (index, selection) in self.selections().iter().enumerate() {
			let range = selection.range();
			let line_text = self.buffer.line_text(range.start.line);
			let chars: Vec<char> = line_text.chars().collect();
			let indent: String = if self.options.auto_indent {
				let limit = range.start.column.min(chars.len());
				leading_whitespace(&chars[..limit].iter().collect::<String>()).to_owned()
			} else {
				String::new()
			};

			let previous = chars[..range.start.column.min(chars.len())]
				.iter()
				.rev()
				.find(|c| !c.is_whitespace())
				.copied();
			let brackets = self.language().get().brackets;
			let opened = self.options.auto_indent
				&& previous.is_some_and(|c| brackets.iter().any(|(open, _)| *open == c));
			let closes = opened
				&& self.buffer.char_at(range.end).is_some_and(|next| {
					brackets
						.iter()
						.any(|(open, close)| Some(*open) == previous && *close == next)
				});

			let inner_indent = if opened {
				format!("{indent}{unit}")
			} else {
				indent.clone()
			};
			let mut text = format!("\n{inner_indent}");
			if closes && self.selections().len() == 1 {
				text.push('\n');
				text.push_str(&indent);
				single_body = Some((range.start.line + 1, inner_indent.chars().count()));
			}
			let _ = index;
			edits.push(TextEdit::replace(range, text));
		}

		if !self.apply(edits, SelectionAfter::AtEditEnd, EditSource::Command) {
			return false;
		}
		if let Some((line, column)) = single_body {
			self.finish_with_selections(vec![Selection::caret(Position::new(line, column))]);
		}
		true
	}

	// -- indentation -------------------------------------------------------

	/// Tab: indents the selected lines, or inserts up to the next tab stop.
	pub fn indent_or_insert_tab(&mut self) -> bool {
		let spans_lines = self.selections().iter().any(|selection| {
			let range = selection.range();
			range.end.line > range.start.line
		});
		if spans_lines {
			return self.indent_lines();
		}

		let tab_size = self.options.tab_size();
		let style = self.options.indent;
		let edits: Vec<TextEdit> = self
			.selections()
			.iter()
			.map(|selection| {
				let range = selection.range();
				let text = if style.use_spaces {
					let chars = self.buffer.line_chars(range.start.line);
					let column = visual_column(&chars, range.start.column, tab_size);
					let width = style.size.max(1);
					" ".repeat(width - (column % width))
				} else {
					"\t".to_owned()
				};
				TextEdit::replace(range, text)
			})
			.collect();
		self.apply(edits, SelectionAfter::AtEditEnd, EditSource::Command)
	}

	pub fn indent_lines(&mut self) -> bool {
		let unit = self.indent_unit();
		let mut edits = Vec::new();
		for (first, last) in self.line_blocks() {
			for line in first..=last.min(self.buffer.last_line()) {
				if self.buffer.line_len(line) == 0 {
					continue;
				}
				edits.push(TextEdit::insert(Position::new(line, 0), unit.clone()));
			}
		}
		self.apply(edits, SelectionAfter::Mapped, EditSource::Command)
	}

	pub fn outdent_lines(&mut self) -> bool {
		let size = self.options.indent.size.max(1);
		let mut edits = Vec::new();
		for (first, last) in self.line_blocks() {
			for line in first..=last.min(self.buffer.last_line()) {
				let text = self.buffer.line_text(line);
				let prefix = leading_whitespace(&text);
				if prefix.is_empty() {
					continue;
				}
				let remove = if prefix.starts_with('\t') {
					1
				} else {
					prefix.chars().take_while(|c| *c == ' ').count().min(size)
				};
				if remove > 0 {
					edits.push(TextEdit::delete(Range::line_span(line, 0, remove)));
				}
			}
		}
		self.apply(edits, SelectionAfter::Mapped, EditSource::Command)
	}

	// -- deletion ----------------------------------------------------------

	pub fn delete_backward(&mut self) -> bool {
		let pairs = self.language().get().auto_closing;
		let smart = self.options.smart_backspace && self.options.indent.use_spaces;
		let size = self.options.indent.size.max(1);
		let mut edits = Vec::new();
		let mut single_char = true;

		for selection in self.selections() {
			if !selection.is_empty() {
				edits.push(TextEdit::delete(selection.range()));
				single_char = false;
				continue;
			}
			let caret = selection.active;
			if caret.column == 0 {
				if caret.line == 0 {
					continue;
				}
				let previous = caret.line - 1;
				edits.push(TextEdit::delete(Range::new(
					Position::new(previous, self.buffer.line_len(previous)),
					caret,
				)));
				single_char = false;
				continue;
			}

			let before = self.buffer.char_at(Position::new(caret.line, caret.column - 1));
			let after = self.buffer.char_at(caret);
			if let (Some(before), Some(after)) = (before, after) {
				if pairs
					.iter()
					.any(|(open, close)| *open == before && *close == after)
				{
					edits.push(TextEdit::delete(Range::line_span(
						caret.line,
						caret.column - 1,
						caret.column + 1,
					)));
					single_char = false;
					continue;
				}
			}

			if smart {
				let chars = self.buffer.line_chars(caret.line);
				if chars[..caret.column].iter().all(|c| *c == ' ') {
					let remainder = caret.column % size;
					let back = if remainder == 0 { size } else { remainder }.min(caret.column);
					if back > 1 {
						single_char = false;
					}
					edits.push(TextEdit::delete(Range::line_span(
						caret.line,
						caret.column - back,
						caret.column,
					)));
					continue;
				}
			}

			edits.push(TextEdit::delete(Range::line_span(
				caret.line,
				caret.column - 1,
				caret.column,
			)));
		}

		let source = if single_char && edits.len() == 1 {
			EditSource::Deleting
		} else {
			EditSource::Command
		};
		self.apply(edits, SelectionAfter::AtEditEnd, source)
	}

	pub fn delete_forward(&mut self) -> bool {
		let mut edits = Vec::new();
		for selection in self.selections() {
			if !selection.is_empty() {
				edits.push(TextEdit::delete(selection.range()));
				continue;
			}
			let caret = selection.active;
			let line_len = self.buffer.line_len(caret.line);
			if caret.column >= line_len {
				if caret.line + 1 >= self.buffer.line_count() {
					continue;
				}
				edits.push(TextEdit::delete(Range::new(
					caret,
					Position::new(caret.line + 1, 0),
				)));
			} else {
				edits.push(TextEdit::delete(Range::line_span(
					caret.line,
					caret.column,
					caret.column + 1,
				)));
			}
		}
		self.apply(edits, SelectionAfter::AtEditEnd, EditSource::Command)
	}

	pub fn delete_word_backward(&mut self) -> bool {
		let mut edits = Vec::new();
		for selection in self.selections() {
			if !selection.is_empty() {
				edits.push(TextEdit::delete(selection.range()));
				continue;
			}
			let caret = selection.active;
			if caret.column == 0 {
				if caret.line == 0 {
					continue;
				}
				let previous = caret.line - 1;
				edits.push(TextEdit::delete(Range::new(
					Position::new(previous, self.buffer.line_len(previous)),
					caret,
				)));
				continue;
			}
			let chars = self.buffer.line_chars(caret.line);
			let start = prev_word_boundary(&chars, caret.column);
			edits.push(TextEdit::delete(Range::line_span(
				caret.line,
				start,
				caret.column,
			)));
		}
		self.apply(edits, SelectionAfter::AtEditEnd, EditSource::Command)
	}

	pub fn delete_word_forward(&mut self) -> bool {
		let mut edits = Vec::new();
		for selection in self.selections() {
			if !selection.is_empty() {
				edits.push(TextEdit::delete(selection.range()));
				continue;
			}
			let caret = selection.active;
			let line_len = self.buffer.line_len(caret.line);
			if caret.column >= line_len {
				if caret.line + 1 >= self.buffer.line_count() {
					continue;
				}
				edits.push(TextEdit::delete(Range::new(
					caret,
					Position::new(caret.line + 1, 0),
				)));
				continue;
			}
			let chars = self.buffer.line_chars(caret.line);
			let end = next_word_boundary(&chars, caret.column);
			edits.push(TextEdit::delete(Range::line_span(caret.line, caret.column, end)));
		}
		self.apply(edits, SelectionAfter::AtEditEnd, EditSource::Command)
	}

	// -- line commands -----------------------------------------------------

	pub fn delete_lines(&mut self) -> bool {
		let last_line = self.buffer.last_line();
		let mut edits = Vec::new();
		for (first, last) in self.line_blocks() {
			let last = last.min(last_line);
			let range = if last < last_line {
				Range::new(Position::new(first, 0), Position::new(last + 1, 0))
			} else if first > 0 {
				Range::new(
					Position::new(first - 1, self.buffer.line_len(first - 1)),
					Position::new(last, self.buffer.line_len(last)),
				)
			} else {
				Range::new(Position::ZERO, Position::new(last, self.buffer.line_len(last)))
			};
			edits.push(TextEdit::delete(range));
		}
		self.apply(edits, SelectionAfter::AtEditEnd, EditSource::Command)
	}

	/// Copy Line Up / Down. The cursor follows the copy, as in VS Code.
	pub fn duplicate_lines(&mut self, down: bool) -> bool {
		let mut edits = Vec::new();
		for (first, last) in self.line_blocks() {
			let last = last.min(self.buffer.last_line());
			let block: Vec<String> = (first..=last).map(|line| self.buffer.line_text(line)).collect();
			let text = block.join("\n");
			if down {
				// Insert above so the cursors, which shift with the text, end up
				// on the lower of the two copies.
				edits.push(TextEdit::insert(Position::new(first, 0), format!("{text}\n")));
			} else {
				edits.push(TextEdit::insert(
					Position::new(last, self.buffer.line_len(last)),
					format!("\n{text}"),
				));
			}
		}
		self.apply(edits, SelectionAfter::Mapped, EditSource::Command)
	}

	/// Alt+Up / Alt+Down: swap the selected lines with their neighbour.
	pub fn move_lines(&mut self, up: bool) -> bool {
		let last_line = self.buffer.last_line();
		let mut edits = Vec::new();
		let mut moved_blocks = Vec::new();

		for (first, last) in self.line_blocks() {
			let last = last.min(last_line);
			if up {
				if first == 0 || moved_blocks.iter().any(|(_, end)| *end >= first - 1) {
					continue;
				}
				let mut lines: Vec<String> = (first..=last).map(|l| self.buffer.line_text(l)).collect();
				lines.push(self.buffer.line_text(first - 1));
				edits.push(TextEdit::replace(
					Range::new(
						Position::new(first - 1, 0),
						Position::new(last, self.buffer.line_len(last)),
					),
					lines.join("\n"),
				));
			} else {
				if last >= last_line {
					continue;
				}
				let mut lines = vec![self.buffer.line_text(last + 1)];
				lines.extend((first..=last).map(|l| self.buffer.line_text(l)));
				edits.push(TextEdit::replace(
					Range::new(
						Position::new(first, 0),
						Position::new(last + 1, self.buffer.line_len(last + 1)),
					),
					lines.join("\n"),
				));
			}
			moved_blocks.push((first, last));
		}

		if edits.is_empty() {
			return false;
		}
		let shifted: Vec<Selection> = self
			.selections()
			.iter()
			.map(|selection| {
				let in_block = moved_blocks.iter().any(|(first, last)| {
					selection.range().start.line >= *first && selection.range().end.line <= *last
				});
				if !in_block {
					return *selection;
				}
				let shift = |position: Position| {
					if up {
						Position::new(position.line.saturating_sub(1), position.column)
					} else {
						Position::new(position.line + 1, position.column)
					}
				};
				Selection::new(shift(selection.anchor), shift(selection.active))
			})
			.collect();

		if !self.apply(edits, SelectionAfter::Mapped, EditSource::Command) {
			return false;
		}
		self.finish_with_selections(shifted);
		true
	}

	/// Toggles `//`-style comments over the selected lines.
	pub fn toggle_line_comment(&mut self) -> bool {
		let Some(prefix) = self.language().get().line_comment else {
			return false;
		};
		let last_line = self.buffer.last_line();
		let mut lines = Vec::new();
		for (first, last) in self.line_blocks() {
			for line in first..=last.min(last_line) {
				lines.push(line);
			}
		}
		let content: Vec<usize> = lines
			.iter()
			.copied()
			.filter(|line| !self.buffer.line_text(*line).trim().is_empty())
			.collect();
		let targets = if content.is_empty() { lines } else { content };
		if targets.is_empty() {
			return false;
		}

		let all_commented = targets
			.iter()
			.all(|line| self.buffer.line_text(*line).trim_start().starts_with(prefix));

		let mut edits = Vec::new();
		if all_commented {
			for line in targets {
				let text = self.buffer.line_text(line);
				let indent = text.chars().take_while(|c| c.is_whitespace()).count();
				let mut width = prefix.chars().count();
				// Remove the single space we insert when commenting.
				if text.chars().nth(indent + width) == Some(' ') {
					width += 1;
				}
				edits.push(TextEdit::delete(Range::line_span(line, indent, indent + width)));
			}
		} else {
			let column = targets
				.iter()
				.map(|line| {
					let text = self.buffer.line_text(*line);
					text.chars().take_while(|c| c.is_whitespace()).count()
				})
				.min()
				.unwrap_or(0);
			for line in targets {
				edits.push(TextEdit::insert(
					Position::new(line, column.min(self.buffer.line_len(line))),
					format!("{prefix} "),
				));
			}
		}
		self.apply(edits, SelectionAfter::Mapped, EditSource::Command)
	}

	/// Expands every selection to cover whole lines.
	pub fn select_lines(&mut self) -> bool {
		let last_line = self.buffer.last_line();
		let selections: Vec<Selection> = self
			.line_blocks()
			.into_iter()
			.map(|(first, last)| {
				let end = if last < last_line {
					Position::new(last + 1, 0)
				} else {
					Position::new(last, self.buffer.line_len(last))
				};
				Selection::new(Position::new(first, 0), end)
			})
			.collect();
		if selections.is_empty() {
			return false;
		}
		self.set_selections(selections);
		true
	}

	// -- clipboard ---------------------------------------------------------

	/// Removes the selected text (or the whole line) and returns it.
	pub fn cut(&mut self) -> String {
		let text = self.selected_text();
		if self.has_selection() {
			let edits = self
				.selections()
				.iter()
				.map(|selection| TextEdit::delete(selection.range()))
				.collect();
			self.apply(edits, SelectionAfter::AtEditEnd, EditSource::Command);
		} else {
			self.delete_lines();
		}
		text
	}

	/// Inserts clipboard text. When the clipboard holds exactly one line per
	/// cursor, each cursor gets its own line.
	pub fn paste(&mut self, text: &str) -> bool {
		if text.is_empty() {
			return false;
		}
		let cursors = self.selections().len();
		let lines: Vec<&str> = text.split('\n').collect();
		let distribute = cursors > 1 && lines.len() == cursors;

		let edits: Vec<TextEdit> = self
			.selections()
			.iter()
			.enumerate()
			.map(|(index, selection)| {
				let piece = if distribute { lines[index] } else { text };
				TextEdit::replace(selection.range(), piece)
			})
			.collect();
		self.apply(edits, SelectionAfter::AtEditEnd, EditSource::Command)
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use code_rs_syntax::language_by_id;

	fn rust_editor(text: &str) -> Editor {
		let mut editor = Editor::new(
			code_rs_text::TextBuffer::from_str(text),
			language_by_id("rust").unwrap(),
		);
		editor.view.resize(20, 80);
		editor.options.indent = code_rs_text::IndentStyle::spaces(4);
		editor
	}

	#[test]
	fn typing_inserts_at_every_cursor() {
		let mut editor = rust_editor("ab\ncd");
		editor.set_selections(vec![
			Selection::caret(Position::new(0, 1)),
			Selection::caret(Position::new(1, 1)),
		]);
		editor.insert_text("X");
		assert_eq!(editor.buffer.text(), "aXb\ncXd");
	}

	#[test]
	fn typing_replaces_the_selection() {
		let mut editor = rust_editor("hello world");
		editor.select(Range::line_span(0, 0, 5));
		editor.insert_text("bye");
		assert_eq!(editor.buffer.text(), "bye world");
		assert_eq!(editor.caret(), Position::new(0, 3));
	}

	#[test]
	fn brackets_auto_close_at_the_end_of_a_line() {
		let mut editor = rust_editor("fn main() ");
		editor.set_caret(Position::new(0, 10));
		editor.insert_text("{");
		assert_eq!(editor.buffer.text(), "fn main() {}");
		assert_eq!(editor.caret(), Position::new(0, 11));
	}

	#[test]
	fn brackets_do_not_auto_close_before_a_word() {
		let mut editor = rust_editor("value");
		editor.set_caret(Position::ZERO);
		editor.insert_text("(");
		assert_eq!(editor.buffer.text(), "(value");
	}

	#[test]
	fn typing_a_closing_bracket_steps_over_the_auto_inserted_one() {
		let mut editor = rust_editor("");
		editor.insert_text("(");
		assert_eq!(editor.buffer.text(), "()");
		editor.insert_text(")");
		assert_eq!(editor.buffer.text(), "()");
		assert_eq!(editor.caret(), Position::new(0, 2));
	}

	#[test]
	fn typing_a_bracket_with_a_selection_wraps_it() {
		let mut editor = rust_editor("value");
		editor.select(Range::line_span(0, 0, 5));
		editor.insert_text("(");
		assert_eq!(editor.buffer.text(), "(value)");
		assert_eq!(editor.selected_text(), "value");
	}

	#[test]
	fn quotes_do_not_close_after_a_word_character() {
		let mut editor = rust_editor("dont");
		editor.set_caret(Position::new(0, 4));
		// Rust's auto-closing pairs deliberately exclude the apostrophe, so a
		// double quote is the interesting case here.
		editor.insert_text("\"");
		assert_eq!(editor.buffer.text(), "dont\"");
	}

	#[test]
	fn enter_keeps_the_current_indentation() {
		let mut editor = rust_editor("    let x = 1;");
		editor.set_caret(Position::new(0, 14));
		editor.insert_newline();
		assert_eq!(editor.buffer.text(), "    let x = 1;\n    ");
		assert_eq!(editor.caret(), Position::new(1, 4));
	}

	#[test]
	fn enter_after_an_opening_brace_adds_a_level() {
		let mut editor = rust_editor("fn main() {");
		editor.set_caret(Position::new(0, 11));
		editor.insert_newline();
		assert_eq!(editor.buffer.text(), "fn main() {\n    ");
		assert_eq!(editor.caret(), Position::new(1, 4));
	}

	#[test]
	fn enter_between_braces_opens_a_body() {
		let mut editor = rust_editor("fn main() {}");
		editor.set_caret(Position::new(0, 11));
		editor.insert_newline();
		assert_eq!(editor.buffer.text(), "fn main() {\n    \n}");
		assert_eq!(editor.caret(), Position::new(1, 4));
	}

	#[test]
	fn tab_inserts_up_to_the_next_stop() {
		let mut editor = rust_editor("ab");
		editor.set_caret(Position::new(0, 2));
		editor.indent_or_insert_tab();
		assert_eq!(editor.buffer.text(), "ab  ");
	}

	#[test]
	fn tab_indents_a_multi_line_selection() {
		let mut editor = rust_editor("a\nb\nc");
		editor.select(Range::new(Position::new(0, 0), Position::new(2, 1)));
		editor.indent_or_insert_tab();
		assert_eq!(editor.buffer.text(), "    a\n    b\n    c");
		// The selection still covers the same text.
		assert_eq!(editor.selected_text(), "a\n    b\n    c");
	}

	#[test]
	fn outdent_removes_one_level_and_stops_at_zero() {
		let mut editor = rust_editor("        a\n  b\nc");
		editor.select(Range::new(Position::new(0, 0), Position::new(2, 1)));
		editor.outdent_lines();
		assert_eq!(editor.buffer.text(), "    a\nb\nc");
		editor.outdent_lines();
		assert_eq!(editor.buffer.text(), "a\nb\nc");
	}

	#[test]
	fn outdent_handles_tab_indentation() {
		let mut editor = rust_editor("\t\tvalue");
		editor.options.indent = code_rs_text::IndentStyle::tabs(4);
		editor.set_caret(Position::new(0, 0));
		editor.outdent_lines();
		assert_eq!(editor.buffer.text(), "\tvalue");
	}

	#[test]
	fn backspace_deletes_one_character_and_merges_undo() {
		let mut editor = rust_editor("abc");
		editor.set_caret(Position::new(0, 3));
		editor.delete_backward();
		editor.delete_backward();
		assert_eq!(editor.buffer.text(), "a");
		assert!(editor.undo());
		assert_eq!(editor.buffer.text(), "abc");
	}

	#[test]
	fn backspace_joins_lines() {
		let mut editor = rust_editor("ab\ncd");
		editor.set_caret(Position::new(1, 0));
		editor.delete_backward();
		assert_eq!(editor.buffer.text(), "abcd");
		assert_eq!(editor.caret(), Position::new(0, 2));
	}

	#[test]
	fn backspace_removes_a_whole_indent_level() {
		let mut editor = rust_editor("        x");
		editor.set_caret(Position::new(0, 8));
		editor.delete_backward();
		assert_eq!(editor.buffer.text(), "    x");
	}

	#[test]
	fn backspace_removes_both_halves_of_an_auto_closed_pair() {
		let mut editor = rust_editor("");
		editor.insert_text("(");
		editor.delete_backward();
		assert_eq!(editor.buffer.text(), "");
	}

	#[test]
	fn delete_forward_joins_and_removes() {
		let mut editor = rust_editor("ab\ncd");
		editor.set_caret(Position::new(0, 2));
		editor.delete_forward();
		assert_eq!(editor.buffer.text(), "abcd");
		editor.set_caret(Position::new(0, 0));
		editor.delete_forward();
		assert_eq!(editor.buffer.text(), "bcd");
	}

	#[test]
	fn delete_word_in_both_directions() {
		let mut editor = rust_editor("alpha beta gamma");
		editor.set_caret(Position::new(0, 10));
		editor.delete_word_backward();
		assert_eq!(editor.buffer.text(), "alpha  gamma");
		editor.set_caret(Position::new(0, 0));
		editor.delete_word_forward();
		assert_eq!(editor.buffer.text(), "  gamma");
	}

	#[test]
	fn delete_line_removes_the_terminator_too() {
		let mut editor = rust_editor("one\ntwo\nthree");
		editor.set_caret(Position::new(1, 1));
		editor.delete_lines();
		assert_eq!(editor.buffer.text(), "one\nthree");
	}

	#[test]
	fn delete_last_line_removes_the_preceding_break() {
		let mut editor = rust_editor("one\ntwo");
		editor.set_caret(Position::new(1, 0));
		editor.delete_lines();
		assert_eq!(editor.buffer.text(), "one");
	}

	#[test]
	fn duplicate_line_down_and_up() {
		let mut editor = rust_editor("one\ntwo");
		editor.set_caret(Position::new(0, 1));
		editor.duplicate_lines(true);
		assert_eq!(editor.buffer.text(), "one\none\ntwo");
		assert_eq!(editor.caret(), Position::new(1, 1));

		let mut editor = rust_editor("one\ntwo");
		editor.set_caret(Position::new(1, 1));
		editor.duplicate_lines(false);
		assert_eq!(editor.buffer.text(), "one\ntwo\ntwo");
		assert_eq!(editor.caret(), Position::new(1, 1));
	}

	#[test]
	fn move_line_up_and_down() {
		let mut editor = rust_editor("one\ntwo\nthree");
		editor.set_caret(Position::new(1, 1));
		editor.move_lines(true);
		assert_eq!(editor.buffer.text(), "two\none\nthree");
		assert_eq!(editor.caret(), Position::new(0, 1));

		editor.move_lines(false);
		assert_eq!(editor.buffer.text(), "one\ntwo\nthree");
		assert_eq!(editor.caret(), Position::new(1, 1));
	}

	#[test]
	fn move_line_stops_at_the_edges() {
		let mut editor = rust_editor("one\ntwo");
		editor.set_caret(Position::new(0, 0));
		assert!(!editor.move_lines(true));
		editor.set_caret(Position::new(1, 0));
		assert!(!editor.move_lines(false));
	}

	#[test]
	fn move_a_multi_line_block() {
		let mut editor = rust_editor("a\nb\nc\nd");
		editor.select(Range::new(Position::new(1, 0), Position::new(2, 1)));
		editor.move_lines(false);
		assert_eq!(editor.buffer.text(), "a\nd\nb\nc");
	}

	#[test]
	fn toggle_line_comment_adds_and_removes() {
		let mut editor = rust_editor("    let a = 1;\n    let b = 2;");
		editor.select(Range::new(Position::new(0, 0), Position::new(1, 5)));
		editor.toggle_line_comment();
		assert_eq!(editor.buffer.text(), "    // let a = 1;\n    // let b = 2;");
		editor.toggle_line_comment();
		assert_eq!(editor.buffer.text(), "    let a = 1;\n    let b = 2;");
	}

	#[test]
	fn toggle_comment_uses_the_shallowest_indentation() {
		let mut editor = rust_editor("  a\n      b");
		editor.select(Range::new(Position::new(0, 0), Position::new(1, 7)));
		editor.toggle_line_comment();
		// The marker goes at the shallowest indent, keeping relative indentation.
		assert_eq!(editor.buffer.text(), "  // a\n  //     b");
	}

	#[test]
	fn toggle_comment_skips_blank_lines() {
		let mut editor = rust_editor("a\n\nb");
		editor.select(Range::new(Position::new(0, 0), Position::new(2, 1)));
		editor.toggle_line_comment();
		assert_eq!(editor.buffer.text(), "// a\n\n// b");
	}

	#[test]
	fn languages_without_line_comments_do_nothing() {
		let mut editor = Editor::from_text("plain text");
		assert!(!editor.toggle_line_comment());
	}

	#[test]
	fn select_line_expands_to_the_whole_line() {
		let mut editor = rust_editor("one\ntwo\nthree");
		editor.set_caret(Position::new(1, 2));
		editor.select_lines();
		assert_eq!(editor.selected_text(), "two\n");
	}

	#[test]
	fn cut_without_a_selection_takes_the_line() {
		let mut editor = rust_editor("one\ntwo");
		editor.set_caret(Position::new(0, 1));
		let cut = editor.cut();
		assert_eq!(cut, "one\n");
		assert_eq!(editor.buffer.text(), "two");
	}

	#[test]
	fn cut_with_a_selection_takes_the_selection() {
		let mut editor = rust_editor("hello world");
		editor.select(Range::line_span(0, 0, 6));
		assert_eq!(editor.cut(), "hello ");
		assert_eq!(editor.buffer.text(), "world");
	}

	#[test]
	fn paste_inserts_at_the_caret() {
		let mut editor = rust_editor("ac");
		editor.set_caret(Position::new(0, 1));
		editor.paste("b");
		assert_eq!(editor.buffer.text(), "abc");
	}

	#[test]
	fn paste_distributes_one_line_per_cursor() {
		let mut editor = rust_editor("1\n2");
		editor.set_selections(vec![
			Selection::caret(Position::new(0, 1)),
			Selection::caret(Position::new(1, 1)),
		]);
		editor.paste("a\nb");
		assert_eq!(editor.buffer.text(), "1a\n2b");
	}

	#[test]
	fn paste_of_a_different_shape_goes_to_every_cursor() {
		let mut editor = rust_editor("1\n2");
		editor.set_selections(vec![
			Selection::caret(Position::new(0, 1)),
			Selection::caret(Position::new(1, 1)),
		]);
		editor.paste("xy");
		assert_eq!(editor.buffer.text(), "1xy\n2xy");
	}

	#[test]
	fn line_blocks_merge_adjacent_selections() {
		let mut editor = rust_editor("a\nb\nc\nd\ne");
		editor.set_selections(vec![
			Selection::caret(Position::new(0, 0)),
			Selection::caret(Position::new(1, 0)),
			Selection::caret(Position::new(4, 0)),
		]);
		assert_eq!(editor.line_blocks(), vec![(0, 1), (4, 4)]);
	}

	#[test]
	fn a_selection_ending_at_column_zero_does_not_claim_the_line() {
		let mut editor = rust_editor("a\nb\nc");
		editor.select(Range::new(Position::new(0, 0), Position::new(2, 0)));
		assert_eq!(editor.line_blocks(), vec![(0, 1)]);
	}
}
