//! The explorer's directory model: lazily read, expandable, flattened for
//! rendering.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};

use crate::path::{glob_match, is_default_excluded, paths_equal};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
	pub path: PathBuf,
	pub name: String,
	pub is_dir: bool,
}

/// One line of the rendered tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
	pub entry: Entry,
	pub depth: usize,
	pub expanded: bool,
}

/// Lists a directory: directories first, then files, each sorted by name
/// ignoring case — the order VS Code's explorer uses.
pub fn read_dir(path: &Path, show_hidden: bool, excludes: &[String]) -> io::Result<Vec<Entry>> {
	let mut entries = Vec::new();
	for item in std::fs::read_dir(path)? {
		let item = item?;
		let name = item.file_name().to_string_lossy().into_owned();
		if !show_hidden && name.starts_with('.') {
			continue;
		}
		if is_default_excluded(&name) {
			continue;
		}
		let item_path = item.path();
		if excludes
			.iter()
			.any(|pattern| glob_match(pattern, &item_path.to_string_lossy()) || glob_match(pattern, &name))
		{
			continue;
		}
		// A broken symlink still deserves a row, so fall back to "not a
		// directory" instead of dropping it.
		let is_dir = item.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
		entries.push(Entry {
			path: item_path,
			name,
			is_dir,
		});
	}
	entries.sort_by(|a, b| {
		b.is_dir
			.cmp(&a.is_dir)
			.then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
			.then_with(|| a.name.cmp(&b.name))
	});
	Ok(entries)
}

#[derive(Debug)]
pub struct FileTree {
	root: PathBuf,
	expanded: HashSet<PathBuf>,
	cache: HashMap<PathBuf, Vec<Entry>>,
	pub show_hidden: bool,
	pub excludes: Vec<String>,
}

impl FileTree {
	pub fn new(root: impl Into<PathBuf>) -> Self {
		let root = root.into();
		let mut expanded = HashSet::new();
		expanded.insert(root.clone());
		Self {
			root,
			expanded,
			cache: HashMap::new(),
			show_hidden: false,
			excludes: Vec::new(),
		}
	}

	pub fn root(&self) -> &Path {
		&self.root
	}

	pub fn is_expanded(&self, path: &Path) -> bool {
		self.expanded.contains(path)
	}

	pub fn expand(&mut self, path: &Path) {
		self.expanded.insert(path.to_path_buf());
	}

	pub fn collapse(&mut self, path: &Path) {
		self.expanded.remove(path);
	}

	pub fn toggle(&mut self, path: &Path) -> bool {
		if self.expanded.remove(path) {
			false
		} else {
			self.expanded.insert(path.to_path_buf());
			true
		}
	}

	pub fn collapse_all(&mut self) {
		self.expanded.clear();
		self.expanded.insert(self.root.clone());
	}

	/// Drops cached listings so the next render hits the disk again.
	pub fn invalidate(&mut self, path: &Path) {
		self.cache.remove(path);
		if let Some(parent) = path.parent() {
			self.cache.remove(parent);
		}
	}

	pub fn invalidate_all(&mut self) {
		self.cache.clear();
	}

	fn children(&mut self, path: &Path) -> &[Entry] {
		if !self.cache.contains_key(path) {
			let entries = read_dir(path, self.show_hidden, &self.excludes).unwrap_or_default();
			self.cache.insert(path.to_path_buf(), entries);
		}
		&self.cache[path]
	}

	/// Expands every ancestor of `path` so it becomes visible.
	pub fn reveal(&mut self, path: &Path) {
		let mut current = path.parent();
		while let Some(directory) = current {
			self.expanded.insert(directory.to_path_buf());
			if paths_equal(directory, &self.root) {
				break;
			}
			current = directory.parent();
		}
	}

	/// The visible rows, depth-first, in display order.
	pub fn rows(&mut self) -> Vec<Row> {
		let mut rows = Vec::new();
		let root = self.root.clone();
		self.collect(&root, 0, &mut rows);
		rows
	}

