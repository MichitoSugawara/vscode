//! Line-at-a-time tokenizers.
//!
//! Every tokenizer takes the state left behind by the previous line and returns
//! the state for the next one, which is what makes incremental highlighting of
//! only the visible viewport possible (see [`crate::cache::TokenCache`]).
//!
//! Tokens always cover the whole line without gaps or overlaps, so a renderer
//! can walk them start to finish and never has to reason about uncovered text.

use crate::language::{classify_word, CodeSpec, LanguageId, PropertyRule, StringSpec, Syntax, WordClass};
use crate::token::{Token, TokenKind};

/// Tokenizer state carried across line boundaries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LineState {
	#[default]
	Normal,
	/// Inside `/* … */`; the payload indexes `CodeSpec::block_comments`.
	BlockComment(u8),
	/// Inside a multi-line string; the payload indexes `CodeSpec::strings`.
	MultilineString(u8),
	/// Inside a fenced code block in Markdown.
	CodeFence,
	/// Inside an unclosed `<tag …` in HTML/XML.
	InTag,
	/// Inside `<!-- … -->` in HTML/XML.
	MarkupComment,
}

/// Tokenizes one line and reports the state the next line starts in.
pub fn tokenize_line(language: LanguageId, line: &[char], state: LineState) -> (Vec<Token>, LineState) {
	let (mut tokens, next) = match language.get().syntax {
		Syntax::Code(spec) => Lexer::new(line, spec, language).run(state),
		Syntax::Markdown => markdown_line(line, state),
		Syntax::Markup => markup_line(line, state),
		Syntax::Plain => (Vec::new(), LineState::Normal),
	};
	fill_gaps(&mut tokens, line.len());
	(tokens, next)
}

/// Inserts `Plain` tokens wherever the tokenizer emitted nothing, so the result
/// is a complete, ordered, non-overlapping cover of the line.
fn fill_gaps(tokens: &mut Vec<Token>, len: usize) {
	tokens.retain(|token| !token.is_empty());
	let mut filled = Vec::with_capacity(tokens.len() + 1);
	let mut cursor = 0usize;
	for token in tokens.iter() {
		if token.start > cursor {
			filled.push(Token::new(cursor, token.start, TokenKind::Plain));
		}
		filled.push(*token);
		cursor = token.end;
	}
	if cursor < len {
		filled.push(Token::new(cursor, len, TokenKind::Plain));
	}
	*tokens = filled;
}

fn matches_at(chars: &[char], at: usize, pattern: &str) -> bool {
	let mut i = at;
	for expected in pattern.chars() {
		if i >= chars.len() || chars[i] != expected {
			return false;
		}
		i += 1;
	}
	true
}

fn pattern_len(pattern: &str) -> usize {
	pattern.chars().count()
}

// ---------------------------------------------------------------------------
// Generic code tokenizer
// ---------------------------------------------------------------------------

struct Lexer<'a> {
	chars: &'a [char],
	spec: &'static CodeSpec,
	language: LanguageId,
	index: usize,
	tokens: Vec<Token>,
}

impl<'a> Lexer<'a> {
	fn new(chars: &'a [char], spec: &'static CodeSpec, language: LanguageId) -> Self {
		Self {
			chars,
			spec,
			language,
			index: 0,
			tokens: Vec::new(),
		}
	}

	fn len(&self) -> usize {
		self.chars.len()
	}

	fn push(&mut self, start: usize, end: usize, kind: TokenKind) {
		if end > start {
			self.tokens.push(Token::new(start, end, kind));
		}
	}

	fn run(mut self, state: LineState) -> (Vec<Token>, LineState) {
		let mut state = match state {
			LineState::BlockComment(idx) => self.continue_block_comment(idx as usize, 0),
			LineState::MultilineString(idx) => self.continue_string(idx as usize, 0, false),
			_ => LineState::Normal,
		};

		while state == LineState::Normal && self.index < self.len() {
			state = self.step();
		}
		(self.tokens, state)
	}

