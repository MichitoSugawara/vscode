//! User settings.
//!
//! Settings are stored the way VS Code stores them: one flat map of dotted
//! keys, layered defaults-then-user, written back as nested JSON.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::jsonc;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
	values: BTreeMap<String, Value>,
}

impl Default for Settings {
	fn default() -> Self {
		Self::defaults()
	}
}

impl Settings {
	pub fn defaults() -> Self {
		let mut values = BTreeMap::new();
		let mut set = |key: &str, value: Value| {
			values.insert(key.to_owned(), value);
		};

		set("editor.tabSize", 4.into());
		set("editor.insertSpaces", true.into());
		set("editor.detectIndentation", true.into());
		set("editor.fontSize", 14.into());
		set("editor.lineNumbers", "on".into());
		set("editor.autoClosingBrackets", true.into());
		set("editor.autoIndent", true.into());
		set("editor.smartHome", true.into());
		set("editor.cursorSurroundingLines", 2.into());
		set("editor.renderWhitespace", "none".into());
		set("editor.highlightCurrentLine", true.into());

		set("files.trimTrailingWhitespace", false.into());
		set("files.insertFinalNewline", false.into());
		set("files.autoSave", "off".into());
		set("files.exclude", Value::Array(Vec::new()));

		set("search.exclude", Value::Array(Vec::new()));
		set("search.maxResults", 2000.into());

		set("workbench.colorTheme", "Dark+".into());
		set("workbench.sideBar.visible", true.into());
		set("workbench.statusBar.visible", true.into());
		set("workbench.editor.showTabs", true.into());

		set("explorer.showHiddenFiles", false.into());

		Self { values }
	}

	pub fn empty() -> Self {
		Self {
			values: BTreeMap::new(),
		}
	}

	/// Defaults overlaid with the given JSONC document.
	pub fn from_jsonc(text: &str) -> Result<Self, String> {
		let mut settings = Settings::defaults();
		settings.merge(&jsonc::parse(text)?);
		Ok(settings)
	}

	/// Overlays a JSON object. Nested objects become dotted keys, so both
	/// `{"editor": {"tabSize": 2}}` and `{"editor.tabSize": 2}` work.
	pub fn merge(&mut self, value: &Value) {
		if let Value::Object(map) = value {
			flatten_into("", map, &mut self.values);
		}
	}

	pub fn get(&self, key: &str) -> Option<&Value> {
		self.values.get(key)
	}

	pub fn set(&mut self, key: &str, value: Value) {
		self.values.insert(key.to_owned(), value);
	}

	pub fn bool_or(&self, key: &str, fallback: bool) -> bool {
		self.get(key).and_then(Value::as_bool).unwrap_or(fallback)
	}

	pub fn usize_or(&self, key: &str, fallback: usize) -> usize {
		self.get(key)
			.and_then(Value::as_u64)
			.map(|value| value as usize)
			.unwrap_or(fallback)
	}

	pub fn str_or<'a>(&'a self, key: &str, fallback: &'a str) -> &'a str {
		self.get(key).and_then(Value::as_str).unwrap_or(fallback)
	}

	pub fn string_list(&self, key: &str) -> Vec<String> {
		self.get(key)
			.and_then(Value::as_array)
			.map(|items| {
				items
					.iter()
					.filter_map(|item| item.as_str().map(str::to_owned))
					.collect()
			})
			.unwrap_or_default()
	}

	pub fn keys(&self) -> impl Iterator<Item = &str> {
		self.values.keys().map(String::as_str)
	}

	/// The settings that differ from the defaults — what gets written to disk.
	pub fn user_overrides(&self) -> BTreeMap<String, Value> {
		let defaults = Settings::defaults();
		self.values
			.iter()
			.filter(|(key, value)| defaults.get(key) != Some(value))
			.map(|(key, value)| (key.clone(), value.clone()))
			.collect()
	}

	/// Serialises the overrides as nested JSON, ready to be saved.
	pub fn to_json(&self) -> Value {
		let mut root = Map::new();
		for (key, value) in self.user_overrides() {
			insert_dotted(&mut root, &key, value);
		}
		Value::Object(root)
	}

	pub fn to_json_string(&self) -> String {
		serde_json::to_string_pretty(&self.to_json()).unwrap_or_else(|_| "{}".to_owned())
	}
}

