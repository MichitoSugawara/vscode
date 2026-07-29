//! Behavioural tests for the workbench, driven the way a front-end drives it.

use std::fs;
use std::path::{Path, PathBuf};

use code_rs_config::keybinding::{Key, KeyStroke, Modifiers};
use code_rs_config::{Keymap, Settings};
use code_rs_editor::EditorCommand;
use code_rs_text::Position;
use tempfile::{tempdir, TempDir};

/// `CODE_RS_HOME` is process-wide, so tests that redirect the configuration
/// directory take turns and always put it back.
struct ConfigHome {
	_guard: std::sync::MutexGuard<'static, ()>,
}

static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

impl ConfigHome {
	fn set(path: &std::path::Path) -> Self {
		let guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
		// SAFETY: ENV_LOCK serialises every writer, and no other thread in this
		// test binary reads the environment outside of one of these guards.
		unsafe { std::env::set_var(code_rs_config::paths::HOME_ENV, path) };
		Self { _guard: guard }
	}
}

impl Drop for ConfigHome {
	fn drop(&mut self) {
		// SAFETY: see `set`.
		unsafe { std::env::remove_var(code_rs_config::paths::HOME_ENV) };
	}
}

use crate::quickpick::QuickPickKind;
use crate::session::SessionState;
use crate::workbench::{Focus, Workbench};

fn project() -> TempDir {
	let dir = tempdir().unwrap();
	let root = dir.path();
	fs::create_dir_all(root.join("src")).unwrap();
	fs::write(
		root.join("src/main.rs"),
		"fn main() {\n    println!(\"hi\");\n}\n",
	)
	.unwrap();
	fs::write(root.join("src/lib.rs"), "pub fn add(a: i32) -> i32 { a }\n").unwrap();
	fs::write(root.join("README.md"), "# project\n\nSome text.\n").unwrap();
	dir
}

fn workbench() -> Workbench {
	Workbench::new(Settings::defaults(), Keymap::defaults())
}

/// A stroke using the platform's primary modifier, as the default key map does.
fn primary(key: Key) -> KeyStroke {
	KeyStroke::new(key, Modifiers::primary())
}

fn plain(key: Key) -> KeyStroke {
	KeyStroke::plain(key)
}

fn typed(ch: char) -> KeyStroke {
	KeyStroke::char(ch)
}

#[test]
fn a_new_workbench_is_empty() {
	let workbench = workbench();
	assert!(workbench.is_empty());
	assert!(workbench.active_editor().is_none());
	assert_eq!(workbench.status().file, "No editor");
	assert!(!workbench.has_unsaved_changes());
}

#[test]
fn opening_a_file_creates_a_tab_with_the_right_language() {
	let dir = project();
	let mut workbench = workbench();
	let index = workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	assert_eq!(index, 0);
	assert_eq!(workbench.tabs.len(), 1);
	assert_eq!(workbench.tabs[0].label(), "main.rs");
	assert_eq!(workbench.active_editor().unwrap().language().get().id, "rust");
}

#[test]
fn opening_the_same_file_twice_focuses_the_existing_tab() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.open_file(&dir.path().join("src/lib.rs")).unwrap();
	assert_eq!(workbench.active, 1);

	let index = workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	assert_eq!(index, 0);
	assert_eq!(workbench.tabs.len(), 2);
	assert_eq!(workbench.active, 0);
}

#[test]
fn opening_a_missing_file_reports_an_error() {
	let dir = project();
	let mut workbench = workbench();
	let error = workbench.open_file(&dir.path().join("nope.rs")).unwrap_err();
	assert!(error.contains("nope.rs"));
	assert!(workbench.is_empty());
}

#[test]
fn untitled_documents_are_numbered() {
	let mut workbench = workbench();
	workbench.new_untitled();
	workbench.new_untitled();
	assert_eq!(workbench.tabs[0].label(), "Untitled-1");
	assert_eq!(workbench.tabs[1].label(), "Untitled-2");
	assert!(workbench.tabs[1].path.is_none());
}