	/// Consumes one construct, returning the state for the next line if the
	/// construct ran past the end of this one.
	fn step(&mut self) -> LineState {
		let start = self.index;
		let ch = self.chars[start];

		if ch.is_whitespace() {
			self.index += 1;
			return LineState::Normal;
		}

		// Line comment: everything up to the end of the line.
		for prefix in self.spec.line_comments {
			if matches_at(self.chars, start, prefix) {
				let kind = if self.is_doc_comment(start, prefix) {
					TokenKind::DocComment
				} else {
					TokenKind::Comment
				};
				self.push(start, self.len(), kind);
				self.index = self.len();
				return LineState::Normal;
			}
		}

		// Block comment.
		for (idx, (open, _)) in self.spec.block_comments.iter().enumerate() {
			if matches_at(self.chars, start, open) {
				self.index = start + pattern_len(open);
				return self.continue_block_comment(idx, start);
			}
		}

		// String literals — longest opening delimiter wins, so `"""` beats `"`.
		if let Some(idx) = self.string_at(start) {
			let spec = self.spec.strings[idx];
			self.index = start + pattern_len(spec.open);
			let mark = self.tokens.len();
			let next_state = self.continue_string(idx, start, true);
			// `"key": value` — a quoted JSON key is a property, not a string.
			if self.spec.property_rule == PropertyRule::StringBeforeColon
				&& next_state == LineState::Normal
				&& self.next_significant(self.index) == Some(':')
			{
				for token in &mut self.tokens[mark..] {
					if token.kind == TokenKind::StringLit {
						token.kind = TokenKind::Property;
					}
				}
			}
			return next_state;
		}

		// Shell-style `$variable`.
		if self.spec.variable_sigils.contains(&ch) {
			self.index += 1;
			if self.index < self.len() && self.chars[self.index] == '{' {
				while self.index < self.len() && self.chars[self.index] != '}' {
					self.index += 1;
				}
				self.index = (self.index + 1).min(self.len());
			} else {
				while self.index < self.len() && is_ident_continue(self.chars[self.index], self.spec) {
					self.index += 1;
				}
			}
			self.push(start, self.index, TokenKind::Variable);
			return LineState::Normal;
		}

		// Numbers, including `0xff`, `1_000`, `3.14e-2` and typed suffixes.
		if ch.is_ascii_digit()
			|| (ch == '.' && start + 1 < self.len() && self.chars[start + 1].is_ascii_digit())
		{
			self.index += 1;
			while self.index < self.len() {
				let c = self.chars[self.index];
				let exponent_sign = matches!(c, '+' | '-')
					&& self.index > 0
					&& matches!(self.chars[self.index - 1], 'e' | 'E');
				if c.is_ascii_alphanumeric() || c == '_' || c == '.' || exponent_sign {
					self.index += 1;
				} else {
					break;
				}
			}
			self.push(start, self.index, TokenKind::Number);
			return LineState::Normal;
		}

		// Identifiers and keywords.
		if is_ident_start(ch) {
			self.index += 1;
			while self.index < self.len() && is_ident_continue(self.chars[self.index], self.spec) {
				self.index += 1;
			}
			let word: String = self.chars[start..self.index].iter().collect();
			let kind = self.classify_identifier(&word, start, self.index);
			self.push(start, self.index, kind);
			return LineState::Normal;
		}

		// Everything else is punctuation or an operator.
		self.index += 1;
		let kind = if matches!(ch, '(' | ')' | '[' | ']' | '{' | '}' | ',' | ';' | ':' | '.') {
			TokenKind::Punctuation
		} else {
			TokenKind::Operator
		};
		self.push(start, self.index, kind);
		LineState::Normal
	}

	fn is_doc_comment(&self, start: usize, prefix: &str) -> bool {
		let after = start + pattern_len(prefix);
		matches!(self.chars.get(after), Some('/') | Some('!')) && prefix == "//"
	}

	fn string_at(&self, at: usize) -> Option<usize> {
		let mut best: Option<(usize, usize)> = None;
		for (idx, spec) in self.spec.strings.iter().enumerate() {
			if matches_at(self.chars, at, spec.open) {
				let len = pattern_len(spec.open);
				if best.is_none_or(|(_, best_len)| len > best_len) {
					best = Some((idx, len));
				}
			}
		}
		best.map(|(idx, _)| idx)
	}

	/// Scans to the end of a block comment. `token_start` is where the comment
	/// began on this line (0 when it started on an earlier line).
	fn continue_block_comment(&mut self, idx: usize, token_start: usize) -> LineState {
		let Some((_, close)) = self.spec.block_comments.get(idx) else {
			self.push(token_start, self.len(), TokenKind::Comment);
			self.index = self.len();
			return LineState::Normal;
		};
		while self.index < self.len() {
			if matches_at(self.chars, self.index, close) {
				self.index += pattern_len(close);
				self.push(token_start, self.index, TokenKind::Comment);
				return LineState::Normal;
			}
			self.index += 1;
		}
		self.push(token_start, self.len(), TokenKind::Comment);
		LineState::BlockComment(idx as u8)
	}

	/// Scans a string body, emitting separate `Escape` tokens for escape
	/// sequences. `opened_here` distinguishes a fresh literal from the
	/// continuation of a multi-line one.
	fn continue_string(&mut self, idx: usize, token_start: usize, opened_here: bool) -> LineState {
		let Some(spec) = self.spec.strings.get(idx).copied() else {
			self.push(token_start, self.len(), TokenKind::StringLit);
			self.index = self.len();
			return LineState::Normal;
		};
		let mut segment_start = token_start;
		while self.index < self.len() {
			let ch = self.chars[self.index];
			if let Some(escape) = spec.escape {
				if ch == escape && self.index + 1 < self.len() {
					self.push(segment_start, self.index, TokenKind::StringLit);
					self.push(self.index, self.index + 2, TokenKind::Escape);
					self.index += 2;
					segment_start = self.index;
					continue;
				}
			}
			if matches_at(self.chars, self.index, spec.close) {
				self.index += pattern_len(spec.close);
				self.push(segment_start, self.index, TokenKind::StringLit);
				return LineState::Normal;
			}
			self.index += 1;
		}

		self.push(segment_start, self.len(), TokenKind::StringLit);
		if spec.multiline {
			LineState::MultilineString(idx as u8)
		} else {
			// An unterminated single-line string stops at the line break; the
			// next line starts clean rather than staining the whole file.
			let _ = opened_here;
			LineState::Normal
		}
	}

	fn classify_identifier(&self, word: &str, start: usize, end: usize) -> TokenKind {
		match classify_word(self.language, word) {
			WordClass::Keyword => return TokenKind::Keyword,
			WordClass::Control => return TokenKind::ControlKeyword,
			WordClass::Type => return TokenKind::Type,
			WordClass::Constant => return TokenKind::Constant,
			WordClass::Other => {}
		}

		let next = self.next_significant(end);
		match self.spec.property_rule {
			PropertyRule::IdentBeforeColon if next == Some(':') => return TokenKind::Property,
			PropertyRule::IdentBeforeEquals if next == Some('=') => return TokenKind::Property,
			_ => {}
		}
		if self.previous_significant(start) == Some('.') {
			return TokenKind::Property;
		}
		if next == Some('(') {
			return TokenKind::Function;
		}
		if self.spec.uppercase_is_type && word.chars().next().is_some_and(|c| c.is_uppercase()) {
			return TokenKind::Type;
		}
		TokenKind::Variable
	}

