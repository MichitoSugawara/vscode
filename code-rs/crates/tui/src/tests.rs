//! Rendering tests that drive the real UI into an in-memory terminal.

use std::fs;

use code_rs_config::keybinding::{Key, KeyStroke, Modifiers};
use code_rs_config::{Keymap, Settings};
use code_rs_editor::EditorCommand;
use code_rs_workbench::workbench::Focus;
use code_rs_workbench::Workbench;
use ratatui::style::{Color, Modifier};
use tempfile::{tempdir, TempDir};

use crate::render::{buffer_lines, editor_area, render_to_buffer, to_color, SIDE_BAR_WIDTH};
use crate::screenshot;

const WIDTH: u16 = 80;
const HEIGHT: u16 = 24;

fn project() -> TempDir {
	let dir = tempdir().unwrap();
	fs::create_dir_all(dir.path().join("src")).unwrap();
	fs::write(
		dir.path().join("src/main.rs"),
		"fn main() {\n    let greeting = \"hello\";\n    println!(\"{greeting}\");\n}\n",
	)
	.unwrap();
	fs::write(dir.path().join("README.md"), "# Title\n").unwrap();
	dir
}

fn workbench() -> Workbench {
	Workbench::new(Settings::defaults(), Keymap::defaults())
}

fn rendered(workbench: &mut Workbench) -> Vec<String> {
	buffer_lines(&render_to_buffer(workbench, WIDTH, HEIGHT))
}

fn contains(lines: &[String], needle: &str) -> bool {
	lines.iter().any(|line| line.contains(needle))
}

#[test]
fn the_welcome_screen_lists_the_main_shortcuts() {
	let mut workbench = workbench();
	let lines = rendered(&mut workbench);
	assert!(contains(&lines, "Code-OSS Rust"));
	assert!(contains(&lines, "Go to File"));
	assert!(contains(&lines, "Show All Commands"));
}

#[test]
fn an_open_file_is_drawn_with_line_numbers() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	let lines = rendered(&mut workbench);

	assert!(contains(&lines, "fn main() {"));
	assert!(contains(&lines, "println!"));
	// Gutter numbering starts at one.
	assert!(lines
		.iter()
		.any(|line| line.trim_start().starts_with("1 fn main")));
	assert!(lines.iter().any(|line| line.trim_start().starts_with("4 }")));
}

#[test]
fn the_tab_bar_shows_names_and_the_dirty_marker() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.open_file(&dir.path().join("README.md")).unwrap();

	let lines = rendered(&mut workbench);
	assert!(lines[0].contains("main.rs"));
	assert!(lines[0].contains("README.md"));
	assert!(!lines[0].contains('●'));

	workbench.insert_text("x");
	let lines = rendered(&mut workbench);
	assert!(lines[0].contains("README.md●"));
}

#[test]
fn the_status_bar_reports_position_and_language() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_folder(dir.path());
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.run_editor_command(EditorCommand::Move {
		motion: code_rs_editor::Motion::Down,
		extend: false,
	});

	let lines = rendered(&mut workbench);
	let status = lines.last().unwrap();
	assert!(status.contains("src/main.rs"));
	assert!(status.contains("Ln 2, Col 1"));
	assert!(status.contains("Rust"));
	assert!(status.contains("LF"));
	assert!(status.contains("UTF-8"));
}

#[test]
fn the_status_bar_can_be_hidden() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.run_command("workbench.action.toggleStatusbarVisibility");
	let lines = rendered(&mut workbench);
	assert!(!contains(&lines, "Ln 1, Col 1"));
}

#[test]
fn the_explorer_is_drawn_beside_the_editor() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_folder(dir.path());
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();

	let lines = rendered(&mut workbench);
	// Opening a file reveals it, so `src` is drawn expanded.
	assert!(contains(&lines, "▾ src"));
	assert!(contains(&lines, "main.rs"));
	assert!(contains(&lines, "README.md"));
	// The document starts after the side bar.
	let code_line = lines.iter().find(|line| line.contains("fn main")).unwrap();
	assert!(code_line.find("fn main").unwrap() >= SIDE_BAR_WIDTH as usize);
}

#[test]
fn hiding_the_side_bar_gives_the_space_to_the_editor() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_folder(dir.path());
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.run_command("workbench.action.toggleSidebarVisibility");

	let lines = rendered(&mut workbench);
	assert!(!contains(&lines, "README.md"));
	let code_line = lines.iter().find(|line| line.contains("fn main")).unwrap();
	assert!(code_line.find("fn main").unwrap() < 6);
}

