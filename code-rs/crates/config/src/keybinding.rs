//! Key bindings, including chords.
//!
//! Bindings are written the way VS Code writes them (`ctrl+shift+p`), with one
//! addition: `mod` resolves to Command on macOS and Control everywhere else, so
//! a single default table serves all platforms.

use std::fmt;

use serde_json::Value;

use crate::jsonc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
	pub ctrl: bool,
	pub shift: bool,
	pub alt: bool,
	/// Command on macOS, Windows key elsewhere.
	pub meta: bool,
}

impl Modifiers {
	pub const NONE: Modifiers = Modifiers {
		ctrl: false,
		shift: false,
		alt: false,
		meta: false,
	};

	pub fn is_none(self) -> bool {
		self == Modifiers::NONE
	}

	/// The platform's primary chord modifier.
	pub fn primary() -> Modifiers {
		if cfg!(target_os = "macos") {
			Modifiers {
				meta: true,
				..Modifiers::NONE
			}
		} else {
			Modifiers {
				ctrl: true,
				..Modifiers::NONE
			}
		}
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
	Char(char),
	Enter,
	Escape,
	Backspace,
	Delete,
	Tab,
	Up,
	Down,
	Left,
	Right,
	Home,
	End,
	PageUp,
	PageDown,
	Insert,
	Function(u8),
}

impl Key {
	pub fn parse(text: &str) -> Option<Key> {
		let lower = text.to_ascii_lowercase();
		let key = match lower.as_str() {
			"enter" | "return" => Key::Enter,
			"escape" | "esc" => Key::Escape,
			"backspace" => Key::Backspace,
			"delete" | "del" => Key::Delete,
			"tab" => Key::Tab,
			"space" => Key::Char(' '),
			"up" | "uparrow" => Key::Up,
			"down" | "downarrow" => Key::Down,
			"left" | "leftarrow" => Key::Left,
			"right" | "rightarrow" => Key::Right,
			"home" => Key::Home,
			"end" => Key::End,
			"pageup" | "pgup" => Key::PageUp,
			"pagedown" | "pgdn" => Key::PageDown,
			"insert" | "ins" => Key::Insert,
			other => {
				if let Some(number) = other.strip_prefix('f') {
					if let Ok(index) = number.parse::<u8>() {
						if (1..=24).contains(&index) {
							return Some(Key::Function(index));
						}
					}
				}
				let mut chars = other.chars();
				let first = chars.next()?;
				if chars.next().is_some() {
					return None;
				}
				Key::Char(first)
			}
		};
		Some(key)
	}
}

impl fmt::Display for Key {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self {
			Key::Char(' ') => write!(f, "Space"),
			Key::Char(c) => write!(f, "{}", c.to_uppercase()),
			Key::Enter => write!(f, "Enter"),
			Key::Escape => write!(f, "Esc"),
			Key::Backspace => write!(f, "Backspace"),
			Key::Delete => write!(f, "Delete"),
			Key::Tab => write!(f, "Tab"),
			Key::Up => write!(f, "Up"),
			Key::Down => write!(f, "Down"),
			Key::Left => write!(f, "Left"),
			Key::Right => write!(f, "Right"),
			Key::Home => write!(f, "Home"),
			Key::End => write!(f, "End"),
			Key::PageUp => write!(f, "PageUp"),
			Key::PageDown => write!(f, "PageDown"),
			Key::Insert => write!(f, "Insert"),
			Key::Function(n) => write!(f, "F{n}"),
		}
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeyStroke {
	pub key: Key,
	pub modifiers: Modifiers,
}

impl KeyStroke {
	pub fn new(key: Key, modifiers: Modifiers) -> Self {
		Self { key, modifiers }
	}

	pub fn plain(key: Key) -> Self {
		Self {
			key,
			modifiers: Modifiers::NONE,
		}
	}

	pub fn char(c: char) -> Self {
		Self::plain(Key::Char(c))
	}

	/// Parses one stroke such as `ctrl+shift+p`.
	pub fn parse(text: &str) -> Option<KeyStroke> {
		let mut modifiers = Modifiers::default();
		let mut rest = text.trim();

		while let Some(index) = rest.find('+') {
			if index == 0 {
				// A leading `+` is the key itself.
				break;
			}
			let (head, tail) = rest.split_at(index);
			let tail = &tail[1..];
			if tail.is_empty() {
				break;
			}
			match head.to_ascii_lowercase().as_str() {
				"ctrl" | "control" => modifiers.ctrl = true,
				"shift" => modifiers.shift = true,
				"alt" | "option" => modifiers.alt = true,
				"cmd" | "command" | "meta" | "super" | "win" => modifiers.meta = true,
				"mod" => {
					if cfg!(target_os = "macos") {
						modifiers.meta = true;
					} else {
						modifiers.ctrl = true;
					}
				}
				_ => break,
			}
			rest = tail;
		}

		Key::parse(rest).map(|key| KeyStroke { key, modifiers })
	}