#[test]
fn editing_marks_a_tab_dirty_and_saving_clears_it() {
	let dir = project();
	let path = dir.path().join("src/main.rs");
	let mut workbench = workbench();
	workbench.open_file(&path).unwrap();

	workbench.insert_text("// note\n");
	assert!(workbench.tabs[0].is_dirty());
	assert!(workbench.has_unsaved_changes());

	workbench.run_command("workbench.action.files.save");
	assert!(!workbench.tabs[0].is_dirty());
	assert!(fs::read_to_string(&path).unwrap().starts_with("// note"));
}

#[test]
fn saving_an_untitled_document_needs_a_name() {
	let mut workbench = workbench();
	workbench.new_untitled();
	assert!(!workbench.run_command("workbench.action.files.save"));
	assert!(workbench
		.notifications
		.latest()
		.unwrap()
		.message
		.contains("file name"));
}

#[test]
fn save_as_adopts_the_new_path_and_language() {
	let dir = project();
	let mut workbench = workbench();
	workbench.new_untitled();
	workbench.insert_text("fn main() {}");
	let target = dir.path().join("src/new.rs");
	workbench.save_tab_as(0, &target).unwrap();

	assert_eq!(workbench.tabs[0].label(), "new.rs");
	assert_eq!(workbench.active_editor().unwrap().language().get().id, "rust");
	assert!(!workbench.tabs[0].is_dirty());
	assert_eq!(fs::read_to_string(&target).unwrap(), "fn main() {}");
}

#[test]
fn save_all_writes_every_dirty_named_document() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.insert_text("//a");
	workbench.open_file(&dir.path().join("src/lib.rs")).unwrap();
	workbench.insert_text("//b");
	workbench.new_untitled();
	workbench.insert_text("untitled stays put");

	assert_eq!(workbench.save_all(), 2);
	assert!(workbench.tabs[2].is_dirty());
}

#[test]
fn reverting_discards_local_edits() {
	let dir = project();
	let path = dir.path().join("README.md");
	let original = fs::read_to_string(&path).unwrap();
	let mut workbench = workbench();
	workbench.open_file(&path).unwrap();
	workbench.insert_text("scribble");
	assert!(workbench.tabs[0].is_dirty());

	workbench.run_command("workbench.action.files.revert");
	assert_eq!(workbench.active_editor().unwrap().buffer.text(), original);
	assert!(!workbench.tabs[0].is_dirty());
}

#[test]
fn closing_tabs_keeps_the_active_index_sane() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.open_file(&dir.path().join("src/lib.rs")).unwrap();
	workbench.open_file(&dir.path().join("README.md")).unwrap();
	assert_eq!(workbench.active, 2);

	// Closing an earlier tab shifts the active index down.
	workbench.close_tab(0);
	assert_eq!(workbench.active, 1);
	assert_eq!(workbench.tabs.len(), 2);

	// Closing the active last tab falls back to the previous one.
	workbench.close_tab(1);
	assert_eq!(workbench.active, 0);
	workbench.close_tab(0);
	assert!(workbench.is_empty());
	assert!(!workbench.close_tab(0));
}

#[test]
fn tab_navigation_wraps() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.open_file(&dir.path().join("src/lib.rs")).unwrap();
	workbench.next_tab();
	assert_eq!(workbench.active, 0);
	workbench.previous_tab();
	assert_eq!(workbench.active, 1);
}

#[test]
fn commands_route_to_the_active_editor() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.insert_text("x");
	assert!(workbench.run_command("undo"));
	assert!(!workbench.tabs[0].is_dirty());
	assert!(workbench.run_command("redo"));
	assert!(workbench.tabs[0].is_dirty());
}

#[test]
fn unknown_commands_are_reported() {
	let mut workbench = workbench();
	assert!(!workbench.run_command("not.a.command"));
	assert!(workbench
		.notifications
		.latest()
		.unwrap()
		.message
		.contains("Unknown command"));
}

#[test]
fn every_registered_command_can_be_dispatched_without_panicking() {
	let dir = project();
	// One command opens settings.json; keep it inside the sandbox.
	let config = tempdir().unwrap();
	let _home = ConfigHome::set(config.path());
	for command in crate::COMMANDS {
		let mut workbench = workbench();
		workbench.open_folder(dir.path());
		workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
		// Quit is the only one that changes the process lifecycle; run it too,
		// it only sets a flag.
		workbench.run_command(command.id);
	}
}

