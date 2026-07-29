//! Persisted window state: which folder and files were open last time.

use std::io;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionState {
	pub workspace: Option<PathBuf>,
	pub open_files: Vec<PathBuf>,
	pub active: usize,
	pub side_bar_visible: bool,
	pub recent_folders: Vec<PathBuf>,
}

impl Default for SessionState {
	fn default() -> Self {
		Self {
			workspace: None,
			open_files: Vec::new(),
			active: 0,
			side_bar_visible: true,
			recent_folders: Vec::new(),
		}
	}
}

const MAX_RECENT_FOLDERS: usize = 12;

impl SessionState {
	pub fn to_json(&self) -> Value {
		json!({
			"workspace": self.workspace.as_ref().map(|path| path.to_string_lossy()),
			"openFiles": self
				.open_files
				.iter()
				.map(|path| path.to_string_lossy().into_owned())
				.collect::<Vec<_>>(),
			"active": self.active,
			"sideBarVisible": self.side_bar_visible,
			"recentFolders": self
				.recent_folders
				.iter()
				.map(|path| path.to_string_lossy().into_owned())
				.collect::<Vec<_>>(),
		})
	}

	pub fn from_json(value: &Value) -> Self {
		let paths = |key: &str| -> Vec<PathBuf> {
			value
				.get(key)
				.and_then(Value::as_array)
				.map(|items| {
					items
						.iter()
						.filter_map(Value::as_str)
						.map(PathBuf::from)
						.collect()
				})
				.unwrap_or_default()
		};
		let defaults = SessionState::default();
		Self {
			workspace: value.get("workspace").and_then(Value::as_str).map(PathBuf::from),
			open_files: paths("openFiles"),
			active: value
				.get("active")
				.and_then(Value::as_u64)
				.map(|value| value as usize)
				.unwrap_or(0),
			side_bar_visible: value
				.get("sideBarVisible")
				.and_then(Value::as_bool)
				.unwrap_or(defaults.side_bar_visible),
			recent_folders: paths("recentFolders"),
		}
	}

	/// Reads the state file. A missing or corrupt file yields the defaults —
	/// losing the previous layout must never stop the editor from starting.
	pub fn load(path: &Path) -> Self {
		let Ok(text) = std::fs::read_to_string(path) else {
			return SessionState::default();
		};
		match serde_json::from_str::<Value>(&text) {
			Ok(value) => SessionState::from_json(&value),
			Err(_) => SessionState::default(),
		}
	}

	pub fn save(&self, path: &Path) -> io::Result<()> {
		if let Some(parent) = path.parent() {
			std::fs::create_dir_all(parent)?;
		}
		let text = serde_json::to_string_pretty(&self.to_json())
			.unwrap_or_else(|_| SessionState::default().to_json().to_string());
		std::fs::write(path, text)
	}

	/// Moves `folder` to the front of the recent list, keeping it deduplicated
	/// and bounded.
	pub fn remember_folder(&mut self, folder: &Path) {
		self.recent_folders
			.retain(|existing| !code_rs_fs::paths_equal(existing, folder));
		self.recent_folders.insert(0, folder.to_path_buf());
		self.recent_folders.truncate(MAX_RECENT_FOLDERS);
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use tempfile::tempdir;

	fn sample() -> SessionState {
		SessionState {
			workspace: Some(PathBuf::from("/work/project")),
			open_files: vec![PathBuf::from("/work/project/a.rs"), PathBuf::from("/work/b.rs")],
			active: 1,
			side_bar_visible: false,
			recent_folders: vec![PathBuf::from("/work/project")],
		}
	}

	#[test]
	fn state_round_trips_through_json() {
		let state = sample();
		let restored = SessionState::from_json(&state.to_json());
		assert_eq!(restored, state);
	}

	#[test]
	fn state_round_trips_through_a_file() {
		let dir = tempdir().unwrap();
		let path = dir.path().join("nested/state.json");
		let state = sample();
		state.save(&path).unwrap();
		assert_eq!(SessionState::load(&path), state);
	}

	#[test]
	fn a_missing_file_gives_the_defaults() {
		let dir = tempdir().unwrap();
		let state = SessionState::load(&dir.path().join("absent.json"));
		assert_eq!(state, SessionState::default());
		assert!(state.side_bar_visible);
	}

	#[test]
	fn a_corrupt_file_gives_the_defaults() {
		let dir = tempdir().unwrap();
		let path = dir.path().join("state.json");
		std::fs::write(&path, "not json at all").unwrap();
		assert_eq!(SessionState::load(&path), SessionState::default());
	}

	#[test]
	fn partial_state_fills_in_defaults() {
		let value = serde_json::json!({ "active": 3 });
		let state = SessionState::from_json(&value);
		assert_eq!(state.active, 3);
		assert!(state.side_bar_visible);
		assert!(state.open_files.is_empty());
		assert!(state.workspace.is_none());
	}

	#[test]
	fn recent_folders_move_to_the_front_without_duplicates() {
		let mut state = SessionState::default();
		state.remember_folder(Path::new("/a"));
		state.remember_folder(Path::new("/b"));
		state.remember_folder(Path::new("/a"));
		assert_eq!(
			state.recent_folders,
			vec![PathBuf::from("/a"), PathBuf::from("/b")]
		);
	}

	#[test]
	fn the_recent_list_is_bounded() {
		let mut state = SessionState::default();
		for index in 0..30 {
			state.remember_folder(Path::new(&format!("/folder{index}")));
		}
		assert_eq!(state.recent_folders.len(), MAX_RECENT_FOLDERS);
		assert_eq!(state.recent_folders[0], PathBuf::from("/folder29"));
	}
}
