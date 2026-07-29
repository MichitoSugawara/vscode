//! Terminal front-end for Code-OSS Rust.
//!
//! Everything here is presentation: the workbench crate owns all behaviour, so
//! the terminal UI and the GUI cannot drift apart.

pub mod app;
pub mod input;
pub mod render;

pub use app::run;
pub use input::to_stroke;
pub use render::{buffer_lines, render, render_to_buffer};

use code_rs_workbench::Workbench;

/// Renders one frame to a string. Used by the tests and by `--screenshot`,
/// which is how the UI can be checked on a machine with no terminal attached.
pub fn screenshot(workbench: &mut Workbench, width: u16, height: u16) -> String {
	let buffer = render_to_buffer(workbench, width, height);
	buffer_lines(&buffer).join("\n")
}

#[cfg(test)]
mod tests;