	fn next_significant(&self, from: usize) -> Option<char> {
		self.chars[from.min(self.len())..]
			.iter()
			.copied()
			.find(|c| !c.is_whitespace())
	}

	fn previous_significant(&self, before: usize) -> Option<char> {
		self.chars[..before.min(self.len())]
			.iter()
			.rev()
			.copied()
			.find(|c| !c.is_whitespace())
	}
}

fn is_ident_start(c: char) -> bool {
	c.is_alphabetic() || c == '_' || c == '$' || !c.is_ascii()
}

fn is_ident_continue(c: char, spec: &CodeSpec) -> bool {
	if c.is_alphanumeric() || c == '_' || c == '$' || (!c.is_ascii() && !c.is_whitespace()) {
		return true;
	}
	// `font-size`, `my-key`: hyphens are part of the name in CSS and YAML.
	c == '-' && matches!(spec.property_rule, PropertyRule::IdentBeforeColon)
}

// ---------------------------------------------------------------------------
// Markdown
// ---------------------------------------------------------------------------

fn markdown_line(line: &[char], state: LineState) -> (Vec<Token>, LineState) {
	let mut tokens = Vec::new();
	let indent = line.iter().take_while(|c| c.is_whitespace()).count();
	let is_fence = matches_at(line, indent, "```") || matches_at(line, indent, "~~~");

	if state == LineState::CodeFence {
		let kind = if is_fence {
			TokenKind::Punctuation
		} else {
			TokenKind::StringLit
		};
		tokens.push(Token::new(indent, line.len(), kind));
		let next = if is_fence {
			LineState::Normal
		} else {
			LineState::CodeFence
		};
		return (tokens, next);
	}

	if is_fence {
		tokens.push(Token::new(indent, line.len(), TokenKind::Punctuation));
		return (tokens, LineState::CodeFence);
	}

	// ATX heading: up to six `#` followed by a space.
	let hashes = line[indent..].iter().take_while(|c| **c == '#').count();
	if (1..=6).contains(&hashes) && line.get(indent + hashes).is_none_or(|c| c.is_whitespace()) {
		tokens.push(Token::new(indent, line.len(), TokenKind::Heading));
		return (tokens, LineState::Normal);
	}

	// Setext underline (`===` / `---`) and thematic breaks.
	let rest: String = line[indent..].iter().collect();
	let trimmed = rest.trim_end();
	if trimmed.len() >= 3 && (trimmed.chars().all(|c| c == '=') || trimmed.chars().all(|c| c == '-')) {
		tokens.push(Token::new(indent, line.len(), TokenKind::Heading));
		return (tokens, LineState::Normal);
	}

	if line.get(indent) == Some(&'>') {
		tokens.push(Token::new(indent, line.len(), TokenKind::Comment));
		return (tokens, LineState::Normal);
	}

	let mut cursor = indent;
	// List markers.
	if matches!(line.get(indent), Some('-') | Some('*') | Some('+'))
		&& line.get(indent + 1).is_some_and(|c| c.is_whitespace())
	{
		tokens.push(Token::new(indent, indent + 1, TokenKind::Operator));
		cursor = indent + 1;
	} else {
		let digits = line[indent..].iter().take_while(|c| c.is_ascii_digit()).count();
		if digits > 0 && matches!(line.get(indent + digits), Some('.') | Some(')')) {
			tokens.push(Token::new(indent, indent + digits + 1, TokenKind::Operator));
			cursor = indent + digits + 1;
		}
	}

	markdown_inline(line, cursor, &mut tokens);
	(tokens, LineState::Normal)
}

fn markdown_inline(line: &[char], from: usize, tokens: &mut Vec<Token>) {
	let mut i = from;
	while i < line.len() {
		match line[i] {
			'`' => {
				let start = i;
				i += 1;
				while i < line.len() && line[i] != '`' {
					i += 1;
				}
				i = (i + 1).min(line.len());
				tokens.push(Token::new(start, i, TokenKind::StringLit));
			}
			'*' | '_' => {
				let marker = line[i];
				let run = line[i..].iter().take_while(|c| **c == marker).count().min(2);
				let start = i;
				let mut j = i + run;
				let mut closed = false;
				while j < line.len() {
					if line[j] == marker {
						j += run;
						closed = true;
						break;
					}
					j += 1;
				}
				if closed {
					tokens.push(Token::new(start, j.min(line.len()), TokenKind::Emphasis));
					i = j.min(line.len());
				} else {
					i = start + run;
				}
			}
			'[' => {
				let start = i;
				let mut j = i + 1;
				while j < line.len() && line[j] != ']' {
					j += 1;
				}
				if j < line.len() {
					j += 1;
					if line.get(j) == Some(&'(') {
						while j < line.len() && line[j] != ')' {
							j += 1;
						}
						j = (j + 1).min(line.len());
					}
					tokens.push(Token::new(start, j, TokenKind::Link));
					i = j;
				} else {
					i = start + 1;
				}
			}
			_ => i += 1,
		}
	}
}

// ---------------------------------------------------------------------------
// HTML / XML
// ---------------------------------------------------------------------------

