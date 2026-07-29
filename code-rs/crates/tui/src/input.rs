//! Translating terminal events into workbench key strokes.

use code_rs_config::keybinding::{Key, KeyStroke, Modifiers};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

/// Converts a crossterm key event, or `None` for events the workbench has no
/// use for (key releases, media keys, bare modifier presses).
pub fn to_stroke(event: KeyEvent) -> Option<KeyStroke> {
	// Windows terminals report press *and* release; only presses are input.
	if event.kind == KeyEventKind::Release {
		return None;
	}

	let mut modifiers = Modifiers {
		ctrl: event.modifiers.contains(KeyModifiers::CONTROL),
		shift: event.modifiers.contains(KeyModifiers::SHIFT),
		alt: event.modifiers.contains(KeyModifiers::ALT),
		meta: event.modifiers.contains(KeyModifiers::SUPER),
	};

	let key = match event.code {
		// With a command modifier held the character is part of a binding, so
		// case does not matter; without one it is literal text.
		KeyCode::Char(ch) if modifiers.ctrl || modifiers.meta => Key::Char(ch.to_ascii_lowercase()),
		KeyCode::Char(ch) => Key::Char(ch),
		KeyCode::Enter => Key::Enter,
		KeyCode::Esc => Key::Escape,
		KeyCode::Backspace => Key::Backspace,
		KeyCode::Delete => Key::Delete,
		KeyCode::Tab => Key::Tab,
		KeyCode::BackTab => {
			// Terminals report Shift+Tab as its own key.
			modifiers.shift = true;
			Key::Tab
		}
		KeyCode::Up => Key::Up,
		KeyCode::Down => Key::Down,
		KeyCode::Left => Key::Left,
		KeyCode::Right => Key::Right,
		KeyCode::Home => Key::Home,
		KeyCode::End => Key::End,
		KeyCode::PageUp => Key::PageUp,
		KeyCode::PageDown => Key::PageDown,
		KeyCode::Insert => Key::Insert,
		KeyCode::F(number) => Key::Function(number),
		_ => return None,
	};

	Some(KeyStroke::new(key, modifiers))
}

#[cfg(test)]
mod tests {
	use super::*;

	fn event(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
		KeyEvent::new(code, modifiers)
	}

	#[test]
	fn plain_characters_keep_their_case() {
		let stroke = to_stroke(event(KeyCode::Char('A'), KeyModifiers::SHIFT)).unwrap();
		assert_eq!(stroke.key, Key::Char('A'));
		assert!(stroke.modifiers.shift);
	}

	#[test]
	fn command_characters_are_lowercased_so_bindings_match() {
		let stroke = to_stroke(event(
			KeyCode::Char('P'),
			KeyModifiers::CONTROL | KeyModifiers::SHIFT,
		))
		.unwrap();
		assert_eq!(stroke.key, Key::Char('p'));
		assert!(stroke.modifiers.ctrl && stroke.modifiers.shift);
	}

	#[test]
	fn named_keys_map_across() {
		let cases = [
			(KeyCode::Enter, Key::Enter),
			(KeyCode::Esc, Key::Escape),
			(KeyCode::Backspace, Key::Backspace),
			(KeyCode::Delete, Key::Delete),
			(KeyCode::Tab, Key::Tab),
			(KeyCode::Up, Key::Up),
			(KeyCode::Down, Key::Down),
			(KeyCode::Left, Key::Left),
			(KeyCode::Right, Key::Right),
			(KeyCode::Home, Key::Home),
			(KeyCode::End, Key::End),
			(KeyCode::PageUp, Key::PageUp),
			(KeyCode::PageDown, Key::PageDown),
			(KeyCode::Insert, Key::Insert),
			(KeyCode::F(5), Key::Function(5)),
		];
		for (code, expected) in cases {
			let stroke = to_stroke(event(code, KeyModifiers::NONE)).unwrap();
			assert_eq!(stroke.key, expected, "{code:?} mapped wrong");
		}
	}

	#[test]
	fn back_tab_becomes_shift_tab() {
		let stroke = to_stroke(event(KeyCode::BackTab, KeyModifiers::NONE)).unwrap();
		assert_eq!(stroke.key, Key::Tab);
		assert!(stroke.modifiers.shift);
	}

	#[test]
	fn key_releases_are_ignored() {
		let mut release = KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE);
		release.kind = KeyEventKind::Release;
		assert!(to_stroke(release).is_none());
	}

	#[test]
	fn unsupported_keys_are_dropped() {
		assert!(to_stroke(event(KeyCode::CapsLock, KeyModifiers::NONE)).is_none());
		assert!(to_stroke(event(KeyCode::Menu, KeyModifiers::NONE)).is_none());
	}

	#[test]
	fn every_modifier_is_carried_over() {
		let stroke = to_stroke(event(
			KeyCode::Left,
			KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SHIFT | KeyModifiers::SUPER,
		))
		.unwrap();
		assert!(stroke.modifiers.ctrl);
		assert!(stroke.modifiers.alt);
		assert!(stroke.modifiers.shift);
		assert!(stroke.modifiers.meta);
	}
}
