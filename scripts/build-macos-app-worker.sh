#!/bin/sh
set -eu
root="$PROJECT_DIR/../../.."
target_dir="${CARGO_TARGET_DIR:-$root/target}"
destination="$TARGET_BUILD_DIR/$EXECUTABLE_FOLDER_PATH"

pinned=$(cat "$root/liquid/office.lock" "$root/scripts/install-office-viewer.mjs" | shasum -a 256 | cut -d " " -f 1)
if [ "$(cat "$root/liquid/app/assets/office/engine/installed.txt" 2>/dev/null)" != "$pinned" ]; then
    echo "error: the pinned Office viewer is missing: run node scripts/install-office-viewer.mjs" >&2
    exit 1
fi

ship() {
    package=$1
    binary=$2
    features=${3:+--features $3}
    target="$destination/$binary"
    rm -f "$target"
    set --
    for arch in $ARCHS; do
        case "$arch" in
            arm64) triple=aarch64-apple-darwin ;;
            x86_64) triple=x86_64-apple-darwin ;;
            *) echo "no Rust target for $binary on $arch" >&2; exit 1 ;;
        esac
        built="$target_dir/$triple/release/$binary"
        rm -f "$built"
        cargo build --release --locked --manifest-path "$root/Cargo.toml" \
            -p "$package" --bin "$binary" $features --target "$triple"
        if [ ! -x "$built" ]; then
            echo "cargo did not build $built" >&2
            exit 1
        fi
        set -- "$@" "$built"
    done
    if [ "$#" -eq 1 ]; then
        cp "$1" "$target"
    else
        lipo -create "$@" -output "$target"
    fi

    if [ "${CODE_SIGNING_ALLOWED:-YES}" = YES ]; then
        identity="${EXPANDED_CODE_SIGN_IDENTITY:--}"
        set -- --force --sign "$identity" --identifier "${PRODUCT_BUNDLE_IDENTIFIER:-org.openequilibrium.liquid}.$binary"
        if [ "${ENABLE_HARDENED_RUNTIME:-NO}" = YES ]; then set -- "$@" --options runtime; fi
        if [ "$identity" != - ]; then set -- "$@" --timestamp; fi
        eval "set -- \"\$@\" ${OTHER_CODE_SIGN_FLAGS:-}"
        codesign "$@" "$target"
    fi
}

ship liquid-app-runtime liquid-app-worker worker
ship liquid-cli liq
