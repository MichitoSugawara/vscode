//! Command line parsing and workbench construction.

use std::path::{Path, PathBuf};

use clap::Parser;
use code_rs_config::{paths, Keymap, Settings};
use code_rs_workbench::{SessionState, Workbench};

#[derive(Parser, Debug, Clone)]
#[command(
	name = "code-rs",
	version,
	about = "Code-OSS Rust — a code editor in the shape of VS Code, written in Rust",
	long_about = None
)]
pub struct Cli {
	/// Files and folders to open.
	#[arg(value_name = "PATH")]
	pub paths: Vec<PathBuf>,

	/// Run in the terminal instead of opening a window.
	#[arg(long, short = 't')]
	pub tui: bool,

	/// Open the first file at this line (1-based).
	#[arg(long, short = 'g', value_name = "LINE")]
	pub goto: Option<usize>,

	/// Render one frame of the terminal UI to stdout and exit. Useful for
	/// smoke tests and for machines with no display.
	#[arg(long, value_name = "WIDTHxHEIGHT", num_args = 0..=1, default_missing_value = "100x30")]
	pub screenshot: Option<String>,

	/// Ignore the saved session and start clean.
	#[arg(long)]
	pub no_restore: bool,

	/// Print where settings and keybindings live, then exit.
	#[arg(long)]
	pub config_path: bool,
}

/// Parses `WIDTHxHEIGHT`, falling back to a sensible terminal size.
pub fn parse_size(text: &str) -> (u16, u16) {
	let mut parts = text.split(['x', 'X', ',']);
	let width = parts
		.next()
		.and_then(|part| part.trim().parse().ok())
		.unwrap_or(100);
	let height = parts
		.next()
		.and_then(|part| part.trim().parse().ok())
		.unwrap_or(30);
	(width.clamp(20, 500), height.clamp(5, 200))
}

/// Loads settings and keybindings, reporting problems as notifications rather
/// than refusing to start.
pub fn load_configuration() -> (Settings, Keymap, Vec<String>) {
	let mut problems = Vec::new();

	let mut settings = Settings::defaults();
	match paths::read_optional(&paths::settings_file()) {
		Ok(Some(text)) => match Settings::from_jsonc(&text) {
			Ok(loaded) => settings = loaded,
			Err(error) => problems.push(format!("settings.json: {error}")),
		},
		Ok(None) => {}
		Err(error) => problems.push(format!("settings.json: {error}")),
	}

	let mut keymap = Keymap::defaults();
	match paths::read_optional(&paths::keybindings_file()) {
		Ok(Some(text)) => {
			if let Err(error) = keymap.merge_jsonc(&text) {
				problems.push(format!("keybindings.json: {error}"));
			}
		}
		Ok(None) => {}
		Err(error) => problems.push(format!("keybindings.json: {error}")),
	}

	(settings, keymap, problems)
}

/// Builds the workbench described by the command line.
pub fn build_workbench(cli: &Cli) -> Workbench {
	let (settings, keymap, problems) = load_configuration();
	let mut workbench = Workbench::new(settings, keymap);
	for problem in problems {
		workbench.notifications.error(problem);
	}

	let opened_anything = open_paths(&mut workbench, &cli.paths);

	// Restoring only makes sense when the user did not name anything.
	if !opened_anything && !cli.no_restore {
		let state = SessionState::load(&paths::state_file());
		workbench.restore_session(&state);
	}
	if workbench.is_empty() && workbench.workspace.is_none() {
		// Nothing to show: start with an empty document rather than a blank
		// window with no way in.
		workbench.new_untitled();
	}
	if let Some(line) = cli.goto {
		if let Some(editor) = workbench.active_editor_mut() {
			editor.go_to_line(line);
		}
	}
	workbench
}

/// Opens every path from the command line. Returns whether anything opened.
pub fn open_paths(workbench: &mut Workbench, paths: &[PathBuf]) -> bool {
	let mut opened = false;
	for path in paths {
		if code_rs_fs::file::is_dir(path) {
			workbench.open_folder(path);
			opened = true;
		} else if code_rs_fs::file::is_file(path) {
			match workbench.open_file(path) {
				Ok(_) => opened = true,
				Err(error) => workbench.notifications.error(error),
			}
		} else {
			// A path that does not exist yet becomes a new empty document, the
			// way `code new-file.txt` behaves.
			match new_file_at(workbench, path) {
				Ok(()) => opened = true,
				Err(error) => workbench.notifications.error(error),
			}
		}
	}
	opened
}

fn new_file_at(workbench: &mut Workbench, path: &Path) -> Result<(), String> {
	let index = workbench.new_untitled();
	let normalized = code_rs_fs::normalize(path);
	let Some(tab) = workbench.tabs.get_mut(index) else {
		return Err("could not create the document".to_owned());
	};
	tab.path = Some(normalized.clone());
	tab.untitled_number = None;
	tab.editor
		.set_language(code_rs_syntax::language_for_path(&normalized));
	Ok(())
}

/// Saves the session, ignoring failures — losing it must never break exit.
pub fn persist_session(workbench: &Workbench) {
	let _ = paths::ensure_app_dir();
	let _ = workbench.session_state().save(&paths::state_file());
}

#[cfg(test)]
mod tests {
	use super::*;
	use clap::Parser;
	use std::fs;
	use tempfile::tempdir;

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

	#[test]
	fn the_command_line_parses() {
		let cli = Cli::parse_from(["code-rs", "a.txt", "b.txt", "--tui", "--goto", "42"]);
		assert_eq!(cli.paths.len(), 2);
		assert!(cli.tui);
		assert_eq!(cli.goto, Some(42));
		assert!(cli.screenshot.is_none());
	}

