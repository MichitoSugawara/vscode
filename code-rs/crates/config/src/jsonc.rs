//! JSON with comments — the dialect VS Code uses for `settings.json`.

use serde_json::Value;

/// Blanks out comments and trailing commas, keeping every other byte in place
/// so parse errors still point at the right offset.
pub fn strip(input: &str) -> String {
	#[derive(PartialEq)]
	enum Mode {
		Code,
		LineComment,
		BlockComment,
		StringLit,
	}

	let chars: Vec<char> = input.chars().collect();
	let mut out: Vec<char> = Vec::with_capacity(chars.len());
	let mut mode = Mode::Code;
	let mut index = 0usize;

	while index < chars.len() {
		let ch = chars[index];
		let next = chars.get(index + 1).copied();
		match mode {
			Mode::Code => {
				if ch == '/' && next == Some('/') {
					mode = Mode::LineComment;
					out.push(' ');
					out.push(' ');
					index += 2;
					continue;
				}
				if ch == '/' && next == Some('*') {
					mode = Mode::BlockComment;
					out.push(' ');
					out.push(' ');
					index += 2;
					continue;
				}
				if ch == '"' {
					mode = Mode::StringLit;
				}
				out.push(ch);
			}
			Mode::LineComment => {
				if ch == '\n' {
					mode = Mode::Code;
					out.push('\n');
				} else {
					out.push(' ');
				}
			}
			Mode::BlockComment => {
				if ch == '*' && next == Some('/') {
					mode = Mode::Code;
					out.push(' ');
					out.push(' ');
					index += 2;
					continue;
				}
				out.push(if ch == '\n' { '\n' } else { ' ' });
			}
			Mode::StringLit => {
				out.push(ch);
				if ch == '\\' {
					if let Some(escaped) = next {
						out.push(escaped);
						index += 2;
						continue;
					}
				} else if ch == '"' {
					mode = Mode::Code;
				}
			}
		}
		index += 1;
	}

	remove_trailing_commas(&out)
}

fn remove_trailing_commas(chars: &[char]) -> String {
	let mut out: Vec<char> = chars.to_vec();
	let mut in_string = false;
	let mut index = 0usize;
	while index < out.len() {
		let ch = out[index];
		if in_string {
			if ch == '\\' {
				index += 2;
				continue;
			}
			if ch == '"' {
				in_string = false;
			}
			index += 1;
			continue;
		}
		if ch == '"' {
			in_string = true;
			index += 1;
			continue;
		}
		if ch == ',' {
			// Look ahead: a comma followed only by whitespace and a closer is
			// trailing and must go.
			let mut lookahead = index + 1;
			while lookahead < out.len() && out[lookahead].is_whitespace() {
				lookahead += 1;
			}
			if matches!(out.get(lookahead), Some(']') | Some('}')) {
				out[index] = ' ';
			}
		}
		index += 1;
	}
	out.into_iter().collect()
}

/// Parses JSONC into a `serde_json::Value`.
pub fn parse(input: &str) -> Result<Value, String> {
	let cleaned = strip(input);
	if cleaned.trim().is_empty() {
		return Ok(Value::Object(Default::default()));
	}
	serde_json::from_str(&cleaned).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn line_comments_are_removed() {
		let value = parse("{\n  // a comment\n  \"a\": 1\n}").unwrap();
		assert_eq!(value["a"], 1);
	}

	#[test]
	fn block_comments_are_removed() {
		let value = parse("{ /* one\n two */ \"a\": 1 }").unwrap();
		assert_eq!(value["a"], 1);
	}

	#[test]
	fn comment_markers_inside_strings_survive() {
		let value = parse(r#"{ "url": "https://example.com", "path": "/* not a comment */" }"#).unwrap();
		assert_eq!(value["url"], "https://example.com");
		assert_eq!(value["path"], "/* not a comment */");
	}

	#[test]
	fn escaped_quotes_do_not_end_strings() {
		let value = parse(r#"{ "a": "say \"hi\" // ok" }"#).unwrap();
		assert_eq!(value["a"], r#"say "hi" // ok"#);
	}

	#[test]
	fn trailing_commas_are_tolerated() {
		let value = parse("{ \"a\": [1, 2, 3,], \"b\": 2, }").unwrap();
		assert_eq!(value["b"], 2);
		assert_eq!(value["a"].as_array().unwrap().len(), 3);
	}

	#[test]
	fn commas_inside_strings_are_untouched() {
		let value = parse(r#"{ "a": "x, }" }"#).unwrap();
		assert_eq!(value["a"], "x, }");
	}

	#[test]
	fn stripping_preserves_line_numbers() {
		let source = "{\n// comment\n\"a\": bad\n}";
		let error = parse(source).unwrap_err();
		assert!(error.contains("line 3"), "unexpected error: {error}");
	}

	#[test]
	fn an_empty_document_is_an_empty_object() {
		assert_eq!(parse("").unwrap(), serde_json::json!({}));
		assert_eq!(parse("  // nothing\n").unwrap(), serde_json::json!({}));
	}

	#[test]
	fn malformed_json_reports_an_error() {
		assert!(parse("{ oops }").is_err());
	}

	#[test]
	fn unicode_content_round_trips() {
		let value = parse(r#"{ "greeting": "こんにちは // 世界" }"#).unwrap();
		assert_eq!(value["greeting"], "こんにちは // 世界");
	}
}
