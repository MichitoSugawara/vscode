//! The eframe application: panels, painting and event plumbing.

use code_rs_editor::EditorCommand;
use code_rs_syntax::{Color as SyntaxColor, Theme};
use code_rs_workbench::workbench::Focus;
use code_rs_workbench::Workbench;
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Style, Vec2};

use crate::input::to_stroke;
use crate::metrics::Metrics;

const TAB_BAR_HEIGHT: f32 = 28.0;
const STATUS_BAR_HEIGHT: f32 = 22.0;
const SIDE_BAR_WIDTH: f32 = 240.0;

pub fn to_color32(color: SyntaxColor) -> Color32 {
	Color32::from_rgb(color.r, color.g, color.b)
}

pub struct CodeApp {
	pub workbench: Workbench,
	font_size: f32,
	/// Called once when the window is closing, so the session survives both the
	/// quit command and the window's close button.
	on_exit: Box<dyn Fn(&Workbench)>,
	exited: bool,
}

impl CodeApp {
	pub fn new(workbench: Workbench) -> Self {
		Self::with_exit_hook(workbench, |_| {})
	}

	pub fn with_exit_hook(workbench: Workbench, on_exit: impl Fn(&Workbench) + 'static) -> Self {
		let font_size = workbench.settings.usize_or("editor.fontSize", 14) as f32;
		Self {
			workbench,
			font_size: font_size.clamp(8.0, 48.0),
			on_exit: Box::new(on_exit),
			exited: false,
		}
	}

	fn finish(&mut self) {
		if !self.exited {
			self.exited = true;
			(self.on_exit)(&self.workbench);
		}
	}

	fn font(&self) -> FontId {
		FontId::monospace(self.font_size)
	}

	fn handle_input(&mut self, ctx: &egui::Context) {
		let events = ctx.input(|input| input.events.clone());
		for event in events {
			match event {
				egui::Event::Key {
					key,
					pressed: true,
					modifiers,
					..
				} => {
					if let Some(stroke) = to_stroke(key, modifiers) {
						self.workbench.handle_key(stroke);
					}
				}
				egui::Event::Text(text) => {
					// Text goes through the key map too, so the palette and the
					// find box receive what the user types.
					for ch in text.chars() {
						self.workbench.handle_key(code_rs_config::KeyStroke::char(ch));
					}
				}
				egui::Event::Paste(text) => {
					self.workbench.clipboard = text.clone();
					self.workbench.run_editor_command(EditorCommand::Paste(text));
				}
				egui::Event::Copy => {
					self.workbench.run_command("editor.action.clipboardCopyAction");
					ctx.copy_text(self.workbench.clipboard.clone());
				}
				egui::Event::Cut => {
					self.workbench.run_command("editor.action.clipboardCutAction");
					ctx.copy_text(self.workbench.clipboard.clone());
				}
				_ => {}
			}
		}
	}

	fn visuals(theme: &Theme) -> egui::Visuals {
		let mut visuals = if theme.is_dark {
			egui::Visuals::dark()
		} else {
			egui::Visuals::light()
		};
		visuals.panel_fill = to_color32(theme.editor_background);
		visuals.window_fill = to_color32(theme.widget_background);
		visuals.override_text_color = Some(to_color32(theme.editor_foreground));
		visuals
	}
}

impl eframe::App for CodeApp {
	fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
		let ctx = ui.ctx().clone();
		self.handle_input(&ctx);

		if self.workbench.quit_requested() {
			self.finish();
			ctx.send_viewport_cmd(egui::ViewportCommand::Close);
		}
		if ctx.input(|input| input.viewport().close_requested()) {
			self.finish();
		}

		let theme = self.workbench.theme.clone();
		ctx.set_visuals(Self::visuals(&theme));
		let style = ui.style().clone();

		self.tab_bar(ui, &theme);
		if self.workbench.layout.status_bar_visible {
			self.status_bar(ui, &theme);
		}
		if self.workbench.layout.side_bar_visible && self.workbench.explorer.is_some() {
			self.side_bar(ui, &theme);
		}
		self.editor_surface(ui, &theme);

		if self.workbench.find_visible {
			self.find_widget(&ctx, &style, &theme);
		}
		if self.workbench.quick_pick.open {
			self.quick_pick(&ctx, &style, &theme);
		}

		// The caret blinks and file watching needs a pulse.
		ctx.request_repaint_after(std::time::Duration::from_millis(500));
	}
}