fn markup_line(line: &[char], state: LineState) -> (Vec<Token>, LineState) {
	let mut tokens = Vec::new();
	let mut i = 0usize;
	let mut state = state;

	if state == LineState::MarkupComment {
		while i < line.len() {
			if matches_at(line, i, "-->") {
				i += 3;
				tokens.push(Token::new(0, i, TokenKind::Comment));
				state = LineState::Normal;
				break;
			}
			i += 1;
		}
		if state == LineState::MarkupComment {
			tokens.push(Token::new(0, line.len(), TokenKind::Comment));
			return (tokens, LineState::MarkupComment);
		}
	}

	while i < line.len() {
		if state == LineState::InTag {
			i = markup_attributes(line, i, &mut tokens, &mut state);
			continue;
		}
		if matches_at(line, i, "<!--") {
			let start = i;
			while i < line.len() && !matches_at(line, i, "-->") {
				i += 1;
			}
			if i < line.len() {
				i += 3;
				tokens.push(Token::new(start, i, TokenKind::Comment));
			} else {
				tokens.push(Token::new(start, line.len(), TokenKind::Comment));
				return (tokens, LineState::MarkupComment);
			}
			continue;
		}
		if line[i] == '<' {
			let start = i;
			i += 1;
			if line.get(i) == Some(&'/') || line.get(i) == Some(&'!') || line.get(i) == Some(&'?') {
				i += 1;
			}
			let name_start = i;
			while i < line.len() && (line[i].is_alphanumeric() || matches!(line[i], '-' | '_' | ':')) {
				i += 1;
			}
			tokens.push(Token::new(start, name_start, TokenKind::Punctuation));
			tokens.push(Token::new(name_start, i, TokenKind::Tag));
			state = LineState::InTag;
			continue;
		}
		if line[i] == '&' {
			let start = i;
			let mut j = i + 1;
			while j < line.len() && j < i + 12 && line[j] != ';' && !line[j].is_whitespace() {
				j += 1;
			}
			if line.get(j) == Some(&';') {
				tokens.push(Token::new(start, j + 1, TokenKind::Escape));
				i = j + 1;
				continue;
			}
		}
		i += 1;
	}

	(tokens, state)
}

/// Scans attributes inside an open tag until `>` or the end of the line.
fn markup_attributes(line: &[char], mut i: usize, tokens: &mut Vec<Token>, state: &mut LineState) -> usize {
	while i < line.len() {
		let ch = line[i];
		if ch.is_whitespace() {
			i += 1;
			continue;
		}
		if ch == '>' {
			tokens.push(Token::new(i, i + 1, TokenKind::Punctuation));
			*state = LineState::Normal;
			return i + 1;
		}
		if ch == '/' && line.get(i + 1) == Some(&'>') {
			tokens.push(Token::new(i, i + 2, TokenKind::Punctuation));
			*state = LineState::Normal;
			return i + 2;
		}
		if ch == '=' {
			tokens.push(Token::new(i, i + 1, TokenKind::Operator));
			i += 1;
			continue;
		}
		if ch == '"' || ch == '\'' {
			let start = i;
			i += 1;
			while i < line.len() && line[i] != ch {
				i += 1;
			}
			i = (i + 1).min(line.len());
			tokens.push(Token::new(start, i, TokenKind::StringLit));
			continue;
		}
		let start = i;
		while i < line.len() && !line[i].is_whitespace() && !matches!(line[i], '=' | '>' | '/') {
			i += 1;
		}
		if i == start {
			i += 1;
		}
		tokens.push(Token::new(start, i, TokenKind::Attribute));
	}
	i
}

// ---------------------------------------------------------------------------
// State-only scanning
// ---------------------------------------------------------------------------

/// Computes the state a line leaves behind, without producing tokens.
///
/// Walking to line *n* of a large file only needs the state at each step, not
/// the colours. Building token vectors for a hundred thousand lines just to
/// throw them away was the bulk of the cost of jumping into a big document.
///
/// This must agree with `tokenize_line(..).1` for every input; the tests hold
/// the two against each other across all languages and start states.
pub fn next_line_state(language: LanguageId, line: &str, state: LineState) -> LineState {
	match language.get().syntax {
		Syntax::Code(spec) => code_next_state(
			spec,
			crate::language::scan_start_bytes(language),
			line.as_bytes(),
			state,
		),
		Syntax::Markdown => markdown_next_state(line, state),
		Syntax::Markup => markup_next_state(line.as_bytes(), state),
		Syntax::Plain => LineState::Normal,
	}
}

/// Delimiters are ASCII, and a UTF-8 continuation byte can never equal an ASCII
/// one, so byte comparison is safe on arbitrary text.
fn byte_match(bytes: &[u8], at: usize, pattern: &str) -> bool {
	let pattern = pattern.as_bytes();
	at + pattern.len() <= bytes.len() && &bytes[at..at + pattern.len()] == pattern
}

fn find_from(bytes: &[u8], from: usize, pattern: &str) -> Option<usize> {
	if pattern.is_empty() || from > bytes.len() {
		return None;
	}
	(from..=bytes.len().saturating_sub(pattern.len())).find(|index| byte_match(bytes, *index, pattern))
}

/// Index just past the closing delimiter, or `None` when the literal runs to
/// the end of the line.
fn string_end(bytes: &[u8], from: usize, spec: &StringSpec) -> Option<usize> {
	let escape = spec.escape.map(|escape| escape as u8);
	let mut index = from;
	while index < bytes.len() {
		if let Some(escape) = escape {
			if bytes[index] == escape && index + 1 < bytes.len() {
				index += 2;
				continue;
			}
		}
		if byte_match(bytes, index, spec.close) {
			return Some(index + spec.close.len());
		}
		index += 1;
	}
	None
}

