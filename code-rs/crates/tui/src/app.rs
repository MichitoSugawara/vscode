//! The terminal event loop.

use std::io::{self, Stdout};
use std::time::Duration;

use code_rs_workbench::Workbench;
use crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event, MouseButton, MouseEventKind};
use crossterm::execute;
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;

use crate::input::to_stroke;
use crate::render::{document_position, editor_area, render};

/// How long to wait for input before redrawing; also bounds how quickly the UI
/// notices external file changes.
const POLL_INTERVAL: Duration = Duration::from_millis(120);

/// Runs the editor until the user quits, handing the workbench back so the
/// caller can persist the session.
pub fn run(workbench: Workbench) -> io::Result<Workbench> {
	let mut terminal = enter()?;
	let result = event_loop(&mut terminal, workbench);
	// Restore the terminal even when the loop failed, or the shell is left in
	// raw mode with no echo.
	leave(&mut terminal)?;
	result
}

fn enter() -> io::Result<Terminal<CrosstermBackend<Stdout>>> {
	enable_raw_mode()?;
	let mut stdout = io::stdout();
	execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
	Terminal::new(CrosstermBackend::new(stdout))
}

fn leave(terminal: &mut Terminal<CrosstermBackend<Stdout>>) -> io::Result<()> {
	disable_raw_mode()?;
	execute!(terminal.backend_mut(), LeaveAlternateScreen, DisableMouseCapture)?;
	terminal.show_cursor()
}

fn event_loop(
	terminal: &mut Terminal<CrosstermBackend<Stdout>>,
	mut workbench: Workbench,
) -> io::Result<Workbench> {
	// Quitting with unsaved work needs a second confirmation.
	let mut quit_confirmed = false;

	loop {
		terminal.draw(|frame| render(frame, &mut workbench))?;

		if workbench.quit_requested() {
			if !workbench.has_unsaved_changes() || quit_confirmed {
				return Ok(workbench);
			}
			workbench.cancel_quit();
			workbench
				.notifications
				.warn("Unsaved changes — press the quit shortcut again to discard them");
			quit_confirmed = true;
			continue;
		}

		if !event::poll(POLL_INTERVAL)? {
			continue;
		}
		match event::read()? {
			Event::Key(key) => {
				if let Some(stroke) = to_stroke(key) {
					// Any key other than the quit shortcut cancels the pending
					// confirmation.
					let was_pending = quit_confirmed;
					workbench.handle_key(stroke);
					if was_pending && !workbench.quit_requested() {
						quit_confirmed = false;
					}
				}
			}
			Event::Paste(text) => {
				workbench.insert_text(&text);
			}
			Event::Mouse(mouse) => handle_mouse(&mut workbench, terminal, mouse)?,
			Event::Resize(_, _) => {}
			_ => {}
		}
	}
}

fn handle_mouse(
	workbench: &mut Workbench,
	terminal: &Terminal<CrosstermBackend<Stdout>>,
	mouse: event::MouseEvent,
) -> io::Result<()> {
	let area = terminal.size()?;
	let full = ratatui::layout::Rect::new(0, 0, area.width, area.height);
	let editor_rect = editor_area(full, workbench);

	match mouse.kind {
		MouseEventKind::ScrollDown => {
			workbench.run_editor_command(code_rs_editor::EditorCommand::ScrollLines(3));
		}
		MouseEventKind::ScrollUp => {
			workbench.run_editor_command(code_rs_editor::EditorCommand::ScrollLines(-3));
		}
		MouseEventKind::Down(MouseButton::Left) | MouseEventKind::Drag(MouseButton::Left) => {
			let extend = matches!(mouse.kind, MouseEventKind::Drag(_));
			let inside = mouse.column >= editor_rect.x
				&& mouse.column < editor_rect.x + editor_rect.width
				&& mouse.row >= editor_rect.y
				&& mouse.row < editor_rect.y + editor_rect.height;
			if inside {
				if let Some(editor) = workbench.active_editor_mut() {
					let position = document_position(editor, editor_rect, mouse.column, mouse.row);
					editor.move_to(position, extend);
				}
			}
		}
		_ => {}
	}
	Ok(())
}