impl CodeApp {
	fn tab_bar(&mut self, ui: &mut egui::Ui, theme: &Theme) {
		let frame = egui::Frame::NONE.fill(to_color32(theme.tab_inactive_background));
		egui::Panel::top("code_rs_tabs")
			.exact_size(TAB_BAR_HEIGHT)
			.frame(frame)
			.show(ui, |ui| {
				ui.horizontal(|ui| {
					let mut activate = None;
					let mut close = None;
					for (index, tab) in self.workbench.tabs.iter().enumerate() {
						let active = index == self.workbench.active;
						let label = format!("{}{}", tab.label(), if tab.is_dirty() { " ●" } else { "" });
						let color = if active {
							to_color32(theme.tab_active_foreground)
						} else {
							to_color32(theme.tab_inactive_foreground)
						};
						let fill = if active {
							theme.tab_active_background
						} else {
							theme.tab_inactive_background
						};
						let response = ui.add(
							egui::Button::new(egui::RichText::new(label).color(color).size(13.0))
								.fill(to_color32(fill)),
						);
						if response.clicked() {
							activate = Some(index);
						}
						if response.middle_clicked() {
							close = Some(index);
						}
					}
					if self.workbench.tabs.is_empty() {
						ui.label(
							egui::RichText::new("  Code-OSS Rust")
								.color(to_color32(theme.tab_inactive_foreground)),
						);
					}
					if let Some(index) = activate {
						self.workbench.active = index;
						self.workbench.focus = Focus::Editor;
					}
					if let Some(index) = close {
						self.workbench.close_tab(index);
					}
				});
			});
	}

