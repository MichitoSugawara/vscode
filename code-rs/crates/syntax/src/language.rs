//! Language registry.
//!
//! Each language carries the little bit of metadata the editor needs — comment
//! markers, brackets, auto-closing pairs — plus the description its tokenizer
//! is driven by.

use std::collections::HashSet;
use std::path::Path;
use std::sync::OnceLock;

use code_rs_text::ByteSet;

/// How a language marks object keys / properties.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropertyRule {
	None,
	/// `key: value` (CSS, YAML)
	IdentBeforeColon,
	/// `key = value` (TOML, INI)
	IdentBeforeEquals,
	/// `"key": value` (JSON)
	StringBeforeColon,
}

#[derive(Clone, Copy, Debug)]
pub struct StringSpec {
	pub open: &'static str,
	pub close: &'static str,
	pub escape: Option<char>,
	/// Whether the literal may span lines (Python's `"""`, JS backticks).
	pub multiline: bool,
}

impl StringSpec {
	const fn quote(delim: &'static str) -> Self {
		StringSpec {
			open: delim,
			close: delim,
			escape: Some('\\'),
			multiline: false,
		}
	}

	const fn multiline_quote(delim: &'static str) -> Self {
		StringSpec {
			open: delim,
			close: delim,
			escape: Some('\\'),
			multiline: true,
		}
	}
}

/// Everything the generic tokenizer needs to colour a C-family-ish language.
#[derive(Clone, Copy, Debug)]
pub struct CodeSpec {
	pub line_comments: &'static [&'static str],
	pub block_comments: &'static [(&'static str, &'static str)],
	pub strings: &'static [StringSpec],
	pub keywords: &'static [&'static str],
	pub control_keywords: &'static [&'static str],
	pub types: &'static [&'static str],
	pub constants: &'static [&'static str],
	/// Treat `CamelCase` identifiers as types (Rust, Go, Java, TS…).
	pub uppercase_is_type: bool,
	pub property_rule: PropertyRule,
	/// Characters that introduce a variable reference, e.g. `$` in shell.
	pub variable_sigils: &'static [char],
}

impl CodeSpec {
	const EMPTY: CodeSpec = CodeSpec {
		line_comments: &[],
		block_comments: &[],
		strings: &[],
		keywords: &[],
		control_keywords: &[],
		types: &[],
		constants: &[],
		uppercase_is_type: false,
		property_rule: PropertyRule::None,
		variable_sigils: &[],
	};
}

/// Which tokenizer a language uses.
#[derive(Clone, Copy, Debug)]
pub enum Syntax {
	Code(&'static CodeSpec),
	Markdown,
	Markup,
	Plain,
}

#[derive(Clone, Copy, Debug)]
pub struct Language {
	pub id: &'static str,
	pub name: &'static str,
	pub extensions: &'static [&'static str],
	pub filenames: &'static [&'static str],
	pub line_comment: Option<&'static str>,
	pub block_comment: Option<(&'static str, &'static str)>,
	pub brackets: &'static [(char, char)],
	pub auto_closing: &'static [(char, char)],
	pub syntax: Syntax,
}

/// Index into [`LANGUAGES`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LanguageId(usize);

impl LanguageId {
	pub const PLAIN_TEXT: LanguageId = LanguageId(0);

	pub fn get(self) -> &'static Language {
		&LANGUAGES[self.0]
	}

	pub fn index(self) -> usize {
		self.0
	}
}

impl Default for LanguageId {
	fn default() -> Self {
		LanguageId::PLAIN_TEXT
	}
}

const BRACKETS: &[(char, char)] = &[('{', '}'), ('[', ']'), ('(', ')')];
const CLOSING: &[(char, char)] = &[
	('{', '}'),
	('[', ']'),
	('(', ')'),
	('"', '"'),
	('\'', '\''),
	('`', '`'),
];
const CLOSING_NO_QUOTE_APOSTROPHE: &[(char, char)] = &[('{', '}'), ('[', ']'), ('(', ')'), ('"', '"')];