	/// The label shown in menus and the command palette.
	pub fn label(&self) -> String {
		let mut out = String::new();
		if cfg!(target_os = "macos") {
			if self.modifiers.ctrl {
				out.push('⌃');
			}
			if self.modifiers.alt {
				out.push('⌥');
			}
			if self.modifiers.shift {
				out.push('⇧');
			}
			if self.modifiers.meta {
				out.push('⌘');
			}
			out.push_str(&self.key.to_string());
		} else {
			if self.modifiers.ctrl {
				out.push_str("Ctrl+");
			}
			if self.modifiers.shift {
				out.push_str("Shift+");
			}
			if self.modifiers.alt {
				out.push_str("Alt+");
			}
			if self.modifiers.meta {
				out.push_str("Win+");
			}
			out.push_str(&self.key.to_string());
		}
		out
	}
}

/// One or more strokes, e.g. `ctrl+k ctrl+t`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chord(pub Vec<KeyStroke>);

impl Chord {
	pub fn parse(text: &str) -> Option<Chord> {
		let strokes: Option<Vec<KeyStroke>> = text.split_whitespace().map(KeyStroke::parse).collect();
		let strokes = strokes?;
		if strokes.is_empty() {
			None
		} else {
			Some(Chord(strokes))
		}
	}

	pub fn label(&self) -> String {
		self.0.iter().map(KeyStroke::label).collect::<Vec<_>>().join(" ")
	}

	fn starts_with(&self, prefix: &[KeyStroke]) -> bool {
		self.0.len() >= prefix.len() && self.0[..prefix.len()] == *prefix
	}
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keybinding {
	pub chord: Chord,
	pub command: String,
}

/// What a key press resolved to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolution {
	/// No binding — the front-end should treat it as text input.
	Unbound,
	/// The start of a chord; the next stroke completes it.
	Pending,
	Command(String),
}

#[derive(Clone, Debug)]
pub struct Keymap {
	bindings: Vec<Keybinding>,
	pending: Vec<KeyStroke>,
}

impl Default for Keymap {
	fn default() -> Self {
		Self::defaults()
	}
}

impl Keymap {
	pub fn new(bindings: Vec<Keybinding>) -> Self {
		Self {
			bindings,
			pending: Vec::new(),
		}
	}

	pub fn defaults() -> Self {
		let bindings = DEFAULT_BINDINGS
			.iter()
			.filter_map(|(keys, command)| {
				Chord::parse(keys).map(|chord| Keybinding {
					chord,
					command: (*command).to_owned(),
				})
			})
			.collect();
		Self::new(bindings)
	}

	pub fn bindings(&self) -> &[Keybinding] {
		&self.bindings
	}

	/// Adds a binding. Later bindings win, so user bindings override defaults.
	pub fn add(&mut self, chord: Chord, command: impl Into<String>) {
		self.bindings.push(Keybinding {
			chord,
			command: command.into(),
		});
	}

	/// Loads user bindings from a JSONC array of `{ "key": …, "command": … }`.
	///
	/// A command prefixed with `-` removes the binding, as in VS Code.
	pub fn merge_jsonc(&mut self, text: &str) -> Result<usize, String> {
		let value = jsonc::parse(text)?;
		let Value::Array(items) = value else {
			return Err("keybindings.json must contain an array".to_owned());
		};
		let mut applied = 0;
		for item in items {
			let Some(keys) = item.get("key").and_then(Value::as_str) else {
				continue;
			};
			let Some(command) = item.get("command").and_then(Value::as_str) else {
				continue;
			};
			let Some(chord) = Chord::parse(keys) else {
				continue;
			};
			if let Some(removed) = command.strip_prefix('-') {
				self.bindings
					.retain(|binding| !(binding.chord == chord && binding.command == removed));
			} else {
				self.add(chord, command);
			}
			applied += 1;
		}
		Ok(applied)
	}

	/// The first binding for a command, for showing shortcuts in the palette.
	pub fn shortcut_for(&self, command: &str) -> Option<&Chord> {
		self.bindings
			.iter()
			.rev()
			.find(|binding| binding.command == command)
			.map(|binding| &binding.chord)
	}