	fn collect(&mut self, directory: &Path, depth: usize, rows: &mut Vec<Row>) {
		let entries = self.children(directory).to_vec();
		for entry in entries {
			let expanded = entry.is_dir && self.expanded.contains(&entry.path);
			let path = entry.path.clone();
			let is_dir = entry.is_dir;
			rows.push(Row {
				entry,
				depth,
				expanded,
			});
			if is_dir && expanded {
				self.collect(&path, depth + 1, rows);
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::fs;
	use tempfile::{tempdir, TempDir};

	fn fixture() -> TempDir {
		let dir = tempdir().unwrap();
		let root = dir.path();
		fs::create_dir_all(root.join("src/nested")).unwrap();
		fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
		fs::create_dir_all(root.join(".git")).unwrap();
		fs::write(root.join("README.md"), "# hi").unwrap();
		fs::write(root.join("Cargo.toml"), "[package]").unwrap();
		fs::write(root.join(".gitignore"), "target").unwrap();
		fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();
		fs::write(root.join("src/lib.rs"), "").unwrap();
		fs::write(root.join("src/nested/deep.rs"), "").unwrap();
		dir
	}

	#[test]
	fn directories_come_first_and_names_sort_case_insensitively() {
		let dir = fixture();
		let entries = read_dir(dir.path(), false, &[]).unwrap();
		let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
		assert_eq!(names, vec!["src", "Cargo.toml", "README.md"]);
	}

	#[test]
	fn hidden_files_and_default_excludes_are_skipped() {
		let dir = fixture();
		let entries = read_dir(dir.path(), false, &[]).unwrap();
		assert!(!entries.iter().any(|entry| entry.name == ".gitignore"));
		assert!(!entries.iter().any(|entry| entry.name == "node_modules"));

		let entries = read_dir(dir.path(), true, &[]).unwrap();
		assert!(entries.iter().any(|entry| entry.name == ".gitignore"));
		// node_modules stays hidden even with show_hidden.
		assert!(!entries.iter().any(|entry| entry.name == "node_modules"));
	}

	#[test]
	fn custom_excludes_apply() {
		let dir = fixture();
		let entries = read_dir(dir.path(), false, &["*.md".to_owned()]).unwrap();
		assert!(!entries.iter().any(|entry| entry.name == "README.md"));
	}

	#[test]
	fn a_new_tree_shows_only_the_top_level() {
		let dir = fixture();
		let mut tree = FileTree::new(dir.path());
		let rows = tree.rows();
		let names: Vec<&str> = rows.iter().map(|row| row.entry.name.as_str()).collect();
		assert_eq!(names, vec!["src", "Cargo.toml", "README.md"]);
		assert!(rows.iter().all(|row| row.depth == 0));
	}

	#[test]
	fn expanding_a_directory_reveals_its_children() {
		let dir = fixture();
		let mut tree = FileTree::new(dir.path());
		assert!(tree.toggle(&dir.path().join("src")));
		let rows = tree.rows();
		let names: Vec<&str> = rows.iter().map(|row| row.entry.name.as_str()).collect();
		assert_eq!(
			names,
			vec!["src", "nested", "lib.rs", "main.rs", "Cargo.toml", "README.md"]
		);
		assert_eq!(rows[1].depth, 1);

		assert!(!tree.toggle(&dir.path().join("src")));
		assert_eq!(tree.rows().len(), 3);
	}

	#[test]
	fn reveal_expands_every_ancestor() {
		let dir = fixture();
		let mut tree = FileTree::new(dir.path());
		tree.reveal(&dir.path().join("src/nested/deep.rs"));
		let rows = tree.rows();
		assert!(rows
			.iter()
			.any(|row| row.entry.name == "deep.rs" && row.depth == 2));
	}

	#[test]
	fn collapse_all_returns_to_the_top_level() {
		let dir = fixture();
		let mut tree = FileTree::new(dir.path());
		tree.reveal(&dir.path().join("src/nested/deep.rs"));
		tree.collapse_all();
		assert_eq!(tree.rows().len(), 3);
	}

	#[test]
	fn invalidating_picks_up_new_files() {
		let dir = fixture();
		let mut tree = FileTree::new(dir.path());
		assert_eq!(tree.rows().len(), 3);
		fs::write(dir.path().join("extra.txt"), "").unwrap();
		// Still cached.
		assert_eq!(tree.rows().len(), 3);
		tree.invalidate(&dir.path().join("extra.txt"));
		assert_eq!(tree.rows().len(), 4);
	}

	#[test]
	fn an_unreadable_directory_yields_no_rows_instead_of_failing() {
		let mut tree = FileTree::new(Path::new("/definitely/not/here"));
		assert!(tree.rows().is_empty());
	}
}
