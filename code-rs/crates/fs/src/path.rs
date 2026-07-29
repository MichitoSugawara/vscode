//! Cross-platform path handling.
//!
//! Windows and macOS compare paths case-insensitively while Linux does not, and
//! Windows accepts both separators. Everything that compares or displays a path
//! goes through here so the three platforms behave the same.

use std::path::{Component, Path, PathBuf};

/// Whether the host file system ignores case when comparing names.
pub const CASE_INSENSITIVE: bool = cfg!(any(target_os = "windows", target_os = "macos"));

/// Lexically resolves `.` and `..` without touching the disk.
///
/// Unlike `canonicalize` this works for paths that do not exist yet and never
/// resolves symlinks, which is what an editor wants when it echoes a path back
/// to the user.
pub fn normalize(path: &Path) -> PathBuf {
	let mut out = PathBuf::new();
	for component in path.components() {
		match component {
			Component::CurDir => {}
			Component::ParentDir => {
				// Only pop real names; keep `..` that would escape the root.
				let pops_a_name = out
					.components()
					.next_back()
					.is_some_and(|last| matches!(last, Component::Normal(_)));
				if pops_a_name {
					out.pop();
				} else {
					out.push("..");
				}
			}
			other => out.push(other.as_os_str()),
		}
	}
	if out.as_os_str().is_empty() {
		out.push(".");
	}
	out
}

/// Compares two paths using the host's case sensitivity rules.
pub fn paths_equal(a: &Path, b: &Path) -> bool {
	let (a, b) = (normalize(a), normalize(b));
	if CASE_INSENSITIVE {
		a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
	} else {
		a == b
	}
}

/// Whether `child` lives inside `parent`.
pub fn is_inside(parent: &Path, child: &Path) -> bool {
	let (parent, child) = (normalize(parent), normalize(child));
	if CASE_INSENSITIVE {
		let (parent, child) = (
			parent.to_string_lossy().to_lowercase(),
			child.to_string_lossy().to_lowercase(),
		);
		Path::new(&child).starts_with(Path::new(&parent))
	} else {
		child.starts_with(&parent)
	}
}

/// Path of `child` relative to `root`, or `None` when it is outside.
pub fn relative_to(root: &Path, child: &Path) -> Option<PathBuf> {
	let (root, child) = (normalize(root), normalize(child));
	if CASE_INSENSITIVE {
		// `strip_prefix` is case sensitive, so walk the components manually.
		let mut root_parts = root.components();
		let mut child_parts = child.components().peekable();
		loop {
			match (root_parts.next(), child_parts.peek()) {
				(None, _) => break,
				(Some(_), None) => return None,
				(Some(a), Some(b)) => {
					if !a.as_os_str().eq_ignore_ascii_case(b.as_os_str()) {
						return None;
					}
					child_parts.next();
				}
			}
		}
		Some(child_parts.map(|c| c.as_os_str()).collect())
	} else {
		child.strip_prefix(&root).ok().map(PathBuf::from)
	}
}

/// The path as shown in tabs and the status bar: relative to the workspace when
/// possible, always with forward slashes so the UI looks the same everywhere.
pub fn display_path(path: &Path, workspace: Option<&Path>) -> String {
	let relative = workspace.and_then(|root| relative_to(root, path));
	let shown = relative.as_deref().unwrap_or(path);
	shown.to_string_lossy().replace('\\', "/")
}

