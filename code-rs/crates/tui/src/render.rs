//! Drawing the workbench into a terminal buffer.
//!
//! The whole UI is a pure function of the workbench state, so the tests render
//! into an in-memory backend and assert on the characters that came out.

use code_rs_editor::Editor;
use code_rs_syntax::{Color as SyntaxColor, Theme};
use code_rs_text::indent::visual_column;
use code_rs_text::Position;
use code_rs_workbench::workbench::Focus;
use code_rs_workbench::Workbench;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};
use ratatui::Frame;

/// Width of the explorer pane.
pub const SIDE_BAR_WIDTH: u16 = 28;

pub fn to_color(color: SyntaxColor) -> Color {
	Color::Rgb(color.r, color.g, color.b)
}

/// Areas the workbench occupies, computed once per frame.
struct Chrome {
	tabs: Rect,
	side_bar: Option<Rect>,
	editor: Rect,
	find: Option<Rect>,
	status: Option<Rect>,
}

fn layout(area: Rect, workbench: &Workbench) -> Chrome {
	let mut rows = vec![Constraint::Length(1), Constraint::Min(1)];
	if workbench.find_visible {
		rows.push(Constraint::Length(if workbench.replace_visible { 2 } else { 1 }));
	}
	if workbench.layout.status_bar_visible {
		rows.push(Constraint::Length(1));
	}
	let chunks = Layout::default()
		.direction(Direction::Vertical)
		.constraints(rows)
		.split(area);

	let mut index = 2;
	let find = if workbench.find_visible {
		index += 1;
		Some(chunks[index - 1])
	} else {
		None
	};
	let status = if workbench.layout.status_bar_visible {
		Some(chunks[index])
	} else {
		None
	};

	let body = chunks[1];
	let (side_bar, editor) = if workbench.layout.side_bar_visible && workbench.explorer.is_some() {
		let split = Layout::default()
			.direction(Direction::Horizontal)
			.constraints([
				Constraint::Length(SIDE_BAR_WIDTH.min(body.width.saturating_sub(10))),
				Constraint::Min(1),
			])
			.split(body);
		(Some(split[0]), split[1])
	} else {
		(None, body)
	};

	Chrome {
		tabs: chunks[0],
		side_bar,
		editor,
		find,
		status,
	}
}

/// The rectangle the document occupies, for translating mouse coordinates.
pub fn editor_area(area: Rect, workbench: &Workbench) -> Rect {
	layout(area, workbench).editor
}

pub fn render(frame: &mut Frame, workbench: &mut Workbench) {
	let theme = workbench.theme.clone();
	let chrome = layout(frame.area(), workbench);

	render_tabs(frame, chrome.tabs, workbench, &theme);
	if let Some(area) = chrome.side_bar {
		render_explorer(frame, area, workbench, &theme);
	}
	render_editor(frame, chrome.editor, workbench, &theme);
	if let Some(area) = chrome.find {
		render_find(frame, area, workbench, &theme);
	}
	if let Some(area) = chrome.status {
		render_status(frame, area, workbench, &theme);
	}
	if workbench.quick_pick.open {
		render_quick_pick(frame, frame.area(), workbench, &theme);
	}
}

fn render_tabs(frame: &mut Frame, area: Rect, workbench: &Workbench, theme: &Theme) {
	let mut spans = Vec::new();
	if workbench.tabs.is_empty() {
		spans.push(Span::styled(
			" Code-OSS Rust ",
			Style::default().fg(to_color(theme.tab_inactive_foreground)),
		));
	}
	for (index, tab) in workbench.tabs.iter().enumerate() {
		let active = index == workbench.active;
		let style = if active {
			Style::default()
				.fg(to_color(theme.tab_active_foreground))
				.bg(to_color(theme.tab_active_background))
				.add_modifier(Modifier::BOLD)
		} else {
			Style::default()
				.fg(to_color(theme.tab_inactive_foreground))
				.bg(to_color(theme.tab_inactive_background))
		};
		let marker = if tab.is_dirty() { "●" } else { "" };
		spans.push(Span::styled(format!(" {}{} ", tab.label(), marker), style));
	}
	let background = Style::default().bg(to_color(theme.tab_inactive_background));
	frame.render_widget(Paragraph::new(Line::from(spans)).style(background), area);
}

