//! The overlay behind Ctrl+P, Ctrl+Shift+P and go-to-line.

use crate::fuzzy::{rank, Match};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickPickKind {
	/// Ctrl+Shift+P — every registered command.
	Commands,
	/// Ctrl+P — files in the workspace.
	Files,
	/// Ctrl+G — a line number, not a list.
	GoToLine,
	/// The colour theme picker.
	Theme,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickPickItem {
	/// What the user reads and what the filter matches against.
	pub label: String,
	/// Secondary text: the keyboard shortcut, or the folder of a file.
	pub detail: String,
	/// Command id or file path, depending on the kind.
	pub id: String,
}

impl QuickPickItem {
	pub fn new(label: impl Into<String>, detail: impl Into<String>, id: impl Into<String>) -> Self {
		Self {
			label: label.into(),
			detail: detail.into(),
			id: id.into(),
		}
	}
}

#[derive(Clone, Debug)]
pub struct QuickPick {
	pub open: bool,
	pub kind: QuickPickKind,
	pub prompt: String,
	pub query: String,
	pub selected: usize,
	items: Vec<QuickPickItem>,
	filtered: Vec<(usize, Match)>,
	/// Longest list rendered at once.
	pub max_visible: usize,
}

impl Default for QuickPick {
	fn default() -> Self {
		Self {
			open: false,
			kind: QuickPickKind::Commands,
			prompt: String::new(),
			query: String::new(),
			selected: 0,
			items: Vec::new(),
			filtered: Vec::new(),
			max_visible: 12,
		}
	}
}

impl QuickPick {
	pub fn show(&mut self, kind: QuickPickKind, prompt: impl Into<String>, items: Vec<QuickPickItem>) {
		self.open = true;
		self.kind = kind;
		self.prompt = prompt.into();
		self.query.clear();
		self.items = items;
		self.selected = 0;
		self.refilter();
	}

	pub fn close(&mut self) {
		self.open = false;
		self.query.clear();
		self.items.clear();
		self.filtered.clear();
		self.selected = 0;
	}

	pub fn items(&self) -> &[QuickPickItem] {
		&self.items
	}

	pub fn set_query(&mut self, query: impl Into<String>) {
		self.query = query.into();
		self.selected = 0;
		self.refilter();
	}

	pub fn push_char(&mut self, ch: char) {
		self.query.push(ch);
		self.selected = 0;
		self.refilter();
	}

	pub fn pop_char(&mut self) {
		self.query.pop();
		self.selected = 0;
		self.refilter();
	}

	fn refilter(&mut self) {
		self.filtered = if self.kind == QuickPickKind::GoToLine {
			// The go-to-line box takes a number, not a filter.
			Vec::new()
		} else {
			rank(&self.query, &self.items, |item| item.label.as_str())
		};
		if self.selected >= self.filtered.len() {
			self.selected = self.filtered.len().saturating_sub(1);
		}
	}

	pub fn len(&self) -> usize {
		self.filtered.len()
	}

	pub fn is_empty(&self) -> bool {
		self.filtered.is_empty()
	}

	/// Moves the highlight, wrapping at both ends.
	pub fn move_selection(&mut self, delta: isize) {
		if self.filtered.is_empty() {
			self.selected = 0;
			return;
		}
		let len = self.filtered.len() as isize;
		let next = (self.selected as isize + delta).rem_euclid(len);
		self.selected = next as usize;
	}

	pub fn current(&self) -> Option<&QuickPickItem> {
		self.filtered
			.get(self.selected)
			.map(|(index, _)| &self.items[*index])
	}

	/// The rows to draw: item, match highlight and whether it is selected.
	pub fn visible(&self) -> Vec<(&QuickPickItem, &Match, bool)> {
		let start = if self.selected >= self.max_visible {
			self.selected + 1 - self.max_visible
		} else {
			0
		};
		self.filtered
			.iter()
			.enumerate()
			.skip(start)
			.take(self.max_visible)
			.map(|(position, (index, found))| (&self.items[*index], found, position == self.selected))
			.collect()
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn items() -> Vec<QuickPickItem> {
		vec![
			QuickPickItem::new("File: Save", "Ctrl+S", "workbench.action.files.save"),
			QuickPickItem::new("File: Save All", "", "workbench.action.files.saveAll"),
			QuickPickItem::new(
				"View: Toggle Side Bar",
				"Ctrl+B",
				"workbench.action.toggleSidebar",
			),
		]
	}

	fn opened() -> QuickPick {
		let mut pick = QuickPick::default();
		pick.show(QuickPickKind::Commands, ">", items());
		pick
	}

	#[test]
	fn opening_shows_everything() {
		let pick = opened();
		assert!(pick.open);
		assert_eq!(pick.len(), 3);
		assert_eq!(pick.current().unwrap().id, "workbench.action.files.save");
	}

	#[test]
	fn typing_filters_the_list() {
		let mut pick = opened();
		pick.set_query("save");
		assert_eq!(pick.len(), 2);
		pick.set_query("sidebar");
		assert_eq!(pick.len(), 1);
		pick.set_query("zzz");
		assert_eq!(pick.len(), 0);
		assert!(pick.current().is_none());
	}

	#[test]
	fn characters_can_be_typed_and_erased() {
		let mut pick = opened();
		pick.push_char('s');
		pick.push_char('a');
		assert_eq!(pick.query, "sa");
		pick.pop_char();
		assert_eq!(pick.query, "s");
		assert!(pick.len() >= 2);
	}

	#[test]
	fn selection_wraps_in_both_directions() {
		let mut pick = opened();
		pick.move_selection(1);
		assert_eq!(pick.selected, 1);
		pick.move_selection(-2);
		assert_eq!(pick.selected, 2);
		pick.move_selection(1);
		assert_eq!(pick.selected, 0);
	}

	#[test]
	fn selection_resets_when_the_query_changes() {
		let mut pick = opened();
		pick.move_selection(2);
		pick.set_query("save");
		assert_eq!(pick.selected, 0);
	}

	#[test]
	fn selection_stays_in_range_when_the_list_shrinks() {
		let mut pick = opened();
		pick.move_selection(2);
		pick.query = "sidebar".to_owned();
		pick.refilter();
		assert!(pick.selected < pick.len().max(1));
		assert!(pick.current().is_some());
	}

	#[test]
	fn moving_an_empty_list_is_safe() {
		let mut pick = QuickPick::default();
		pick.show(QuickPickKind::Commands, ">", Vec::new());
		pick.move_selection(1);
		assert_eq!(pick.selected, 0);
		assert!(pick.current().is_none());
	}

	#[test]
	fn go_to_line_does_not_filter() {
		let mut pick = QuickPick::default();
		pick.show(QuickPickKind::GoToLine, ":", items());
		pick.set_query("42");
		assert_eq!(pick.len(), 0);
		assert_eq!(pick.query, "42");
	}

	#[test]
	fn the_visible_window_follows_the_selection() {
		let many: Vec<QuickPickItem> = (0..50)
			.map(|index| QuickPickItem::new(format!("item {index}"), "", index.to_string()))
			.collect();
		let mut pick = QuickPick {
			max_visible: 5,
			..QuickPick::default()
		};
		pick.show(QuickPickKind::Commands, ">", many);
		assert_eq!(pick.visible().len(), 5);
		assert!(pick.visible()[0].2);

		pick.move_selection(10);
		let window = pick.visible();
		assert_eq!(window.len(), 5);
		assert!(window.iter().any(|(_, _, selected)| *selected));
	}

	#[test]
	fn closing_clears_state() {
		let mut pick = opened();
		pick.set_query("save");
		pick.close();
		assert!(!pick.open);
		assert!(pick.query.is_empty());
		assert!(pick.is_empty());
	}
}