	#[test]
	fn screenshot_has_a_default_size() {
		let cli = Cli::parse_from(["code-rs", "--screenshot"]);
		assert_eq!(cli.screenshot.as_deref(), Some("100x30"));
		let cli = Cli::parse_from(["code-rs", "--screenshot", "120x40"]);
		assert_eq!(cli.screenshot.as_deref(), Some("120x40"));
	}

	#[test]
	fn sizes_parse_and_clamp() {
		assert_eq!(parse_size("120x40"), (120, 40));
		assert_eq!(parse_size("80,24"), (80, 24));
		assert_eq!(parse_size("nonsense"), (100, 30));
		assert_eq!(parse_size("1x1"), (20, 5));
		assert_eq!(parse_size("9999x9999"), (500, 200));
	}

	#[test]
	fn opening_a_folder_and_a_file() {
		let dir = tempdir().unwrap();
		fs::write(dir.path().join("a.rs"), "fn a() {}\n").unwrap();

		let mut workbench = Workbench::default();
		let opened = open_paths(
			&mut workbench,
			&[dir.path().to_path_buf(), dir.path().join("a.rs")],
		);
		assert!(opened);
		assert!(workbench.workspace.is_some());
		assert_eq!(workbench.tabs.len(), 1);
	}

	#[test]
	fn a_path_that_does_not_exist_becomes_a_new_document() {
		let dir = tempdir().unwrap();
		let path = dir.path().join("brand-new.rs");
		let mut workbench = Workbench::default();
		assert!(open_paths(&mut workbench, std::slice::from_ref(&path)));

		assert_eq!(workbench.tabs.len(), 1);
		assert_eq!(workbench.tabs[0].label(), "brand-new.rs");
		assert_eq!(workbench.active_editor().unwrap().language().get().id, "rust");
		// Nothing is written until the user saves.
		assert!(!path.exists());
	}

	#[test]
	fn an_empty_command_line_still_gives_the_user_a_document() {
		let dir = tempdir().unwrap();
		let _home = ConfigHome::set(dir.path());
		let cli = Cli::parse_from(["code-rs", "--no-restore"]);
		let workbench = build_workbench(&cli);
		assert_eq!(workbench.tabs.len(), 1);
	}

	#[test]
	fn goto_moves_the_caret_in_the_opened_file() {
		let dir = tempdir().unwrap();
		let path = dir.path().join("many.txt");
		fs::write(&path, (0..20).map(|i| format!("line {i}\n")).collect::<String>()).unwrap();
		let _home = ConfigHome::set(dir.path());

		let cli = Cli::parse_from(["code-rs", path.to_str().unwrap(), "--goto", "7", "--no-restore"]);
		let workbench = build_workbench(&cli);
		assert_eq!(workbench.active_editor().unwrap().caret().line, 6);
	}

	#[test]
	fn broken_configuration_is_reported_but_does_not_stop_startup() {
		let dir = tempdir().unwrap();
		fs::write(dir.path().join("settings.json"), "{ this is not json").unwrap();
		fs::write(dir.path().join("keybindings.json"), "{}").unwrap();
		let _home = ConfigHome::set(dir.path());

		let (settings, _, problems) = load_configuration();
		assert_eq!(problems.len(), 2);
		// Defaults survive.
		assert_eq!(settings.usize_or("editor.tabSize", 0), 4);

		let cli = Cli::parse_from(["code-rs", "--no-restore"]);
		let workbench = build_workbench(&cli);
		assert_eq!(workbench.notifications.len(), 2);
	}

	#[test]
	fn valid_configuration_is_applied() {
		let dir = tempdir().unwrap();
		fs::write(
			dir.path().join("settings.json"),
			r#"{ "editor": { "tabSize": 2 }, "workbench.colorTheme": "Light+" }"#,
		)
		.unwrap();
		fs::write(
			dir.path().join("keybindings.json"),
			r#"[ { "key": "mod+shift+d", "command": "editor.action.deleteLines" } ]"#,
		)
		.unwrap();
		let _home = ConfigHome::set(dir.path());

		let (settings, keymap, problems) = load_configuration();
		assert!(problems.is_empty());
		assert_eq!(settings.usize_or("editor.tabSize", 0), 2);
		assert!(keymap.shortcut_for("editor.action.deleteLines").is_some());
	}

	#[test]
	fn the_session_round_trips_through_disk() {
		let dir = tempdir().unwrap();
		let project = dir.path().join("project");
		fs::create_dir_all(&project).unwrap();
		fs::write(project.join("main.rs"), "fn main() {}\n").unwrap();
		let _home = ConfigHome::set(&dir.path().join("config"));

		let mut workbench = Workbench::default();
		workbench.open_folder(&project);
		workbench.open_file(&project.join("main.rs")).unwrap();
		persist_session(&workbench);

		let cli = Cli::parse_from(["code-rs"]);
		let restored = build_workbench(&cli);
		assert_eq!(restored.tabs.len(), 1);
		assert_eq!(restored.tabs[0].label(), "main.rs");
		assert_eq!(restored.workspace, Some(code_rs_fs::normalize(&project)));
	}

	#[test]
	fn no_restore_starts_clean() {
		let dir = tempdir().unwrap();
		let project = dir.path().join("project");
		fs::create_dir_all(&project).unwrap();
		fs::write(project.join("main.rs"), "fn main() {}\n").unwrap();
		let _home = ConfigHome::set(&dir.path().join("config"));

		let mut workbench = Workbench::default();
		workbench.open_file(&project.join("main.rs")).unwrap();
		persist_session(&workbench);

		let cli = Cli::parse_from(["code-rs", "--no-restore"]);
		let restored = build_workbench(&cli);
		assert_eq!(restored.tabs[0].label(), "Untitled-1");
	}
}