	pub fn cancel_pending(&mut self) {
		self.pending.clear();
	}

	pub fn has_pending(&self) -> bool {
		!self.pending.is_empty()
	}

	/// Feeds one stroke into the resolver.
	pub fn resolve(&mut self, stroke: KeyStroke) -> Resolution {
		let mut sequence = self.pending.clone();
		sequence.push(stroke);

		// Later bindings win, so scan from the end.
		if let Some(binding) = self
			.bindings
			.iter()
			.rev()
			.find(|binding| binding.chord.0 == sequence)
		{
			self.pending.clear();
			return Resolution::Command(binding.command.clone());
		}
		if self
			.bindings
			.iter()
			.any(|binding| binding.chord.starts_with(&sequence))
		{
			self.pending = sequence;
			return Resolution::Pending;
		}
		self.pending.clear();
		Resolution::Unbound
	}
}

/// The built-in key bindings. `mod` is Command on macOS, Control elsewhere.
pub static DEFAULT_BINDINGS: &[(&str, &str)] = &[
	("mod+n", "workbench.action.files.newUntitledFile"),
	("mod+s", "workbench.action.files.save"),
	("mod+shift+s", "workbench.action.files.saveAll"),
	("mod+w", "workbench.action.closeActiveEditor"),
	("mod+q", "workbench.action.quit"),
	("mod+p", "workbench.action.quickOpen"),
	("mod+shift+p", "workbench.action.showCommands"),
	("f1", "workbench.action.showCommands"),
	("mod+g", "workbench.action.gotoLine"),
	("mod+f", "actions.find"),
	("mod+h", "editor.action.startFindReplaceAction"),
	("f3", "editor.action.nextMatchFindAction"),
	("shift+f3", "editor.action.previousMatchFindAction"),
	("mod+shift+f", "workbench.action.findInFiles"),
	("mod+b", "workbench.action.toggleSidebarVisibility"),
	("mod+shift+e", "workbench.view.explorer"),
	("mod+,", "workbench.action.openSettings"),
	("mod+k mod+t", "workbench.action.selectTheme"),
	("mod+tab", "workbench.action.nextEditor"),
	("mod+shift+tab", "workbench.action.previousEditor"),
	("mod+z", "undo"),
	("mod+shift+z", "redo"),
	("mod+y", "redo"),
	("mod+x", "editor.action.clipboardCutAction"),
	("mod+c", "editor.action.clipboardCopyAction"),
	("mod+v", "editor.action.clipboardPasteAction"),
	("mod+a", "editor.action.selectAll"),
	("mod+d", "editor.action.addSelectionToNextFindMatch"),
	("mod+l", "expandLineSelection"),
	("mod+/", "editor.action.commentLine"),
	("mod+]", "editor.action.indentLines"),
	("mod+[", "editor.action.outdentLines"),
	("alt+up", "editor.action.moveLinesUpAction"),
	("alt+down", "editor.action.moveLinesDownAction"),
	("shift+alt+up", "editor.action.copyLinesUpAction"),
	("shift+alt+down", "editor.action.copyLinesDownAction"),
	("mod+shift+k", "editor.action.deleteLines"),
	("mod+alt+up", "editor.action.insertCursorAbove"),
	("mod+alt+down", "editor.action.insertCursorBelow"),
	("escape", "workbench.action.cancel"),
];

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn plain_keys_parse() {
		assert_eq!(KeyStroke::parse("a"), Some(KeyStroke::char('a')));
		assert_eq!(KeyStroke::parse("A"), Some(KeyStroke::char('a')));
		assert_eq!(KeyStroke::parse("enter"), Some(KeyStroke::plain(Key::Enter)));
		assert_eq!(KeyStroke::parse("F12"), Some(KeyStroke::plain(Key::Function(12))));
		assert_eq!(KeyStroke::parse("space"), Some(KeyStroke::char(' ')));
	}

	#[test]
	fn modifiers_parse_in_any_order() {
		let a = KeyStroke::parse("ctrl+shift+p").unwrap();
		let b = KeyStroke::parse("shift+ctrl+p").unwrap();
		assert_eq!(a, b);
		assert!(a.modifiers.ctrl && a.modifiers.shift);
		assert!(!a.modifiers.alt);
	}

	#[test]
	fn the_plus_key_itself_parses() {
		let stroke = KeyStroke::parse("ctrl++").unwrap();
		assert_eq!(stroke.key, Key::Char('+'));
		assert!(stroke.modifiers.ctrl);
	}

