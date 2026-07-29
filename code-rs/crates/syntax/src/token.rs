//! Token kinds produced by the tokenizers.

/// A classified span of a single line. `start`/`end` are `char` columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
	pub start: usize,
	pub end: usize,
	pub kind: TokenKind,
}

impl Token {
	pub fn new(start: usize, end: usize, kind: TokenKind) -> Self {
		Self { start, end, kind }
	}

	pub fn len(&self) -> usize {
		self.end.saturating_sub(self.start)
	}

	pub fn is_empty(&self) -> bool {
		self.end <= self.start
	}

	pub fn contains(&self, column: usize) -> bool {
		column >= self.start && column < self.end
	}
}

/// The palette of semantic categories the themes assign colours to. This is a
/// deliberately small, TextMate-inspired set: enough for readable highlighting
/// without shipping a grammar engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TokenKind {
	Plain,
	Keyword,
	ControlKeyword,
	Type,
	Function,
	Variable,
	Property,
	Constant,
	Number,
	StringLit,
	Escape,
	Comment,
	DocComment,
	Operator,
	Punctuation,
	Tag,
	Attribute,
	Heading,
	Emphasis,
	Link,
	Invalid,
}

impl TokenKind {
	/// Stable index used by themes to store colours in a flat array.
	pub const ALL: [TokenKind; 21] = [
		TokenKind::Plain,
		TokenKind::Keyword,
		TokenKind::ControlKeyword,
		TokenKind::Type,
		TokenKind::Function,
		TokenKind::Variable,
		TokenKind::Property,
		TokenKind::Constant,
		TokenKind::Number,
		TokenKind::StringLit,
		TokenKind::Escape,
		TokenKind::Comment,
		TokenKind::DocComment,
		TokenKind::Operator,
		TokenKind::Punctuation,
		TokenKind::Tag,
		TokenKind::Attribute,
		TokenKind::Heading,
		TokenKind::Emphasis,
		TokenKind::Link,
		TokenKind::Invalid,
	];

	pub fn index(self) -> usize {
		self as usize
	}

	/// Whether brackets inside this token should be ignored by bracket matching.
	pub fn is_literal(self) -> bool {
		matches!(
			self,
			TokenKind::StringLit | TokenKind::Comment | TokenKind::DocComment | TokenKind::Escape
		)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn all_kinds_have_unique_stable_indices() {
		for (i, kind) in TokenKind::ALL.iter().enumerate() {
			assert_eq!(kind.index(), i, "{kind:?} is out of order in TokenKind::ALL");
		}
	}

	#[test]
	fn token_spans() {
		let token = Token::new(2, 6, TokenKind::Keyword);
		assert_eq!(token.len(), 4);
		assert!(token.contains(2));
		assert!(token.contains(5));
		assert!(!token.contains(6));
	}

	#[test]
	fn literals_are_skipped_by_bracket_matching() {
		assert!(TokenKind::StringLit.is_literal());
		assert!(TokenKind::Comment.is_literal());
		assert!(!TokenKind::Punctuation.is_literal());
	}
}
