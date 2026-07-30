#!/usr/bin/env bash
#
# Builds Code-OSS Rust from source and installs it on this Mac:
#
#   * "Code-OSS Rust.app" in ~/Applications, launchable from Spotlight
#   * a `code-rs` command on your PATH
#
# Building locally rather than downloading a binary is deliberate: an unsigned
# binary fetched from the internet is quarantined by Gatekeeper and refuses to
# start, while one you compiled yourself just runs.
#
#   curl -fsSL <raw-url>/install-macos.sh | bash
# or
#   cd code-rs && ./scripts/install-macos.sh

set -euo pipefail

APP_NAME="Code-OSS Rust"
APPLICATIONS="${HOME}/Applications"
BIN_DIR="${HOME}/.local/bin"

say() { printf '\033[1;34m==>\033[0m %s\n' "$*"; }
die() { printf '\033[1;31merror:\033[0m %s\n' "$*" >&2; exit 1; }

[ "$(uname -s)" = "Darwin" ] || die "this installer is for macOS; on Linux or Windows run 'cargo build --release'"

# --- the linker ------------------------------------------------------------
# Rust compiles on its own but links with clang from the Command Line Tools.
# Without them the build dies deep in a cargo error about a missing `cc`, so
# check up front and say what to do about it.
if ! xcode-select -p >/dev/null 2>&1; then
	printf '\033[1;31merror:\033[0m %s\n' "Xcode Command Line Tools are missing (they provide the linker)." >&2
	echo >&2
	echo "  Install them, wait for the download to finish, then re-run this script:" >&2
	echo >&2
	echo "      xcode-select --install" >&2
	echo >&2
	exit 1
fi

# --- toolchain -------------------------------------------------------------
if ! command -v cargo >/dev/null 2>&1; then
	# rustup puts cargo here before the shell has been restarted.
	if [ -f "${HOME}/.cargo/env" ]; then
		# shellcheck disable=SC1091
		. "${HOME}/.cargo/env"
	fi
fi

if ! command -v cargo >/dev/null 2>&1; then
	say "Rust is not installed. Installing it with rustup…"
	curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs | sh -s -- -y --no-modify-path
	# shellcheck disable=SC1091
	. "${HOME}/.cargo/env"
fi
command -v cargo >/dev/null 2>&1 || die "cargo is still not on PATH; open a new terminal and re-run"

# --- locate the workspace --------------------------------------------------
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]:-$0}")" && pwd)"
WORKSPACE="$(dirname "$SCRIPT_DIR")"

if [ ! -f "${WORKSPACE}/Cargo.toml" ]; then
	# Being piped from curl: fetch the sources first.
	WORKSPACE="${TMPDIR:-/tmp}/code-rs-build/code-rs"
	say "Fetching the sources into ${WORKSPACE}…"
	rm -rf "${TMPDIR:-/tmp}/code-rs-build"
	mkdir -p "${TMPDIR:-/tmp}/code-rs-build"
	git clone --depth 1 --single-branch --branch claude/vscode-oss-rust-rewrite-ryf1z4 \
		https://github.com/MichitoSugawara/vscode.git "${TMPDIR:-/tmp}/code-rs-build/vscode"
	WORKSPACE="${TMPDIR:-/tmp}/code-rs-build/vscode/code-rs"
fi

# --- build -----------------------------------------------------------------
say "Building (a few minutes the first time, seconds after that)…"
( cd "$WORKSPACE" && cargo build --release --bin code-rs )

BINARY="${WORKSPACE}/target/release/code-rs"
[ -x "$BINARY" ] || die "the build did not produce $BINARY"

VERSION="$("$BINARY" --version | awk '{print $2}')"

# --- install ---------------------------------------------------------------
say "Creating ${APP_NAME}.app…"
mkdir -p "$APPLICATIONS"
"${WORKSPACE}/scripts/bundle-macos.sh" "$BINARY" "$APPLICATIONS" "$VERSION" >/dev/null

say "Linking the 'code-rs' command into ${BIN_DIR}…"
mkdir -p "$BIN_DIR"
ln -sf "${APPLICATIONS}/${APP_NAME}.app/Contents/MacOS/code-rs" "${BIN_DIR}/code-rs"

echo
say "Installed."
echo "    App:     ${APPLICATIONS}/${APP_NAME}.app   (open it from Spotlight)"
echo "    Command: ${BIN_DIR}/code-rs"
echo

case ":${PATH}:" in
	*":${BIN_DIR}:"*) ;;
	*)
		echo "  ${BIN_DIR} is not on your PATH yet. Add it with:"
		echo
		echo "      echo 'export PATH=\"\$HOME/.local/bin:\$PATH\"' >> ~/.zshrc && exec zsh"
		echo
		;;
esac

echo "  Try it:"
echo "      open -a \"${APP_NAME}\""
echo "      code-rs ~/some/project"
echo "      code-rs --tui ~/some/project     # terminal UI"
echo
