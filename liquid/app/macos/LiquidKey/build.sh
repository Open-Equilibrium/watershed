#!/bin/sh
set -eu
app="$TARGET_BUILD_DIR/$CONTENTS_FOLDER_PATH/Library/LoginItems/LiquidKey.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS"

set --
for arch in $ARCHS; do set -- "$@" -arch "$arch"; done
echo 'int main(void) { return 0; }' > "$DERIVED_FILE_DIR/LiquidKey.c"
xcrun --sdk macosx clang "$@" "-mmacosx-version-min=$MACOSX_DEPLOYMENT_TARGET" \
    -o "$app/Contents/MacOS/LiquidKey" "$DERIVED_FILE_DIR/LiquidKey.c"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleExecutable</key>
	<string>LiquidKey</string>
	<key>CFBundleIdentifier</key>
	<string>$PRODUCT_BUNDLE_IDENTIFIER.key</string>
	<key>CFBundleName</key>
	<string>Liquid Key</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>LSBackgroundOnly</key>
	<true/>
	<key>LSMinimumSystemVersion</key>
	<string>$MACOSX_DEPLOYMENT_TARGET</string>
</dict>
</plist>
PLIST

if [ "${CODE_SIGNING_ALLOWED:-YES}" = YES ]; then
    identity="${EXPANDED_CODE_SIGN_IDENTITY:--}"
    set -- --force --sign "$identity"
    if [ "${ENABLE_HARDENED_RUNTIME:-NO}" = YES ]; then set -- "$@" --options runtime; fi
    if [ "$identity" != - ]; then set -- "$@" --timestamp; fi
    eval "set -- \"\$@\" ${OTHER_CODE_SIGN_FLAGS:-}"
    codesign "$@" "$app"
fi
