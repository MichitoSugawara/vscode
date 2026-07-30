# Code-OSS Rust (`code-rs`)

A code editor in the shape of VS Code, written in Rust. One binary, no runtime,
no Node, no Electron — it opens a native window on **macOS**, **Windows** and
**Linux**, and falls back to a full terminal UI when there is no display.

```
 token.rs
   1 //! Token kinds produced by the tokenizers.
   2
   3 /// A classified span of a single line. `start`/`end` are `char` columns.
   4 #[derive(Clone, Copy, Debug, PartialEq, Eq)]
   5 pub struct Token {
   6     pub start: usize,
   7     pub end: usize,
   8     pub kind: TokenKind,
   9 }
 crates/syntax/src/token.rs        Ln 1, Col 1  Tab Size: 4  LF  UTF-8  Rust
```

## Scope — read this first

This is **not** a complete port of VS Code. VS Code is ~2 million lines of
TypeScript; what is here is a faithful rewrite of the parts that make it an
*editor*, laid out along the same architectural seams so the rest can be added
incrementally.

**Implemented**

- Rope-backed text buffers with correct UTF-8 handling, CRLF/LF preservation and
  BOM round-tripping
- Multi-cursor editing, the full movement/selection command set, auto-indent,
  auto-closing pairs, comment toggling and the line commands
- Undo/redo with typing-run coalescing and cursor restoration
- Incremental syntax highlighting for 17 languages, plus Dark+/Light+ themes
- Find & replace with regex and capture-group substitution; find-in-files across
  a workspace
- File explorer, editor tabs, dirty tracking, atomic saves
- Command palette, quick open, go-to-line and the theme picker, all with fuzzy
  matching
- `settings.json` and `keybindings.json` in JSONC, with per-platform defaults and
  chord support
- Session restore (open folder, open files, layout)
- Two front-ends over one shared workbench: egui/eframe window and a
  ratatui/crossterm terminal UI

**Not implemented** (and deliberately out of scope for this pass)

- The extension host and the extension API — no marketplace, no extensions
- Language servers, IntelliSense, refactorings, the debugger (DAP)
- The integrated terminal, SCM/git integration, notebooks, settings UI, the
  remote/server story, and the web build

Where a VS Code behaviour was simplified, the code says so in a comment rather
than pretending otherwise.

## Installing on macOS

Two things trip people up, so both are worth stating before the commands:

1. **The code lives on the `claude/vscode-oss-rust-rewrite-ryf1z4` branch, not
   `main`.** Cloning the default branch gets you the TypeScript VS Code tree and
   no `code-rs/` directory at all.
2. **Xcode Command Line Tools must be installed** — Rust compiles by itself but
   links with clang from the Tools. `xcode-select --install` if you have never
   done it; the installer checks and tells you.

Beyond that macOS needs nothing: no Homebrew packages, no system libraries.

One command then builds it and installs `Code-OSS Rust.app` into
`~/Applications` plus a `code-rs` command on your PATH, fetching Rust first if
you do not have it:

```bash
# --depth 1 matters: the full VS Code history is well over a gigabyte.
git clone --depth 1 --single-branch \
    --branch claude/vscode-oss-rust-rewrite-ryf1z4 \
    https://github.com/MichitoSugawara/vscode.git
cd vscode/code-rs
./scripts/install-macos.sh
```

The first build compiles the dependency tree and takes a few minutes; after
that it is seconds.

Then open it from Spotlight, or:

```bash
code-rs ~/some/project        # window
code-rs --tui ~/some/project  # terminal
```