static RUST_SPEC: CodeSpec = CodeSpec {
	line_comments: &["//"],
	block_comments: &[("/*", "*/")],
	strings: &[
		StringSpec::quote("\""),
		StringSpec {
			open: "'",
			close: "'",
			escape: Some('\\'),
			multiline: false,
		},
	],
	keywords: &[
		"as", "async", "await", "const", "crate", "dyn", "enum", "extern", "fn", "impl", "in", "let", "mod",
		"move", "mut", "pub", "ref", "static", "struct", "trait", "type", "union", "unsafe", "use", "where",
	],
	control_keywords: &[
		"break", "continue", "else", "for", "if", "loop", "match", "return", "while", "yield",
	],
	types: &[
		"bool", "char", "f32", "f64", "i128", "i16", "i32", "i64", "i8", "isize", "str", "u128", "u16",
		"u32", "u64", "u8", "usize",
	],
	constants: &["Self", "false", "self", "super", "true"],
	uppercase_is_type: true,
	property_rule: PropertyRule::None,
	variable_sigils: &[],
};

static TS_SPEC: CodeSpec = CodeSpec {
	line_comments: &["//"],
	block_comments: &[("/*", "*/")],
	strings: &[
		StringSpec::quote("\""),
		StringSpec::quote("'"),
		StringSpec::multiline_quote("`"),
	],
	keywords: &[
		"abstract",
		"as",
		"asserts",
		"async",
		"class",
		"const",
		"constructor",
		"debugger",
		"declare",
		"default",
		"delete",
		"enum",
		"export",
		"extends",
		"from",
		"function",
		"get",
		"implements",
		"import",
		"in",
		"infer",
		"instanceof",
		"interface",
		"is",
		"keyof",
		"let",
		"module",
		"namespace",
		"new",
		"of",
		"override",
		"package",
		"private",
		"protected",
		"public",
		"readonly",
		"require",
		"satisfies",
		"set",
		"static",
		"type",
		"typeof",
		"unique",
		"var",
		"with",
	],
	control_keywords: &[
		"await", "break", "case", "catch", "continue", "do", "else", "finally", "for", "if", "return",
		"switch", "throw", "try", "while", "yield",
	],
	types: &[
		"Array", "Date", "Error", "Map", "Promise", "Record", "Set", "any", "bigint", "boolean", "never",
		"number", "object", "string", "symbol", "unknown", "void",
	],
	constants: &[
		"Infinity",
		"NaN",
		"false",
		"null",
		"super",
		"this",
		"true",
		"undefined",
	],
	uppercase_is_type: true,
	property_rule: PropertyRule::None,
	variable_sigils: &[],
};

static JSON_SPEC: CodeSpec = CodeSpec {
	line_comments: &["//"],
	block_comments: &[("/*", "*/")],
	strings: &[StringSpec::quote("\"")],
	keywords: &[],
	control_keywords: &[],
	types: &[],
	constants: &["false", "null", "true"],
	uppercase_is_type: false,
	property_rule: PropertyRule::StringBeforeColon,
	variable_sigils: &[],
};

static PYTHON_SPEC: CodeSpec = CodeSpec {
	line_comments: &["#"],
	block_comments: &[],
	strings: &[
		StringSpec::multiline_quote("\"\"\""),
		StringSpec::multiline_quote("'''"),
		StringSpec::quote("\""),
		StringSpec::quote("'"),
	],
	keywords: &[
		"as", "assert", "async", "class", "def", "del", "global", "import", "in", "is", "lambda", "nonlocal",
		"not", "and", "or", "pass", "from", "with",
	],
	control_keywords: &[
		"await", "break", "case", "continue", "elif", "else", "except", "finally", "for", "if", "match",
		"raise", "return", "try", "while", "yield",
	],
	types: &[
		"bool",
		"bytes",
		"dict",
		"float",
		"frozenset",
		"int",
		"list",
		"object",
		"set",
		"str",
		"tuple",
		"type",
	],
	constants: &["False", "None", "True", "cls", "self"],
	uppercase_is_type: true,
	property_rule: PropertyRule::None,
	variable_sigils: &[],
};