#[test]
fn copy_and_paste_go_through_the_workbench_clipboard() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/lib.rs")).unwrap();
	workbench.run_editor_command(EditorCommand::SelectAll);
	workbench.run_command("editor.action.clipboardCopyAction");
	assert!(workbench.clipboard.contains("pub fn add"));

	workbench.new_untitled();
	workbench.run_command("editor.action.clipboardPasteAction");
	assert!(workbench
		.active_editor()
		.unwrap()
		.buffer
		.text()
		.contains("pub fn add"));
}

#[test]
fn typing_reaches_the_editor_through_the_key_map() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.handle_key(typed('/'));
	workbench.handle_key(typed('/'));
	assert!(workbench.active_editor().unwrap().buffer.text().starts_with("//"));
}

#[test]
fn bound_keys_run_commands_instead_of_typing() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	let before = workbench.active_editor().unwrap().buffer.text();

	workbench.handle_key(primary(Key::Char('a')));
	assert!(workbench.active_editor().unwrap().has_selection());
	assert_eq!(workbench.active_editor().unwrap().buffer.text(), before);
}

#[test]
fn arrow_keys_move_the_caret_and_shift_extends() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.handle_key(plain(Key::Right));
	assert_eq!(workbench.active_editor().unwrap().caret(), Position::new(0, 1));

	workbench.handle_key(KeyStroke::new(
		Key::Right,
		Modifiers {
			shift: true,
			..Modifiers::NONE
		},
	));
	assert!(workbench.active_editor().unwrap().has_selection());
}

#[test]
fn the_command_palette_filters_and_runs() {
	let mut workbench = workbench();
	workbench.new_untitled();
	workbench.handle_key(KeyStroke::new(
		Key::Char('p'),
		Modifiers {
			shift: true,
			..Modifiers::primary()
		},
	));
	assert!(workbench.quick_pick.open);
	assert_eq!(workbench.focus, Focus::QuickPick);
	assert_eq!(workbench.quick_pick.kind, QuickPickKind::Commands);

	for ch in "new untitled".chars() {
		workbench.handle_key(typed(ch));
	}
	assert_eq!(
		workbench.quick_pick.current().unwrap().id,
		"workbench.action.files.newUntitledFile"
	);
	workbench.handle_key(plain(Key::Enter));
	assert!(!workbench.quick_pick.open);
	assert_eq!(workbench.tabs.len(), 2);
}

#[test]
fn typing_in_the_palette_does_not_trigger_commands() {
	let mut workbench = workbench();
	workbench.new_untitled();
	workbench.show_command_palette();
	// 'p' is bound to quick open when combined with the primary modifier, but
	// bare characters must only reach the filter box.
	workbench.handle_key(typed('p'));
	assert_eq!(workbench.quick_pick.query, "p");
	assert_eq!(workbench.tabs.len(), 1);
	assert!(workbench.active_editor().unwrap().buffer.is_empty());
}

#[test]
fn quick_open_lists_workspace_files_and_opens_one() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_folder(dir.path());
	workbench.show_quick_open();
	assert!(workbench.quick_pick.items().len() >= 3);

	workbench.quick_pick.set_query("main.rs");
	workbench.accept_quick_pick();
	assert_eq!(workbench.tabs.len(), 1);
	assert_eq!(workbench.tabs[0].label(), "main.rs");
}

#[test]
fn go_to_line_moves_the_caret() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.show_go_to_line();
	workbench.quick_pick.set_query("2");
	assert!(workbench.accept_quick_pick());
	assert_eq!(workbench.active_editor().unwrap().caret().line, 1);
}

#[test]
fn go_to_line_ignores_nonsense() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.show_go_to_line();
	workbench.quick_pick.set_query("banana");
	assert!(!workbench.accept_quick_pick());
	assert_eq!(workbench.active_editor().unwrap().caret().line, 0);
}