fn render_explorer(frame: &mut Frame, area: Rect, workbench: &mut Workbench, theme: &Theme) {
	let focused = workbench.focus == Focus::Explorer;
	let selection = workbench.explorer_selection;
	let root_name = workbench
		.workspace
		.as_deref()
		.map(code_rs_fs::file_name)
		.unwrap_or_else(|| "No Folder".to_owned());

	let rows = match &mut workbench.explorer {
		Some(explorer) => explorer.rows(),
		None => Vec::new(),
	};

	let mut lines = vec![Line::from(Span::styled(
		root_name.to_uppercase(),
		Style::default()
			.fg(to_color(theme.side_bar_foreground))
			.add_modifier(Modifier::BOLD),
	))];

	let visible_height = area.height.saturating_sub(1) as usize;
	let start = selection.saturating_sub(visible_height.saturating_sub(1));
	for (index, row) in rows.iter().enumerate().skip(start).take(visible_height) {
		let indent = "  ".repeat(row.depth);
		let marker = if row.entry.is_dir {
			if row.expanded {
				"▾ "
			} else {
				"▸ "
			}
		} else {
			"  "
		};
		let mut style = Style::default().fg(to_color(theme.side_bar_foreground));
		if index == selection {
			style = style.bg(to_color(if focused {
				theme.selection
			} else {
				theme.inactive_selection
			}));
		}
		lines.push(Line::from(Span::styled(
			format!("{indent}{marker}{}", row.entry.name),
			style,
		)));
	}

	let background = Style::default().bg(to_color(theme.side_bar_background));
	frame.render_widget(Paragraph::new(lines).style(background), area);
}

fn render_editor(frame: &mut Frame, area: Rect, workbench: &mut Workbench, theme: &Theme) {
	let background = Style::default()
		.bg(to_color(theme.editor_background))
		.fg(to_color(theme.editor_foreground));

	let focused = matches!(workbench.focus, Focus::Editor | Focus::Find);
	let Some(editor) = workbench.active_editor_mut() else {
		let hint = Paragraph::new(vec![
			Line::from(""),
			Line::from(Span::styled(
				"  Code-OSS Rust",
				Style::default().add_modifier(Modifier::BOLD),
			)),
			Line::from(""),
			Line::from("  Ctrl+P   Go to File"),
			Line::from("  Ctrl+Shift+P   Show All Commands"),
			Line::from("  Ctrl+N   New File"),
		])
		.style(background);
		frame.render_widget(hint, area);
		return;
	};

	let gutter = gutter_width(editor);
	let text_width = area.width.saturating_sub(gutter) as usize;
	editor.view.resize(area.height as usize, text_width);
	editor.reveal_caret();

	let first_line = editor.view.first_line;
	let first_column = editor.view.first_column;
	let last_line = (first_line + area.height as usize).min(editor.buffer.line_count());
	let caret = editor.caret();

	let mut lines = Vec::with_capacity(area.height as usize);
	for line in first_line..last_line {
		let mut spans = Vec::new();
		spans.push(Span::styled(
			format!("{:>width$} ", line + 1, width = gutter as usize - 1),
			Style::default().fg(to_color(if line == caret.line {
				theme.line_number_active
			} else {
				theme.line_number
			})),
		));
		spans.extend(editor_line_spans(editor, theme, line, first_column, text_width));
		lines.push(Line::from(spans));
	}
	// Fill the rest of the pane so the background is uniform.
	while lines.len() < area.height as usize {
		lines.push(Line::from(""));
	}

	frame.render_widget(Paragraph::new(lines).style(background), area);

	if focused && !workbench.quick_pick.open {
		if let Some(editor) = workbench.active_editor() {
			let chars = editor.buffer.line_chars(caret.line);
			let visual = visual_column(&chars, caret.column, editor.options.tab_size());
			if caret.line >= first_line && visual >= first_column {
				let x = area.x + gutter + (visual - first_column) as u16;
				let y = area.y + (caret.line - first_line) as u16;
				if x < area.x + area.width && y < area.y + area.height {
					frame.set_cursor_position((x, y));
				}
			}
		}
	}
}

fn gutter_width(editor: &Editor) -> u16 {
	let digits = editor.buffer.line_count().to_string().len() as u16;
	digits + 2
}