#[test]
fn syntax_colours_reach_the_terminal_buffer() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	let theme = workbench.theme.clone();
	let buffer = render_to_buffer(&mut workbench, WIDTH, HEIGHT);

	// Row 1 is the first document line; the gutter is "1 " then `fn`.
	let keyword = to_color(theme.token_color(code_rs_syntax::TokenKind::Keyword));
	let cell = buffer[(3u16, 1u16)].clone();
	assert_eq!(cell.symbol(), "f");
	assert_eq!(cell.fg, keyword);
}

#[test]
fn strings_and_keywords_get_different_colours() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	let theme = workbench.theme.clone();
	let buffer = render_to_buffer(&mut workbench, WIDTH, HEIGHT);

	let mut seen = std::collections::HashSet::new();
	for x in 0..WIDTH {
		for y in 1..5 {
			seen.insert(format!("{:?}", buffer[(x, y)].fg));
		}
	}
	assert!(seen.contains(&format!(
		"{:?}",
		to_color(theme.token_color(code_rs_syntax::TokenKind::StringLit))
	)));
	assert!(seen.contains(&format!(
		"{:?}",
		to_color(theme.token_color(code_rs_syntax::TokenKind::Keyword))
	)));
}

#[test]
fn the_selection_is_painted() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.run_editor_command(EditorCommand::SelectAll);
	let theme = workbench.theme.clone();
	let buffer = render_to_buffer(&mut workbench, WIDTH, HEIGHT);

	assert_eq!(buffer[(3u16, 1u16)].bg, to_color(theme.selection));
}

#[test]
fn extra_cursors_are_marked() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.run_editor_command(EditorCommand::AddCursorBelow);
	let buffer = render_to_buffer(&mut workbench, WIDTH, HEIGHT);

	let reversed = (0..WIDTH)
		.flat_map(|x| (1..5).map(move |y| (x, y)))
		.any(|(x, y)| buffer[(x, y)].modifier.contains(Modifier::REVERSED));
	assert!(reversed, "no cell marked for the secondary cursor");
}

#[test]
fn tabs_are_expanded_to_the_tab_stop() {
	let dir = tempdir().unwrap();
	let path = dir.path().join("tabs.txt");
	fs::write(&path, "\tindented\n").unwrap();
	let mut workbench = workbench();
	workbench.open_file(&path).unwrap();

	let lines = rendered(&mut workbench);
	let line = lines.iter().find(|line| line.contains("indented")).unwrap();
	// A three-column gutter (" 1 ") plus four columns of expanded tab.
	assert_eq!(line.find("indented"), Some(7));
}

#[test]
fn long_lines_scroll_horizontally_with_the_caret() {
	let dir = tempdir().unwrap();
	let path = dir.path().join("wide.txt");
	// Distinct markers at both ends: the alphabet alone repeats, so a naive
	// substring check would match the wrong part of the line.
	let long = format!("START{}FINISH", "-".repeat(200));
	fs::write(&path, format!("{long}\n")).unwrap();

	let mut workbench = workbench();
	workbench.open_file(&path).unwrap();
	workbench.run_editor_command(EditorCommand::Move {
		motion: code_rs_editor::Motion::LineEnd,
		extend: false,
	});
	let lines = rendered(&mut workbench);
	// The end of the line is visible, the beginning has scrolled away.
	assert!(contains(&lines, "FINISH"));
	assert!(!contains(&lines, "START"));
}

#[test]
fn the_viewport_follows_the_caret_down_a_long_file() {
	let dir = tempdir().unwrap();
	let path = dir.path().join("long.txt");
	let text: String = (0..500).map(|index| format!("line {index}\n")).collect();
	fs::write(&path, text).unwrap();

	let mut workbench = workbench();
	workbench.open_file(&path).unwrap();
	for _ in 0..60 {
		workbench.run_editor_command(EditorCommand::Move {
			motion: code_rs_editor::Motion::Down,
			extend: false,
		});
	}
	let lines = rendered(&mut workbench);
	assert!(contains(&lines, "line 60"));
	assert!(!contains(&lines, "line 0\n"));
}

#[test]
fn the_command_palette_overlays_the_editor() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.show_command_palette();
	workbench.quick_pick.set_query("theme");

	let lines = rendered(&mut workbench);
	assert!(contains(&lines, "Type a command"));
	assert!(contains(&lines, "Color Theme"));
	assert!(contains(&lines, "theme"));
}

#[test]
fn the_palette_says_when_nothing_matches() {
	let mut workbench = workbench();
	workbench.show_command_palette();
	workbench.quick_pick.set_query("zzzzzz");
	let lines = rendered(&mut workbench);
	assert!(contains(&lines, "No matching results"));
}