/// The longest string delimiter opening at `at`, so `"""` wins over `"`.
fn string_open_at(spec: &CodeSpec, bytes: &[u8], at: usize) -> Option<usize> {
	let mut best: Option<(usize, usize)> = None;
	for (index, string) in spec.strings.iter().enumerate() {
		if byte_match(bytes, at, string.open) {
			let length = string.open.len();
			if best.is_none_or(|(_, best_length)| length > best_length) {
				best = Some((index, length));
			}
		}
	}
	best.map(|(index, _)| index)
}

fn code_next_state(
	spec: &CodeSpec,
	starts: code_rs_text::ByteSet,
	bytes: &[u8],
	state: LineState,
) -> LineState {
	let mut index = 0usize;

	// Finish whatever the previous line left open.
	match state {
		LineState::BlockComment(open_index) => {
			let Some((_, close)) = spec.block_comments.get(open_index as usize) else {
				return LineState::Normal;
			};
			match find_from(bytes, 0, close) {
				Some(found) => index = found + close.len(),
				None => return LineState::BlockComment(open_index),
			}
		}
		LineState::MultilineString(string_index) => {
			let Some(string) = spec.strings.get(string_index as usize) else {
				return LineState::Normal;
			};
			match string_end(bytes, 0, string) {
				Some(found) => index = found,
				None => return LineState::MultilineString(string_index),
			}
		}
		_ => {}
	}

	while index < bytes.len() {
		// Nothing here can begin a comment or a literal, so step over it without
		// testing a single delimiter. On ordinary code this is most of the line.
		if !starts.contains(bytes[index]) {
			index += 1;
			continue;
		}

		// A line comment swallows the rest of the line and ends in `Normal`.
		if spec
			.line_comments
			.iter()
			.any(|prefix| byte_match(bytes, index, prefix))
		{
			return LineState::Normal;
		}

		if let Some((comment_index, (open, close))) = spec
			.block_comments
			.iter()
			.enumerate()
			.find(|(_, (open, _))| byte_match(bytes, index, open))
		{
			match find_from(bytes, index + open.len(), close) {
				Some(found) => {
					index = found + close.len();
					continue;
				}
				None => return LineState::BlockComment(comment_index as u8),
			}
		}

		if let Some(string_index) = string_open_at(spec, bytes, index) {
			let string = spec.strings[string_index];
			match string_end(bytes, index + string.open.len(), &string) {
				Some(found) => {
					index = found;
					continue;
				}
				None => {
					return if string.multiline {
						LineState::MultilineString(string_index as u8)
					} else {
						// An unterminated single-line literal stops at the break.
						LineState::Normal
					};
				}
			}
		}

		index += 1;
	}
	LineState::Normal
}

fn markdown_next_state(line: &str, state: LineState) -> LineState {
	let indent = line.len() - line.trim_start().len();
	let rest = &line[indent..];
	let is_fence = rest.starts_with("```") || rest.starts_with("~~~");
	if state == LineState::CodeFence {
		if is_fence {
			LineState::Normal
		} else {
			LineState::CodeFence
		}
	} else if is_fence {
		LineState::CodeFence
	} else {
		LineState::Normal
	}
}

