//! The application model: editor groups, the explorer, the palette and the
//! command dispatcher that connects them.
//!
//! Both front-ends drive this type and nothing else, which is why they stay
//! thin and why the behaviour is identical in the terminal and in the window.

use std::path::{Path, PathBuf};

use code_rs_config::keybinding::{Key, KeyStroke, Resolution};
use code_rs_config::{Keymap, Settings};
use code_rs_editor::{Editor, EditorCommand, EditorOptions, Motion};
use code_rs_fs::search::{candidate_files, SearchQuery, SearchResults};
use code_rs_fs::{display_path, file_name, FileTree};
use code_rs_syntax::{language_for_path, Theme};
use code_rs_text::indent::guess_indent;
use code_rs_text::{IndentStyle, Position, TextBuffer};

use crate::commands::{command_by_id, COMMANDS};
use crate::notifications::Notifications;
use crate::quickpick::{QuickPick, QuickPickItem, QuickPickKind};
use crate::session::SessionState;

/// Largest number of files offered by quick open.
const QUICK_OPEN_LIMIT: usize = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
	Editor,
	Explorer,
	QuickPick,
	Find,
}

/// Which box of the find widget has the caret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindField {
	Query,
	Replace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
	pub side_bar_visible: bool,
	pub status_bar_visible: bool,
}

impl Default for Layout {
	fn default() -> Self {
		Self {
			side_bar_visible: true,
			status_bar_visible: true,
		}
	}
}

/// One open document.
pub struct Tab {
	pub editor: Editor,
	pub path: Option<PathBuf>,
	pub untitled_number: Option<usize>,
}

impl Tab {
	/// The name on the tab.
	pub fn label(&self) -> String {
		match (&self.path, self.untitled_number) {
			(Some(path), _) => file_name(path),
			(None, Some(number)) => format!("Untitled-{number}"),
			(None, None) => "Untitled".to_owned(),
		}
	}

	/// The folder shown next to the name when several tabs share a file name.
	pub fn description(&self, workspace: Option<&Path>) -> String {
		match &self.path {
			Some(path) => path
				.parent()
				.map(|parent| display_path(parent, workspace))
				.unwrap_or_default(),
			None => String::new(),
		}
	}

	pub fn is_dirty(&self) -> bool {
		self.editor.is_dirty()
	}
}

/// What the status bar needs to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusInfo {
	pub file: String,
	pub dirty: bool,
	pub position: String,
	pub selection: String,
	pub indent: String,
	pub eol: String,
	pub encoding: String,
	pub language: String,
	pub message: Option<String>,
}

pub struct Workbench {
	pub workspace: Option<PathBuf>,
	pub tabs: Vec<Tab>,
	pub active: usize,
	pub explorer: Option<FileTree>,
	pub explorer_selection: usize,
	pub settings: Settings,
	pub keymap: Keymap,
	pub theme: Theme,
	pub quick_pick: QuickPick,
	pub notifications: Notifications,
	pub layout: Layout,
	pub focus: Focus,
	pub find_visible: bool,
	pub replace_visible: bool,
	pub find_field: FindField,
	pub search_results: Option<SearchResults>,
	/// Fallback clipboard used when the host has no system clipboard.
	pub clipboard: String,
	untitled_counter: usize,
	quit_requested: bool,
	recent_folders: Vec<PathBuf>,
}

impl Default for Workbench {
	fn default() -> Self {
		Self::new(Settings::defaults(), Keymap::defaults())
	}
}

impl Workbench {
	pub fn new(settings: Settings, keymap: Keymap) -> Self {
		let theme =
			Theme::by_name(settings.str_or("workbench.colorTheme", "Dark+")).unwrap_or_else(Theme::dark_plus);
		let layout = Layout {
			side_bar_visible: settings.bool_or("workbench.sideBar.visible", true),
			status_bar_visible: settings.bool_or("workbench.statusBar.visible", true),
		};
		Self {
			workspace: None,
			tabs: Vec::new(),
			active: 0,
			explorer: None,
			explorer_selection: 0,
			settings,
			keymap,
			theme,
			quick_pick: QuickPick::default(),
			notifications: Notifications::default(),
			layout,
			focus: Focus::Editor,
			find_visible: false,
			replace_visible: false,
			find_field: FindField::Query,
			search_results: None,
			clipboard: String::new(),
			untitled_counter: 0,
			quit_requested: false,
			recent_folders: Vec::new(),
		}
	}

