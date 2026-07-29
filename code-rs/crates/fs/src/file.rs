//! Reading and writing text files.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use code_rs_text::TextBuffer;

/// A file loaded into a buffer, plus what we noticed while decoding it.
#[derive(Clone, Debug)]
pub struct LoadedFile {
	pub path: PathBuf,
	pub buffer: TextBuffer,
	/// The bytes were not valid UTF-8 and were decoded with replacements.
	pub lossy: bool,
	/// The file exists on disk but cannot be written to.
	pub read_only: bool,
}

/// Bytes read before deciding whether a file is binary.
const SNIFF_BYTES: usize = 8192;

/// Files larger than this are refused: the editor is not a hex viewer.
pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug)]
pub enum LoadError {
	Io(io::Error),
	Binary,
	TooLarge(u64),
}

impl std::fmt::Display for LoadError {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		match self {
			LoadError::Io(error) => write!(f, "{error}"),
			LoadError::Binary => write!(f, "the file is binary"),
			LoadError::TooLarge(size) => {
				write!(f, "the file is too large ({} MB)", size / (1024 * 1024))
			}
		}
	}
}

impl std::error::Error for LoadError {}

impl From<io::Error> for LoadError {
	fn from(error: io::Error) -> Self {
		LoadError::Io(error)
	}
}

/// True when the first few kilobytes contain a NUL byte, the same heuristic
/// `grep` and `git` use.
pub fn looks_binary(bytes: &[u8]) -> bool {
	bytes.iter().take(SNIFF_BYTES).any(|byte| *byte == 0)
}

/// Loads a text file, refusing binary and oversized files.
pub fn load(path: &Path) -> Result<LoadedFile, LoadError> {
	let metadata = fs::metadata(path)?;
	if metadata.len() > MAX_FILE_BYTES {
		return Err(LoadError::TooLarge(metadata.len()));
	}
	let bytes = fs::read(path)?;
	if looks_binary(&bytes) {
		return Err(LoadError::Binary);
	}
	let decoded = TextBuffer::from_bytes(&bytes);
	Ok(LoadedFile {
		path: path.to_path_buf(),
		buffer: decoded.buffer,
		lossy: decoded.had_invalid_utf8,
		read_only: metadata.permissions().readonly(),
	})
}

/// Writes a buffer back to disk.
///
/// The bytes go to a sibling temporary file that is then renamed over the
/// target, so a crash mid-write cannot truncate the user's file. `fs::rename`
/// replaces an existing destination on every platform we support.
pub fn save(path: &Path, buffer: &TextBuffer) -> io::Result<()> {
	if let Some(parent) = path.parent() {
		if !parent.as_os_str().is_empty() {
			fs::create_dir_all(parent)?;
		}
	}
	let bytes = buffer.to_bytes();
	let temporary = temp_sibling(path);
	fs::write(&temporary, &bytes)?;

	match fs::rename(&temporary, path) {
		Ok(()) => Ok(()),
		Err(error) => {
			// Cross-device or permission trouble: fall back to writing in place
			// rather than leaving the user with no saved file at all.
			let _ = fs::remove_file(&temporary);
			if error.kind() == io::ErrorKind::PermissionDenied {
				return Err(error);
			}
			fs::write(path, &bytes)
		}
	}
}

fn temp_sibling(path: &Path) -> PathBuf {
	let name = path
		.file_name()
		.map(|name| name.to_string_lossy().into_owned())
		.unwrap_or_else(|| "unnamed".to_owned());
	let unique = std::process::id();
	let temporary = format!(".{name}.{unique}.tmp");
	match path.parent() {
		Some(parent) if !parent.as_os_str().is_empty() => parent.join(temporary),
		_ => PathBuf::from(temporary),
	}
}

/// Whether the path exists and is a regular file.
pub fn is_file(path: &Path) -> bool {
	fs::metadata(path).map(|meta| meta.is_file()).unwrap_or(false)
}

pub fn is_dir(path: &Path) -> bool {
	fs::metadata(path).map(|meta| meta.is_dir()).unwrap_or(false)
}

/// Modification time as a comparable value, used to detect changes on disk.
pub fn modified(path: &Path) -> Option<std::time::SystemTime> {
	fs::metadata(path).ok().and_then(|meta| meta.modified().ok())
}

#[cfg(test)]
mod tests {
	use super::*;
	use code_rs_text::EndOfLine;
	use tempfile::tempdir;

