#!/bin/sh
set -eu
root="$PROJECT_DIR/../../.."
destination="$TARGET_BUILD_DIR/$EXECUTABLE_FOLDER_PATH"
worker="$destination/liquid-app-worker"

rm -f "$worker"
set --
for arch in $ARCHS; do
    case "$arch" in
        arm64) triple=aarch64-apple-darwin ;;
        x86_64) triple=x86_64-apple-darwin ;;
        *) echo "no Rust target for the App worker on $arch" >&2; exit 1 ;;
    esac
    cargo build --release --locked --manifest-path "$root/Cargo.toml" \
        -p liquid-app-runtime --bin liquid-app-worker --target "$triple"
    set -- "$@" "$root/target/$triple/release/liquid-app-worker"
done
if [ "$#" -eq 1 ]; then
    cp "$1" "$worker"
else
    lipo -create "$@" -output "$worker"
fi

if [ "${CODE_SIGNING_ALLOWED:-YES}" = YES ]; then
    identity="${EXPANDED_CODE_SIGN_IDENTITY:--}"
    set -- --force --sign "$identity" --identifier "${PRODUCT_BUNDLE_IDENTIFIER:-org.openequilibrium.liquid}.app-worker"
    if [ "${ENABLE_HARDENED_RUNTIME:-NO}" = YES ]; then set -- "$@" --options runtime; fi
    if [ "$identity" != - ]; then set -- "$@" --timestamp; fi
    eval "set -- \"\$@\" ${OTHER_CODE_SIGN_FLAGS:-}"
    codesign "$@" "$worker"
fi
