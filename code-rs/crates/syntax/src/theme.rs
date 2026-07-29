//! Colour themes.
//!
//! The two built-ins approximate VS Code's Dark+ and Light+ so a screenshot of
//! the Rust build is recognisably the same editor.

use crate::token::TokenKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color {
	pub r: u8,
	pub g: u8,
	pub b: u8,
}

impl Color {
	pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
		Self { r, g, b }
	}

	/// Parses `#rrggbb` / `#rgb`, returning `None` for anything else.
	pub fn parse_hex(text: &str) -> Option<Self> {
		let hex = text.strip_prefix('#')?;
		match hex.len() {
			3 => {
				let digit = |i: usize| u8::from_str_radix(&hex[i..i + 1], 16).ok();
				let (r, g, b) = (digit(0)?, digit(1)?, digit(2)?);
				Some(Color::rgb(r * 17, g * 17, b * 17))
			}
			6 => {
				let pair = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
				Some(Color::rgb(pair(0)?, pair(2)?, pair(4)?))
			}
			_ => None,
		}
	}

	pub fn to_hex(self) -> String {
		format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
	}

	/// Perceived brightness, used to pick readable foregrounds.
	pub fn luminance(self) -> f32 {
		(0.299 * self.r as f32 + 0.587 * self.g as f32 + 0.114 * self.b as f32) / 255.0
	}

	pub fn blend(self, other: Color, t: f32) -> Color {
		let t = t.clamp(0.0, 1.0);
		let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
		Color::rgb(mix(self.r, other.r), mix(self.g, other.g), mix(self.b, other.b))
	}
}

/// Workbench colours plus the token palette.
#[derive(Clone, Debug)]
pub struct Theme {
	pub name: &'static str,
	pub is_dark: bool,
	pub editor_background: Color,
	pub editor_foreground: Color,
	pub selection: Color,
	pub inactive_selection: Color,
	pub cursor: Color,
	pub current_line: Color,
	pub line_number: Color,
	pub line_number_active: Color,
	pub side_bar_background: Color,
	pub side_bar_foreground: Color,
	pub tab_active_background: Color,
	pub tab_inactive_background: Color,
	pub tab_active_foreground: Color,
	pub tab_inactive_foreground: Color,
	pub status_bar_background: Color,
	pub status_bar_foreground: Color,
	pub border: Color,
	pub accent: Color,
	pub find_match: Color,
	pub find_match_current: Color,
	pub bracket_match: Color,
	pub error: Color,
	pub warning: Color,
	pub widget_background: Color,
	token_colors: [Color; TokenKind::ALL.len()],
}

impl Theme {
	pub fn token_color(&self, kind: TokenKind) -> Color {
		self.token_colors[kind.index()]
	}