	#[test]
	fn round_trips_a_utf8_file() {
		let dir = tempdir().unwrap();
		let path = dir.path().join("hello.txt");
		fs::write(&path, "héllo\nwörld\n").unwrap();

		let loaded = load(&path).unwrap();
		assert!(!loaded.lossy);
		assert_eq!(loaded.buffer.line_text(0), "héllo");

		save(&path, &loaded.buffer).unwrap();
		assert_eq!(fs::read_to_string(&path).unwrap(), "héllo\nwörld\n");
	}

	#[test]
	fn crlf_files_stay_crlf() {
		let dir = tempdir().unwrap();
		let path = dir.path().join("windows.txt");
		fs::write(&path, b"one\r\ntwo\r\n").unwrap();

		let loaded = load(&path).unwrap();
		assert_eq!(loaded.buffer.eol(), EndOfLine::Crlf);
		save(&path, &loaded.buffer).unwrap();
		assert_eq!(fs::read(&path).unwrap(), b"one\r\ntwo\r\n");
	}

	#[test]
	fn byte_order_marks_are_preserved() {
		let dir = tempdir().unwrap();
		let path = dir.path().join("bom.txt");
		let mut raw = vec![0xEF, 0xBB, 0xBF];
		raw.extend_from_slice(b"text\n");
		fs::write(&path, &raw).unwrap();

		let loaded = load(&path).unwrap();
		assert!(loaded.buffer.has_bom());
		save(&path, &loaded.buffer).unwrap();
		assert_eq!(fs::read(&path).unwrap(), raw);
	}

	#[test]
	fn binary_files_are_refused() {
		let dir = tempdir().unwrap();
		let path = dir.path().join("blob.bin");
		fs::write(&path, [0x00, 0x01, 0x02, 0x03]).unwrap();
		assert!(matches!(load(&path), Err(LoadError::Binary)));
	}

	#[test]
	fn invalid_utf8_loads_lossily() {
		let dir = tempdir().unwrap();
		let path = dir.path().join("latin1.txt");
		fs::write(&path, [0x68, 0x69, 0xff, 0x0a]).unwrap();
		let loaded = load(&path).unwrap();
		assert!(loaded.lossy);
	}

	#[test]
	fn missing_files_report_io_errors() {
		let dir = tempdir().unwrap();
		let error = load(&dir.path().join("nope.txt")).unwrap_err();
		assert!(matches!(error, LoadError::Io(_)));
	}

	#[test]
	fn saving_creates_missing_directories() {
		let dir = tempdir().unwrap();
		let path = dir.path().join("a/b/c/new.txt");
		let buffer = TextBuffer::from_str("content\n");
		save(&path, &buffer).unwrap();
		assert_eq!(fs::read_to_string(&path).unwrap(), "content\n");
	}

	#[test]
	fn saving_leaves_no_temporary_files_behind() {
		let dir = tempdir().unwrap();
		let path = dir.path().join("file.txt");
		save(&path, &TextBuffer::from_str("x")).unwrap();
		let entries: Vec<String> = fs::read_dir(dir.path())
			.unwrap()
			.map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
			.collect();
		assert_eq!(entries, vec!["file.txt".to_owned()]);
	}

	#[test]
	fn overwriting_replaces_the_previous_contents() {
		let dir = tempdir().unwrap();
		let path = dir.path().join("file.txt");
		fs::write(&path, "old content that is long").unwrap();
		save(&path, &TextBuffer::from_str("new")).unwrap();
		assert_eq!(fs::read_to_string(&path).unwrap(), "new");
	}

	#[test]
	fn binary_sniffing_only_looks_at_the_prefix() {
		assert!(looks_binary(&[b'a', 0x00]));
		assert!(!looks_binary(b"plain text"));
		let mut long = vec![b'a'; SNIFF_BYTES + 10];
		long.push(0x00);
		assert!(!looks_binary(&long));
	}

	#[test]
	fn file_and_directory_probes() {
		let dir = tempdir().unwrap();
		let path = dir.path().join("f.txt");
		fs::write(&path, "x").unwrap();
		assert!(is_file(&path));
		assert!(!is_dir(&path));
		assert!(is_dir(dir.path()));
		assert!(modified(&path).is_some());
		assert!(modified(&dir.path().join("missing")).is_none());
	}
}