#[test]
fn the_find_widget_shows_the_query_and_match_count() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.run_command("actions.find");
	for ch in "greeting".chars() {
		workbench.handle_key(KeyStroke::char(ch));
	}

	let lines = rendered(&mut workbench);
	assert!(contains(&lines, "Find greeting"));
	assert!(contains(&lines, "/2"));
	assert_eq!(workbench.focus, Focus::Find);
	// Typing in the find box must not touch the document.
	assert!(!workbench.tabs[0].is_dirty());
}

#[test]
fn find_matches_are_highlighted_in_the_document() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.run_command("actions.find");
	for ch in "greeting".chars() {
		workbench.handle_key(KeyStroke::char(ch));
	}
	let theme = workbench.theme.clone();
	let buffer = render_to_buffer(&mut workbench, WIDTH, HEIGHT);

	let highlighted = (0..WIDTH)
		.flat_map(|x| (1..5).map(move |y| (x, y)))
		.any(|(x, y)| buffer[(x, y)].bg == to_color(theme.find_match));
	assert!(highlighted, "no cell painted with the find highlight");
}

#[test]
fn the_replace_row_appears_only_when_asked_for() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.run_command("actions.find");
	assert!(!contains(&rendered(&mut workbench), "Repl"));

	workbench.run_command("editor.action.startFindReplaceAction");
	assert!(contains(&rendered(&mut workbench), "Repl"));
}

#[test]
fn notifications_appear_in_the_status_bar() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.insert_text("x");
	workbench.run_command("workbench.action.files.save");

	let lines = rendered(&mut workbench);
	assert!(contains(&lines, "Saved main.rs"));
}

#[test]
fn the_light_theme_changes_the_background() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	// Row 3 is a document line away from the caret, so it shows the plain
	// editor background rather than the current-line highlight.
	let dark = render_to_buffer(&mut workbench, WIDTH, HEIGHT)[(10u16, 3u16)].bg;

	workbench.set_theme("Light+");
	let light = render_to_buffer(&mut workbench, WIDTH, HEIGHT)[(10u16, 3u16)].bg;
	assert_ne!(dark, light);
	assert_eq!(light, Color::Rgb(0xff, 0xff, 0xff));
}

#[test]
fn mouse_coordinates_map_back_to_document_positions() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	// Render once so the viewport knows its size.
	let _ = rendered(&mut workbench);

	let full = ratatui::layout::Rect::new(0, 0, WIDTH, HEIGHT);
	let area = editor_area(full, &workbench);
	let editor = workbench.active_editor().unwrap();
	let position = crate::render::document_position(editor, area, area.x + 3 + 5, area.y + 1);
	assert_eq!(position.line, 1);
	assert_eq!(position.column, 5);
}

#[test]
fn rendering_survives_a_tiny_terminal() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_folder(dir.path());
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	workbench.show_command_palette();
	// Deliberately absurd sizes: nothing may panic or index out of bounds.
	for (width, height) in [(20u16, 5u16), (10, 3), (4, 2), (1, 1)] {
		let _ = render_to_buffer(&mut workbench, width, height);
	}
}

#[test]
fn the_screenshot_helper_produces_readable_text() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_folder(dir.path());
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();
	let text = screenshot(&mut workbench, WIDTH, HEIGHT);
	assert!(text.contains("fn main"));
	assert!(text.lines().count() as u16 == HEIGHT);
}

#[test]
fn a_full_editing_session_renders_at_every_step() {
	let dir = project();
	let mut workbench = workbench();
	workbench.open_folder(dir.path());
	workbench.open_file(&dir.path().join("src/main.rs")).unwrap();

	let steps: Vec<KeyStroke> = vec![
		KeyStroke::new(Key::Char('a'), Modifiers::primary()),
		KeyStroke::char('x'),
		KeyStroke::new(Key::Char('z'), Modifiers::primary()),
		KeyStroke::plain(Key::Down),
		KeyStroke::plain(Key::End),
		KeyStroke::plain(Key::Enter),
		KeyStroke::char('/'),
		KeyStroke::char('/'),
		KeyStroke::new(Key::Char('s'), Modifiers::primary()),
	];
	for stroke in steps {
		workbench.handle_key(stroke);
		let lines = rendered(&mut workbench);
		assert!(!lines.is_empty());
	}
	assert!(fs::read_to_string(dir.path().join("src/main.rs"))
		.unwrap()
		.contains("//"));
}