/// Builds the styled spans for one document line, expanding tabs and applying
/// selection, find and token colours.
fn editor_line_spans(
	editor: &mut Editor,
	theme: &Theme,
	line: usize,
	first_column: usize,
	width: usize,
) -> Vec<Span<'static>> {
	let chars = editor.buffer.line_chars(line);
	let tab_size = editor.options.tab_size();
	let tokens = editor.tokens.tokens(&editor.buffer, line);

	let selections: Vec<(usize, usize)> = editor
		.selections()
		.iter()
		.filter_map(|selection| range_on_line(selection.range(), line, chars.len()))
		.filter(|(start, end)| end > start)
		.collect();
	let extra_carets: Vec<usize> = editor
		.selections()
		.iter()
		.filter(|selection| selection.active.line == line)
		.map(|selection| selection.active.column)
		.collect();
	let matches: Vec<(usize, usize)> = if editor.find.is_active() {
		let found = editor.find.matches(&editor.buffer).to_vec();
		found
			.iter()
			.filter_map(|range| range_on_line(*range, line, chars.len()))
			.collect()
	} else {
		Vec::new()
	};
	let caret_line = editor.caret().line;
	let highlight_current = caret_line == line && selections.is_empty();

	// One entry per visual column.
	let mut cells: Vec<(char, Style)> = Vec::with_capacity(chars.len() + 8);
	for (column, ch) in chars.iter().enumerate() {
		let kind = tokens
			.iter()
			.find(|token| token.contains(column))
			.map(|token| token.kind)
			.unwrap_or(code_rs_syntax::TokenKind::Plain);
		let mut style = Style::default().fg(to_color(theme.token_color(kind)));
		if highlight_current {
			style = style.bg(to_color(theme.current_line));
		}
		if matches
			.iter()
			.any(|(start, end)| column >= *start && column < *end)
		{
			style = style.bg(to_color(theme.find_match));
		}
		if selections
			.iter()
			.any(|(start, end)| column >= *start && column < *end)
		{
			style = style.bg(to_color(theme.selection));
		}
		if extra_carets.contains(&column) {
			style = style.add_modifier(Modifier::REVERSED);
		}

		if *ch == '\t' {
			let stop = tab_size - (cells.len() % tab_size);
			for _ in 0..stop {
				cells.push((' ', style));
			}
		} else {
			cells.push((*ch, style));
		}
	}
	// Selections that reach past the end of the line show as a trailing block.
	if selections
		.iter()
		.any(|(_, end)| *end > chars.len().saturating_sub(1) && *end >= chars.len())
		&& editor
			.selections()
			.iter()
			.any(|selection| selection.range().end.line > line && selection.range().start.line <= line)
	{
		cells.push((' ', Style::default().bg(to_color(theme.selection))));
	}

	let window: Vec<(char, Style)> = cells.into_iter().skip(first_column).take(width).collect();

	// Group runs of identical styling into as few spans as possible.
	let mut spans = Vec::new();
	let mut current = String::new();
	let mut current_style: Option<Style> = None;
	for (ch, style) in window {
		match current_style {
			Some(existing) if existing == style => current.push(ch),
			Some(existing) => {
				spans.push(Span::styled(std::mem::take(&mut current), existing));
				current.push(ch);
				current_style = Some(style);
			}
			None => {
				current.push(ch);
				current_style = Some(style);
			}
		}
	}
	if let Some(style) = current_style {
		spans.push(Span::styled(current, style));
	}
	spans
}

/// The part of `range` that falls on `line`, in columns.
fn range_on_line(range: code_rs_text::Range, line: usize, line_len: usize) -> Option<(usize, usize)> {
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
	Some((start, end.min(line_len)))
}

fn render_find(frame: &mut Frame, area: Rect, workbench: &mut Workbench, theme: &Theme) {
	let accent = Style::default().fg(to_color(theme.accent));
	let base = Style::default()
		.bg(to_color(theme.widget_background))
		.fg(to_color(theme.editor_foreground));

	let (query, replace, count, current) = match workbench.active_editor_mut() {
		Some(editor) => {
			let total = editor.find.count(&editor.buffer);
			let current = editor.find.current_index().map(|index| index + 1).unwrap_or(0);
			(
				editor.find.options.query.clone(),
				editor.find.options.replace.clone(),
				total,
				current,
			)
		}
		None => (String::new(), String::new(), 0, 0),
	};

	let mut lines = vec![Line::from(vec![
		Span::styled(" Find ", accent),
		Span::raw(query),
		Span::styled(format!("   {current}/{count}"), accent),
	])];
	if workbench.replace_visible {
		lines.push(Line::from(vec![
			Span::styled(" Repl ", accent),
			Span::raw(replace),
		]));
	}
	frame.render_widget(Paragraph::new(lines).style(base), area);
}

