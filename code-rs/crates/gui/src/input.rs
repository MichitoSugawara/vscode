//! Translating egui input into workbench key strokes.

use code_rs_config::keybinding::{Key, KeyStroke, Modifiers};

/// Converts egui modifiers. `command` is already normalised by egui to Cmd on
/// macOS and Ctrl elsewhere, which is exactly what `mod+` bindings expect.
pub fn to_modifiers(modifiers: egui::Modifiers) -> Modifiers {
	Modifiers {
		ctrl: modifiers.ctrl,
		shift: modifiers.shift,
		alt: modifiers.alt,
		meta: modifiers.mac_cmd,
	}
}

/// Whether a key press also arrives as a text event, in which case it must not
/// be handled twice.
pub fn produces_text(key: egui::Key) -> bool {
	use egui::Key::*;
	matches!(
		key,
		A | B
			| C | D | E
			| F | G | H
			| I | J | K
			| L | M | N
			| O | P | Q
			| R | S | T
			| U | V | W
			| X | Y | Z
			| Num0 | Num1
			| Num2 | Num3
			| Num4 | Num5
			| Num6 | Num7
			| Num8 | Num9
			| Minus | Equals
			| Semicolon
			| Quote | Comma
			| Period | Slash
			| Backslash
			| OpenBracket
			| CloseBracket
			| Backtick
			| Space
	)
}

/// Maps an egui key onto the workbench key vocabulary.
pub fn to_key(key: egui::Key) -> Option<Key> {
	use egui::Key as E;
	let mapped = match key {
		E::ArrowLeft => Key::Left,
		E::ArrowRight => Key::Right,
		E::ArrowUp => Key::Up,
		E::ArrowDown => Key::Down,
		E::Enter => Key::Enter,
		E::Escape => Key::Escape,
		E::Backspace => Key::Backspace,
		E::Delete => Key::Delete,
		E::Tab => Key::Tab,
		E::Home => Key::Home,
		E::End => Key::End,
		E::PageUp => Key::PageUp,
		E::PageDown => Key::PageDown,
		E::Insert => Key::Insert,
		E::Space => Key::Char(' '),
		E::Minus => Key::Char('-'),
		E::Equals => Key::Char('='),
		E::Comma => Key::Char(','),
		E::Period => Key::Char('.'),
		E::Semicolon => Key::Char(';'),
		E::Quote => Key::Char('\''),
		E::Slash => Key::Char('/'),
		E::Backslash => Key::Char('\\'),
		E::OpenBracket => Key::Char('['),
		E::CloseBracket => Key::Char(']'),
		E::Backtick => Key::Char('`'),
		E::F1 => Key::Function(1),
		E::F2 => Key::Function(2),
		E::F3 => Key::Function(3),
		E::F4 => Key::Function(4),
		E::F5 => Key::Function(5),
		E::F6 => Key::Function(6),
		E::F7 => Key::Function(7),
		E::F8 => Key::Function(8),
		E::F9 => Key::Function(9),
		E::F10 => Key::Function(10),
		E::F11 => Key::Function(11),
		E::F12 => Key::Function(12),
		other => {
			let name = other.name();
			let mut chars = name.chars();
			let first = chars.next()?;
			if chars.next().is_some() {
				return None;
			}
			Key::Char(first.to_ascii_lowercase())
		}
	};
	Some(mapped)
}

/// Builds a stroke for a key press, or `None` when the press should be left to
/// the text event that follows it.
pub fn to_stroke(key: egui::Key, modifiers: egui::Modifiers) -> Option<KeyStroke> {
	let is_command = modifiers.ctrl || modifiers.command || modifiers.mac_cmd;
	if produces_text(key) && !is_command {
		return None;
	}
	let mut mapped = to_modifiers(modifiers);
	// egui reports `command` on macOS without setting `mac_cmd` for synthetic
	// events; make sure a command chord always has a modifier set.
	if modifiers.command && !mapped.ctrl && !mapped.meta {
		if cfg!(target_os = "macos") {
			mapped.meta = true;
		} else {
			mapped.ctrl = true;
		}
	}
	to_key(key).map(|key| KeyStroke::new(key, mapped))
}

#[cfg(test)]
mod tests {
	use super::*;

	fn command() -> egui::Modifiers {
		egui::Modifiers {
			command: true,
			ctrl: !cfg!(target_os = "macos"),
			mac_cmd: cfg!(target_os = "macos"),
			..Default::default()
		}
	}

	#[test]
	fn plain_letters_are_left_to_the_text_event() {
		assert!(to_stroke(egui::Key::A, egui::Modifiers::default()).is_none());
		assert!(to_stroke(egui::Key::Space, egui::Modifiers::default()).is_none());
	}

	#[test]
	fn letters_with_a_command_modifier_become_bindings() {
		let stroke = to_stroke(egui::Key::S, command()).unwrap();
		assert_eq!(stroke.key, Key::Char('s'));
		assert_eq!(stroke.modifiers, Modifiers::primary());
	}

	#[test]
	fn navigation_keys_always_produce_a_stroke() {
		for (key, expected) in [
			(egui::Key::ArrowLeft, Key::Left),
			(egui::Key::ArrowRight, Key::Right),
			(egui::Key::ArrowUp, Key::Up),
			(egui::Key::ArrowDown, Key::Down),
			(egui::Key::Enter, Key::Enter),
			(egui::Key::Escape, Key::Escape),
			(egui::Key::Backspace, Key::Backspace),
			(egui::Key::Delete, Key::Delete),
			(egui::Key::Tab, Key::Tab),
			(egui::Key::Home, Key::Home),
			(egui::Key::End, Key::End),
			(egui::Key::PageUp, Key::PageUp),
			(egui::Key::PageDown, Key::PageDown),
		] {
			let stroke = to_stroke(key, egui::Modifiers::default()).unwrap();
			assert_eq!(stroke.key, expected, "{key:?} mapped wrong");
		}
	}

	#[test]
	fn function_keys_map_through() {
		let stroke = to_stroke(egui::Key::F3, egui::Modifiers::default()).unwrap();
		assert_eq!(stroke.key, Key::Function(3));
	}

	#[test]
	fn punctuation_bindings_work() {
		let stroke = to_stroke(egui::Key::Slash, command()).unwrap();
		assert_eq!(stroke.key, Key::Char('/'));
		let stroke = to_stroke(egui::Key::OpenBracket, command()).unwrap();
		assert_eq!(stroke.key, Key::Char('['));
	}

	#[test]
	fn shift_and_alt_are_carried_over() {
		let modifiers = egui::Modifiers {
			shift: true,
			alt: true,
			..Default::default()
		};
		let stroke = to_stroke(egui::Key::ArrowUp, modifiers).unwrap();
		assert!(stroke.modifiers.shift);
		assert!(stroke.modifiers.alt);
	}

	#[test]
	fn the_command_modifier_alone_still_resolves_to_a_platform_modifier() {
		let modifiers = egui::Modifiers {
			command: true,
			..Default::default()
		};
		let stroke = to_stroke(egui::Key::P, modifiers).unwrap();
		assert_eq!(stroke.modifiers, Modifiers::primary());
	}
}