static TOML_SPEC: CodeSpec = CodeSpec {
	line_comments: &["#"],
	block_comments: &[],
	strings: &[
		StringSpec::multiline_quote("\"\"\""),
		StringSpec::quote("\""),
		StringSpec::quote("'"),
	],
	keywords: &[],
	control_keywords: &[],
	types: &[],
	constants: &["false", "true"],
	uppercase_is_type: false,
	property_rule: PropertyRule::IdentBeforeEquals,
	variable_sigils: &[],
};

static YAML_SPEC: CodeSpec = CodeSpec {
	line_comments: &["#"],
	block_comments: &[],
	strings: &[StringSpec::quote("\""), StringSpec::quote("'")],
	keywords: &[],
	control_keywords: &[],
	types: &[],
	constants: &["false", "no", "null", "true", "yes", "~"],
	uppercase_is_type: false,
	property_rule: PropertyRule::IdentBeforeColon,
	variable_sigils: &[],
};

static CSS_SPEC: CodeSpec = CodeSpec {
	line_comments: &["//"],
	block_comments: &[("/*", "*/")],
	strings: &[StringSpec::quote("\""), StringSpec::quote("'")],
	keywords: &[
		"charset",
		"import",
		"include",
		"keyframes",
		"media",
		"mixin",
		"supports",
		"use",
	],
	control_keywords: &[],
	types: &[],
	constants: &[
		"absolute",
		"auto",
		"block",
		"bold",
		"center",
		"column",
		"flex",
		"grid",
		"hidden",
		"inherit",
		"initial",
		"inline",
		"none",
		"relative",
		"row",
		"solid",
		"transparent",
		"unset",
	],
	uppercase_is_type: false,
	property_rule: PropertyRule::IdentBeforeColon,
	variable_sigils: &['$', '@'],
};

static C_SPEC: CodeSpec = CodeSpec {
	line_comments: &["//"],
	block_comments: &[("/*", "*/")],
	strings: &[StringSpec::quote("\""), StringSpec::quote("'")],
	keywords: &[
		"auto", "const", "enum", "extern", "inline", "register", "restrict", "sizeof", "static", "struct",
		"typedef", "union", "volatile",
	],
	control_keywords: &[
		"break", "case", "continue", "default", "do", "else", "for", "goto", "if", "return", "switch",
		"while",
	],
	types: &[
		"bool", "char", "double", "float", "int", "int16_t", "int32_t", "int64_t", "int8_t", "long", "short",
		"signed", "size_t", "uint16_t", "uint32_t", "uint64_t", "uint8_t", "unsigned", "void",
	],
	constants: &["EOF", "NULL", "false", "true"],
	uppercase_is_type: false,
	property_rule: PropertyRule::None,
	variable_sigils: &[],
};

static CPP_SPEC: CodeSpec = CodeSpec {
	line_comments: &["//"],
	block_comments: &[("/*", "*/")],
	strings: &[StringSpec::quote("\""), StringSpec::quote("'")],
	keywords: &[
		"auto",
		"class",
		"const",
		"const_cast",
		"constexpr",
		"decltype",
		"delete",
		"dynamic_cast",
		"enum",
		"explicit",
		"export",
		"extern",
		"friend",
		"inline",
		"mutable",
		"namespace",
		"new",
		"noexcept",
		"operator",
		"private",
		"protected",
		"public",
		"register",
		"reinterpret_cast",
		"sizeof",
		"static",
		"static_cast",
		"struct",
		"template",
		"typedef",
		"typeid",
		"typename",
		"union",
		"using",
		"virtual",
		"volatile",
	],
	control_keywords: &[
		"break",
		"case",
		"catch",
		"continue",
		"co_await",
		"co_return",
		"co_yield",
		"default",
		"do",
		"else",
		"for",
		"goto",
		"if",
		"return",
		"switch",
		"throw",
		"try",
		"while",
	],
	types: &[
		"bool", "char", "char16_t", "char32_t", "double", "float", "int", "long", "short", "signed",
		"size_t", "string", "unsigned", "void", "wchar_t",
	],
	constants: &["false", "nullptr", "override", "this", "true"],
	uppercase_is_type: true,
	property_rule: PropertyRule::None,
	variable_sigils: &[],
};

