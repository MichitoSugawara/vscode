//! Workspace file access for Code-OSS Rust.
//!
//! The counterpart of `vs/platform/files`: everything that touches the disk
//! lives here, so the editor and workbench crates stay pure and testable.

pub mod file;
pub mod path;
pub mod search;
pub mod tree;
pub mod watch;

pub use file::{load, save, LoadError, LoadedFile};
pub use path::{display_path, file_name, glob_match, is_inside, normalize, paths_equal, relative_to};
pub use search::{search, SearchHit, SearchQuery, SearchResults};
pub use tree::{read_dir, Entry, FileTree, Row};
pub use watch::{FileChange, WorkspaceWatcher};