	// -- editors -----------------------------------------------------------

	pub fn active_tab(&self) -> Option<&Tab> {
		self.tabs.get(self.active)
	}

	pub fn active_tab_mut(&mut self) -> Option<&mut Tab> {
		self.tabs.get_mut(self.active)
	}

	pub fn active_editor(&self) -> Option<&Editor> {
		self.active_tab().map(|tab| &tab.editor)
	}

	pub fn active_editor_mut(&mut self) -> Option<&mut Editor> {
		self.active_tab_mut().map(|tab| &mut tab.editor)
	}

	pub fn is_empty(&self) -> bool {
		self.tabs.is_empty()
	}

	pub fn has_unsaved_changes(&self) -> bool {
		self.tabs.iter().any(Tab::is_dirty)
	}

	/// Opens a file, focusing it if it is already open.
	pub fn open_file(&mut self, path: &Path) -> Result<usize, String> {
		let path = code_rs_fs::normalize(path);
		if let Some(index) = self.index_of(&path) {
			self.active = index;
			self.focus = Focus::Editor;
			return Ok(index);
		}
		let loaded = code_rs_fs::load(&path).map_err(|error| format!("{}: {error}", file_name(&path)))?;
		if loaded.lossy {
			self.notifications
				.warn(format!("{} contains invalid UTF-8", file_name(&path)));
		}
		let mut editor = Editor::new(loaded.buffer, language_for_path(&path));
		self.configure_editor(&mut editor);
		self.tabs.push(Tab {
			editor,
			path: Some(path.clone()),
			untitled_number: None,
		});
		self.active = self.tabs.len() - 1;
		self.focus = Focus::Editor;
		if let Some(explorer) = &mut self.explorer {
			explorer.reveal(&path);
		}
		Ok(self.active)
	}

	pub fn index_of(&self, path: &Path) -> Option<usize> {
		self.tabs.iter().position(|tab| {
			tab.path
				.as_deref()
				.is_some_and(|existing| code_rs_fs::paths_equal(existing, path))
		})
	}

	pub fn new_untitled(&mut self) -> usize {
		self.untitled_counter += 1;
		let mut editor = Editor::empty();
		self.configure_editor(&mut editor);
		self.tabs.push(Tab {
			editor,
			path: None,
			untitled_number: Some(self.untitled_counter),
		});
		self.active = self.tabs.len() - 1;
		self.focus = Focus::Editor;
		self.active
	}

	/// Opens a folder in the explorer.
	pub fn open_folder(&mut self, path: &Path) {
		let path = code_rs_fs::normalize(path);
		let mut tree = FileTree::new(path.clone());
		tree.show_hidden = self.settings.bool_or("explorer.showHiddenFiles", false);
		tree.excludes = self.settings.string_list("files.exclude");
		self.explorer = Some(tree);
		self.explorer_selection = 0;
		self.remember_folder(&path);
		self.workspace = Some(path);
	}

	fn remember_folder(&mut self, folder: &Path) {
		self.recent_folders
			.retain(|existing| !code_rs_fs::paths_equal(existing, folder));
		self.recent_folders.insert(0, folder.to_path_buf());
		self.recent_folders.truncate(12);
	}

	pub fn recent_folders(&self) -> &[PathBuf] {
		&self.recent_folders
	}

	/// Closes a tab. Returns `false` when the index is out of range.
	pub fn close_tab(&mut self, index: usize) -> bool {
		if index >= self.tabs.len() {
			return false;
		}
		self.tabs.remove(index);
		if self.active >= self.tabs.len() {
			self.active = self.tabs.len().saturating_sub(1);
		} else if index < self.active {
			self.active -= 1;
		}
		true
	}

	pub fn next_tab(&mut self) {
		if !self.tabs.is_empty() {
			self.active = (self.active + 1) % self.tabs.len();
		}
	}

	pub fn previous_tab(&mut self) {
		if !self.tabs.is_empty() {
			self.active = (self.active + self.tabs.len() - 1) % self.tabs.len();
		}
	}

	pub fn save_tab(&mut self, index: usize) -> Result<PathBuf, String> {
		let Some(tab) = self.tabs.get_mut(index) else {
			return Err("no editor to save".to_owned());
		};
		let Some(path) = tab.path.clone() else {
			return Err("the document has no file name yet".to_owned());
		};
		tab.editor.apply_save_formatting();
		code_rs_fs::save(&path, &tab.editor.buffer).map_err(|error| format!("{error}"))?;
		tab.editor.mark_saved();
		Ok(path)
	}