#[test]
fn the_theme_picker_switches_themes() {
	let mut workbench = workbench();
	assert_eq!(workbench.theme.name, "Dark+");
	workbench.show_theme_picker();
	workbench.quick_pick.set_query("Light");
	assert!(workbench.accept_quick_pick());
	assert_eq!(workbench.theme.name, "Light+");
	assert_eq!(workbench.settings.str_or("workbench.colorTheme", ""), "Light+");
}

#[test]
fn escape_closes_the_palette_then_collapses_cursors() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.show_command_palette();
	workbench.handle_key(plain(Key::Escape));
	assert!(!workbench.quick_pick.open);
	assert_eq!(workbench.focus, Focus::Editor);

	workbench.run_editor_command(EditorCommand::SelectAll);
	workbench.handle_key(plain(Key::Escape));
	assert!(!workbench.active_editor().unwrap().has_selection());
}

#[test]
fn escape_hides_the_find_widget() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.run_command("actions.find");
	assert!(workbench.find_visible);
	workbench.run_command("workbench.action.cancel");
	assert!(!workbench.find_visible);
}

#[test]
fn chords_do_not_leak_into_the_document() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	let before = workbench.active_editor().unwrap().buffer.text();

	workbench.handle_key(primary(Key::Char('k')));
	assert!(workbench.keymap.has_pending());
	workbench.handle_key(primary(Key::Char('t')));
	assert_eq!(workbench.quick_pick.kind, QuickPickKind::Theme);
	assert_eq!(workbench.active_editor().unwrap().buffer.text(), before);
}

#[test]
fn the_side_bar_toggles() {
	let mut workbench = workbench();
	assert!(workbench.layout.side_bar_visible);
	workbench.run_command("workbench.action.toggleSidebarVisibility");
	assert!(!workbench.layout.side_bar_visible);
	workbench.run_command("workbench.action.toggleSidebarVisibility");
	assert!(workbench.layout.side_bar_visible);
}

#[test]
fn opening_a_folder_populates_the_explorer() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_folder(dir.path());
	assert!(workbench.workspace.is_some());
	let rows = workbench.explorer.as_mut().unwrap().rows();
	let names: Vec<&str> = rows.iter().map(|row| row.entry.name.as_str()).collect();
	assert_eq!(names, vec!["src", "README.md"]);
	assert_eq!(workbench.recent_folders().len(), 1);
}

#[test]
fn the_explorer_opens_files_with_the_keyboard() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_folder(dir.path());
	workbench.focus = Focus::Explorer;

	// Expand `src`, step onto `lib.rs`, open it.
	workbench.handle_key(plain(Key::Right));
	workbench.handle_key(plain(Key::Down));
	workbench.handle_key(plain(Key::Enter));
	assert_eq!(workbench.tabs.len(), 1);
	assert_eq!(workbench.tabs[0].label(), "lib.rs");
}

#[test]
fn settings_flow_through_to_editors() {
	let dir = project();
	let mut settings = Settings::defaults();
	settings.set("editor.tabSize", 2.into());
	settings.set("editor.insertSpaces", false.into());
	settings.set("editor.detectIndentation", false.into());
	settings.set("workbench.colorTheme", "Light+".into());

	let mut workbench = Workbench::new(settings, Keymap::defaults());
	workbench.open_file(&dir.path().join("README.md")).unwrap();
	assert_eq!(workbench.theme.name, "Light+");
	let style = workbench.active_editor().unwrap().indent_style();
	assert!(!style.use_spaces);
	assert_eq!(style.tab_size, 2);
}

#[test]
fn changed_settings_reach_already_open_editors() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("README.md")).unwrap();
	workbench.settings.set("editor.detectIndentation", false.into());
	workbench.settings.set("editor.tabSize", 8.into());
	workbench.settings.set("workbench.colorTheme", "Light+".into());
	workbench.apply_settings();

	assert_eq!(workbench.active_editor().unwrap().indent_style().size, 8);
	assert_eq!(workbench.theme.name, "Light+");
}

#[test]
fn detect_indentation_beats_the_configured_default() {
	let dir = tempdir().unwrap();
	let path = dir.path().join("two.rs");
	fs::write(&path, "fn a() {\n  b();\n  c();\n}\n").unwrap();

	let mut workbench = workbench();
	workbench.open_file(&path).unwrap();
	assert_eq!(workbench.active_editor().unwrap().indent_style().size, 2);
}

