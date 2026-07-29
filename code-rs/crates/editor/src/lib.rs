//! The editing model for Code-OSS Rust.
//!
//! Equivalent to `vs/editor/common/cursor` and friends: it owns the cursors,
//! turns commands into text edits, and keeps the undo history and the syntax
//! token cache in sync. It is completely free of I/O and rendering so both the
//! terminal and the GUI front-end drive exactly the same code.

pub mod commands;
pub mod editor;
pub mod find;
pub mod motion;
pub mod ops;
pub mod options;
pub mod view;

pub use commands::{CommandOutcome, EditorCommand};
pub use editor::{Editor, SelectionAfter};
pub use find::{FindOptions, FindState};
pub use motion::Motion;
pub use options::EditorOptions;
pub use view::ViewState;
