import 'dart:io';

import 'package:flutter_rust_bridge_hooks/flutter_rust_bridge_hooks.dart';
import 'package:logging/logging.dart';

const bridgeInputs = [
  '../../.cargo/config.toml',
  '../../Cargo.lock',
  '../../Cargo.toml',
  '../liquid-app-layout/Cargo.toml',
  '../liquid-app-runtime/Cargo.toml',
  '../liquid-bridge/Cargo.toml',
  '../liquid-bridge/rust-toolchain.toml',
  '../liquid-channel/Cargo.toml',
  '../liquid-core/Cargo.toml',
  '../liquid-storage/Cargo.toml',
  '../../meta-harness/meta-harness-core/Cargo.toml',
  '../../shared/visible-text/Cargo.toml',
];

void main(List<String> args) async {
  await build(args, (input, output) async {
    await FlutterRustBridgeNativeAssetsBuilder(
      cratePath: '../liquid-bridge',
      extraCargoBuildArgs: const ['--locked'],
      extraCargoEnvironmentVariables: {
        'CARGO_TARGET_DIR': input.packageRoot
            .resolve('../../target')
            .toFilePath(),
      },
    ).run(input: input, output: output, logger: buildLog(stdout));
    output.dependencies.addAll([
      for (final file in bridgeInputs) input.packageRoot.resolve(file),
    ]);
  });
}

Logger buildLog(StringSink sink) => .detached('liquid_bridge')
  ..level = .INFO
  ..onRecord.listen(sink.writeln);