	fn status_bar(&mut self, ui: &mut egui::Ui, theme: &Theme) {
		let status = self.workbench.status();
		let frame = egui::Frame::NONE.fill(to_color32(theme.status_bar_background));
		let foreground = to_color32(theme.status_bar_foreground);
		egui::Panel::bottom("code_rs_status")
			.exact_size(STATUS_BAR_HEIGHT)
			.frame(frame)
			.show(ui, |ui| {
				ui.horizontal(|ui| {
					let label = |ui: &mut egui::Ui, value: &str| {
						if !value.is_empty() {
							ui.label(egui::RichText::new(value).color(foreground).size(12.0));
						}
					};
					label(ui, &status.file);
					if status.dirty {
						label(ui, "●");
					}
					if let Some(message) = &status.message {
						label(ui, message);
					}
					ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
						label(ui, &status.language);
						label(ui, &status.encoding);
						label(ui, &status.eol);
						label(ui, &status.indent);
						label(ui, &status.selection);
						label(ui, &status.position);
					});
				});
			});
	}

	fn side_bar(&mut self, ui: &mut egui::Ui, theme: &Theme) {
		let rows = match &mut self.workbench.explorer {
			Some(explorer) => explorer.rows(),
			None => return,
		};
		let root = self
			.workbench
			.workspace
			.as_deref()
			.map(code_rs_fs::file_name)
			.unwrap_or_default();
		let frame = egui::Frame::NONE.fill(to_color32(theme.side_bar_background));
		let foreground = to_color32(theme.side_bar_foreground);

		egui::Panel::left("code_rs_explorer")
			.exact_size(SIDE_BAR_WIDTH)
			.frame(frame)
			.show(ui, |ui| {
				ui.add_space(4.0);
				ui.label(
					egui::RichText::new(root.to_uppercase())
						.color(foreground)
						.strong()
						.size(12.0),
				);
				egui::ScrollArea::vertical().show(ui, |ui| {
					let mut clicked = None;
					for (index, row) in rows.iter().enumerate() {
						let marker = if row.entry.is_dir {
							if row.expanded {
								"▾"
							} else {
								"▸"
							}
						} else {
							" "
						};
						let text = format!("{}{marker} {}", "  ".repeat(row.depth), row.entry.name);
						let selected = index == self.workbench.explorer_selection;
						if ui
							.selectable_label(
								selected,
								egui::RichText::new(text).color(foreground).size(13.0),
							)
							.clicked()
						{
							clicked = Some(index);
						}
					}
					if let Some(index) = clicked {
						self.workbench.explorer_selection = index;
						self.workbench.focus = Focus::Explorer;
						let row = &rows[index];
						let path = row.entry.path.clone();
						if row.entry.is_dir {
							if let Some(explorer) = &mut self.workbench.explorer {
								explorer.toggle(&path);
							}
						} else if let Err(error) = self.workbench.open_file(&path) {
							self.workbench.notifications.error(error);
						}
					}
				});
			});
	}

	fn editor_surface(&mut self, ui: &mut egui::Ui, theme: &Theme) {
		let frame = egui::Frame::NONE.fill(to_color32(theme.editor_background));
		egui::CentralPanel::default().frame(frame).show(ui, |ui| {
			let available = ui.available_size();
			let (response, painter) = ui.allocate_painter(available, Sense::click_and_drag());
			let origin = response.rect.min;
			let font = self.font();
			let (char_width, row_height) = ui.ctx().fonts_mut(|fonts| {
				(
					fonts.glyph_width(&font, 'M').max(1.0),
					fonts.row_height(&font).max(1.0),
				)
			});

			if self.workbench.active_editor().is_none() {
				painter.text(
					origin + Vec2::new(24.0, 24.0),
					Align2::LEFT_TOP,
					"Ctrl+P          Go to File\nCtrl+Shift+P    Show All Commands\nCtrl+N          New File",
					font,
					to_color32(theme.line_number),
				);
				return;
			}

			let line_count = self
				.workbench
				.active_editor()
				.map(|editor| editor.buffer.line_count())
				.unwrap_or(1);
			let metrics = Metrics::new(char_width, row_height, line_count);

			// Interaction first, so the caret painted below is already the new
			// one and the UI never lags a frame behind the mouse.
			if response.clicked() || response.dragged() {
				if let Some(pointer) = response.interact_pointer_pos() {
					let local = pointer - origin;
					let extend = response.dragged();
					if let Some(editor) = self.workbench.active_editor_mut() {
						let position = metrics.position_at(editor, local.x, local.y);
						editor.move_to(position, extend);
					}
					self.workbench.focus = Focus::Editor;
				}
			}
			let scroll = ui.input(|input| input.smooth_scroll_delta.y);
			if scroll.abs() > 0.5 {
				let lines = -(scroll / row_height).round() as isize;
				self.workbench
					.run_editor_command(EditorCommand::ScrollLines(lines));
			}

			let rows = metrics.rows(response.rect.height());
			let columns = metrics.columns(response.rect.width());
			let Some(editor) = self.workbench.active_editor_mut() else {
				return;
			};
			editor.view.resize(rows, columns);
			editor.reveal_caret();
			paint_document(&painter, editor, &metrics, theme, &font, response.rect);
		});
	}

	fn find_widget(&mut self, ctx: &egui::Context, style: &Style, theme: &Theme) {
		let (query, replace, total, current) = match self.workbench.active_editor_mut() {
			Some(editor) => (
				editor.find.options.query.clone(),
				editor.find.options.replace.clone(),
				editor.find.count(&editor.buffer),
				editor.find.current_index().map(|index| index + 1).unwrap_or(0),
			),
			None => (String::new(), String::new(), 0, 0),
		};
		let replace_visible = self.workbench.replace_visible;
		let accent = to_color32(theme.accent);
		let dim = to_color32(theme.line_number);

		egui::Window::new("Find")
			.title_bar(false)
			.resizable(false)
			.anchor(Align2::RIGHT_TOP, Vec2::new(-16.0, TAB_BAR_HEIGHT + 8.0))
			.frame(egui::Frame::window(style).fill(to_color32(theme.widget_background)))
			.show(ctx, |ui| {
				ui.horizontal(|ui| {
					ui.label(egui::RichText::new("Find").color(accent));
					ui.label(egui::RichText::new(&query).monospace());
					ui.label(egui::RichText::new(format!("{current}/{total}")).color(dim));
					if ui.button("▲").clicked() {
						self.workbench.run_editor_command(EditorCommand::FindPrevious);
					}
					if ui.button("▼").clicked() {
						self.workbench.run_editor_command(EditorCommand::FindNext);
					}
					if ui.button("✕").clicked() {
						self.workbench.cancel();
					}
				});
				if replace_visible {
					ui.horizontal(|ui| {
						ui.label(egui::RichText::new("Repl").color(accent));
						ui.label(egui::RichText::new(&replace).monospace());
						if ui.button("Replace").clicked() {
							self.workbench.run_editor_command(EditorCommand::ReplaceCurrent);
						}
						if ui.button("All").clicked() {
							self.workbench.run_editor_command(EditorCommand::ReplaceAll);
						}
					});
				}
			});
	}

	fn quick_pick(&mut self, ctx: &egui::Context, style: &Style, theme: &Theme) {
		let prompt = self.workbench.quick_pick.prompt.clone();
		let query = self.workbench.quick_pick.query.clone();
		let rows: Vec<(String, String, bool)> = self
			.workbench
			.quick_pick
			.visible()
			.into_iter()
			.map(|(item, _, selected)| (item.label.clone(), item.detail.clone(), selected))
			.collect();
		let empty = self.workbench.quick_pick.is_empty();
		let accent = to_color32(theme.accent);
		let dim = to_color32(theme.line_number);

		egui::Window::new("Quick Pick")
			.title_bar(false)
			.resizable(false)
			.anchor(Align2::CENTER_TOP, Vec2::new(0.0, TAB_BAR_HEIGHT + 16.0))
			.default_width(640.0)
			.frame(egui::Frame::window(style).fill(to_color32(theme.widget_background)))
			.show(ctx, |ui| {
				ui.set_width(620.0);
				ui.horizontal(|ui| {
					ui.label(egui::RichText::new(&prompt).color(accent));
					ui.label(egui::RichText::new(&query).monospace().strong());
				});
				ui.separator();
				let mut accept = false;
				for (label, detail, selected) in rows {
					let text = if detail.is_empty() {
						label.clone()
					} else {
						format!("{label}    {detail}")
					};
					if ui
						.selectable_label(selected, egui::RichText::new(text).monospace())
						.clicked()
					{
						accept = true;
					}
				}
				if empty && !query.is_empty() {
					ui.label(egui::RichText::new("No matching results").color(dim));
				}
				if accept {
					self.workbench.accept_quick_pick();
				}
			});
	}
}

