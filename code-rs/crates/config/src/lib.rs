//! Configuration for Code-OSS Rust: settings, key bindings and their files.

pub mod jsonc;
pub mod keybinding;
pub mod paths;
pub mod settings;

pub use keybinding::{Chord, Key, KeyStroke, Keybinding, Keymap, Modifiers, Resolution};
pub use paths::{app_dir, keybindings_file, settings_file, state_file};
pub use settings::Settings;
