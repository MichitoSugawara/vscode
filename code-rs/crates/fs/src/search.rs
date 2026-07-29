//! Text search across a workspace.
//!
//! A single walk collects candidate files, which are then scanned on a handful
//! of threads. Results come back in a stable order (by path, then line) so the
//! results panel does not reshuffle between runs.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use regex::{Regex, RegexBuilder};
use walkdir::WalkDir;

use crate::file::{looks_binary, MAX_FILE_BYTES};
use crate::path::{glob_match, is_default_excluded};

#[derive(Clone, Debug)]
pub struct SearchQuery {
	pub query: String,
	pub regex: bool,
	pub case_sensitive: bool,
	pub whole_word: bool,
	/// Only search files matching one of these globs (all files when empty).
	pub includes: Vec<String>,
	pub excludes: Vec<String>,
	pub max_results: usize,
	pub max_file_bytes: u64,
}

impl Default for SearchQuery {
	fn default() -> Self {
		Self {
			query: String::new(),
			regex: false,
			case_sensitive: false,
			whole_word: false,
			includes: Vec::new(),
			excludes: Vec::new(),
			max_results: 2000,
			max_file_bytes: MAX_FILE_BYTES,
		}
	}
}

impl SearchQuery {
	pub fn new(query: impl Into<String>) -> Self {
		Self {
			query: query.into(),
			..Default::default()
		}
	}