/// The file name, or the whole path when there is none (a drive root).
pub fn file_name(path: &Path) -> String {
	path.file_name()
		.map(|name| name.to_string_lossy().into_owned())
		.unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// Matches a path against a glob supporting `*`, `?` and `**`.
///
/// `*` and `?` never cross a path separator; `**` matches any number of
/// segments. Matching follows the host's case sensitivity.
pub fn glob_match(pattern: &str, path: &str) -> bool {
	let normalized = path.replace('\\', "/");
	let (pattern, text) = if CASE_INSENSITIVE {
		(pattern.to_lowercase(), normalized.to_lowercase())
	} else {
		(pattern.to_owned(), normalized)
	};
	let pattern: Vec<char> = pattern.chars().collect();
	let text: Vec<char> = text.chars().collect();
	glob_here(&pattern, &text)
}

fn glob_here(pattern: &[char], text: &[char]) -> bool {
	if pattern.is_empty() {
		return text.is_empty();
	}
	match pattern[0] {
		'*' => {
			if pattern.len() > 1 && pattern[1] == '*' {
				// `**` — skip the following slash if present, then try every
				// suffix including ones that cross separators.
				let rest = if pattern.len() > 2 && pattern[2] == '/' {
					&pattern[3..]
				} else {
					&pattern[2..]
				};
				if glob_here(rest, text) {
					return true;
				}
				for index in 0..text.len() {
					if text[index] == '/' && glob_here(rest, &text[index + 1..]) {
						return true;
					}
				}
				// `**` at the end matches everything that is left.
				rest.is_empty()
			} else {
				let rest = &pattern[1..];
				for index in 0..=text.len() {
					if text[..index].contains(&'/') {
						break;
					}
					if glob_here(rest, &text[index..]) {
						return true;
					}
				}
				false
			}
		}
		'?' => !text.is_empty() && text[0] != '/' && glob_here(&pattern[1..], &text[1..]),
		expected => !text.is_empty() && text[0] == expected && glob_here(&pattern[1..], &text[1..]),
	}
}

/// Directory names skipped by search and the explorer unless asked for.
pub const DEFAULT_EXCLUDES: &[&str] = &[
	".git",
	".hg",
	".svn",
	"node_modules",
	"target",
	"out",
	"dist",
	"build",
	".cache",
	"__pycache__",
	".venv",
	".next",
];

pub fn is_default_excluded(name: &str) -> bool {
	DEFAULT_EXCLUDES.contains(&name)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn normalization_resolves_dot_segments() {
		assert_eq!(normalize(Path::new("a/./b/../c")), PathBuf::from("a/c"));
		assert_eq!(normalize(Path::new("./a")), PathBuf::from("a"));
		assert_eq!(normalize(Path::new("a/b/../..")), PathBuf::from("."));
	}

	#[test]
	fn normalization_keeps_leading_parent_segments() {
		assert_eq!(normalize(Path::new("../a")), PathBuf::from("../a"));
		assert_eq!(normalize(Path::new("../../a")), PathBuf::from("../../a"));
	}

	#[test]
	fn absolute_paths_survive_normalization() {
		let path = if cfg!(windows) { r"C:\a\.\b" } else { "/a/./b" };
		let expected = if cfg!(windows) { r"C:\a\b" } else { "/a/b" };
		assert_eq!(normalize(Path::new(path)), PathBuf::from(expected));
	}

	#[test]
	fn path_equality_follows_the_platform() {
		assert!(paths_equal(Path::new("a/b"), Path::new("./a/./b")));
		let mixed_case = paths_equal(Path::new("a/B"), Path::new("a/b"));
		assert_eq!(mixed_case, CASE_INSENSITIVE);
	}

	#[test]
	fn containment_and_relative_paths() {
		let root = Path::new("/work/project");
		let file = Path::new("/work/project/src/main.rs");
		assert!(is_inside(root, file));
		assert!(!is_inside(root, Path::new("/work/other/main.rs")));
		assert_eq!(relative_to(root, file), Some(PathBuf::from("src/main.rs")));
		assert_eq!(relative_to(root, Path::new("/elsewhere")), None);
	}

	#[test]
	fn display_path_is_relative_and_slash_separated() {
		let root = Path::new("/work/project");
		let file = Path::new("/work/project/src/main.rs");
		assert_eq!(display_path(file, Some(root)), "src/main.rs");
		assert_eq!(display_path(file, None), "/work/project/src/main.rs");
	}

	#[test]
	fn file_name_falls_back_to_the_whole_path() {
		assert_eq!(file_name(Path::new("/a/b/c.txt")), "c.txt");
		assert_eq!(file_name(Path::new("/")), "/");
	}

	#[test]
	fn literal_globs() {
		assert!(glob_match("src/main.rs", "src/main.rs"));
		assert!(!glob_match("src/main.rs", "src/lib.rs"));
	}

	#[test]
	fn star_does_not_cross_separators() {
		assert!(glob_match("*.rs", "main.rs"));
		assert!(glob_match("src/*.rs", "src/main.rs"));
		assert!(!glob_match("src/*.rs", "src/nested/main.rs"));
		assert!(!glob_match("*.rs", "src/main.rs"));
	}

	#[test]
	fn double_star_crosses_separators() {
		assert!(glob_match("**/*.rs", "src/nested/main.rs"));
		assert!(glob_match("**/*.rs", "main.rs"));
		assert!(glob_match("src/**", "src/a/b/c.rs"));
		assert!(glob_match("**/node_modules/**", "a/node_modules/b/c.js"));
		assert!(!glob_match("**/*.ts", "src/main.rs"));
	}

	#[test]
	fn question_mark_matches_one_character() {
		assert!(glob_match("a?c.txt", "abc.txt"));
		assert!(!glob_match("a?c.txt", "ac.txt"));
		assert!(!glob_match("a?c", "a/c"));
	}

	#[test]
	fn globs_accept_windows_separators_in_the_subject() {
		assert!(glob_match("src/*.rs", r"src\main.rs"));
	}

	#[test]
	fn default_excludes_cover_the_usual_suspects() {
		assert!(is_default_excluded("node_modules"));
		assert!(is_default_excluded(".git"));
		assert!(!is_default_excluded("src"));
	}
}