	/// Saves a document under a new name, adopting the new language.
	pub fn save_tab_as(&mut self, index: usize, path: &Path) -> Result<(), String> {
		let path = code_rs_fs::normalize(path);
		let Some(tab) = self.tabs.get_mut(index) else {
			return Err("no editor to save".to_owned());
		};
		tab.editor.apply_save_formatting();
		code_rs_fs::save(&path, &tab.editor.buffer).map_err(|error| format!("{error}"))?;
		tab.editor.set_language(language_for_path(&path));
		tab.editor.mark_saved();
		tab.path = Some(path);
		tab.untitled_number = None;
		Ok(())
	}

	/// Saves every dirty document that has a file name. Returns how many were
	/// written.
	pub fn save_all(&mut self) -> usize {
		let dirty: Vec<usize> = self
			.tabs
			.iter()
			.enumerate()
			.filter(|(_, tab)| tab.is_dirty() && tab.path.is_some())
			.map(|(index, _)| index)
			.collect();
		let mut saved = 0;
		for index in dirty {
			match self.save_tab(index) {
				Ok(_) => saved += 1,
				Err(error) => self.notifications.error(error),
			}
		}
		saved
	}

	/// Reloads a document from disk, discarding local edits.
	pub fn revert_tab(&mut self, index: usize) -> Result<(), String> {
		let Some(path) = self.tabs.get(index).and_then(|tab| tab.path.clone()) else {
			return Err("the document has no file on disk".to_owned());
		};
		let loaded = code_rs_fs::load(&path).map_err(|error| format!("{error}"))?;
		let language = language_for_path(&path);
		let tab = &mut self.tabs[index];
		tab.editor.reset(loaded.buffer, language);
		Ok(())
	}

	// -- settings ----------------------------------------------------------

	/// Options derived from the current settings.
	pub fn editor_options(&self) -> EditorOptions {
		let mut options = EditorOptions::default();
		let size = self.settings.usize_or("editor.tabSize", 4).clamp(1, 16);
		options.indent = if self.settings.bool_or("editor.insertSpaces", true) {
			IndentStyle::spaces(size)
		} else {
			IndentStyle::tabs(size)
		};
		options.auto_closing_brackets = self.settings.bool_or("editor.autoClosingBrackets", true);
		options.auto_closing_overtype = options.auto_closing_brackets;
		options.auto_indent = self.settings.bool_or("editor.autoIndent", true);
		options.smart_home = self.settings.bool_or("editor.smartHome", true);
		options.cursor_surrounding_lines = self.settings.usize_or("editor.cursorSurroundingLines", 2);
		options.trim_trailing_whitespace = self.settings.bool_or("files.trimTrailingWhitespace", false);
		options.insert_final_newline = self.settings.bool_or("files.insertFinalNewline", false);
		options
	}

	fn configure_editor(&self, editor: &mut Editor) {
		let mut options = self.editor_options();
		if self.settings.bool_or("editor.detectIndentation", true) {
			options.indent = guess_indent(&editor.buffer, options.indent);
		}
		editor.options = options;
	}

	/// Re-applies settings to the theme, the explorer and every open editor.
	pub fn apply_settings(&mut self) {
		if let Some(theme) = Theme::by_name(self.settings.str_or("workbench.colorTheme", "Dark+")) {
			self.theme = theme;
		}
		self.layout.side_bar_visible = self.settings.bool_or("workbench.sideBar.visible", true);
		self.layout.status_bar_visible = self.settings.bool_or("workbench.statusBar.visible", true);

		let detect = self.settings.bool_or("editor.detectIndentation", true);
		let base = self.editor_options();
		for tab in &mut self.tabs {
			let mut options = base;
			if detect {
				options.indent = guess_indent(&tab.editor.buffer, base.indent);
			}
			tab.editor.options = options;
		}
		if let Some(explorer) = &mut self.explorer {
			explorer.show_hidden = self.settings.bool_or("explorer.showHiddenFiles", false);
			explorer.excludes = self.settings.string_list("files.exclude");
			explorer.invalidate_all();
		}
	}