	#[test]
	fn mod_resolves_per_platform() {
		let stroke = KeyStroke::parse("mod+s").unwrap();
		if cfg!(target_os = "macos") {
			assert!(stroke.modifiers.meta && !stroke.modifiers.ctrl);
		} else {
			assert!(stroke.modifiers.ctrl && !stroke.modifiers.meta);
		}
		assert_eq!(Modifiers::primary(), stroke.modifiers);
	}

	#[test]
	fn nonsense_bindings_are_rejected() {
		assert_eq!(KeyStroke::parse("ctrl+notakey"), None);
		assert_eq!(KeyStroke::parse("f99"), None);
		assert_eq!(Chord::parse(""), None);
	}

	#[test]
	fn labels_match_the_platform_convention() {
		let stroke = KeyStroke::parse("mod+shift+p").unwrap();
		let label = stroke.label();
		if cfg!(target_os = "macos") {
			assert_eq!(label, "⇧⌘P");
		} else {
			assert_eq!(label, "Ctrl+Shift+P");
		}
	}

	#[test]
	fn simple_bindings_resolve() {
		let mut keymap = Keymap::defaults();
		let stroke = KeyStroke::parse("mod+s").unwrap();
		assert_eq!(
			keymap.resolve(stroke),
			Resolution::Command("workbench.action.files.save".to_owned())
		);
	}

	#[test]
	fn chords_need_both_strokes() {
		let mut keymap = Keymap::defaults();
		assert_eq!(
			keymap.resolve(KeyStroke::parse("mod+k").unwrap()),
			Resolution::Pending
		);
		assert!(keymap.has_pending());
		assert_eq!(
			keymap.resolve(KeyStroke::parse("mod+t").unwrap()),
			Resolution::Command("workbench.action.selectTheme".to_owned())
		);
		assert!(!keymap.has_pending());
	}

	#[test]
	fn an_unknown_second_stroke_cancels_the_chord() {
		let mut keymap = Keymap::defaults();
		keymap.resolve(KeyStroke::parse("mod+k").unwrap());
		assert_eq!(keymap.resolve(KeyStroke::char('z')), Resolution::Unbound);
		assert!(!keymap.has_pending());
	}

	#[test]
	fn unbound_keys_report_unbound() {
		let mut keymap = Keymap::defaults();
		assert_eq!(keymap.resolve(KeyStroke::char('q')), Resolution::Unbound);
	}

	#[test]
	fn user_bindings_override_defaults() {
		let mut keymap = Keymap::defaults();
		let count = keymap
			.merge_jsonc(r#"[ { "key": "mod+s", "command": "my.custom.save" } ]"#)
			.unwrap();
		assert_eq!(count, 1);
		assert_eq!(
			keymap.resolve(KeyStroke::parse("mod+s").unwrap()),
			Resolution::Command("my.custom.save".to_owned())
		);
	}

	#[test]
	fn a_minus_prefix_removes_a_binding() {
		let mut keymap = Keymap::defaults();
		keymap
			.merge_jsonc(r#"[ { "key": "mod+w", "command": "-workbench.action.closeActiveEditor" } ]"#)
			.unwrap();
		assert_eq!(
			keymap.resolve(KeyStroke::parse("mod+w").unwrap()),
			Resolution::Unbound
		);
	}

	#[test]
	fn malformed_user_bindings_are_skipped_not_fatal() {
		let mut keymap = Keymap::defaults();
		let count = keymap
			.merge_jsonc(
				r#"[
					{ "key": "not+a+key", "command": "x" },
					{ "command": "missing.key" },
					{ "key": "mod+j", "command": "good.one" }
				]"#,
			)
			.unwrap();
		assert_eq!(count, 1);
		assert!(keymap.shortcut_for("good.one").is_some());
	}

	#[test]
	fn keybindings_must_be_an_array() {
		let mut keymap = Keymap::defaults();
		assert!(keymap.merge_jsonc("{}").is_err());
	}

	#[test]
	fn shortcuts_can_be_looked_up_for_display() {
		let keymap = Keymap::defaults();
		let chord = keymap.shortcut_for("workbench.action.showCommands").unwrap();
		assert!(!chord.label().is_empty());
		assert!(keymap.shortcut_for("nonexistent.command").is_none());
	}

	#[test]
	fn every_default_binding_parses() {
		assert_eq!(Keymap::defaults().bindings().len(), DEFAULT_BINDINGS.len());
	}

	#[test]
	fn cancelling_clears_a_pending_chord() {
		let mut keymap = Keymap::defaults();
		keymap.resolve(KeyStroke::parse("mod+k").unwrap());
		keymap.cancel_pending();
		assert!(!keymap.has_pending());
	}
}