static GO_SPEC: CodeSpec = CodeSpec {
	line_comments: &["//"],
	block_comments: &[("/*", "*/")],
	strings: &[
		StringSpec::quote("\""),
		StringSpec::quote("'"),
		StringSpec {
			open: "`",
			close: "`",
			escape: None,
			multiline: true,
		},
	],
	keywords: &[
		"chan",
		"const",
		"defer",
		"func",
		"go",
		"import",
		"interface",
		"map",
		"package",
		"struct",
		"type",
		"var",
	],
	control_keywords: &[
		"break",
		"case",
		"continue",
		"default",
		"else",
		"fallthrough",
		"for",
		"goto",
		"if",
		"range",
		"return",
		"select",
		"switch",
	],
	types: &[
		"any",
		"bool",
		"byte",
		"complex128",
		"complex64",
		"error",
		"float32",
		"float64",
		"int",
		"int16",
		"int32",
		"int64",
		"int8",
		"rune",
		"string",
		"uint",
		"uint16",
		"uint32",
		"uint64",
		"uint8",
		"uintptr",
	],
	constants: &["false", "iota", "nil", "true"],
	uppercase_is_type: true,
	property_rule: PropertyRule::None,
	variable_sigils: &[],
};

static JAVA_SPEC: CodeSpec = CodeSpec {
	line_comments: &["//"],
	block_comments: &[("/*", "*/")],
	strings: &[StringSpec::quote("\""), StringSpec::quote("'")],
	keywords: &[
		"abstract",
		"assert",
		"class",
		"enum",
		"extends",
		"final",
		"implements",
		"import",
		"instanceof",
		"interface",
		"native",
		"new",
		"package",
		"permits",
		"private",
		"protected",
		"public",
		"record",
		"sealed",
		"static",
		"strictfp",
		"synchronized",
		"transient",
		"var",
		"volatile",
	],
	control_keywords: &[
		"break", "case", "catch", "continue", "default", "do", "else", "finally", "for", "goto", "if",
		"return", "switch", "throw", "throws", "try", "while", "yield",
	],
	types: &[
		"boolean", "byte", "char", "double", "float", "int", "long", "short", "void",
	],
	constants: &["false", "null", "super", "this", "true"],
	uppercase_is_type: true,
	property_rule: PropertyRule::None,
	variable_sigils: &[],
};

static SHELL_SPEC: CodeSpec = CodeSpec {
	line_comments: &["#"],
	block_comments: &[],
	strings: &[StringSpec::quote("\""), StringSpec::quote("'")],
	keywords: &[
		"alias", "declare", "eval", "exec", "export", "function", "in", "local", "readonly", "set", "shift",
		"source", "trap", "unset",
	],
	control_keywords: &[
		"break", "case", "continue", "do", "done", "elif", "else", "esac", "fi", "for", "if", "return",
		"select", "then", "until", "while",
	],
	types: &[],
	constants: &["false", "true"],
	uppercase_is_type: false,
	property_rule: PropertyRule::None,
	variable_sigils: &['$'],
};