	pub fn dark_plus() -> Self {
		let mut token_colors = [Color::rgb(0xd4, 0xd4, 0xd4); TokenKind::ALL.len()];
		let mut set = |kind: TokenKind, color: Color| token_colors[kind.index()] = color;
		set(TokenKind::Plain, Color::rgb(0xd4, 0xd4, 0xd4));
		set(TokenKind::Keyword, Color::rgb(0x56, 0x9c, 0xd6));
		set(TokenKind::ControlKeyword, Color::rgb(0xc5, 0x86, 0xc0));
		set(TokenKind::Type, Color::rgb(0x4e, 0xc9, 0xb0));
		set(TokenKind::Function, Color::rgb(0xdc, 0xdc, 0xaa));
		set(TokenKind::Variable, Color::rgb(0x9c, 0xdc, 0xfe));
		set(TokenKind::Property, Color::rgb(0x9c, 0xdc, 0xfe));
		set(TokenKind::Constant, Color::rgb(0x56, 0x9c, 0xd6));
		set(TokenKind::Number, Color::rgb(0xb5, 0xce, 0xa8));
		set(TokenKind::StringLit, Color::rgb(0xce, 0x91, 0x78));
		set(TokenKind::Escape, Color::rgb(0xd7, 0xba, 0x7d));
		set(TokenKind::Comment, Color::rgb(0x6a, 0x99, 0x55));
		set(TokenKind::DocComment, Color::rgb(0x6a, 0x99, 0x55));
		set(TokenKind::Operator, Color::rgb(0xd4, 0xd4, 0xd4));
		set(TokenKind::Punctuation, Color::rgb(0xd4, 0xd4, 0xd4));
		set(TokenKind::Tag, Color::rgb(0x56, 0x9c, 0xd6));
		set(TokenKind::Attribute, Color::rgb(0x9c, 0xdc, 0xfe));
		set(TokenKind::Heading, Color::rgb(0x56, 0x9c, 0xd6));
		set(TokenKind::Emphasis, Color::rgb(0xce, 0x91, 0x78));
		set(TokenKind::Link, Color::rgb(0x4e, 0xc9, 0xb0));
		set(TokenKind::Invalid, Color::rgb(0xf4, 0x47, 0x47));

		Theme {
			name: "Dark+",
			is_dark: true,
			editor_background: Color::rgb(0x1e, 0x1e, 0x1e),
			editor_foreground: Color::rgb(0xd4, 0xd4, 0xd4),
			selection: Color::rgb(0x26, 0x4f, 0x78),
			inactive_selection: Color::rgb(0x3a, 0x3d, 0x41),
			cursor: Color::rgb(0xae, 0xaf, 0xad),
			current_line: Color::rgb(0x28, 0x28, 0x28),
			line_number: Color::rgb(0x85, 0x85, 0x85),
			line_number_active: Color::rgb(0xc6, 0xc6, 0xc6),
			side_bar_background: Color::rgb(0x25, 0x25, 0x26),
			side_bar_foreground: Color::rgb(0xcc, 0xcc, 0xcc),
			tab_active_background: Color::rgb(0x1e, 0x1e, 0x1e),
			tab_inactive_background: Color::rgb(0x2d, 0x2d, 0x2d),
			tab_active_foreground: Color::rgb(0xff, 0xff, 0xff),
			tab_inactive_foreground: Color::rgb(0x96, 0x96, 0x96),
			status_bar_background: Color::rgb(0x00, 0x7a, 0xcc),
			status_bar_foreground: Color::rgb(0xff, 0xff, 0xff),
			border: Color::rgb(0x3c, 0x3c, 0x3c),
			accent: Color::rgb(0x00, 0x7a, 0xcc),
			find_match: Color::rgb(0x51, 0x3f, 0x1b),
			find_match_current: Color::rgb(0x9e, 0x6a, 0x03),
			bracket_match: Color::rgb(0x88, 0x88, 0x88),
			error: Color::rgb(0xf4, 0x47, 0x47),
			warning: Color::rgb(0xcc, 0xa7, 0x00),
			widget_background: Color::rgb(0x25, 0x25, 0x26),
			token_colors,
		}
	}

	pub fn light_plus() -> Self {
		let mut token_colors = [Color::rgb(0x00, 0x00, 0x00); TokenKind::ALL.len()];
		let mut set = |kind: TokenKind, color: Color| token_colors[kind.index()] = color;
		set(TokenKind::Plain, Color::rgb(0x00, 0x00, 0x00));
		set(TokenKind::Keyword, Color::rgb(0x00, 0x00, 0xff));
		set(TokenKind::ControlKeyword, Color::rgb(0xaf, 0x00, 0xdb));
		set(TokenKind::Type, Color::rgb(0x26, 0x7f, 0x99));
		set(TokenKind::Function, Color::rgb(0x79, 0x5e, 0x26));
		set(TokenKind::Variable, Color::rgb(0x00, 0x10, 0x80));
		set(TokenKind::Property, Color::rgb(0x00, 0x10, 0x80));
		set(TokenKind::Constant, Color::rgb(0x00, 0x00, 0xff));
		set(TokenKind::Number, Color::rgb(0x09, 0x86, 0x58));
		set(TokenKind::StringLit, Color::rgb(0xa3, 0x15, 0x15));
		set(TokenKind::Escape, Color::rgb(0xee, 0x00, 0x00));
		set(TokenKind::Comment, Color::rgb(0x00, 0x80, 0x00));
		set(TokenKind::DocComment, Color::rgb(0x00, 0x80, 0x00));
		set(TokenKind::Operator, Color::rgb(0x00, 0x00, 0x00));
		set(TokenKind::Punctuation, Color::rgb(0x00, 0x00, 0x00));
		set(TokenKind::Tag, Color::rgb(0x80, 0x00, 0x00));
		set(TokenKind::Attribute, Color::rgb(0xe5, 0x00, 0x00));
		set(TokenKind::Heading, Color::rgb(0x00, 0x00, 0xff));
		set(TokenKind::Emphasis, Color::rgb(0xa3, 0x15, 0x15));
		set(TokenKind::Link, Color::rgb(0x26, 0x7f, 0x99));
		set(TokenKind::Invalid, Color::rgb(0xcd, 0x31, 0x31));

		Theme {
			name: "Light+",
			is_dark: false,
			editor_background: Color::rgb(0xff, 0xff, 0xff),
			editor_foreground: Color::rgb(0x00, 0x00, 0x00),
			selection: Color::rgb(0xad, 0xd6, 0xff),
			inactive_selection: Color::rgb(0xe5, 0xeb, 0xf1),
			cursor: Color::rgb(0x00, 0x00, 0x00),
			current_line: Color::rgb(0xf3, 0xf3, 0xf3),
			line_number: Color::rgb(0x23, 0x78, 0x93),
			line_number_active: Color::rgb(0x08, 0x08, 0x08),
			side_bar_background: Color::rgb(0xf3, 0xf3, 0xf3),
			side_bar_foreground: Color::rgb(0x61, 0x61, 0x61),
			tab_active_background: Color::rgb(0xff, 0xff, 0xff),
			tab_inactive_background: Color::rgb(0xec, 0xec, 0xec),
			tab_active_foreground: Color::rgb(0x33, 0x33, 0x33),
			tab_inactive_foreground: Color::rgb(0x70, 0x70, 0x70),
			status_bar_background: Color::rgb(0x00, 0x7a, 0xcc),
			status_bar_foreground: Color::rgb(0xff, 0xff, 0xff),
			border: Color::rgb(0xe7, 0xe7, 0xe7),
			accent: Color::rgb(0x00, 0x5f, 0xb8),
			find_match: Color::rgb(0xa8, 0xac, 0x94),
			find_match_current: Color::rgb(0xa8, 0xac, 0x94),
			bracket_match: Color::rgb(0xb9, 0xb9, 0xb9),
			error: Color::rgb(0xe5, 0x14, 0x00),
			warning: Color::rgb(0xbf, 0x89, 0x03),
			widget_background: Color::rgb(0xef, 0xef, 0xef),
			token_colors,
		}
	}

