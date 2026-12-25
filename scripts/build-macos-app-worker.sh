#!/bin/sh
set -eu
root="$PROJECT_DIR/../../.."
target_dir="${CARGO_TARGET_DIR:-$root/target}"
programs="$TARGET_BUILD_DIR/$EXECUTABLE_FOLDER_PATH"
helpers="$TARGET_BUILD_DIR/$CONTENTS_FOLDER_PATH/Helpers"
mkdir -p "$helpers"

if ! (cd "$root/liquid/app/assets/office" && shasum -a 256 -c --status engine/installed.txt); then
    echo "error: the pinned viewers are missing or changed: run node scripts/install-viewers.mjs" >&2
    exit 1
fi
case " $ARCHS " in
    *" arm64 "*)
        if ! (cd "$root/liquid/liquid-model-runtime/engine" && shasum -a 256 -c --status built.txt); then
            echo "error: llama.cpp is missing or changed: run node scripts/build-llama.mjs" >&2
            exit 1
        fi ;;
esac

ship() {
    target="$1/$3"
    package=$2
    binary=$3
    features=${4:+--features $4}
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

ship "$programs" liquid-app-runtime liquid-app-worker worker
ship "$helpers" liquid-model-runtime liquid-model-worker worker
ship "$programs" liquid-cli liq