/// The registry. Order is stable — [`LanguageId`] indexes into it.
pub static LANGUAGES: &[Language] = &[
	Language {
		id: "plaintext",
		name: "Plain Text",
		extensions: &["txt", "log", "text"],
		filenames: &["LICENSE", "NOTICE"],
		line_comment: None,
		block_comment: None,
		brackets: BRACKETS,
		auto_closing: &[],
		syntax: Syntax::Plain,
	},
	Language {
		id: "rust",
		name: "Rust",
		extensions: &["rs"],
		filenames: &[],
		line_comment: Some("//"),
		block_comment: Some(("/*", "*/")),
		brackets: BRACKETS,
		auto_closing: CLOSING_NO_QUOTE_APOSTROPHE,
		syntax: Syntax::Code(&RUST_SPEC),
	},
	Language {
		id: "typescript",
		name: "TypeScript",
		extensions: &["ts", "tsx", "mts", "cts"],
		filenames: &[],
		line_comment: Some("//"),
		block_comment: Some(("/*", "*/")),
		brackets: BRACKETS,
		auto_closing: CLOSING,
		syntax: Syntax::Code(&TS_SPEC),
	},
	Language {
		id: "javascript",
		name: "JavaScript",
		extensions: &["js", "jsx", "mjs", "cjs"],
		filenames: &[],
		line_comment: Some("//"),
		block_comment: Some(("/*", "*/")),
		brackets: BRACKETS,
		auto_closing: CLOSING,
		syntax: Syntax::Code(&TS_SPEC),
	},
	Language {
		id: "json",
		name: "JSON",
		extensions: &["json", "jsonc", "json5", "webmanifest"],
		filenames: &[".babelrc", ".eslintrc", "tsconfig.json"],
		line_comment: Some("//"),
		block_comment: Some(("/*", "*/")),
		brackets: BRACKETS,
		auto_closing: CLOSING_NO_QUOTE_APOSTROPHE,
		syntax: Syntax::Code(&JSON_SPEC),
	},
	Language {
		id: "python",
		name: "Python",
		extensions: &["py", "pyi", "pyw"],
		filenames: &[],
		line_comment: Some("#"),
		block_comment: None,
		brackets: BRACKETS,
		auto_closing: CLOSING_NO_QUOTE_APOSTROPHE,
		syntax: Syntax::Code(&PYTHON_SPEC),
	},
	Language {
		id: "markdown",
		name: "Markdown",
		extensions: &["md", "markdown", "mdown", "mkd"],
		filenames: &["README", "CHANGELOG"],
		line_comment: None,
		block_comment: Some(("<!--", "-->")),
		brackets: BRACKETS,
		auto_closing: &[('(', ')'), ('[', ']'), ('`', '`')],
		syntax: Syntax::Markdown,
	},
	Language {
		id: "toml",
		name: "TOML",
		extensions: &["toml"],
		filenames: &["Cargo.lock"],
		line_comment: Some("#"),
		block_comment: None,
		brackets: BRACKETS,
		auto_closing: CLOSING_NO_QUOTE_APOSTROPHE,
		syntax: Syntax::Code(&TOML_SPEC),
	},
	Language {
		id: "yaml",
		name: "YAML",
		extensions: &["yaml", "yml"],
		filenames: &[],
		line_comment: Some("#"),
		block_comment: None,
		brackets: BRACKETS,
		auto_closing: CLOSING_NO_QUOTE_APOSTROPHE,
		syntax: Syntax::Code(&YAML_SPEC),
	},
	Language {
		id: "html",
		name: "HTML",
		extensions: &["html", "htm", "xhtml"],
		filenames: &[],
		line_comment: None,
		block_comment: Some(("<!--", "-->")),
		brackets: &[('{', '}'), ('[', ']'), ('(', ')'), ('<', '>')],
		auto_closing: CLOSING_NO_QUOTE_APOSTROPHE,
		syntax: Syntax::Markup,
	},
	Language {
		id: "xml",
		name: "XML",
		extensions: &["xml", "svg", "xsd", "plist"],
		filenames: &[],
		line_comment: None,
		block_comment: Some(("<!--", "-->")),
		brackets: &[('{', '}'), ('[', ']'), ('(', ')'), ('<', '>')],
		auto_closing: CLOSING_NO_QUOTE_APOSTROPHE,
		syntax: Syntax::Markup,
	},
	Language {
		id: "css",
		name: "CSS",
		extensions: &["css", "scss", "less"],
		filenames: &[],
		line_comment: Some("//"),
		block_comment: Some(("/*", "*/")),
		brackets: BRACKETS,
		auto_closing: CLOSING_NO_QUOTE_APOSTROPHE,
		syntax: Syntax::Code(&CSS_SPEC),
	},
	Language {
		id: "c",
		name: "C",
		extensions: &["c", "h"],
		filenames: &[],
		line_comment: Some("//"),
		block_comment: Some(("/*", "*/")),
		brackets: BRACKETS,
		auto_closing: CLOSING_NO_QUOTE_APOSTROPHE,
		syntax: Syntax::Code(&C_SPEC),
	},
	Language {
		id: "cpp",
		name: "C++",
		extensions: &["cpp", "cc", "cxx", "hpp", "hh", "hxx", "ipp"],
		filenames: &[],
		line_comment: Some("//"),
		block_comment: Some(("/*", "*/")),
		brackets: BRACKETS,
		auto_closing: CLOSING_NO_QUOTE_APOSTROPHE,
		syntax: Syntax::Code(&CPP_SPEC),
	},
	Language {
		id: "go",
		name: "Go",
		extensions: &["go"],
		filenames: &["go.mod", "go.sum"],
		line_comment: Some("//"),
		block_comment: Some(("/*", "*/")),
		brackets: BRACKETS,
		auto_closing: CLOSING,
		syntax: Syntax::Code(&GO_SPEC),
	},
	Language {
		id: "java",
		name: "Java",
		extensions: &["java"],
		filenames: &[],
		line_comment: Some("//"),
		block_comment: Some(("/*", "*/")),
		brackets: BRACKETS,
		auto_closing: CLOSING_NO_QUOTE_APOSTROPHE,
		syntax: Syntax::Code(&JAVA_SPEC),
	},
	Language {
		id: "shellscript",
		name: "Shell Script",
		extensions: &["sh", "bash", "zsh", "fish", "bashrc", "zshrc"],
		filenames: &[".bashrc", ".zshrc", ".profile"],
		line_comment: Some("#"),
		block_comment: None,
		brackets: BRACKETS,
		auto_closing: CLOSING_NO_QUOTE_APOSTROPHE,
		syntax: Syntax::Code(&SHELL_SPEC),
	},
];