	pub fn set_theme(&mut self, name: &str) -> bool {
		match Theme::by_name(name) {
			Some(theme) => {
				self.settings.set("workbench.colorTheme", theme.name.into());
				self.theme = theme;
				true
			}
			None => false,
		}
	}

	// -- status ------------------------------------------------------------

	pub fn status(&self) -> StatusInfo {
		let message = self
			.notifications
			.latest()
			.map(|notification| notification.message.clone());
		let Some(tab) = self.active_tab() else {
			return StatusInfo {
				file: "No editor".to_owned(),
				dirty: false,
				position: String::new(),
				selection: String::new(),
				indent: String::new(),
				eol: String::new(),
				encoding: String::new(),
				language: String::new(),
				message,
			};
		};
		let editor = &tab.editor;
		let caret = editor.caret();
		let selected: usize = editor
			.selections()
			.iter()
			.map(|selection| editor.buffer.text_in(selection.range()).chars().count())
			.sum();
		let selection = if selected > 0 {
			format!("({selected} selected)")
		} else if editor.selections().len() > 1 {
			format!("({} cursors)", editor.selections().len())
		} else {
			String::new()
		};

		StatusInfo {
			file: tab
				.path
				.as_deref()
				.map(|path| display_path(path, self.workspace.as_deref()))
				.unwrap_or_else(|| tab.label()),
			dirty: tab.is_dirty(),
			position: format!("Ln {}, Col {}", caret.line + 1, caret.column + 1),
			selection,
			indent: editor.indent_style().label(),
			eol: editor.buffer.eol().label().to_owned(),
			encoding: if editor.buffer.has_bom() {
				"UTF-8 with BOM"
			} else {
				"UTF-8"
			}
			.to_owned(),
			language: editor.language().get().name.to_owned(),
			message,
		}
	}

	// -- session -----------------------------------------------------------

	pub fn session_state(&self) -> SessionState {
		SessionState {
			workspace: self.workspace.clone(),
			open_files: self.tabs.iter().filter_map(|tab| tab.path.clone()).collect(),
			active: self.active,
			side_bar_visible: self.layout.side_bar_visible,
			recent_folders: self.recent_folders.clone(),
		}
	}

	/// Restores a saved session, skipping files that have since disappeared.
	pub fn restore_session(&mut self, state: &SessionState) {
		if let Some(workspace) = &state.workspace {
			if code_rs_fs::file::is_dir(workspace) {
				self.open_folder(workspace);
			}
		}
		for path in &state.open_files {
			let _ = self.open_file(path);
		}
		self.recent_folders = state.recent_folders.clone();
		self.layout.side_bar_visible = state.side_bar_visible;
		if state.active < self.tabs.len() {
			self.active = state.active;
		}
	}

	pub fn request_quit(&mut self) {
		self.quit_requested = true;
	}

	pub fn cancel_quit(&mut self) {
		self.quit_requested = false;
	}

	pub fn quit_requested(&self) -> bool {
		self.quit_requested
	}

	// -- quick pick --------------------------------------------------------

	pub fn show_command_palette(&mut self) {
		let items = COMMANDS
			.iter()
			.map(|command| {
				let shortcut = self
					.keymap
					.shortcut_for(command.id)
					.map(|chord| chord.label())
					.unwrap_or_default();
				QuickPickItem::new(command.label(), shortcut, command.id)
			})
			.collect();
		self.quick_pick
			.show(QuickPickKind::Commands, "Type a command", items);
		self.focus = Focus::QuickPick;
	}

	pub fn show_quick_open(&mut self) {
		let items = match &self.workspace {
			Some(root) => {
				let query = SearchQuery {
					excludes: self.settings.string_list("files.exclude"),
					..SearchQuery::default()
				};
				let mut files = candidate_files(root, &query);
				files.truncate(QUICK_OPEN_LIMIT);
				files
					.into_iter()
					.map(|path| {
						let relative = display_path(&path, Some(root));
						let folder = path
							.parent()
							.map(|parent| display_path(parent, Some(root)))
							.unwrap_or_default();
						QuickPickItem::new(relative, folder, path.to_string_lossy())
					})
					.collect()
			}
			None => self
				.tabs
				.iter()
				.filter_map(|tab| tab.path.clone())
				.map(|path| QuickPickItem::new(file_name(&path), String::new(), path.to_string_lossy()))
				.collect(),
		};
		self.quick_pick.show(QuickPickKind::Files, "Go to File", items);
		self.focus = Focus::QuickPick;
	}

