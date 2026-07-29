//! Text primitives for Code-OSS Rust.
//!
//! This crate is the equivalent of `vs/editor/common/model` in the TypeScript
//! code base: it owns the document representation and knows nothing about
//! cursors, rendering or the workbench.
//!
//! The buffer always stores text with `\n` line separators internally — the
//! original end-of-line sequence is remembered separately and restored when the
//! document is serialised back to bytes. That keeps line/column arithmetic
//! identical on Windows and on Unix while preserving the file on disk.

pub mod buffer;
pub mod edit;
pub mod indent;
pub mod position;
pub mod undo;
pub mod word;

pub use buffer::{ByteSet, EndOfLine, TextBuffer};
pub use edit::TextEdit;
pub use indent::{indent_width, leading_whitespace, visual_column, IndentStyle};
pub use position::{Position, Range, Selection};
pub use undo::{EditSource, UndoEntry, UndoStack};
pub use word::{classify, CharClass};

/// Re-exported so front-ends can work with rope slices without adding a direct
/// dependency on a specific `ropey` version.
pub use ropey;