#[test]
fn the_status_bar_describes_the_active_editor() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_folder(dir.path());
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.run_editor_command(EditorCommand::Move {
		motion: code_rs_editor::Motion::Down,
		extend: false,
	});

	let status = workbench.status();
	assert_eq!(status.file, "src/main.rs");
	assert_eq!(status.position, "Ln 2, Col 1");
	assert_eq!(status.language, "Rust");
	assert_eq!(status.eol, "LF");
	assert_eq!(status.encoding, "UTF-8");
	assert!(!status.dirty);
}

#[test]
fn the_status_bar_counts_selected_characters_and_cursors() {
	let mut workbench = workbench();
	workbench.new_untitled();
	workbench.insert_text("hello world");
	workbench.run_editor_command(EditorCommand::SelectAll);
	assert_eq!(workbench.status().selection, "(11 selected)");

	workbench.run_editor_command(EditorCommand::CollapseSelection);
	workbench.insert_text("\nsecond line");
	workbench.run_editor_command(EditorCommand::AddCursorAbove);
	assert_eq!(workbench.status().selection, "(2 cursors)");
}

#[test]
fn find_in_files_needs_a_folder_and_a_query() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	assert!(!workbench.run_command("workbench.action.findInFiles"));

	workbench.open_folder(dir.path());
	workbench.active_editor_mut().unwrap().find.set_query("println");
	assert!(workbench.run_command("workbench.action.findInFiles"));
	let results = workbench.search_results.as_ref().unwrap();
	assert_eq!(results.hits.len(), 1);
}

#[test]
fn a_search_hit_can_be_revealed() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_folder(dir.path());
	workbench.new_untitled();
	workbench.active_editor_mut().unwrap().find.set_query("println");
	workbench.run_command("workbench.action.findInFiles");

	assert!(workbench.reveal_search_hit(0));
	assert_eq!(workbench.tabs.last().unwrap().label(), "main.rs");
	assert_eq!(workbench.active_editor().unwrap().caret().line, 1);
	assert!(!workbench.reveal_search_hit(99));
}

#[test]
fn session_state_round_trips_through_the_workbench() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_folder(dir.path());
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.open_file(&dir.path().join("README.md")).unwrap();
	workbench.layout.side_bar_visible = false;

	let state = workbench.session_state();
	assert_eq!(state.open_files.len(), 2);
	assert_eq!(state.active, 1);

	let mut restored = Workbench::new(Settings::defaults(), Keymap::defaults());
	restored.restore_session(&state);
	assert_eq!(restored.tabs.len(), 2);
	assert_eq!(restored.active, 1);
	assert!(!restored.layout.side_bar_visible);
	assert_eq!(restored.workspace, workbench.workspace);
}

#[test]
fn restoring_skips_files_that_have_disappeared() {
	let dir = project();
	let state = SessionState {
		workspace: Some(dir.path().to_path_buf()),
		open_files: vec![dir.path().join("src/main.rs"), PathBuf::from("/gone/away.rs")],
		active: 1,
		side_bar_visible: true,
		recent_folders: Vec::new(),
	};
	let mut workbench = workbench();
	workbench.restore_session(&state);
	assert_eq!(workbench.tabs.len(), 1);
	assert_eq!(workbench.active, 0);
}

#[test]
fn restoring_a_missing_workspace_is_harmless() {
	let state = SessionState {
		workspace: Some(PathBuf::from("/no/such/folder")),
		..SessionState::default()
	};
	let mut workbench = workbench();
	workbench.restore_session(&state);
	assert!(workbench.workspace.is_none());
	assert!(workbench.explorer.is_none());
}

#[test]
fn quitting_sets_and_clears_a_flag() {
	let mut workbench = workbench();
	assert!(!workbench.quit_requested());
	workbench.run_command("workbench.action.quit");
	assert!(workbench.quit_requested());
	workbench.cancel_quit();
	assert!(!workbench.quit_requested());
}

