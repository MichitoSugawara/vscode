#!/usr/bin/env bash
#
# Wraps the code-rs binary in a macOS .app bundle so it can be launched from
# Finder, Spotlight and the Dock like any other application.
#
#   ./bundle-macos.sh <binary> <output-dir> [version]
#
# Kept separate from the installer so continuous integration can bundle a
# universal binary it built elsewhere.

set -euo pipefail

BINARY="${1:?usage: bundle-macos.sh <binary> <output-dir> [version]}"
OUTPUT_DIR="${2:?usage: bundle-macos.sh <binary> <output-dir> [version]}"
VERSION="${3:-0.1.0}"

APP_NAME="Code-OSS Rust"
BUNDLE="${OUTPUT_DIR}/${APP_NAME}.app"

if [ ! -f "$BINARY" ]; then
	echo "error: no binary at $BINARY" >&2
	exit 1
fi

rm -rf "$BUNDLE"
mkdir -p "$BUNDLE/Contents/MacOS" "$BUNDLE/Contents/Resources"

cp "$BINARY" "$BUNDLE/Contents/MacOS/code-rs"
chmod +x "$BUNDLE/Contents/MacOS/code-rs"

cat > "$BUNDLE/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleName</key>
	<string>${APP_NAME}</string>
	<key>CFBundleDisplayName</key>
	<string>${APP_NAME}</string>
	<key>CFBundleIdentifier</key>
	<string>dev.code-rs.editor</string>
	<key>CFBundleExecutable</key>
	<string>code-rs</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>${VERSION}</string>
	<key>CFBundleVersion</key>
	<string>${VERSION}</string>
	<key>LSMinimumSystemVersion</key>
	<string>10.15</string>
	<key>NSHighResolutionCapable</key>
	<true/>
	<key>NSSupportsAutomaticGraphicsSwitching</key>
	<true/>
	<key>CFBundleDocumentTypes</key>
	<array>
		<dict>
			<key>CFBundleTypeName</key>
			<string>Text Document</string>
			<key>CFBundleTypeRole</key>
			<string>Editor</string>
			<key>LSItemContentTypes</key>
			<array>
				<string>public.plain-text</string>
				<string>public.source-code</string>
			</array>
		</dict>
	</array>
</dict>
</plist>
PLIST

echo "$BUNDLE"
