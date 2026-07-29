//! Watching the workspace for changes made outside the editor.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};

use crate::path::is_default_excluded;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileChange {
	Created(PathBuf),
	Modified(PathBuf),
	Removed(PathBuf),
}

impl FileChange {
	pub fn path(&self) -> &Path {
		match self {
			FileChange::Created(path) | FileChange::Modified(path) | FileChange::Removed(path) => path,
		}
	}
}

/// Turns a platform event into the changes the workbench cares about.
///
/// Events inside `.git`, `node_modules` and friends are dropped here so a build
/// or a checkout does not flood the UI.
pub fn classify(event: &Event) -> Vec<FileChange> {
	let interesting = |path: &PathBuf| {
		!path
			.components()
			.any(|component| is_default_excluded(&component.as_os_str().to_string_lossy()))
	};

	let paths: Vec<PathBuf> = event
		.paths
		.iter()
		.filter(|path| interesting(path))
		.cloned()
		.collect();
	match event.kind {
		EventKind::Create(_) => paths.into_iter().map(FileChange::Created).collect(),
		EventKind::Remove(_) => paths.into_iter().map(FileChange::Removed).collect(),
		EventKind::Modify(_) => paths.into_iter().map(FileChange::Modified).collect(),
		// Access events are noise; `Any`/`Other` are treated as a modification
		// because a rename arrives that way on some backends.
		EventKind::Access(_) => Vec::new(),
		_ => paths.into_iter().map(FileChange::Modified).collect(),
	}
}

/// A recursive watcher over one directory.
pub struct WorkspaceWatcher {
	// Dropping the watcher stops the background thread, so it must be kept
	// alive even though nothing reads it.
	_watcher: RecommendedWatcher,
	receiver: Receiver<FileChange>,
	root: PathBuf,
}

impl WorkspaceWatcher {
	pub fn new(root: &Path) -> notify::Result<Self> {
		let (sender, receiver) = channel();
		let mut watcher = notify::recommended_watcher(move |result: notify::Result<Event>| {
			let Ok(event) = result else { return };
			for change in classify(&event) {
				// The UI has gone away; nothing left to do.
				if sender.send(change).is_err() {
					return;
				}
			}
		})?;
		watcher.watch(root, RecursiveMode::Recursive)?;
		Ok(Self {
			_watcher: watcher,
			receiver,
			root: root.to_path_buf(),
		})
	}

	pub fn root(&self) -> &Path {
		&self.root
	}

	/// Drains everything seen since the last call. Never blocks.
	pub fn drain(&self) -> Vec<FileChange> {
		let mut changes = Vec::new();
		while let Ok(change) = self.receiver.try_recv() {
			changes.push(change);
		}
		changes.dedup();
		changes
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use notify::event::{CreateKind, ModifyKind, RemoveKind};
	use std::fs;
	use std::time::{Duration, Instant};
	use tempfile::tempdir;

	fn event(kind: EventKind, paths: &[&str]) -> Event {
		Event {
			kind,
			paths: paths.iter().map(PathBuf::from).collect(),
			attrs: Default::default(),
		}
	}

	#[test]
	fn event_kinds_map_to_changes() {
		assert_eq!(
			classify(&event(EventKind::Create(CreateKind::File), &["/w/a.txt"])),
			vec![FileChange::Created(PathBuf::from("/w/a.txt"))]
		);
		assert_eq!(
			classify(&event(EventKind::Remove(RemoveKind::File), &["/w/a.txt"])),
			vec![FileChange::Removed(PathBuf::from("/w/a.txt"))]
		);
		assert_eq!(
			classify(&event(EventKind::Modify(ModifyKind::Any), &["/w/a.txt"])),
			vec![FileChange::Modified(PathBuf::from("/w/a.txt"))]
		);
	}

	#[test]
	fn access_events_are_ignored() {
		let ignored = classify(&event(
			EventKind::Access(notify::event::AccessKind::Read),
			&["/w/a.txt"],
		));
		assert!(ignored.is_empty());
	}

	#[test]
	fn noisy_directories_are_filtered_out() {
		let changes = classify(&event(
			EventKind::Modify(ModifyKind::Any),
			&["/w/.git/index", "/w/node_modules/x/y.js", "/w/src/main.rs"],
		));
		assert_eq!(
			changes,
			vec![FileChange::Modified(PathBuf::from("/w/src/main.rs"))]
		);
	}

	#[test]
	fn a_rename_arrives_as_two_paths() {
		let changes = classify(&event(
			EventKind::Modify(ModifyKind::Name(notify::event::RenameMode::Both)),
			&["/w/old.txt", "/w/new.txt"],
		));
		assert_eq!(changes.len(), 2);
	}

	#[test]
	fn change_path_accessor() {
		let change = FileChange::Created(PathBuf::from("/w/a.txt"));
		assert_eq!(change.path(), Path::new("/w/a.txt"));
	}

	#[test]
	fn watching_reports_a_real_file_change() {
		let dir = tempdir().unwrap();
		let watcher = WorkspaceWatcher::new(dir.path()).unwrap();
		assert_eq!(watcher.root(), dir.path());

		fs::write(dir.path().join("created.txt"), "hello").unwrap();

		// Backends differ in latency (FSEvents batches for up to a second), so
		// poll rather than sleeping a fixed amount.
		let deadline = Instant::now() + Duration::from_secs(20);
		let mut seen = Vec::new();
		while Instant::now() < deadline && seen.is_empty() {
			seen = watcher.drain();
			if seen.is_empty() {
				std::thread::sleep(Duration::from_millis(50));
			}
		}
		assert!(
			seen.iter().any(|change| change.path().ends_with("created.txt")),
			"no change event for the new file: {seen:?}"
		);
	}
}
