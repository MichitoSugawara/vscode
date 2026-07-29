//! Zero-based positions, ranges and selections.

use std::cmp::Ordering;
use std::fmt;

/// A location in a document. Both coordinates are zero-based and `column`
/// counts Unicode scalar values (`char`s), not bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Position {
	pub line: usize,
	pub column: usize,
}

impl Position {
	pub const ZERO: Position = Position { line: 0, column: 0 };

	pub fn new(line: usize, column: usize) -> Self {
		Self { line, column }
	}

	pub fn with_column(self, column: usize) -> Self {
		Self { column, ..self }
	}

	pub fn with_line(self, line: usize) -> Self {
		Self { line, ..self }
	}

	pub fn is_before(self, other: Position) -> bool {
		self < other
	}

	pub fn is_before_or_equal(self, other: Position) -> bool {
		self <= other
	}
}

impl Ord for Position {
	fn cmp(&self, other: &Self) -> Ordering {
		self.line.cmp(&other.line).then(self.column.cmp(&other.column))
	}
}

impl PartialOrd for Position {
	fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
		Some(self.cmp(other))
	}
}

impl fmt::Display for Position {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		// Displayed one-based, the way the status bar shows it.
		write!(f, "{}:{}", self.line + 1, self.column + 1)
	}
}

/// A normalised span of text: `start <= end` always holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Range {
	pub start: Position,
	pub end: Position,
}

impl Range {
	/// Builds a range from two positions in any order.
	pub fn new(a: Position, b: Position) -> Self {
		if a <= b {
			Self { start: a, end: b }
		} else {
			Self { start: b, end: a }
		}
	}

	pub fn empty(at: Position) -> Self {
		Self { start: at, end: at }
	}

	pub fn line_span(line: usize, start_column: usize, end_column: usize) -> Self {
		Self::new(Position::new(line, start_column), Position::new(line, end_column))
	}

	pub fn is_empty(self) -> bool {
		self.start == self.end
	}

	pub fn is_single_line(self) -> bool {
		self.start.line == self.end.line
	}

	pub fn contains(self, pos: Position) -> bool {
		pos >= self.start && pos <= self.end
	}

	/// Strict containment used by find-highlighting: the end position is
	/// exclusive so adjacent matches do not both light up.
	pub fn contains_exclusive_end(self, pos: Position) -> bool {
		pos >= self.start && pos < self.end
	}

	pub fn intersects(self, other: Range) -> bool {
		self.start < other.end && other.start < self.end
	}

	/// Whether the two ranges touch or overlap — used to merge cursors.
	pub fn touches(self, other: Range) -> bool {
		self.start <= other.end && other.start <= self.end
	}

	pub fn union(self, other: Range) -> Range {
		Range {
			start: self.start.min(other.start),
			end: self.end.max(other.end),
		}
	}
}

impl fmt::Display for Range {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "[{} -> {}]", self.start, self.end)
	}
}

/// A cursor with a selection. `active` is where the caret is drawn; `anchor` is
/// the fixed end. An empty selection has `anchor == active`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
	pub anchor: Position,
	pub active: Position,
	/// Column the cursor "wants" when moving vertically through short lines.
	/// `None` means "use the active column".
	pub goal_column: Option<usize>,
}

impl Selection {
	pub fn caret(at: Position) -> Self {
		Self {
			anchor: at,
			active: at,
			goal_column: None,
		}
	}

	pub fn new(anchor: Position, active: Position) -> Self {
		Self {
			anchor,
			active,
			goal_column: None,
		}
	}

	pub fn from_range(range: Range) -> Self {
		Self::new(range.start, range.end)
	}

	pub fn range(self) -> Range {
		Range::new(self.anchor, self.active)
	}

	pub fn is_empty(self) -> bool {
		self.anchor == self.active
	}

	pub fn is_reversed(self) -> bool {
		self.active < self.anchor
	}

	/// Collapses the selection onto its caret.
	pub fn collapsed(self) -> Self {
		Selection::caret(self.active)
	}

	pub fn effective_goal_column(self) -> usize {
		self.goal_column.unwrap_or(self.active.column)
	}
}

/// Sorts cursors by position and merges the ones that overlap, mirroring the
/// behaviour of VS Code's `CursorCollection`.
pub fn normalize_selections(mut selections: Vec<Selection>) -> Vec<Selection> {
	if selections.len() <= 1 {
		if selections.is_empty() {
			selections.push(Selection::caret(Position::ZERO));
		}
		return selections;
	}

	selections.sort_by(|a, b| {
		a.range()
			.start
			.cmp(&b.range().start)
			.then(a.active.cmp(&b.active))
	});

	let mut merged: Vec<Selection> = Vec::with_capacity(selections.len());
	for sel in selections {
		match merged.last_mut() {
			Some(prev) if prev.range().touches(sel.range()) => {
				let union = prev.range().union(sel.range());
				// Keep the direction of the cursor that was added last, which is
				// the one the user is actively dragging.
				let reversed = sel.is_reversed();
				*prev = if reversed {
					Selection::new(union.end, union.start)
				} else {
					Selection::new(union.start, union.end)
				};
			}
			_ => merged.push(sel),
		}
	}
	merged
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn positions_order_lexicographically() {
		assert!(Position::new(0, 5) < Position::new(1, 0));
		assert!(Position::new(2, 1) > Position::new(2, 0));
		assert_eq!(Position::new(3, 3), Position::new(3, 3));
	}

	#[test]
	fn range_normalizes_reversed_input() {
		let r = Range::new(Position::new(4, 2), Position::new(1, 7));
		assert_eq!(r.start, Position::new(1, 7));
		assert_eq!(r.end, Position::new(4, 2));
	}

	#[test]
	fn range_containment_and_intersection() {
		let r = Range::line_span(0, 2, 6);
		assert!(r.contains(Position::new(0, 2)));
		assert!(r.contains(Position::new(0, 6)));
		assert!(!r.contains_exclusive_end(Position::new(0, 6)));
		assert!(r.intersects(Range::line_span(0, 5, 9)));
		assert!(!r.intersects(Range::line_span(0, 6, 9)));
		assert!(r.touches(Range::line_span(0, 6, 9)));
	}

	#[test]
	fn selection_direction() {
		let sel = Selection::new(Position::new(1, 4), Position::new(1, 1));
		assert!(sel.is_reversed());
		assert_eq!(sel.range(), Range::line_span(1, 1, 4));
		assert_eq!(sel.collapsed().active, Position::new(1, 1));
	}

	#[test]
	fn overlapping_cursors_merge() {
		let selections = vec![
			Selection::new(Position::new(0, 0), Position::new(0, 5)),
			Selection::new(Position::new(0, 3), Position::new(0, 9)),
			Selection::caret(Position::new(4, 0)),
		];
		let merged = normalize_selections(selections);
		assert_eq!(merged.len(), 2);
		assert_eq!(merged[0].range(), Range::line_span(0, 0, 9));
		assert_eq!(merged[1].active, Position::new(4, 0));
	}

	#[test]
	fn normalize_never_returns_empty() {
		assert_eq!(normalize_selections(vec![]).len(), 1);
	}
}
