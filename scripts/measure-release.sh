#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
node scripts/install-viewers.mjs
cargo build --locked --release -p liquid-core --example pipeline_observe --example joined_observe
examples="$CARGO_TARGET_DIR/release/examples"
/usr/bin/time -l "$examples/pipeline_observe" --table
/usr/bin/time -l "$examples/pipeline_observe"
/usr/bin/time -l "$examples/joined_observe"
cd liquid/app
flutter pub get --enforce-lockfile
for workload in typing_latency file_typing composer_typing chat_scroll seam_scroll diagram latex
do
  flutter drive -d macos --profile --driver=benchmarks/driver.dart --target="benchmarks/$workload.dart"
done