Building locally is the recommended route, and not only out of caution: a binary
downloaded from the internet is unsigned, so macOS quarantines it and refuses to
launch. If you would rather take a prebuilt `.zip` from the
[releases page](https://github.com/MichitoSugawara/vscode/releases), clear the
flag after unzipping:

```bash
xattr -dr com.apple.quarantine "Code-OSS Rust.app"
open "Code-OSS Rust.app"
```

Both Apple silicon and Intel are covered — the release build is a universal
binary.

## Building and running

Requires a stable Rust toolchain (1.82+).

```bash
cd code-rs
cargo build --release
```

On Linux the windowing stack needs development headers:

```bash
sudo apt-get install -y libgtk-3-dev libxkbcommon-dev libwayland-dev \
    libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libgl1-mesa-dev
```

macOS and Windows need nothing beyond the toolchain.

```bash
# Open a window on the current folder
cargo run --release -- .

# Open specific files
cargo run --release -- src/main.rs README.md

# Terminal UI (also the automatic fallback over SSH)
cargo run --release -- --tui .

# Jump straight to a line
cargo run --release -- --goto 120 src/main.rs

# Render one frame to stdout — no TTY, no display needed
cargo run --release -- --screenshot 100x30 src/main.rs

# Where do settings live on this machine?
cargo run --release -- --config-path
```

The binary is `target/release/code-rs` (`code-rs.exe` on Windows) and is
self-contained.

## Architecture

Each crate maps onto the VS Code layer it replaces. Dependencies only ever point
downwards, and nothing below `tui`/`gui` knows that rendering exists.

| Crate | VS Code counterpart | Responsibility |
| --- | --- | --- |
| `code-rs-text` | `vs/editor/common/model` | Rope buffer, positions, edits, undo history |
| `code-rs-syntax` | `vs/editor/common/languages` + themes | Languages, incremental tokenizer, bracket matching, colours |
| `code-rs-editor` | `vs/editor/common/cursor` | Cursors, editing commands, find/replace, viewport |
| `code-rs-fs` | `vs/platform/files` | Paths, file I/O, explorer tree, search, watching |
| `code-rs-config` | `vs/platform/configuration` | JSONC settings, keybindings, config locations |
| `code-rs-workbench` | `vs/workbench` | Editor groups, commands, palette, session state |
| `code-rs-tui` | — | Terminal front-end (ratatui + crossterm) |
| `code-rs-gui` | `vs/workbench/electron-*` | Window front-end (egui + eframe, OpenGL) |
| `code-rs` (app) | `src/main.ts` | CLI, startup, front-end selection |

The split is what makes the two front-ends possible: `workbench` owns every
behaviour and every decision, and the front-ends only translate input events in
and pixels out. Any behaviour tested once is correct in both.

### Cross-platform specifics

The three platforms differ in more places than they look, and each one is
handled in exactly one spot:

- **Line endings** — the buffer normalises to `\n` internally and restores the
  file's original sequence on save, so a Windows file stays CRLF and line/column
  arithmetic stays identical everywhere (`text/buffer.rs`)
- **Path comparison** — case-insensitive on Windows and macOS, sensitive on
  Linux; every comparison goes through `fs/path.rs`
- **Modifiers** — bindings are written with `mod+`, which resolves to Command on
  macOS and Control elsewhere (`config/keybinding.rs`)
- **Config location** — `%APPDATA%`, `~/Library/Application Support` or
  `$XDG_CONFIG_HOME` (`config/paths.rs`)
- **Atomic saves** — write to a sibling temp file then rename, which replaces the
  destination on all three platforms (`fs/file.rs`)

## Key bindings

`mod` is <kbd>Cmd</kbd> on macOS and <kbd>Ctrl</kbd> elsewhere. The full table
lives in `crates/config/src/keybinding.rs` and can be overridden in
`keybindings.json`.

| Keys | Command |
| --- | --- |
| `mod+P` / `mod+shift+P` | Go to file / Show all commands |
| `mod+G` | Go to line |
| `mod+N` `mod+S` `mod+W` | New / Save / Close editor |
| `mod+F` `mod+H` `F3` | Find / Replace / Find next |
| `mod+shift+F` | Find in files |
| `mod+D` | Add selection to next match |
| `mod+/` | Toggle line comment |
| `alt+↑/↓` | Move line up/down |
| `shift+alt+↑/↓` | Copy line up/down |
| `mod+alt+↑/↓` | Add cursor above/below |
| `mod+shift+K` | Delete line |
| `mod+B` | Toggle side bar |
| `mod+K mod+T` | Colour theme (a chord) |

## Configuration

`settings.json` is JSONC — comments and trailing commas are fine — and uses the
same keys as VS Code:

```jsonc
{
  // Two-space indentation, unless the file says otherwise
  "editor": {
    "tabSize": 2,
    "detectIndentation": true,
    "fontSize": 14
  },
  "files.trimTrailingWhitespace": true,
  "workbench.colorTheme": "Light+",
  "files.exclude": ["**/*.log"],
}
```

Run `code-rs --config-path` to see where the files live on your machine.
`CODE_RS_HOME` overrides the whole directory, which makes portable installs and
sandboxed tests possible.

## Performance

Rust is here for one reason: the editor core is CPU- and memory-bound work on
every keystroke, and that is where a native language pays. The claim is only
worth making with numbers, so the numbers are committed:

```bash
cargo run --release -p code-rs-bench
```

The suite times what the editor really does on a keystroke or a frame, against a
200,000-line document, and marks anything that misses a 60 Hz frame. `setup` is
excluded from every measurement — an earlier version of the harness timed its
own fixtures and made a 12 µs keystroke look like 40 ms.

**Where it stands** (200k lines / 8.4 MB, release build):

| Operation | Per op | vs. 16.67 ms frame |
| --- | ---: | --- |
| type a character | 11.7 µs | 1400× headroom |
| type with 100 cursors | 783 µs | 21× headroom |
| move the cursor | 3.5 µs | 4754× headroom |
| undo a 2000-character run | 13.2 µs | 1263× headroom |
| scroll (warm tokenization) | 82.7 µs | 202× headroom |
| find next | 20.8 µs | 803× headroom |
| bracket match | 6.3 µs | 2643× headroom |
| jump into a cold document | 11.6 ms | fits |

**What measuring actually changed.** Every one of these was found by running the
suite, not by guessing:

| Fix | Before | After |
| --- | ---: | ---: |
| Load a 48 MB file — three redundant copies of the text | 347 ms / 207 MB | 122 ms / 109 MB |
| Cold jump — a rope tree descent per line | 187 ms | 11.6 ms |
| Find-all — whole document flattened, two tree descents per match | 153 ms | 10.3 ms |
| Find next | 373 µs | 20.8 µs |
| Jump to the end of a 1M-line file | 937 ms | 267 ms |

The cold-jump path is worth explaining, because it is the one place the
architecture had to change rather than the code. Tokenization is stateful: to
colour line 100,000 you need the state left by line 99,999, so a jump into a
large file means walking everything before it. Three things now make that cheap:

1. lines are walked with one sequential pass instead of a tree descent each;
2. a line containing none of the language's *state bytes* cannot change the
   state and is skipped without being looked at further — `"` is excluded for
   languages where an unterminated string stops at the line break, which is what
   makes the check pay;
3. the lines that survive are scanned for **state only**, never tokenized into
   vectors that would be thrown away, and that scan skips over any byte that
   cannot begin a comment or a literal.

Steps 2 and 3 are a second implementation of the tokenizer's state machine, so
they are held against the real one by tests that compare the two across every
language, every reachable start state, a corpus of awkward lines, and whole
documents. A fast path that can silently disagree with the slow one is worse
than no fast path.

**For honesty, the parts that are not fast:** tokenizing an entire 200k-line
document in one call takes ~450 ms. The editor never does this — it tokenizes
viewports — but the number is in the suite rather than hidden. And the memory
measurement above is the one that first came out *worse* than a naive
`readFileSync` in Node; the three redundant copies were mine, not Rust's.

## Tests

462 tests, covering everything from rope arithmetic to rendered terminal frames.

```bash
cargo test --workspace          # everything
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

| Crate | Lines | Tests |
| --- | --- | --- |
| `text` | 1,729 | 47 |
| `syntax` | 2,741 | 51 |
| `editor` | 2,998 | 97 |
| `fs` | 1,410 | 52 |
| `config` | 1,187 | 43 |
| `workbench` | 3,016 | 88 |
| `tui` | 1,271 | 32 |
| `gui` | 1,087 | 25 |
| `app` | 397 | 11 |
| `bench` | 470 | 6 |

The terminal front-end renders into an in-memory backend, so the UI tests assert
on real rendered output — syntax colours in specific cells, the selection
highlight, gutter numbering, the palette overlay — rather than on mocks. The GUI
keeps its pixel arithmetic and input mapping in plain functions
(`gui/src/metrics.rs`, `gui/src/input.rs`) so those are tested without a window.

## Continuous integration

`.github/workflows/code-rs.yml` builds and tests on Linux, both macOS
architectures and Windows, and separately cross-checks
`x86_64-pc-windows-msvc`, `aarch64-apple-darwin` and `x86_64-apple-darwin` from
Linux so platform-specific mistakes surface on every push.

## Licence

MIT, matching the Code-OSS project this lives alongside.
