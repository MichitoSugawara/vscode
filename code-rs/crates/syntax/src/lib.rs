//! Syntax highlighting for Code-OSS Rust.
//!
//! This is the counterpart of `vs/editor/common/languages` plus the built-in
//! themes. Instead of shipping a TextMate grammar engine it drives a small
//! hand-written tokenizer from declarative per-language data, which keeps the
//! binary dependency-free and fast enough to re-tokenize on every keystroke.

pub mod cache;
pub mod language;
pub mod theme;
pub mod token;
pub mod tokenizer;

pub use cache::TokenCache;
pub use language::{
	all_languages, classify_word, language_by_id, language_for_extension, language_for_filename,
	language_for_path, Language, LanguageId, Syntax, WordClass, LANGUAGES,
};
pub use theme::{Color, Theme};
pub use token::{Token, TokenKind};
pub use tokenizer::{next_line_state, tokenize_line, LineState};