	pub fn show_theme_picker(&mut self) {
		let items = Theme::available()
			.iter()
			.map(|name| QuickPickItem::new(*name, "Color theme", *name))
			.collect();
		self.quick_pick
			.show(QuickPickKind::Theme, "Select Color Theme", items);
		self.focus = Focus::QuickPick;
	}

	pub fn show_go_to_line(&mut self) {
		self.quick_pick
			.show(QuickPickKind::GoToLine, "Go to line", Vec::new());
		self.focus = Focus::QuickPick;
	}

	/// Runs whatever the quick pick is showing.
	pub fn accept_quick_pick(&mut self) -> bool {
		let kind = self.quick_pick.kind;
		let selected = self.quick_pick.current().map(|item| item.id.clone());
		let query = self.quick_pick.query.clone();
		self.quick_pick.close();
		self.focus = Focus::Editor;

		match kind {
			QuickPickKind::Commands => match selected {
				Some(id) => self.run_command(&id),
				None => false,
			},
			QuickPickKind::Files => match selected {
				Some(path) => match self.open_file(Path::new(&path)) {
					Ok(_) => true,
					Err(error) => {
						self.notifications.error(error);
						false
					}
				},
				None => false,
			},
			QuickPickKind::Theme => match selected {
				Some(name) => self.set_theme(&name),
				None => false,
			},
			QuickPickKind::GoToLine => {
				let Ok(line) = query.trim().parse::<usize>() else {
					return false;
				};
				match self.active_editor_mut() {
					Some(editor) => {
						editor.go_to_line(line);
						true
					}
					None => false,
				}
			}
		}
	}

	// -- commands ----------------------------------------------------------

	/// Runs a command by id. Unknown ids are reported and return `false`.
	pub fn run_command(&mut self, id: &str) -> bool {
		match id {
			"workbench.action.files.newUntitledFile" => {
				self.new_untitled();
				true
			}
			"workbench.action.files.save" => match self.save_tab(self.active) {
				Ok(path) => {
					self.notifications.info(format!("Saved {}", file_name(&path)));
					true
				}
				Err(error) => {
					self.notifications.error(error);
					false
				}
			},
			"workbench.action.files.saveAll" => {
				let saved = self.save_all();
				self.notifications.info(format!("Saved {saved} file(s)"));
				saved > 0
			}
			"workbench.action.files.revert" => match self.revert_tab(self.active) {
				Ok(()) => true,
				Err(error) => {
					self.notifications.error(error);
					false
				}
			},
			"workbench.action.closeActiveEditor" => self.close_tab(self.active),
			"workbench.action.quit" => {
				self.request_quit();
				true
			}
			"workbench.action.quickOpen" => {
				self.show_quick_open();
				true
			}
			"workbench.action.showCommands" => {
				self.show_command_palette();
				true
			}
			"workbench.action.gotoLine" => {
				self.show_go_to_line();
				true
			}
			"workbench.action.selectTheme" => {
				self.show_theme_picker();
				true
			}
			"workbench.action.openSettings" => {
				let path = code_rs_config::settings_file();
				if !code_rs_fs::file::is_file(&path) {
					let _ = code_rs_config::paths::ensure_app_dir();
					let _ = code_rs_fs::save(&path, &TextBuffer::from_str("{\n}\n"));
				}
				match self.open_file(&path) {
					Ok(_) => true,
					Err(error) => {
						self.notifications.error(error);
						false
					}
				}
			}
			"workbench.action.nextEditor" => {
				self.next_tab();
				true
			}
			"workbench.action.previousEditor" => {
				self.previous_tab();
				true
			}
			"workbench.action.toggleSidebarVisibility" => {
				self.layout.side_bar_visible = !self.layout.side_bar_visible;
				true
			}
			"workbench.action.toggleStatusbarVisibility" => {
				self.layout.status_bar_visible = !self.layout.status_bar_visible;
				true
			}
			"workbench.view.explorer" => {
				self.layout.side_bar_visible = true;
				self.focus = Focus::Explorer;
				true
			}
			"workbench.action.findInFiles" => self.find_in_files(),
			"actions.find" => {
				self.seed_find_from_selection();
				self.find_visible = true;
				self.replace_visible = false;
				self.find_field = FindField::Query;
				self.focus = Focus::Find;
				true
			}
			"editor.action.startFindReplaceAction" => {
				self.seed_find_from_selection();
				self.find_visible = true;
				self.replace_visible = true;
				self.find_field = FindField::Query;
				self.focus = Focus::Find;
				true
			}
			"editor.action.trimTrailingWhitespace" => {
				let Some(editor) = self.active_editor_mut() else {
					return false;
				};
				let previous = editor.options.trim_trailing_whitespace;
				editor.options.trim_trailing_whitespace = true;
				let changed = editor.apply_save_formatting();
				editor.options.trim_trailing_whitespace = previous;
				changed
			}
			"workbench.action.cancel" => self.cancel(),
			_ => match editor_command_for(id) {
				Some(command) => self.run_editor_command(command),
				None => {
					if command_by_id(id).is_none() {
						self.notifications.warn(format!("Unknown command: {id}"));
					}
					false
				}
			},
		}
	}