/// Keyword lookup tables, built once and shared.
struct Tables {
	keywords: HashSet<&'static str>,
	control: HashSet<&'static str>,
	types: HashSet<&'static str>,
	constants: HashSet<&'static str>,
	/// Bytes that could begin or end a construct spanning a line break.
	state_bytes: ByteSet,
	/// Bytes that could begin *any* construct the state scanner cares about.
	scan_bytes: ByteSet,
}

/// Bytes at which the state scanner has to stop and test its delimiters.
///
/// Every construct it cares about — line comments, block comments, string
/// literals — begins with one of these. Anything else can be stepped over with
/// a single bitmap test instead of a comparison against every delimiter the
/// language defines, which on ordinary code is most of every line.
fn scan_bytes_for(language: &Language) -> ByteSet {
	match language.syntax {
		Syntax::Code(spec) => {
			let mut set = ByteSet::EMPTY;
			for prefix in spec.line_comments {
				set = set.with_first_byte_of(prefix);
			}
			for (open, _) in spec.block_comments {
				set = set.with_first_byte_of(open);
			}
			for string in spec.strings {
				set = set.with_first_byte_of(string.open);
			}
			set
		}
		Syntax::Markdown => ByteSet::from_bytes(b"`~"),
		Syntax::Markup => ByteSet::from_bytes(b"<>-\"'"),
		Syntax::Plain => ByteSet::EMPTY,
	}
}

/// The bytes a line must contain before it can possibly change the tokenizer's
/// state.
///
/// Single-line strings are deliberately absent: an unterminated one stops at the
/// line break, so a bare `"` can never carry state to the next line. That is
/// what makes the check worth doing — quotes are everywhere, block comments and
/// multi-line strings are rare.
fn state_bytes_for(language: &Language) -> ByteSet {
	match language.syntax {
		Syntax::Code(spec) => {
			let mut set = ByteSet::EMPTY;
			for (open, close) in spec.block_comments {
				set = set.with_first_byte_of(open).with_first_byte_of(close);
			}
			for string in spec.strings {
				if string.multiline {
					set = set
						.with_first_byte_of(string.open)
						.with_first_byte_of(string.close);
				}
			}
			set
		}
		// Fenced code blocks.
		Syntax::Markdown => ByteSet::from_bytes(b"`~"),
		// `<!--`, `-->`, and an unclosed `<tag` carrying into the next line.
		Syntax::Markup => ByteSet::from_bytes(b"<>-"),
		// Plain text has exactly one state.
		Syntax::Plain => ByteSet::EMPTY,
	}
}

static TABLES: OnceLock<Vec<Tables>> = OnceLock::new();

fn tables() -> &'static [Tables] {
	TABLES.get_or_init(|| {
		LANGUAGES
			.iter()
			.map(|lang| {
				let spec = match lang.syntax {
					Syntax::Code(spec) => spec,
					_ => &CodeSpec::EMPTY,
				};
				Tables {
					keywords: spec.keywords.iter().copied().collect(),
					control: spec.control_keywords.iter().copied().collect(),
					types: spec.types.iter().copied().collect(),
					constants: spec.constants.iter().copied().collect(),
					state_bytes: state_bytes_for(lang),
					scan_bytes: scan_bytes_for(lang),
				}
			})
			.collect()
	})
}

