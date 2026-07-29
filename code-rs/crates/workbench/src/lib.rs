//! The workbench: the application shell around the editor.
//!
//! Equivalent to `vs/workbench` — editor groups, the explorer, the command
//! palette, notifications and session state. It has no rendering code, so the
//! terminal and GUI front-ends share every behaviour and every test.

pub mod commands;
pub mod fuzzy;
pub mod notifications;
pub mod quickpick;
pub mod session;
pub mod workbench;

#[cfg(test)]
mod tests;

pub use commands::{command_by_id, CommandInfo, COMMANDS};
pub use fuzzy::{fuzzy_match, rank, Match};
pub use notifications::{Notification, Notifications, Severity};
pub use quickpick::{QuickPick, QuickPickItem, QuickPickKind};
pub use session::SessionState;
pub use workbench::{FindField, Focus, Layout, StatusInfo, Tab, Workbench};