	/// Looks a theme up by the identifiers accepted in settings.
	pub fn by_name(name: &str) -> Option<Theme> {
		match name.to_ascii_lowercase().replace(['_', ' '], "-").as_str() {
			"dark" | "dark+" | "dark-plus" | "default-dark+" => Some(Theme::dark_plus()),
			"light" | "light+" | "light-plus" | "default-light+" => Some(Theme::light_plus()),
			_ => None,
		}
	}

	pub fn available() -> [&'static str; 2] {
		["Dark+", "Light+"]
	}
}

impl Default for Theme {
	fn default() -> Self {
		Theme::dark_plus()
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn hex_round_trip() {
		let color = Color::parse_hex("#1e1e1e").unwrap();
		assert_eq!(color, Color::rgb(0x1e, 0x1e, 0x1e));
		assert_eq!(color.to_hex(), "#1e1e1e");
	}

	#[test]
	fn short_hex_expands() {
		assert_eq!(Color::parse_hex("#fff").unwrap(), Color::rgb(255, 255, 255));
		assert_eq!(Color::parse_hex("#08f").unwrap(), Color::rgb(0, 0x88, 0xff));
	}

	#[test]
	fn invalid_hex_is_rejected() {
		assert!(Color::parse_hex("1e1e1e").is_none());
		assert!(Color::parse_hex("#12345").is_none());
		assert!(Color::parse_hex("#gggggg").is_none());
	}

	#[test]
	fn luminance_separates_light_from_dark() {
		assert!(Theme::dark_plus().editor_background.luminance() < 0.3);
		assert!(Theme::light_plus().editor_background.luminance() > 0.9);
	}

	#[test]
	fn blending_interpolates() {
		let black = Color::rgb(0, 0, 0);
		let white = Color::rgb(255, 255, 255);
		assert_eq!(black.blend(white, 0.0), black);
		assert_eq!(black.blend(white, 1.0), white);
		assert_eq!(black.blend(white, 0.5), Color::rgb(128, 128, 128));
	}

	#[test]
	fn every_token_kind_has_a_color_in_both_themes() {
		for theme in [Theme::dark_plus(), Theme::light_plus()] {
			for kind in TokenKind::ALL {
				let color = theme.token_color(kind);
				// Contrast against the background must be visible.
				let delta = (color.luminance() - theme.editor_background.luminance()).abs();
				assert!(delta > 0.08, "{:?} in {} is not readable", kind, theme.name);
			}
		}
	}

	#[test]
	fn themes_resolve_by_setting_name() {
		assert_eq!(Theme::by_name("Default Dark+").unwrap().name, "Dark+");
		assert_eq!(Theme::by_name("light").unwrap().name, "Light+");
		assert!(Theme::by_name("Monokai").is_none());
	}
}