/// Classification of a bare identifier, resolved through the shared tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WordClass {
	Keyword,
	Control,
	Type,
	Constant,
	Other,
}

/// The bytes that could make `language` change tokenizer state on a line.
pub fn state_change_bytes(language: LanguageId) -> ByteSet {
	tables()[language.index()].state_bytes
}

/// The bytes at which the state scanner has to stop and test its patterns.
///
/// Everything else can be stepped over with a single bitmap test instead of a
/// comparison against every comment and string delimiter the language has.
pub fn scan_start_bytes(language: LanguageId) -> ByteSet {
	tables()[language.index()].scan_bytes
}

pub fn classify_word(language: LanguageId, word: &str) -> WordClass {
	let table = &tables()[language.index()];
	if table.constants.contains(word) {
		WordClass::Constant
	} else if table.control.contains(word) {
		WordClass::Control
	} else if table.keywords.contains(word) {
		WordClass::Keyword
	} else if table.types.contains(word) {
		WordClass::Type
	} else {
		WordClass::Other
	}
}

/// Resolves a language from a file name or path.
pub fn language_for_path(path: impl AsRef<Path>) -> LanguageId {
	let path = path.as_ref();
	if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
		if let Some(id) = language_for_filename(name) {
			return id;
		}
	}
	if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
		if let Some(id) = language_for_extension(ext) {
			return id;
		}
	}
	LanguageId::PLAIN_TEXT
}

pub fn language_for_filename(name: &str) -> Option<LanguageId> {
	LANGUAGES
		.iter()
		.position(|lang| {
			lang.filenames
				.iter()
				.any(|candidate| candidate.eq_ignore_ascii_case(name))
		})
		.map(LanguageId)
}

pub fn language_for_extension(ext: &str) -> Option<LanguageId> {
	let ext = ext.trim_start_matches('.');
	LANGUAGES
		.iter()
		.position(|lang| {
			lang.extensions
				.iter()
				.any(|candidate| candidate.eq_ignore_ascii_case(ext))
		})
		.map(LanguageId)
}

pub fn language_by_id(id: &str) -> Option<LanguageId> {
	LANGUAGES.iter().position(|lang| lang.id == id).map(LanguageId)
}

