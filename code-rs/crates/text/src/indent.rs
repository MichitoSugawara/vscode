//! Indentation helpers: detection, measurement and tab expansion.

use crate::buffer::TextBuffer;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndentStyle {
	pub use_spaces: bool,
	pub size: usize,
	/// Rendered width of a tab character.
	pub tab_size: usize,
}

impl Default for IndentStyle {
	fn default() -> Self {
		Self {
			use_spaces: true,
			size: 4,
			tab_size: 4,
		}
	}
}

impl IndentStyle {
	pub fn tabs(tab_size: usize) -> Self {
		Self {
			use_spaces: false,
			size: tab_size,
			tab_size,
		}
	}

	pub fn spaces(size: usize) -> Self {
		Self {
			use_spaces: true,
			size,
			tab_size: size,
		}
	}

	/// One indentation level as literal text.
	pub fn unit(&self) -> String {
		if self.use_spaces {
			" ".repeat(self.size)
		} else {
			"\t".to_owned()
		}
	}

	pub fn label(&self) -> String {
		if self.use_spaces {
			format!("Spaces: {}", self.size)
		} else {
			format!("Tab Size: {}", self.tab_size)
		}
	}
}

pub fn leading_whitespace(line: &str) -> &str {
	let end = line
		.char_indices()
		.find(|(_, c)| !matches!(c, ' ' | '\t'))
		.map(|(i, _)| i)
		.unwrap_or(line.len());
	&line[..end]
}

/// Visual width of a whitespace prefix, expanding tabs to the next stop.
pub fn indent_width(prefix: &str, tab_size: usize) -> usize {
	let mut width = 0;
	for c in prefix.chars() {
		if c == '\t' {
			width += tab_size - (width % tab_size.max(1));
		} else {
			width += 1;
		}
	}
	width
}

/// Column on screen for a character index into `line`, expanding tabs.
pub fn visual_column(line: &[char], column: usize, tab_size: usize) -> usize {
	let mut width = 0;
	for c in line.iter().take(column) {
		if *c == '\t' {
			width += tab_size - (width % tab_size.max(1));
		} else {
			width += 1;
		}
	}
	width
}

/// Inverse of [`visual_column`]: the character index closest to a screen column.
pub fn column_from_visual(line: &[char], visual: usize, tab_size: usize) -> usize {
	let mut width = 0;
	for (i, c) in line.iter().enumerate() {
		if width >= visual {
			return i;
		}
		if *c == '\t' {
			width += tab_size - (width % tab_size.max(1));
		} else {
			width += 1;
		}
	}
	line.len()
}

/// Guesses the indentation style of a document by looking at the differences
/// between the indentation of consecutive lines.
pub fn guess_indent(buffer: &TextBuffer, fallback: IndentStyle) -> IndentStyle {
	let mut tab_lines = 0usize;
	let mut space_lines = 0usize;
	// Histogram of indentation deltas of 2, 4, 6 and 8 spaces.
	let mut deltas = [0usize; 9];
	let mut previous_spaces: Option<usize> = None;

	let limit = buffer.line_count().min(10_000);
	for line in 0..limit {
		let text = buffer.line_text(line);
		if text.trim().is_empty() {
			continue;
		}
		let prefix = leading_whitespace(&text);
		if prefix.is_empty() {
			previous_spaces = Some(0);
			continue;
		}
		if prefix.starts_with('\t') {
			tab_lines += 1;
			previous_spaces = None;
			continue;
		}
		let spaces = prefix.chars().filter(|c| *c == ' ').count();
		space_lines += 1;
		if let Some(prev) = previous_spaces {
			let delta = spaces.abs_diff(prev);
			if (1..=8).contains(&delta) {
				deltas[delta] += 1;
			}
		}
		previous_spaces = Some(spaces);
	}

	if tab_lines > space_lines {
		return IndentStyle::tabs(fallback.tab_size);
	}
	if space_lines == 0 {
		return fallback;
	}

	let best = deltas
		.iter()
		.enumerate()
		.skip(2)
		.max_by_key(|(size, count)| {
			// Prefer common sizes when counts tie.
			let bonus = usize::from(matches!(*size, 2 | 4));
			(**count, bonus)
		})
		.filter(|(_, count)| **count > 0)
		.map(|(size, _)| size);

	match best {
		Some(size) => IndentStyle::spaces(size),
		None => IndentStyle::spaces(fallback.size),
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn leading_whitespace_is_extracted() {
		assert_eq!(leading_whitespace("    code"), "    ");
		assert_eq!(leading_whitespace("\t\tcode"), "\t\t");
		assert_eq!(leading_whitespace("code"), "");
		assert_eq!(leading_whitespace("   "), "   ");
	}

	#[test]
	fn tabs_expand_to_stops() {
		assert_eq!(indent_width("\t", 4), 4);
		assert_eq!(indent_width("a\t", 4), 4);
		assert_eq!(indent_width("ab\t", 4), 4);
		assert_eq!(indent_width("abcd\t", 4), 8);
		assert_eq!(indent_width("  ", 4), 2);
	}

	#[test]
	fn visual_column_round_trips() {
		let line: Vec<char> = "\tif (x) {".chars().collect();
		assert_eq!(visual_column(&line, 1, 4), 4);
		assert_eq!(visual_column(&line, 3, 4), 6);
		assert_eq!(column_from_visual(&line, 4, 4), 1);
		assert_eq!(column_from_visual(&line, 6, 4), 3);
		assert_eq!(column_from_visual(&line, 999, 4), line.len());
	}

	#[test]
	fn detects_two_space_indentation() {
		let buffer = TextBuffer::from_str("a\n  b\n    c\n  d\ne\n  f\n");
		let style = guess_indent(&buffer, IndentStyle::default());
		assert!(style.use_spaces);
		assert_eq!(style.size, 2);
	}

	#[test]
	fn detects_tab_indentation() {
		let buffer = TextBuffer::from_str("a\n\tb\n\t\tc\n\td\n");
		let style = guess_indent(&buffer, IndentStyle::default());
		assert!(!style.use_spaces);
	}

	#[test]
	fn falls_back_when_document_is_flat() {
		let buffer = TextBuffer::from_str("a\nb\nc\n");
		let style = guess_indent(&buffer, IndentStyle::spaces(3));
		assert_eq!(style.size, 3);
	}

	#[test]
	fn indent_unit_matches_style() {
		assert_eq!(IndentStyle::spaces(2).unit(), "  ");
		assert_eq!(IndentStyle::tabs(4).unit(), "\t");
	}
}
