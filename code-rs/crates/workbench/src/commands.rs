//! The command registry.
//!
//! Ids match VS Code's so muscle memory and `keybindings.json` snippets carry
//! over. Everything the command palette can run is listed here.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandInfo {
	pub id: &'static str,
	pub title: &'static str,
	pub category: &'static str,
}

impl CommandInfo {
	/// What the palette shows: `Category: Title`.
	pub fn label(&self) -> String {
		if self.category.is_empty() {
			self.title.to_owned()
		} else {
			format!("{}: {}", self.category, self.title)
		}
	}
}

pub static COMMANDS: &[CommandInfo] = &[
	// File
	CommandInfo {
		id: "workbench.action.files.newUntitledFile",
		title: "New Untitled File",
		category: "File",
	},
	CommandInfo {
		id: "workbench.action.files.save",
		title: "Save",
		category: "File",
	},
	CommandInfo {
		id: "workbench.action.files.saveAll",
		title: "Save All",
		category: "File",
	},
	CommandInfo {
		id: "workbench.action.files.revert",
		title: "Revert File",
		category: "File",
	},
	CommandInfo {
		id: "workbench.action.closeActiveEditor",
		title: "Close Editor",
		category: "View",
	},
	CommandInfo {
		id: "workbench.action.quit",
		title: "Quit",
		category: "File",
	},
	// Navigation
	CommandInfo {
		id: "workbench.action.quickOpen",
		title: "Go to File...",
		category: "Go",
	},
	CommandInfo {
		id: "workbench.action.showCommands",
		title: "Show All Commands",
		category: "",
	},
	CommandInfo {
		id: "workbench.action.gotoLine",
		title: "Go to Line/Column...",
		category: "Go",
	},
	CommandInfo {
		id: "workbench.action.nextEditor",
		title: "Next Editor",
		category: "View",
	},
	CommandInfo {
		id: "workbench.action.previousEditor",
		title: "Previous Editor",
		category: "View",
	},
	// View
	CommandInfo {
		id: "workbench.action.toggleSidebarVisibility",
		title: "Toggle Side Bar",
		category: "View",
	},
	CommandInfo {
		id: "workbench.view.explorer",
		title: "Focus on Explorer",
		category: "View",
	},
	CommandInfo {
		id: "workbench.action.selectTheme",
		title: "Color Theme",
		category: "Preferences",
	},
	CommandInfo {
		id: "workbench.action.openSettings",
		title: "Open Settings",
		category: "Preferences",
	},
	CommandInfo {
		id: "workbench.action.toggleStatusbarVisibility",
		title: "Toggle Status Bar",
		category: "View",
	},
	// Search
	CommandInfo {
		id: "actions.find",
		title: "Find",
		category: "Edit",
	},
	CommandInfo {
		id: "editor.action.startFindReplaceAction",
		title: "Replace",
		category: "Edit",
	},
	CommandInfo {
		id: "editor.action.nextMatchFindAction",
		title: "Find Next",
		category: "Edit",
	},
	CommandInfo {
		id: "editor.action.previousMatchFindAction",
		title: "Find Previous",
		category: "Edit",
	},
	CommandInfo {
		id: "workbench.action.findInFiles",
		title: "Find in Files",
		category: "Search",
	},
	// Editing
	CommandInfo {
		id: "undo",
		title: "Undo",
		category: "Edit",
	},
	CommandInfo {
		id: "redo",
		title: "Redo",
		category: "Edit",
	},
	CommandInfo {
		id: "editor.action.clipboardCutAction",
		title: "Cut",
		category: "Edit",
	},
	CommandInfo {
		id: "editor.action.clipboardCopyAction",
		title: "Copy",
		category: "Edit",
	},
	CommandInfo {
		id: "editor.action.clipboardPasteAction",
		title: "Paste",
		category: "Edit",
	},
	CommandInfo {
		id: "editor.action.selectAll",
		title: "Select All",
		category: "Edit",
	},
	CommandInfo {
		id: "editor.action.addSelectionToNextFindMatch",
		title: "Add Selection to Next Find Match",
		category: "Selection",
	},
	CommandInfo {
		id: "expandLineSelection",
		title: "Expand Line Selection",
		category: "Selection",
	},
	CommandInfo {
		id: "editor.action.commentLine",
		title: "Toggle Line Comment",
		category: "Edit",
	},
	CommandInfo {
		id: "editor.action.indentLines",
		title: "Indent Lines",
		category: "Edit",
	},
	CommandInfo {
		id: "editor.action.outdentLines",
		title: "Outdent Lines",
		category: "Edit",
	},
	CommandInfo {
		id: "editor.action.moveLinesUpAction",
		title: "Move Line Up",
		category: "Edit",
	},
	CommandInfo {
		id: "editor.action.moveLinesDownAction",
		title: "Move Line Down",
		category: "Edit",
	},
	CommandInfo {
		id: "editor.action.copyLinesUpAction",
		title: "Copy Line Up",
		category: "Edit",
	},
	CommandInfo {
		id: "editor.action.copyLinesDownAction",
		title: "Copy Line Down",
		category: "Edit",
	},
	CommandInfo {
		id: "editor.action.deleteLines",
		title: "Delete Line",
		category: "Edit",
	},
	CommandInfo {
		id: "editor.action.insertCursorAbove",
		title: "Add Cursor Above",
		category: "Selection",
	},
	CommandInfo {
		id: "editor.action.insertCursorBelow",
		title: "Add Cursor Below",
		category: "Selection",
	},
	CommandInfo {
		id: "editor.action.trimTrailingWhitespace",
		title: "Trim Trailing Whitespace",
		category: "Edit",
	},
	CommandInfo {
		id: "workbench.action.cancel",
		title: "Cancel",
		category: "",
	},
];

pub fn command_by_id(id: &str) -> Option<&'static CommandInfo> {
	COMMANDS.iter().find(|command| command.id == id)
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::collections::HashSet;

	#[test]
	fn ids_are_unique() {
		let mut seen = HashSet::new();
		for command in COMMANDS {
			assert!(seen.insert(command.id), "duplicate command id {}", command.id);
		}
	}

	#[test]
	fn labels_include_the_category() {
		let save = command_by_id("workbench.action.files.save").unwrap();
		assert_eq!(save.label(), "File: Save");
		let palette = command_by_id("workbench.action.showCommands").unwrap();
		assert_eq!(palette.label(), "Show All Commands");
	}

	#[test]
	fn unknown_ids_resolve_to_nothing() {
		assert!(command_by_id("nope").is_none());
	}

	#[test]
	fn every_default_key_binding_names_a_real_command() {
		for (keys, command) in code_rs_config::keybinding::DEFAULT_BINDINGS {
			assert!(
				command_by_id(command).is_some(),
				"{keys} is bound to unknown command {command}"
			);
		}
	}
}
