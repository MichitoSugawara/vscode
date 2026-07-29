//! Word classification and boundary navigation.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CharClass {
	Whitespace,
	Word,
	Punctuation,
}

/// Classifies a character the way the editor's word navigation does.
///
/// CJK characters are treated as word characters, which matches VS Code's
/// default `editor.wordSeparators` (they contain no CJK ranges).
pub fn classify(c: char) -> CharClass {
	if c.is_whitespace() {
		CharClass::Whitespace
	} else if c.is_alphanumeric() || c == '_' {
		CharClass::Word
	} else {
		CharClass::Punctuation
	}
}

/// Start/end column of the word under `column`, or an empty span when the
/// cursor is on whitespace.
pub fn word_at(line: &[char], column: usize) -> (usize, usize) {
	if line.is_empty() {
		return (0, 0);
	}
	// Prefer the word to the left when sitting just past its last character.
	let probe = if column < line.len() && classify(line[column]) == CharClass::Word {
		column
	} else if column > 0 && classify(line[column - 1]) == CharClass::Word {
		column - 1
	} else {
		return (column, column);
	};

	let mut start = probe;
	while start > 0 && classify(line[start - 1]) == CharClass::Word {
		start -= 1;
	}
	let mut end = probe;
	while end < line.len() && classify(line[end]) == CharClass::Word {
		end += 1;
	}
	(start, end)
}

/// Next word boundary strictly to the right of `column` within the line.
/// Returns `line.len()` when the cursor should wrap to the following line.
pub fn next_word_boundary(line: &[char], column: usize) -> usize {
	let len = line.len();
	let mut i = column;
	if i >= len {
		return len;
	}
	// Skip whitespace first, then consume one run of like-classified characters.
	while i < len && classify(line[i]) == CharClass::Whitespace {
		i += 1;
	}
	if i >= len {
		return len;
	}
	let class = classify(line[i]);
	while i < len && classify(line[i]) == class {
		i += 1;
	}
	i
}

/// Previous word boundary strictly to the left of `column`.
pub fn prev_word_boundary(line: &[char], column: usize) -> usize {
	let mut i = column.min(line.len());
	if i == 0 {
		return 0;
	}
	while i > 0 && classify(line[i - 1]) == CharClass::Whitespace {
		i -= 1;
	}
	if i == 0 {
		return 0;
	}
	let class = classify(line[i - 1]);
	while i > 0 && classify(line[i - 1]) == class {
		i -= 1;
	}
	i
}

#[cfg(test)]
mod tests {
	use super::*;

	fn chars(s: &str) -> Vec<char> {
		s.chars().collect()
	}

	#[test]
	fn classification() {
		assert_eq!(classify('a'), CharClass::Word);
		assert_eq!(classify('_'), CharClass::Word);
		assert_eq!(classify('7'), CharClass::Word);
		assert_eq!(classify('あ'), CharClass::Word);
		assert_eq!(classify(' '), CharClass::Whitespace);
		assert_eq!(classify('\t'), CharClass::Whitespace);
		assert_eq!(classify('-'), CharClass::Punctuation);
	}

	#[test]
	fn word_at_finds_surrounding_word() {
		let line = chars("let value = 42;");
		assert_eq!(word_at(&line, 5), (4, 9));
		// Just past the end of a word still selects that word.
		assert_eq!(word_at(&line, 9), (4, 9));
		// On whitespace nothing is selected.
		assert_eq!(word_at(&line, 11), (11, 11));
	}

	#[test]
	fn forward_word_navigation() {
		let line = chars("foo.bar  baz");
		assert_eq!(next_word_boundary(&line, 0), 3); // end of "foo"
		assert_eq!(next_word_boundary(&line, 3), 4); // past "."
		assert_eq!(next_word_boundary(&line, 4), 7); // end of "bar"
		assert_eq!(next_word_boundary(&line, 7), 12); // skip spaces, end of "baz"
		assert_eq!(next_word_boundary(&line, 12), 12);
	}

	#[test]
	fn backward_word_navigation() {
		let line = chars("foo.bar  baz");
		assert_eq!(prev_word_boundary(&line, 12), 9);
		assert_eq!(prev_word_boundary(&line, 9), 4);
		assert_eq!(prev_word_boundary(&line, 4), 3);
		assert_eq!(prev_word_boundary(&line, 3), 0);
		assert_eq!(prev_word_boundary(&line, 0), 0);
	}

	#[test]
	fn navigation_handles_wide_characters() {
		let line = chars("値 = 変数名");
		assert_eq!(next_word_boundary(&line, 0), 1);
		assert_eq!(prev_word_boundary(&line, 8), 4);
	}
}