	/// Opening find with text selected searches for that text, as VS Code does.
	fn seed_find_from_selection(&mut self) {
		let Some(editor) = self.active_editor_mut() else {
			return;
		};
		let primary = editor.primary();
		if primary.is_empty() {
			return;
		}
		let selected = editor.buffer.text_in(primary.range());
		if selected.is_empty() || selected.contains('\n') {
			return;
		}
		editor.find.set_query(selected);
		editor.sync_find_highlight();
	}

	/// Escape: close whatever is open, innermost first.
	pub fn cancel(&mut self) -> bool {
		if self.keymap.has_pending() {
			self.keymap.cancel_pending();
			return true;
		}
		if self.quick_pick.open {
			self.quick_pick.close();
			self.focus = Focus::Editor;
			return true;
		}
		if self.find_visible {
			self.find_visible = false;
			self.replace_visible = false;
			self.focus = Focus::Editor;
			return true;
		}
		if self.search_results.is_some() {
			self.search_results = None;
			return true;
		}
		if let Some(editor) = self.active_editor_mut() {
			if editor.collapse_to_primary() {
				return true;
			}
		}
		self.notifications.dismiss_latest()
	}

	pub fn run_editor_command(&mut self, command: EditorCommand) -> bool {
		let clipboard = self.clipboard.clone();
		let command = match command {
			EditorCommand::Paste(text) if text.is_empty() => EditorCommand::Paste(clipboard),
			other => other,
		};
		let Some(editor) = self.active_editor_mut() else {
			return false;
		};
		let outcome = editor.execute(command);
		if let Some(text) = outcome.clipboard {
			self.clipboard = text;
		}
		outcome.changed
	}

	fn find_in_files(&mut self) -> bool {
		let Some(root) = self.workspace.clone() else {
			self.notifications.warn("Open a folder to search in files");
			return false;
		};
		let needle = self
			.active_editor()
			.map(|editor| editor.find.options.query.clone())
			.unwrap_or_default();
		if needle.is_empty() {
			self.notifications.warn("Type something to search for first");
			return false;
		}
		let mut query = SearchQuery::new(needle);
		query.excludes = self.settings.string_list("search.exclude");
		query.max_results = self.settings.usize_or("search.maxResults", 2000);
		match code_rs_fs::search(&root, &query) {
			Ok(results) => {
				self.notifications.info(format!(
					"{} result(s) in {} file(s)",
					results.hits.len(),
					results.file_count()
				));
				self.search_results = Some(results);
				true
			}
			Err(error) => {
				self.notifications.error(error);
				false
			}
		}
	}

	// -- input -------------------------------------------------------------

	/// Feeds a key stroke through the key map and then the focused component.
	pub fn handle_key(&mut self, stroke: KeyStroke) -> bool {
		// The quick pick swallows plain keys so typing a query never triggers a
		// command; Escape still falls through to the key map.
		if self.quick_pick.open && stroke.key != Key::Escape && self.quick_pick_key(stroke) {
			return true;
		}

		match self.keymap.resolve(stroke) {
			Resolution::Command(id) => return self.run_command(&id),
			Resolution::Pending => return true,
			Resolution::Unbound => {}
		}

		match self.focus {
			Focus::QuickPick => self.quick_pick_key(stroke),
			Focus::Explorer => self.explorer_key(stroke),
			Focus::Find => self.find_key(stroke),
			Focus::Editor => self.editor_key(stroke),
		}
	}