fn flatten_into(prefix: &str, map: &Map<String, Value>, out: &mut BTreeMap<String, Value>) {
	for (key, value) in map {
		let full = if prefix.is_empty() {
			key.clone()
		} else {
			format!("{prefix}.{key}")
		};
		match value {
			Value::Object(nested) => flatten_into(&full, nested, out),
			other => {
				out.insert(full, other.clone());
			}
		}
	}
}

fn insert_dotted(root: &mut Map<String, Value>, dotted: &str, value: Value) {
	let mut parts = dotted.split('.').peekable();
	let mut current = root;
	while let Some(part) = parts.next() {
		if parts.peek().is_none() {
			current.insert(part.to_owned(), value);
			return;
		}
		let entry = current
			.entry(part.to_owned())
			.or_insert_with(|| Value::Object(Map::new()));
		if !entry.is_object() {
			*entry = Value::Object(Map::new());
		}
		current = entry.as_object_mut().expect("just ensured it is an object");
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use serde_json::json;

	#[test]
	fn defaults_are_populated() {
		let settings = Settings::defaults();
		assert_eq!(settings.usize_or("editor.tabSize", 0), 4);
		assert!(settings.bool_or("editor.insertSpaces", false));
		assert_eq!(settings.str_or("workbench.colorTheme", ""), "Dark+");
	}

	#[test]
	fn nested_user_json_overrides_defaults() {
		let settings = Settings::from_jsonc(
			r#"{
				// two-space indentation
				"editor": { "tabSize": 2, "insertSpaces": true },
				"workbench": { "colorTheme": "Light+" }
			}"#,
		)
		.unwrap();
		assert_eq!(settings.usize_or("editor.tabSize", 0), 2);
		assert_eq!(settings.str_or("workbench.colorTheme", ""), "Light+");
		// Untouched defaults survive.
		assert_eq!(settings.usize_or("editor.fontSize", 0), 14);
	}

	#[test]
	fn dotted_user_keys_work_too() {
		let settings = Settings::from_jsonc(r#"{ "editor.tabSize": 8 }"#).unwrap();
		assert_eq!(settings.usize_or("editor.tabSize", 0), 8);
	}

	#[test]
	fn unknown_keys_are_kept() {
		let settings = Settings::from_jsonc(r#"{ "some.future.setting": "value" }"#).unwrap();
		assert_eq!(settings.str_or("some.future.setting", ""), "value");
	}

	#[test]
	fn wrong_types_fall_back_instead_of_failing() {
		let settings = Settings::from_jsonc(r#"{ "editor.tabSize": "huge" }"#).unwrap();
		assert_eq!(settings.usize_or("editor.tabSize", 4), 4);
	}

	#[test]
	fn string_lists_are_read() {
		let settings = Settings::from_jsonc(r#"{ "files.exclude": ["**/*.log", "tmp", 42] }"#).unwrap();
		assert_eq!(settings.string_list("files.exclude"), vec!["**/*.log", "tmp"]);
	}

	#[test]
	fn only_overrides_are_written_back() {
		let mut settings = Settings::defaults();
		settings.set("editor.tabSize", 2.into());
		settings.set("workbench.colorTheme", "Light+".into());
		assert_eq!(
			settings.to_json(),
			json!({
				"editor": { "tabSize": 2 },
				"workbench": { "colorTheme": "Light+" }
			})
		);
	}

	#[test]
	fn defaults_serialise_to_an_empty_object() {
		assert_eq!(Settings::defaults().to_json(), json!({}));
	}

	#[test]
	fn saved_settings_round_trip() {
		let mut settings = Settings::defaults();
		settings.set("editor.tabSize", 3.into());
		settings.set("files.exclude", json!(["a", "b"]));
		let text = settings.to_json_string();
		let reloaded = Settings::from_jsonc(&text).unwrap();
		assert_eq!(reloaded, settings);
	}

	#[test]
	fn invalid_json_reports_an_error() {
		assert!(Settings::from_jsonc("{ nope }").is_err());
	}

	#[test]
	fn merging_a_non_object_is_ignored() {
		let mut settings = Settings::defaults();
		settings.merge(&json!(["not", "an", "object"]));
		assert_eq!(settings.usize_or("editor.tabSize", 0), 4);
	}
}