pub fn all_languages() -> impl Iterator<Item = LanguageId> {
	(0..LANGUAGES.len()).map(LanguageId)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn extensions_resolve_to_languages() {
		assert_eq!(language_for_path("src/main.rs").get().id, "rust");
		assert_eq!(language_for_path("a/b/index.TS").get().id, "typescript");
		assert_eq!(language_for_path("style.scss").get().id, "css");
		assert_eq!(language_for_path("script.sh").get().id, "shellscript");
		assert_eq!(language_for_path("notes.unknownext").get().id, "plaintext");
		assert_eq!(language_for_path("noextension").get().id, "plaintext");
	}

	#[test]
	fn well_known_filenames_win_over_extensions() {
		assert_eq!(language_for_path("project/Cargo.lock").get().id, "toml");
		assert_eq!(language_for_path("tsconfig.json").get().id, "json");
	}

	#[test]
	fn windows_style_paths_resolve() {
		assert_eq!(language_for_path(r"C:\projects\app\main.go").get().id, "go");
	}

	#[test]
	fn ids_are_unique_and_resolvable() {
		let mut seen = HashSet::new();
		for lang in LANGUAGES {
			assert!(seen.insert(lang.id), "duplicate language id {}", lang.id);
			assert!(language_by_id(lang.id).is_some());
		}
	}

	#[test]
	fn extensions_are_not_claimed_twice() {
		let mut seen = HashSet::new();
		for lang in LANGUAGES {
			for ext in lang.extensions {
				assert!(
					seen.insert(*ext),
					"extension {ext} claimed by more than one language"
				);
			}
		}
	}

	#[test]
	fn word_classification_uses_language_tables() {
		let rust = language_by_id("rust").unwrap();
		assert_eq!(classify_word(rust, "fn"), WordClass::Keyword);
		assert_eq!(classify_word(rust, "match"), WordClass::Control);
		assert_eq!(classify_word(rust, "usize"), WordClass::Type);
		assert_eq!(classify_word(rust, "true"), WordClass::Constant);
		assert_eq!(classify_word(rust, "banana"), WordClass::Other);

		let python = language_by_id("python").unwrap();
		assert_eq!(classify_word(python, "def"), WordClass::Keyword);
		// `fn` is Rust-only.
		assert_eq!(classify_word(python, "fn"), WordClass::Other);
	}

	#[test]
	fn keyword_lists_have_no_internal_duplicates() {
		for (index, lang) in LANGUAGES.iter().enumerate() {
			if let Syntax::Code(spec) = lang.syntax {
				let mut all = Vec::new();
				all.extend_from_slice(spec.keywords);
				all.extend_from_slice(spec.control_keywords);
				all.extend_from_slice(spec.types);
				all.extend_from_slice(spec.constants);
				let unique: HashSet<_> = all.iter().collect();
				assert_eq!(
					all.len(),
					unique.len(),
					"{} lists a word in more than one category",
					LANGUAGES[index].id
				);
			}
		}
	}

	#[test]
	fn a_line_without_the_state_bytes_can_never_change_state() {
		use crate::tokenizer::{tokenize_line, LineState};

		// Lines built only from characters outside the state set must leave the
		// tokenizer in whatever state it started in. Only states the language can
		// actually reach are meaningful: plain text, for instance, has exactly
		// one, and feeding it a block-comment state would prove nothing.
		fn reachable_states(language: LanguageId) -> Vec<LineState> {
			let mut states = vec![LineState::Normal];
			match language.get().syntax {
				Syntax::Code(spec) => {
					for index in 0..spec.block_comments.len() {
						states.push(LineState::BlockComment(index as u8));
					}
					for (index, string) in spec.strings.iter().enumerate() {
						if string.multiline {
							states.push(LineState::MultilineString(index as u8));
						}
					}
				}
				Syntax::Markdown => states.push(LineState::CodeFence),
				Syntax::Markup => {
					states.push(LineState::InTag);
					states.push(LineState::MarkupComment);
				}
				Syntax::Plain => {}
			}
			states
		}
		let samples = [
			"let value = compute(1, 2);",
			"    // not a block comment",
			"if (a && b) { return 'text'; }",
			"key: \"quoted value\", other: 42",
			"# heading-ish text",
			"日本語のテキストと identifier_1",
			"",
			"          ",
		];

		for language in all_languages() {
			let needles = state_change_bytes(language);
			for sample in samples {
				if sample.bytes().any(|byte| needles.contains(byte)) {
					continue;
				}
				let chars: Vec<char> = sample.chars().collect();
				for state in reachable_states(language) {
					let (_, next) = tokenize_line(language, &chars, state);
					assert_eq!(
						next,
						state,
						"{} changed state on {sample:?} despite containing none of its state bytes",
						language.get().id
					);
				}
			}
		}
	}

	#[test]
	fn state_bytes_cover_the_delimiters_that_span_lines() {
		let rust = language_by_id("rust").unwrap();
		let needles = state_change_bytes(rust);
		assert!(needles.contains(b'/'));
		assert!(needles.contains(b'*'));
		// A plain double quote cannot carry state in Rust, so it stays out.
		assert!(!needles.contains(b'"'));

		let python = language_by_id("python").unwrap();
		// Python's triple quote can, so there it must be in.
		assert!(state_change_bytes(python).contains(b'"'));

		let ts = language_by_id("typescript").unwrap();
		assert!(state_change_bytes(ts).contains(b'`'));

		assert!(state_change_bytes(LanguageId::PLAIN_TEXT).is_empty());
	}

	#[test]
	fn every_language_has_a_comment_or_is_deliberately_without_one() {
		for lang in LANGUAGES {
			if matches!(lang.id, "plaintext" | "markdown" | "html" | "xml") {
				continue;
			}
			assert!(lang.line_comment.is_some(), "{} has no line comment", lang.id);
		}
	}
}