/// Paints line numbers, highlights, tokens and carets for the visible region.
fn paint_document(
	painter: &egui::Painter,
	editor: &mut code_rs_editor::Editor,
	metrics: &Metrics,
	theme: &Theme,
	font: &FontId,
	area: Rect,
) {
	let origin = area.min;
	let row_height = metrics.row_height;
	let first_line = editor.view.first_line;
	let first_column = editor.view.first_column;
	let rows = metrics.rows(area.height());
	let last_line = (first_line + rows).min(editor.buffer.line_count());
	let caret = editor.caret();
	let tab_size = editor.options.tab_size();

	let selections: Vec<code_rs_text::Range> = editor
		.selections()
		.iter()
		.map(|selection| selection.range())
		.collect();
	let matches = if editor.find.is_active() {
		editor.find.matches(&editor.buffer).to_vec()
	} else {
		Vec::new()
	};
	let carets: Vec<code_rs_text::Position> = editor
		.selections()
		.iter()
		.map(|selection| selection.active)
		.collect();

	for line in first_line..last_line {
		let y = origin.y + metrics.y_of_line(line, first_line);
		let chars = editor.buffer.line_chars(line);

		if line == caret.line && selections.iter().all(|range| range.is_empty()) {
			painter.rect_filled(
				Rect::from_min_size(
					Pos2::new(origin.x + metrics.gutter_width(), y),
					Vec2::new(area.width(), row_height),
				),
				0.0,
				to_color32(theme.current_line),
			);
		}

		// Find highlights first, selections on top of them.
		for (ranges, color) in [(&matches, theme.find_match), (&selections, theme.selection)] {
			for range in ranges.iter() {
				let Some((start, end)) = columns_on_line(*range, line, chars.len()) else {
					continue;
				};
				if end <= start {
					continue;
				}
				let x0 = metrics.x_of_column(
					code_rs_text::indent::visual_column(&chars, start, tab_size),
					first_column,
				);
				let x1 = metrics.x_of_column(
					code_rs_text::indent::visual_column(&chars, end, tab_size),
					first_column,
				);
				painter.rect_filled(
					Rect::from_min_max(
						Pos2::new(origin.x + x0, y),
						Pos2::new(origin.x + x1, y + row_height),
					),
					0.0,
					to_color32(color),
				);
			}
		}

		painter.text(
			Pos2::new(origin.x + metrics.gutter_width() - metrics.char_width, y),
			Align2::RIGHT_TOP,
			(line + 1).to_string(),
			font.clone(),
			to_color32(if line == caret.line {
				theme.line_number_active
			} else {
				theme.line_number
			}),
		);

		for token in editor.tokens.tokens(&editor.buffer, line) {
			let start = token.start.min(chars.len());
			let end = token.end.min(chars.len());
			if end <= start {
				continue;
			}
			let text: String = chars[start..end]
				.iter()
				.map(|ch| if *ch == '\t' { ' ' } else { *ch })
				.collect();
			if text.trim().is_empty() {
				continue;
			}
			let visual = code_rs_text::indent::visual_column(&chars, start, tab_size);
			if visual + text.chars().count() < first_column {
				continue;
			}
			painter.text(
				Pos2::new(origin.x + metrics.x_of_column(visual, first_column), y),
				Align2::LEFT_TOP,
				text,
				font.clone(),
				to_color32(theme.token_color(token.kind)),
			);
		}
	}

	for position in carets {
		if position.line < first_line || position.line >= last_line {
			continue;
		}
		let (x, y) = metrics.caret_offset(editor, position);
		painter.rect_filled(
			Rect::from_min_size(Pos2::new(origin.x + x, origin.y + y), Vec2::new(2.0, row_height)),
			0.0,
			to_color32(theme.cursor),
		);
	}
}