fn render_status(frame: &mut Frame, area: Rect, workbench: &Workbench, theme: &Theme) {
	let status = workbench.status();
	let style = Style::default()
		.bg(to_color(theme.status_bar_background))
		.fg(to_color(theme.status_bar_foreground));

	let mut left = format!(" {}", status.file);
	if status.dirty {
		left.push_str(" ●");
	}
	if let Some(message) = &status.message {
		left.push_str(&format!("   {message}"));
	}
	let right = [
		status.position.as_str(),
		status.selection.as_str(),
		status.indent.as_str(),
		status.eol.as_str(),
		status.encoding.as_str(),
		status.language.as_str(),
	]
	.iter()
	.filter(|part| !part.is_empty())
	.cloned()
	.collect::<Vec<_>>()
	.join("  ");

	let width = area.width as usize;
	let padding = width
		.saturating_sub(left.chars().count())
		.saturating_sub(right.chars().count() + 1);
	let text = format!("{left}{}{right} ", " ".repeat(padding));
	frame.render_widget(Paragraph::new(text).style(style), area);
}

fn render_quick_pick(frame: &mut Frame, area: Rect, workbench: &Workbench, theme: &Theme) {
	let pick = &workbench.quick_pick;
	let width = area.width.saturating_sub(8).clamp(20, 90);
	// Query row + results (or the "nothing matched" line) + the border rows.
	let listed = pick
		.len()
		.min(pick.max_visible)
		.max(usize::from(!pick.query.is_empty()));
	let rows = (listed + 3) as u16;
	let height = rows.min(area.height.saturating_sub(2)).max(3);
	let overlay = Rect {
		x: area.x + (area.width.saturating_sub(width)) / 2,
		y: area.y + 1,
		width,
		height,
	};

	let base = Style::default()
		.bg(to_color(theme.widget_background))
		.fg(to_color(theme.editor_foreground));
	let mut lines = vec![Line::from(vec![
		Span::styled(
			format!("{} ", pick.prompt),
			Style::default().fg(to_color(theme.accent)),
		),
		Span::styled(pick.query.clone(), Style::default().add_modifier(Modifier::BOLD)),
		Span::styled("▌", Style::default().fg(to_color(theme.cursor))),
	])];

	for (item, _, selected) in pick.visible() {
		let style = if selected {
			Style::default()
				.bg(to_color(theme.selection))
				.add_modifier(Modifier::BOLD)
		} else {
			Style::default()
		};
		let mut spans = vec![Span::styled(format!(" {}", item.label), style)];
		if !item.detail.is_empty() {
			spans.push(Span::styled(
				format!("  {}", item.detail),
				Style::default().fg(to_color(theme.line_number)),
			));
		}
		lines.push(Line::from(spans));
	}
	if pick.is_empty() && !pick.query.is_empty() {
		lines.push(Line::from(Span::styled(
			" No matching results",
			Style::default().fg(to_color(theme.line_number)),
		)));
	}

	frame.render_widget(Clear, overlay);
	frame.render_widget(
		Paragraph::new(lines)
			.block(
				Block::default()
					.borders(Borders::ALL)
					.border_style(Style::default().fg(to_color(theme.accent))),
			)
			.style(base),
		overlay,
	);
}

/// Renders into an off-screen buffer — used by the tests and by `--screenshot`.
pub fn render_to_buffer(workbench: &mut Workbench, width: u16, height: u16) -> ratatui::buffer::Buffer {
	let backend = ratatui::backend::TestBackend::new(width, height);
	let mut terminal = ratatui::Terminal::new(backend).expect("in-memory terminal");
	terminal
		.draw(|frame| render(frame, workbench))
		.expect("render into memory");
	terminal.backend().buffer().clone()
}

/// The rendered buffer as one string per row, for assertions and screenshots.
pub fn buffer_lines(buffer: &ratatui::buffer::Buffer) -> Vec<String> {
	let area = buffer.area();
	(0..area.height)
		.map(|y| {
			(0..area.width)
				.map(|x| buffer[(x, y)].symbol())
				.collect::<String>()
				.trim_end()
				.to_owned()
		})
		.collect()
}

/// Where a caret at `position` lands, for pointer hit-testing in reverse.
pub fn document_position(editor: &Editor, area: Rect, x: u16, y: u16) -> Position {
	let gutter = gutter_width(editor);
	let line = editor.view.first_line + y.saturating_sub(area.y) as usize;
	let visual = editor.view.first_column + x.saturating_sub(area.x + gutter) as usize;
	let line = line.min(editor.buffer.last_line());
	let chars = editor.buffer.line_chars(line);
	let column = code_rs_text::indent::column_from_visual(&chars, visual, editor.options.tab_size());
	Position::new(line, column)
}