	/// Keys typed while the find widget has focus edit the query, not the file.
	fn find_key(&mut self, stroke: KeyStroke) -> bool {
		let field = self.find_field;
		let replace_visible = self.replace_visible;
		match stroke.key {
			Key::Enter if stroke.modifiers.shift => self.run_editor_command(EditorCommand::FindPrevious),
			Key::Enter if field == FindField::Replace => {
				self.run_editor_command(EditorCommand::ReplaceCurrent)
			}
			Key::Enter => self.run_editor_command(EditorCommand::FindNext),
			Key::Down => self.run_editor_command(EditorCommand::FindNext),
			Key::Up => self.run_editor_command(EditorCommand::FindPrevious),
			Key::Tab if replace_visible => {
				self.find_field = if field == FindField::Query {
					FindField::Replace
				} else {
					FindField::Query
				};
				true
			}
			Key::Backspace => {
				let Some(editor) = self.active_editor_mut() else {
					return false;
				};
				match field {
					FindField::Query => {
						let mut query = editor.find.options.query.clone();
						query.pop();
						editor.find.set_query(query);
					}
					FindField::Replace => {
						let mut replace = editor.find.options.replace.clone();
						replace.pop();
						editor.find.set_replace(replace);
					}
				}
				true
			}
			Key::Char(ch) if !stroke.modifiers.ctrl && !stroke.modifiers.meta => {
				let Some(editor) = self.active_editor_mut() else {
					return false;
				};
				match field {
					FindField::Query => {
						let query = format!("{}{ch}", editor.find.options.query);
						editor.find.set_query(query);
						editor.sync_find_highlight();
					}
					FindField::Replace => {
						let replace = format!("{}{ch}", editor.find.options.replace);
						editor.find.set_replace(replace);
					}
				}
				true
			}
			_ => false,
		}
	}

	fn quick_pick_key(&mut self, stroke: KeyStroke) -> bool {
		match stroke.key {
			Key::Enter => self.accept_quick_pick(),
			Key::Up => {
				self.quick_pick.move_selection(-1);
				true
			}
			Key::Down => {
				self.quick_pick.move_selection(1);
				true
			}
			Key::Backspace => {
				self.quick_pick.pop_char();
				true
			}
			Key::Char(ch) if !stroke.modifiers.ctrl && !stroke.modifiers.meta => {
				self.quick_pick.push_char(ch);
				true
			}
			_ => false,
		}
	}

	fn explorer_key(&mut self, stroke: KeyStroke) -> bool {
		let rows = match &mut self.explorer {
			Some(explorer) => explorer.rows(),
			None => return false,
		};
		match stroke.key {
			Key::Up => {
				self.explorer_selection = self.explorer_selection.saturating_sub(1);
				true
			}
			Key::Down => {
				if self.explorer_selection + 1 < rows.len() {
					self.explorer_selection += 1;
				}
				true
			}
			Key::Enter | Key::Right => {
				let Some(row) = rows.get(self.explorer_selection) else {
					return false;
				};
				let path = row.entry.path.clone();
				if row.entry.is_dir {
					if let Some(explorer) = &mut self.explorer {
						explorer.expand(&path);
					}
				} else if let Err(error) = self.open_file(&path) {
					self.notifications.error(error);
				}
				true
			}
			Key::Left => {
				let Some(row) = rows.get(self.explorer_selection) else {
					return false;
				};
				let path = row.entry.path.clone();
				if let Some(explorer) = &mut self.explorer {
					explorer.collapse(&path);
				}
				true
			}
			_ => false,
		}
	}