/// The part of `range` that falls on `line`, in columns.
fn columns_on_line(range: code_rs_text::Range, line: usize, line_len: usize) -> Option<(usize, usize)> {
	if line < range.start.line || line > range.end.line {
		return None;
	}
	let start = if line == range.start.line {
		range.start.column
	} else {
		0
	};
	let end = if line == range.end.line {
		range.end.column
	} else {
		line_len
	};
	Some((start.min(line_len), end.min(line_len)))
}

/// Opens the window and runs until the user quits. `on_exit` runs once, just
/// before the window closes.
pub fn run(workbench: Workbench, on_exit: impl Fn(&Workbench) + 'static) -> eframe::Result<()> {
	let options = eframe::NativeOptions {
		viewport: egui::ViewportBuilder::default()
			.with_inner_size([1280.0, 800.0])
			.with_min_inner_size([480.0, 320.0])
			.with_title("Code-OSS Rust"),
		..Default::default()
	};
	eframe::run_native(
		"Code-OSS Rust",
		options,
		Box::new(move |_cc| Ok(Box::new(CodeApp::with_exit_hook(workbench, on_exit)))),
	)
}

#[cfg(test)]
mod tests {
	use super::*;
	use code_rs_text::{Position, Range};

	#[test]
	fn colours_convert() {
		assert_eq!(to_color32(SyntaxColor::rgb(1, 2, 3)), Color32::from_rgb(1, 2, 3));
	}

	#[test]
	fn a_range_inside_one_line() {
		let range = Range::line_span(3, 2, 7);
		assert_eq!(columns_on_line(range, 3, 20), Some((2, 7)));
		assert_eq!(columns_on_line(range, 2, 20), None);
		assert_eq!(columns_on_line(range, 4, 20), None);
	}

	#[test]
	fn a_range_across_lines_covers_the_middle_completely() {
		let range = Range::new(Position::new(1, 4), Position::new(3, 2));
		assert_eq!(columns_on_line(range, 1, 10), Some((4, 10)));
		assert_eq!(columns_on_line(range, 2, 10), Some((0, 10)));
		assert_eq!(columns_on_line(range, 3, 10), Some((0, 2)));
	}

	#[test]
	fn columns_are_clamped_to_the_line_length() {
		assert_eq!(columns_on_line(Range::line_span(0, 2, 99), 0, 5), Some((2, 5)));
	}

	#[test]
	fn the_app_reads_the_font_size_from_settings() {
		let mut settings = code_rs_config::Settings::defaults();
		settings.set("editor.fontSize", 20.into());
		let workbench = Workbench::new(settings, code_rs_config::Keymap::defaults());
		assert_eq!(CodeApp::new(workbench).font_size, 20.0);
	}

	#[test]
	fn absurd_font_sizes_are_clamped() {
		let mut settings = code_rs_config::Settings::defaults();
		settings.set("editor.fontSize", 900.into());
		let workbench = Workbench::new(settings, code_rs_config::Keymap::defaults());
		assert_eq!(CodeApp::new(workbench).font_size, 48.0);
	}

	#[test]
	fn the_exit_hook_runs_exactly_once() {
		use std::sync::atomic::{AtomicUsize, Ordering};
		use std::sync::Arc;

		let calls = Arc::new(AtomicUsize::new(0));
		let counter = Arc::clone(&calls);
		let workbench = Workbench::default();
		let mut app = CodeApp::with_exit_hook(workbench, move |_| {
			counter.fetch_add(1, Ordering::SeqCst);
		});
		app.finish();
		app.finish();
		assert_eq!(calls.load(Ordering::SeqCst), 1);
	}

	#[test]
	fn visuals_follow_the_theme() {
		let dark = CodeApp::visuals(&Theme::dark_plus());
		let light = CodeApp::visuals(&Theme::light_plus());
		assert_eq!(dark.panel_fill, to_color32(Theme::dark_plus().editor_background));
		assert_ne!(dark.panel_fill, light.panel_fill);
	}
}
