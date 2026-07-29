//! Where configuration lives on each platform.
//!
//! | Platform | Location                                          |
//! |----------|---------------------------------------------------|
//! | Windows  | `%APPDATA%\code-rs`                               |
//! | macOS    | `~/Library/Application Support/code-rs`           |
//! | Linux    | `$XDG_CONFIG_HOME/code-rs` (or `~/.config/code-rs`)|
//!
//! Setting `CODE_RS_HOME` overrides all of it, which is what the tests use and
//! what makes a portable install possible.

use std::io;
use std::path::PathBuf;

pub const HOME_ENV: &str = "CODE_RS_HOME";
const APP_FOLDER: &str = "code-rs";

/// Root directory for settings, keybindings and session state.
pub fn app_dir() -> PathBuf {
	if let Some(custom) = std::env::var_os(HOME_ENV) {
		if !custom.is_empty() {
			return PathBuf::from(custom);
		}
	}
	dirs::config_dir()
		.unwrap_or_else(|| dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")))
		.join(APP_FOLDER)
}

pub fn settings_file() -> PathBuf {
	app_dir().join("settings.json")
}

pub fn keybindings_file() -> PathBuf {
	app_dir().join("keybindings.json")
}

/// Open editors, recent folders and window layout.
pub fn state_file() -> PathBuf {
	app_dir().join("state.json")
}

/// Creates the configuration directory if it is missing.
pub fn ensure_app_dir() -> io::Result<PathBuf> {
	let dir = app_dir();
	std::fs::create_dir_all(&dir)?;
	Ok(dir)
}

/// Reads a configuration file, returning `None` when it does not exist yet.
/// Any other error is reported so the user learns about permission problems.
pub fn read_optional(path: &std::path::Path) -> io::Result<Option<String>> {
	match std::fs::read_to_string(path) {
		Ok(text) => Ok(Some(text)),
		Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
		Err(error) => Err(error),
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::sync::Mutex;

	/// `set_var` is process-wide, so the environment tests take turns.
	static ENV_LOCK: Mutex<()> = Mutex::new(());

	#[test]
	fn the_home_override_wins() {
		let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
		let dir = tempfile::tempdir().unwrap();
		// SAFETY: guarded by ENV_LOCK; no other thread reads the environment
		// while this test runs.
		unsafe { std::env::set_var(HOME_ENV, dir.path()) };
		assert_eq!(app_dir(), dir.path());
		assert_eq!(settings_file(), dir.path().join("settings.json"));
		assert_eq!(keybindings_file(), dir.path().join("keybindings.json"));
		assert_eq!(state_file(), dir.path().join("state.json"));
		unsafe { std::env::remove_var(HOME_ENV) };
	}

	#[test]
	fn an_empty_override_is_ignored() {
		let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
		unsafe { std::env::set_var(HOME_ENV, "") };
		assert!(app_dir().ends_with(APP_FOLDER));
		unsafe { std::env::remove_var(HOME_ENV) };
	}

	#[test]
	fn the_default_location_is_under_the_user_config_directory() {
		let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
		unsafe { std::env::remove_var(HOME_ENV) };
		let dir = app_dir();
		assert!(dir.ends_with(APP_FOLDER));
		assert!(dir.is_absolute() || dir.starts_with("."));
	}

	#[test]
	fn ensure_creates_the_directory() {
		let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
		let dir = tempfile::tempdir().unwrap();
		let nested = dir.path().join("a/b");
		unsafe { std::env::set_var(HOME_ENV, &nested) };
		let created = ensure_app_dir().unwrap();
		assert!(created.is_dir());
		unsafe { std::env::remove_var(HOME_ENV) };
	}

	#[test]
	fn missing_files_read_as_none() {
		let dir = tempfile::tempdir().unwrap();
		let path = dir.path().join("settings.json");
		assert_eq!(read_optional(&path).unwrap(), None);
		std::fs::write(&path, "{}").unwrap();
		assert_eq!(read_optional(&path).unwrap().as_deref(), Some("{}"));
	}
}