	fn build_regex(&self) -> Result<Regex, String> {
		let mut pattern = if self.regex {
			self.query.clone()
		} else {
			regex::escape(&self.query)
		};
		if self.whole_word {
			pattern = format!(r"\b(?:{pattern})\b");
		}
		RegexBuilder::new(&pattern)
			.case_insensitive(!self.case_sensitive)
			.build()
			.map_err(|error| error.to_string())
	}
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHit {
	pub path: PathBuf,
	/// Zero-based line index.
	pub line: usize,
	/// Zero-based `char` column.
	pub column: usize,
	pub length: usize,
	/// The whole line, for display in the results panel.
	pub preview: String,
}

#[derive(Clone, Debug, Default)]
pub struct SearchResults {
	pub hits: Vec<SearchHit>,
	pub files_searched: usize,
	/// `max_results` was reached and the scan stopped early.
	pub truncated: bool,
}

impl SearchResults {
	pub fn file_count(&self) -> usize {
		let mut paths: Vec<&Path> = self.hits.iter().map(|hit| hit.path.as_path()).collect();
		paths.sort();
		paths.dedup();
		paths.len()
	}
}

/// Collects the files a query would scan, honouring includes and excludes.
pub fn candidate_files(root: &Path, query: &SearchQuery) -> Vec<PathBuf> {
	let mut files = Vec::new();
	let walker = WalkDir::new(root).follow_links(false).into_iter();
	for entry in walker.filter_entry(|entry| {
		if entry.depth() == 0 {
			return true;
		}
		let name = entry.file_name().to_string_lossy();
		if name.starts_with('.') || is_default_excluded(&name) {
			return false;
		}
		true
	}) {
		let Ok(entry) = entry else { continue };
		if !entry.file_type().is_file() {
			continue;
		}
		let path = entry.path();
		let relative = path
			.strip_prefix(root)
			.unwrap_or(path)
			.to_string_lossy()
			.into_owned();
		if query
			.excludes
			.iter()
			.any(|pattern| glob_match(pattern, &relative))
		{
			continue;
		}
		if !query.includes.is_empty()
			&& !query
				.includes
				.iter()
				.any(|pattern| glob_match(pattern, &relative))
		{
			continue;
		}
		if entry.metadata().map(|meta| meta.len()).unwrap_or(0) > query.max_file_bytes {
			continue;
		}
		files.push(path.to_path_buf());
	}
	files.sort();
	files
}

/// Searches `root`, returning hits ordered by path and line.
pub fn search(root: &Path, query: &SearchQuery) -> Result<SearchResults, String> {
	if query.query.is_empty() {
		return Ok(SearchResults::default());
	}
	let regex = query.build_regex()?;
	let files = candidate_files(root, query);

	let threads = std::thread::available_parallelism()
		.map(|count| count.get().min(8))
		.unwrap_or(2)
		.max(1);
	let next = AtomicUsize::new(0);
	let found = AtomicUsize::new(0);
	let collected: Mutex<Vec<SearchHit>> = Mutex::new(Vec::new());
	let scanned = AtomicUsize::new(0);

	std::thread::scope(|scope| {
		for _ in 0..threads {
			scope.spawn(|| loop {
				let index = next.fetch_add(1, Ordering::Relaxed);
				if index >= files.len() || found.load(Ordering::Relaxed) >= query.max_results {
					break;
				}
				let path = &files[index];
				let Ok(bytes) = std::fs::read(path) else {
					continue;
				};
				if looks_binary(&bytes) {
					continue;
				}
				let Ok(text) = std::str::from_utf8(&bytes) else {
					continue;
				};
				scanned.fetch_add(1, Ordering::Relaxed);

				let mut hits = Vec::new();
				for (line_index, line) in text.split('\n').enumerate() {
					let line = line.strip_suffix('\r').unwrap_or(line);
					for found_match in regex.find_iter(line) {
						if found_match.start() == found_match.end() {
							continue;
						}
						hits.push(SearchHit {
							path: path.clone(),
							line: line_index,
							column: line[..found_match.start()].chars().count(),
							length: found_match.as_str().chars().count(),
							preview: line.to_owned(),
						});
					}
				}
				if !hits.is_empty() {
					found.fetch_add(hits.len(), Ordering::Relaxed);
					collected.lock().expect("search results lock").extend(hits);
				}
			});
		}
	});

	let mut hits = collected.into_inner().expect("search results lock");
	hits.sort_by(|a, b| {
		a.path
			.cmp(&b.path)
			.then(a.line.cmp(&b.line))
			.then(a.column.cmp(&b.column))
	});
	let truncated = hits.len() > query.max_results;
	hits.truncate(query.max_results);

	Ok(SearchResults {
		hits,
		files_searched: scanned.load(Ordering::Relaxed),
		truncated,
	})
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::fs;
	use tempfile::{tempdir, TempDir};

	fn fixture() -> TempDir {
		let dir = tempdir().unwrap();
		let root = dir.path();
		fs::create_dir_all(root.join("src")).unwrap();
		fs::create_dir_all(root.join("node_modules")).unwrap();
		fs::write(
			root.join("src/main.rs"),
			"fn main() {\n    println!(\"needle\");\n}\n",
		)
		.unwrap();
		fs::write(root.join("src/lib.rs"), "// needle here\n// and NEEDLE again\n").unwrap();
		fs::write(root.join("README.md"), "no match in here\n").unwrap();
		fs::write(root.join("node_modules/dep.js"), "needle\n").unwrap();
		fs::write(root.join("binary.bin"), [0x00, 0x01, b'n', b'e']).unwrap();
		dir
	}

	#[test]
	fn finds_matches_across_files() {
		let dir = fixture();
		let results = search(dir.path(), &SearchQuery::new("needle")).unwrap();
		assert_eq!(results.hits.len(), 3);
		assert_eq!(results.file_count(), 2);
		assert!(!results.truncated);
	}

	#[test]
	fn results_are_ordered_by_path_then_line() {
		let dir = fixture();
		let results = search(dir.path(), &SearchQuery::new("needle")).unwrap();
		let ordered: Vec<(String, usize)> = results
			.hits
			.iter()
			.map(|hit| {
				(
					hit.path.file_name().unwrap().to_string_lossy().into_owned(),
					hit.line,
				)
			})
			.collect();
		assert_eq!(
			ordered,
			vec![
				("lib.rs".to_owned(), 0),
				("lib.rs".to_owned(), 1),
				("main.rs".to_owned(), 1),
			]
		);
	}

	#[test]
	fn case_sensitivity_is_honoured() {
		let dir = fixture();
		let mut query = SearchQuery::new("NEEDLE");
		query.case_sensitive = true;
		let results = search(dir.path(), &query).unwrap();
		assert_eq!(results.hits.len(), 1);
	}

	#[test]
	fn hidden_and_excluded_directories_are_skipped() {
		let dir = fixture();
		let results = search(dir.path(), &SearchQuery::new("needle")).unwrap();
		assert!(!results
			.hits
			.iter()
			.any(|hit| hit.path.to_string_lossy().contains("node_modules")));
	}

	#[test]
	fn include_globs_narrow_the_scan() {
		let dir = fixture();
		let mut query = SearchQuery::new("needle");
		query.includes = vec!["**/*.rs".to_owned()];
		let results = search(dir.path(), &query).unwrap();
		assert_eq!(results.hits.len(), 3);

		let mut query = SearchQuery::new("needle");
		query.includes = vec!["**/*.md".to_owned()];
		assert!(search(dir.path(), &query).unwrap().hits.is_empty());
	}

	#[test]
	fn exclude_globs_drop_files() {
		let dir = fixture();
		let mut query = SearchQuery::new("needle");
		query.excludes = vec!["**/lib.rs".to_owned()];
		let results = search(dir.path(), &query).unwrap();
		assert_eq!(results.hits.len(), 1);
	}

	#[test]
	fn binary_files_are_not_searched() {
		let dir = fixture();
		let results = search(dir.path(), &SearchQuery::new("ne")).unwrap();
		assert!(!results.hits.iter().any(|hit| hit.path.ends_with("binary.bin")));
	}

	#[test]
	fn columns_are_char_offsets() {
		let dir = tempdir().unwrap();
		fs::write(dir.path().join("wide.txt"), "日本語 needle\n").unwrap();
		let results = search(dir.path(), &SearchQuery::new("needle")).unwrap();
		assert_eq!(results.hits[0].column, 4);
		assert_eq!(results.hits[0].length, 6);
	}

	#[test]
	fn regex_queries_and_invalid_patterns() {
		let dir = fixture();
		let mut query = SearchQuery::new(r"n\w+dle");
		query.regex = true;
		assert_eq!(search(dir.path(), &query).unwrap().hits.len(), 3);

		let mut bad = SearchQuery::new("[unclosed");
		bad.regex = true;
		assert!(search(dir.path(), &bad).is_err());
	}

	#[test]
	fn whole_word_matching() {
		let dir = tempdir().unwrap();
		fs::write(dir.path().join("a.txt"), "cat category cat\n").unwrap();
		let mut query = SearchQuery::new("cat");
		assert_eq!(search(dir.path(), &query).unwrap().hits.len(), 3);
		query.whole_word = true;
		assert_eq!(search(dir.path(), &query).unwrap().hits.len(), 2);
	}

	#[test]
	fn an_empty_query_returns_nothing() {
		let dir = fixture();
		let results = search(dir.path(), &SearchQuery::new("")).unwrap();
		assert!(results.hits.is_empty());
	}

	#[test]
	fn results_are_capped() {
		let dir = tempdir().unwrap();
		let many: String = (0..100).map(|_| "hit\n").collect();
		fs::write(dir.path().join("many.txt"), many).unwrap();
		let mut query = SearchQuery::new("hit");
		query.max_results = 10;
		let results = search(dir.path(), &query).unwrap();
		assert_eq!(results.hits.len(), 10);
		assert!(results.truncated);
	}

	#[test]
	fn crlf_lines_do_not_leak_carriage_returns_into_previews() {
		let dir = tempdir().unwrap();
		fs::write(dir.path().join("win.txt"), "alpha needle\r\nbeta\r\n").unwrap();
		let results = search(dir.path(), &SearchQuery::new("needle")).unwrap();
		assert_eq!(results.hits[0].preview, "alpha needle");
	}
}