	fn editor_key(&mut self, stroke: KeyStroke) -> bool {
		let extend = stroke.modifiers.shift;
		// Word-wise movement is Alt on macOS and Ctrl elsewhere; accept both so
		// muscle memory from either platform works.
		let by_word = stroke.modifiers.ctrl || stroke.modifiers.alt;
		let to_boundary = stroke.modifiers.meta;

		let command = match stroke.key {
			Key::Left if to_boundary => EditorCommand::Move {
				motion: Motion::LineStart,
				extend,
			},
			Key::Right if to_boundary => EditorCommand::Move {
				motion: Motion::LineEnd,
				extend,
			},
			Key::Left => EditorCommand::Move {
				motion: if by_word { Motion::WordLeft } else { Motion::Left },
				extend,
			},
			Key::Right => EditorCommand::Move {
				motion: if by_word { Motion::WordRight } else { Motion::Right },
				extend,
			},
			Key::Up if to_boundary => EditorCommand::Move {
				motion: Motion::DocumentStart,
				extend,
			},
			Key::Down if to_boundary => EditorCommand::Move {
				motion: Motion::DocumentEnd,
				extend,
			},
			Key::Up => EditorCommand::Move {
				motion: Motion::Up,
				extend,
			},
			Key::Down => EditorCommand::Move {
				motion: Motion::Down,
				extend,
			},
			Key::Home => EditorCommand::Move {
				motion: if by_word {
					Motion::DocumentStart
				} else {
					Motion::LineStart
				},
				extend,
			},
			Key::End => EditorCommand::Move {
				motion: if by_word {
					Motion::DocumentEnd
				} else {
					Motion::LineEnd
				},
				extend,
			},
			Key::PageUp => EditorCommand::Move {
				motion: Motion::PageUp,
				extend,
			},
			Key::PageDown => EditorCommand::Move {
				motion: Motion::PageDown,
				extend,
			},
			Key::Enter => EditorCommand::InsertNewline,
			Key::Tab if extend => EditorCommand::Outdent,
			Key::Tab => EditorCommand::IndentOrTab,
			Key::Backspace if by_word => EditorCommand::DeleteWordBackward,
			Key::Backspace => EditorCommand::DeleteBackward,
			Key::Delete if by_word => EditorCommand::DeleteWordForward,
			Key::Delete => EditorCommand::DeleteForward,
			Key::Char(ch) if !stroke.modifiers.ctrl && !stroke.modifiers.meta => {
				EditorCommand::InsertText(ch.to_string())
			}
			_ => return false,
		};
		self.run_editor_command(command)
	}

	/// Inserts text that did not come from a key binding — IME input, paste
	/// from the host, bracketed paste in the terminal.
	pub fn insert_text(&mut self, text: &str) -> bool {
		self.run_editor_command(EditorCommand::InsertText(text.to_owned()))
	}

	/// Moves the caret to a search hit, opening the file if needed.
	pub fn reveal_search_hit(&mut self, index: usize) -> bool {
		let Some(hit) = self
			.search_results
			.as_ref()
			.and_then(|results| results.hits.get(index))
			.cloned()
		else {
			return false;
		};
		if self.open_file(&hit.path).is_err() {
			return false;
		}
		let Some(editor) = self.active_editor_mut() else {
			return false;
		};
		editor.move_to(Position::new(hit.line, hit.column), false);
		true
	}
}

/// Maps the editor-owned command ids onto the editor's command enum.
fn editor_command_for(id: &str) -> Option<EditorCommand> {
	let command = match id {
		"undo" => EditorCommand::Undo,
		"redo" => EditorCommand::Redo,
		"editor.action.clipboardCutAction" => EditorCommand::Cut,
		"editor.action.clipboardCopyAction" => EditorCommand::Copy,
		// An empty string means "use the workbench clipboard".
		"editor.action.clipboardPasteAction" => EditorCommand::Paste(String::new()),
		"editor.action.selectAll" => EditorCommand::SelectAll,
		"editor.action.addSelectionToNextFindMatch" => EditorCommand::SelectNextOccurrence,
		"expandLineSelection" => EditorCommand::SelectLine,
		"editor.action.commentLine" => EditorCommand::ToggleLineComment,
		"editor.action.indentLines" => EditorCommand::IndentOrTab,
		"editor.action.outdentLines" => EditorCommand::Outdent,
		"editor.action.moveLinesUpAction" => EditorCommand::MoveLineUp,
		"editor.action.moveLinesDownAction" => EditorCommand::MoveLineDown,
		"editor.action.copyLinesUpAction" => EditorCommand::DuplicateLineUp,
		"editor.action.copyLinesDownAction" => EditorCommand::DuplicateLineDown,
		"editor.action.deleteLines" => EditorCommand::DeleteLines,
		"editor.action.insertCursorAbove" => EditorCommand::AddCursorAbove,
		"editor.action.insertCursorBelow" => EditorCommand::AddCursorBelow,
		"editor.action.nextMatchFindAction" => EditorCommand::FindNext,
		"editor.action.previousMatchFindAction" => EditorCommand::FindPrevious,
		_ => return None,
	};
	Some(command)
}
