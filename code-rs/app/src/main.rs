//! Code-OSS Rust — entry point.
//!
//! One binary serves three platforms and two front-ends: a window by default
//! (`--tui` for the terminal), plus `--screenshot` for headless smoke tests.

mod startup;

use anyhow::{Context, Result};
use clap::Parser;
use code_rs_config::paths;

use startup::{build_workbench, parse_size, persist_session, Cli};

fn main() -> Result<()> {
	let cli = Cli::parse();

	if cli.config_path {
		println!("settings:    {}", paths::settings_file().display());
		println!("keybindings: {}", paths::keybindings_file().display());
		println!("session:     {}", paths::state_file().display());
		return Ok(());
	}

	let mut workbench = build_workbench(&cli);

	if let Some(size) = &cli.screenshot {
		let (width, height) = parse_size(size);
		println!("{}", code_rs_tui::screenshot(&mut workbench, width, height));
		return Ok(());
	}

	if cli.tui || !has_display() {
		if !cli.tui {
			workbench
				.notifications
				.info("No display found — running in the terminal");
		}
		let workbench = code_rs_tui::run(workbench).context("the terminal front-end stopped")?;
		persist_session(&workbench);
	} else {
		// The GUI takes ownership, so the session is saved from its exit hook.
		code_rs_gui::run(workbench, persist_session)
			.map_err(|error| anyhow::anyhow!("the window front-end stopped: {error}"))?;
	}
	Ok(())
}

/// Whether a graphical session is available.
///
/// Windows and macOS always have one; on Unix it depends on X11 or Wayland
/// being reachable, which is how running over plain SSH ends up in the terminal
/// UI instead of failing to open a window.
fn has_display() -> bool {
	if cfg!(any(target_os = "windows", target_os = "macos")) {
		return true;
	}
	std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some()
}