fn markup_next_state(bytes: &[u8], state: LineState) -> LineState {
	let mut index = 0usize;
	let mut state = state;

	if state == LineState::MarkupComment {
		match find_from(bytes, 0, "-->") {
			Some(found) => {
				index = found + 3;
				state = LineState::Normal;
			}
			None => return LineState::MarkupComment,
		}
	}

	while index < bytes.len() {
		if state == LineState::InTag {
			// Quoted attribute values may contain `>`, so they are skipped whole.
			match bytes[index] {
				b'"' | b'\'' => {
					let quote = bytes[index];
					index += 1;
					while index < bytes.len() && bytes[index] != quote {
						index += 1;
					}
					index = (index + 1).min(bytes.len());
				}
				b'>' => {
					index += 1;
					state = LineState::Normal;
				}
				_ => index += 1,
			}
			continue;
		}
		if byte_match(bytes, index, "<!--") {
			match find_from(bytes, index + 4, "-->") {
				Some(found) => {
					index = found + 3;
					continue;
				}
				None => return LineState::MarkupComment,
			}
		}
		if bytes[index] == b'<' {
			state = LineState::InTag;
			index += 1;
			continue;
		}
		index += 1;
	}
	state
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::language::language_by_id;

	fn tokenize(lang: &str, text: &str) -> Vec<(String, TokenKind)> {
		let id = language_by_id(lang).unwrap();
		let chars: Vec<char> = text.chars().collect();
		let (tokens, _) = tokenize_line(id, &chars, LineState::Normal);
		tokens
			.into_iter()
			.map(|t| (chars[t.start..t.end].iter().collect::<String>(), t.kind))
			.collect()
	}

	fn kinds_of(lang: &str, text: &str, needle: &str) -> Vec<TokenKind> {
		tokenize(lang, text)
			.into_iter()
			.filter(|(text, _)| text == needle)
			.map(|(_, kind)| kind)
			.collect()
	}

	fn assert_covers(lang: &str, text: &str) {
		let id = language_by_id(lang).unwrap();
		let chars: Vec<char> = text.chars().collect();
		let (tokens, _) = tokenize_line(id, &chars, LineState::Normal);
		let mut cursor = 0;
		for token in &tokens {
			assert_eq!(
				token.start, cursor,
				"gap or overlap in {lang}: {text:?} -> {tokens:?}"
			);
			assert!(token.end > token.start, "empty token in {text:?}");
			cursor = token.end;
		}
		assert_eq!(cursor, chars.len(), "tokens do not reach end of {text:?}");
	}

	/// Start states a language can actually be in.
	fn reachable_states(language: crate::language::LanguageId) -> Vec<LineState> {
		let mut states = vec![LineState::Normal];
		match language.get().syntax {
			Syntax::Code(spec) => {
				for index in 0..spec.block_comments.len() {
					states.push(LineState::BlockComment(index as u8));
				}
				for (index, string) in spec.strings.iter().enumerate() {
					if string.multiline {
						states.push(LineState::MultilineString(index as u8));
					}
				}
			}
			Syntax::Markdown => states.push(LineState::CodeFence),
			Syntax::Markup => {
				states.push(LineState::InTag);
				states.push(LineState::MarkupComment);
			}
			Syntax::Plain => {}
		}
		states
	}

	/// Lines chosen to exercise every construct that can carry state across a
	/// line break, plus the near misses that must not.
	const STATE_CORPUS: &[&str] = &[
		"",
		"    ",
		"let value = compute(1, 2);",
		"// a line comment",
		"/// documentation",
		"# a hash comment",
		"code(); // trailing",
		"/* opens a block comment",
		"still inside the block",
		"closes it */ and continues",
		"/* opens */ and /* opens again",
		"a /* b */ c /* d */ e",
		"*/ stray close",
		r#"let s = "a string";"#,
		r#"let s = "unterminated"#,
		r#"let s = "with \" an escape";"#,
		r#"let s = "ends with a backslash\\";"#,
		"let c = 'x';",
		"let lifetime: &'a str = x;",
		"`a template literal`",
		"`an unterminated template",
		r#""""a python docstring"#,
		"still in the docstring",
		r#"ends it""" then code()"#,
		"'''another kind",
		"ends it''' then code()",
		r#"key: "value", other: 42"#,
		"```rust",
		"```",
		"~~~",
		"text with ``inline code``",
		r#"<div class="a">text</div>"#,
		"<div",
		r#"  class="b">"#,
		"<!-- a comment -->",
		"<!-- opens",
		"closes --><p>",
		r#"<a href="x>y">tricky</a>"#,
		"<br/>",
		"日本語 // コメント",
		r#"値 = "文字列""#,
		"x = 1'000;",
		"$VAR and ${OTHER}",
		"a-b-c: value;",
		"@media screen {",
	];

	#[test]
	fn the_state_only_scanner_agrees_with_the_tokenizer() {
		for language in crate::language::all_languages() {
			for state in reachable_states(language) {
				for line in STATE_CORPUS {
					let chars: Vec<char> = line.chars().collect();
					let expected = tokenize_line(language, &chars, state).1;
					let actual = next_line_state(language, line, state);
					assert_eq!(
						actual,
						expected,
						"{} diverged on {line:?} from {state:?}",
						language.get().id
					);
				}
			}
		}
	}

	#[test]
	fn the_state_only_scanner_agrees_over_whole_documents() {
		// Running documents through both paths catches divergence that only
		// appears once a state has been carried across several lines.
		let documents: &[(&str, &str)] = &[
			(
				"rust",
				"fn a() {\n/* one\ntwo */\nlet s = \"x\";\n/* unterminated\nmore\n",
			),
			(
				"typescript",
				"const a = `one\ntwo`;\nconst b = /* c */ 1;\nconst d = `open\n",
			),
			(
				"python",
				"def f():\n    \"\"\"doc\n    more\n    \"\"\"\n    return 1\n",
			),
			(
				"html",
				"<div\n  class=\"a\">\n<!-- c\nd -->\n<p>text</p>\n<span attr=\"a>b\">\n",
			),
			("markdown", "# t\n```rust\nfn a() {}\n```\ntext\n~~~\nraw\n~~~\n"),
			("json", "{\n  \"a\": \"b\",\n  /* c */ \"d\": 1\n}\n"),
			("go", "func a() {\n\ts := `raw\nstring`\n\t// c\n}\n"),
			("css", "/* header */\n.a {\n  color: red;\n}\n/* open\n"),
		];

		for (id, document) in documents {
			let language = crate::language::language_by_id(id).unwrap();
			let mut fast = LineState::Normal;
			let mut slow = LineState::Normal;
			for (number, line) in document.lines().enumerate() {
				let chars: Vec<char> = line.chars().collect();
				slow = tokenize_line(language, &chars, slow).1;
				fast = next_line_state(language, line, fast);
				assert_eq!(fast, slow, "{id} diverged at line {number}: {line:?}");
			}
		}
	}

	#[test]
	fn tokens_always_cover_the_whole_line() {
		let samples = [
			("rust", "fn main() { let x = 1; } // done"),
			("rust", ""),
			("rust", "   "),
			("typescript", "const s = `hi ${name}`;"),
			("python", "def f(x): return x  # comment"),
			("json", "{\"a\": [1, 2, null]}"),
			("markdown", "# Title with `code` and **bold**"),
			("html", "<div class=\"a\">text &amp; more</div>"),
			("css", ".cls { font-size: 12px; }"),
			("shellscript", "echo \"$HOME/bin\" # path"),
			("toml", "name = \"code-rs\"  # crate"),
			("yaml", "key: value # note"),
			("plaintext", "just some text"),
		];
		for (lang, text) in samples {
			assert_covers(lang, text);
		}
	}

	#[test]
	fn rust_keywords_types_and_literals() {
		assert_eq!(kinds_of("rust", "fn main() {}", "fn"), vec![TokenKind::Keyword]);
		assert_eq!(
			kinds_of("rust", "fn main() {}", "main"),
			vec![TokenKind::Function]
		);
		assert_eq!(
			kinds_of("rust", "let x: usize = 1;", "usize"),
			vec![TokenKind::Type]
		);
		assert_eq!(
			kinds_of("rust", "let x: usize = 1;", "1"),
			vec![TokenKind::Number]
		);
		assert_eq!(
			kinds_of("rust", "if a { }", "if"),
			vec![TokenKind::ControlKeyword]
		);
		assert_eq!(
			kinds_of("rust", "let b = true;", "true"),
			vec![TokenKind::Constant]
		);
		assert_eq!(
			kinds_of("rust", "let v = Vec::new();", "Vec"),
			vec![TokenKind::Type]
		);
	}

	#[test]
	fn numbers_with_bases_suffixes_and_exponents() {
		assert_eq!(
			kinds_of("rust", "let a = 0xff_u8;", "0xff_u8"),
			vec![TokenKind::Number]
		);
		assert_eq!(
			kinds_of("rust", "let a = 1_000;", "1_000"),
			vec![TokenKind::Number]
		);
		assert_eq!(
			kinds_of("typescript", "x = 3.14e-2;", "3.14e-2"),
			vec![TokenKind::Number]
		);
	}

	#[test]
	fn line_and_doc_comments() {
		let tokens = tokenize("rust", "let x = 1; // trailing");
		assert!(tokens
			.iter()
			.any(|(t, k)| t == "// trailing" && *k == TokenKind::Comment));
		let tokens = tokenize("rust", "/// documentation");
		assert_eq!(tokens[0].1, TokenKind::DocComment);
	}

	#[test]
	fn block_comments_span_lines() {
		let id = language_by_id("rust").unwrap();
		let open: Vec<char> = "let a = 1; /* start".chars().collect();
		let (_, state) = tokenize_line(id, &open, LineState::Normal);
		assert_eq!(state, LineState::BlockComment(0));

		let middle: Vec<char> = "still comment".chars().collect();
		let (tokens, state) = tokenize_line(id, &middle, state);
		assert_eq!(tokens[0].kind, TokenKind::Comment);
		assert_eq!(state, LineState::BlockComment(0));

		let close: Vec<char> = "end */ let b = 2;".chars().collect();
		let (tokens, state) = tokenize_line(id, &close, state);
		assert_eq!(state, LineState::Normal);
		assert_eq!(tokens[0].kind, TokenKind::Comment);
		assert_eq!(tokens[0].end, 6);
		assert!(tokens.iter().any(|t| t.kind == TokenKind::Keyword));
	}

	#[test]
	fn escape_sequences_are_highlighted_inside_strings() {
		let tokens = tokenize("rust", r#"let s = "a\nb";"#);
		assert!(tokens.iter().any(|(t, k)| t == "\\n" && *k == TokenKind::Escape));
		assert!(tokens
			.iter()
			.any(|(t, k)| t == "\"a" && *k == TokenKind::StringLit));
	}

	#[test]
	fn brackets_inside_strings_are_not_punctuation() {
		let id = language_by_id("rust").unwrap();
		let chars: Vec<char> = r#"let s = "({[";"#.chars().collect();
		let (tokens, _) = tokenize_line(id, &chars, LineState::Normal);
		let brace = tokens.iter().find(|t| t.contains(9)).unwrap();
		assert_eq!(brace.kind, TokenKind::StringLit);
	}

	#[test]
	fn unterminated_single_line_string_stops_at_the_line_break() {
		let id = language_by_id("rust").unwrap();
		let chars: Vec<char> = r#"let s = "oops"#.chars().collect();
		let (_, state) = tokenize_line(id, &chars, LineState::Normal);
		assert_eq!(state, LineState::Normal);
	}

	#[test]
	fn template_literals_and_triple_quotes_span_lines() {
		let ts = language_by_id("typescript").unwrap();
		let chars: Vec<char> = "const a = `line one".chars().collect();
		let (_, state) = tokenize_line(ts, &chars, LineState::Normal);
		assert!(matches!(state, LineState::MultilineString(_)));

		let py = language_by_id("python").unwrap();
		let chars: Vec<char> = r#"doc = """start"#.chars().collect();
		let (_, state) = tokenize_line(py, &chars, LineState::Normal);
		assert!(matches!(state, LineState::MultilineString(_)));
		let chars: Vec<char> = r#"end""" + 1"#.chars().collect();
		let (tokens, state) = tokenize_line(py, &chars, state);
		assert_eq!(state, LineState::Normal);
		assert_eq!(tokens[0].kind, TokenKind::StringLit);
	}

	#[test]
	fn python_comments_use_hash() {
		assert_eq!(
			kinds_of("python", "x = 1  # note", "# note"),
			vec![TokenKind::Comment]
		);
		assert_eq!(
			kinds_of("python", "def f(): pass", "def"),
			vec![TokenKind::Keyword]
		);
		assert_eq!(
			kinds_of("python", "self.value", "value"),
			vec![TokenKind::Property]
		);
	}

	#[test]
	fn json_keys_are_properties() {
		let tokens = tokenize("json", r#"{"name": "code-rs", "n": 1}"#);
		assert!(tokens
			.iter()
			.any(|(t, k)| t == "\"name\"" && *k == TokenKind::Property));
		assert!(tokens
			.iter()
			.any(|(t, k)| t == "\"code-rs\"" && *k == TokenKind::StringLit));
	}

	#[test]
	fn css_and_yaml_properties() {
		assert_eq!(
			kinds_of("css", "a { font-size: 10px; }", "font-size"),
			vec![TokenKind::Property]
		);
		assert_eq!(
			kinds_of("yaml", "version: 2", "version"),
			vec![TokenKind::Property]
		);
	}

	#[test]
	fn toml_keys_are_properties() {
		assert_eq!(
			kinds_of("toml", "edition = \"2021\"", "edition"),
			vec![TokenKind::Property]
		);
	}

	#[test]
	fn shell_variables() {
		assert_eq!(
			kinds_of("shellscript", "echo $HOME", "$HOME"),
			vec![TokenKind::Variable]
		);
		assert_eq!(
			kinds_of("shellscript", "echo ${PATH}", "${PATH}"),
			vec![TokenKind::Variable]
		);
	}

	#[test]
	fn markdown_structure() {
		let id = language_by_id("markdown").unwrap();
		let chars: Vec<char> = "## Heading".chars().collect();
		let (tokens, _) = tokenize_line(id, &chars, LineState::Normal);
		assert_eq!(tokens[0].kind, TokenKind::Heading);

		let tokens = tokenize("markdown", "text with `code` here");
		assert!(tokens
			.iter()
			.any(|(t, k)| t == "`code`" && *k == TokenKind::StringLit));

		let tokens = tokenize("markdown", "see [docs](https://example.com)");
		assert!(tokens
			.iter()
			.any(|(t, k)| t == "[docs](https://example.com)" && *k == TokenKind::Link));

		let tokens = tokenize("markdown", "- item **bold**");
		assert!(tokens
			.iter()
			.any(|(t, k)| t == "**bold**" && *k == TokenKind::Emphasis));
	}

	#[test]
	fn markdown_code_fences_hold_state() {
		let id = language_by_id("markdown").unwrap();
		let open: Vec<char> = "```rust".chars().collect();
		let (_, state) = tokenize_line(id, &open, LineState::Normal);
		assert_eq!(state, LineState::CodeFence);

		let body: Vec<char> = "# not a heading".chars().collect();
		let (tokens, state) = tokenize_line(id, &body, state);
		assert_eq!(tokens[0].kind, TokenKind::StringLit);
		assert_eq!(state, LineState::CodeFence);

		let close: Vec<char> = "```".chars().collect();
		let (_, state) = tokenize_line(id, &close, state);
		assert_eq!(state, LineState::Normal);
	}

	#[test]
	fn html_tags_attributes_and_entities() {
		let tokens = tokenize("html", r#"<a href="x.html">go &amp; see</a>"#);
		assert!(tokens.iter().any(|(t, k)| t == "a" && *k == TokenKind::Tag));
		assert!(tokens
			.iter()
			.any(|(t, k)| t == "href" && *k == TokenKind::Attribute));
		assert!(tokens
			.iter()
			.any(|(t, k)| t == "\"x.html\"" && *k == TokenKind::StringLit));
		assert!(tokens
			.iter()
			.any(|(t, k)| t == "&amp;" && *k == TokenKind::Escape));
	}

	#[test]
	fn html_comments_span_lines() {
		let id = language_by_id("html").unwrap();
		let chars: Vec<char> = "<!-- start".chars().collect();
		let (_, state) = tokenize_line(id, &chars, LineState::Normal);
		assert_eq!(state, LineState::MarkupComment);
		let chars: Vec<char> = "end --><p>".chars().collect();
		let (tokens, state) = tokenize_line(id, &chars, state);
		assert_eq!(state, LineState::Normal);
		assert_eq!(tokens[0].kind, TokenKind::Comment);
		assert_eq!(tokens[0].end, 7);
		assert!(tokens.iter().any(|t| t.kind == TokenKind::Tag));
	}

	#[test]
	fn html_tag_spanning_lines_keeps_state() {
		let id = language_by_id("html").unwrap();
		let chars: Vec<char> = "<div".chars().collect();
		let (_, state) = tokenize_line(id, &chars, LineState::Normal);
		assert_eq!(state, LineState::InTag);
		let chars: Vec<char> = "  class=\"x\">".chars().collect();
		let (tokens, state) = tokenize_line(id, &chars, state);
		assert_eq!(state, LineState::Normal);
		assert!(tokens.iter().any(|t| t.kind == TokenKind::Attribute));
	}

	#[test]
	fn plaintext_is_one_plain_token() {
		let id = language_by_id("plaintext").unwrap();
		let chars: Vec<char> = "hello world".chars().collect();
		let (tokens, _) = tokenize_line(id, &chars, LineState::Normal);
		assert_eq!(tokens.len(), 1);
		assert_eq!(tokens[0].kind, TokenKind::Plain);
	}

	#[test]
	fn wide_characters_use_char_columns() {
		let id = language_by_id("rust").unwrap();
		let chars: Vec<char> = r#"let s = "日本語";"#.chars().collect();
		let (tokens, _) = tokenize_line(id, &chars, LineState::Normal);
		let string = tokens.iter().find(|t| t.kind == TokenKind::StringLit).unwrap();
		assert_eq!(
			chars[string.start..string.end].iter().collect::<String>(),
			"\"日本語\""
		);
	}
}