#[test]
fn tab_descriptions_disambiguate_same_named_files() {
	let dir = project();
	fs::create_dir_all(dir.path().join("tests")).unwrap();
	fs::write(dir.path().join("tests/main.rs"), "// test\n").unwrap();

	let mut workbench = workbench();
	workbench.open_folder(dir.path());
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.open_file(&dir.path().join("tests/main.rs")).unwrap();

	assert_eq!(workbench.tabs[0].label(), workbench.tabs[1].label());
	assert_eq!(
		workbench.tabs[0].description(workbench.workspace.as_deref()),
		"src"
	);
	assert_eq!(
		workbench.tabs[1].description(workbench.workspace.as_deref()),
		"tests"
	);
}

#[test]
fn binary_files_are_refused_with_a_message() {
	let dir = tempdir().unwrap();
	let path = dir.path().join("image.png");
	fs::write(&path, [0x89, b'P', b'N', b'G', 0x00, 0x01]).unwrap();

	let mut workbench = workbench();
	let error = workbench.open_file(&path).unwrap_err();
	assert!(error.contains("binary"));
	assert!(workbench.is_empty());
}

#[test]
fn crlf_files_keep_their_line_endings_when_saved() {
	let dir = tempdir().unwrap();
	let path = dir.path().join("win.txt");
	fs::write(&path, b"one\r\ntwo\r\n").unwrap();

	let mut workbench = workbench();
	workbench.open_file(&path).unwrap();
	assert_eq!(workbench.status().eol, "CRLF");
	workbench.insert_text("x");
	workbench.run_command("workbench.action.files.save");
	assert_eq!(fs::read(&path).unwrap(), b"xone\r\ntwo\r\n");
}

#[test]
fn save_formatting_options_apply_on_save() {
	let dir = tempdir().unwrap();
	let path = dir.path().join("messy.txt");
	fs::write(&path, "a   \nb").unwrap();

	let mut settings = Settings::defaults();
	settings.set("files.trimTrailingWhitespace", true.into());
	settings.set("files.insertFinalNewline", true.into());
	let mut workbench = Workbench::new(settings, Keymap::defaults());
	workbench.open_file(&path).unwrap();
	workbench.insert_text("");
	workbench.run_command("workbench.action.files.save");
	assert_eq!(fs::read_to_string(&path).unwrap(), "a\nb\n");
}

#[test]
fn the_trim_command_works_without_the_save_setting() {
	let mut workbench = workbench();
	workbench.new_untitled();
	workbench.insert_text("a   \nb\t");
	assert!(workbench.run_command("editor.action.trimTrailingWhitespace"));
	assert_eq!(workbench.active_editor().unwrap().buffer.text(), "a\nb");
	assert!(
		!workbench
			.active_editor()
			.unwrap()
			.options
			.trim_trailing_whitespace
	);
}

#[test]
fn opening_a_file_reveals_it_in_the_explorer() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_folder(dir.path());
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();

	let rows = workbench.explorer.as_mut().unwrap().rows();
	assert!(rows.iter().any(|row| row.entry.name == "main.rs"));
}

#[test]
fn paths_are_normalised_so_the_same_file_is_not_opened_twice() {
	let dir = project();
	let mut workbench = workbench();
	let direct = dir.path().join("src/main.rs");
	let indirect = dir.path().join("src/./nested/../main.rs");
	workbench.open_file(&direct).unwrap();
	workbench.open_file(&indirect).unwrap();
	assert_eq!(workbench.tabs.len(), 1);
}

#[test]
fn the_editor_survives_having_no_tabs() {
	let mut workbench = workbench();
	assert!(!workbench.run_command("undo"));
	assert!(!workbench.insert_text("x"));
	assert!(!workbench.handle_key(plain(Key::Right)));
	assert!(!workbench.reveal_search_hit(0));
	assert_eq!(workbench.status().position, "");
}

#[test]
fn open_settings_creates_the_file_on_first_use() {
	let dir = tempdir().unwrap();
	let _home = ConfigHome::set(dir.path());

	let mut workbench = workbench();
	assert!(workbench.run_command("workbench.action.openSettings"));
	assert_eq!(workbench.tabs[0].label(), "settings.json");
	assert!(Path::new(&dir.path().join("settings.json")).is_file());
}
