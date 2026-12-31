import 'dart:io';

import 'package:flutter_rust_bridge_hooks/flutter_rust_bridge_hooks.dart';
import 'package:logging/logging.dart';

const bridgeInputs = [
  '../../.cargo/config.toml',
  '../../Cargo.lock',
  '../../Cargo.toml',
  '../hexane/Cargo.toml',
  '../liquid-app-layout/Cargo.toml',
  '../liquid-app-runtime/Cargo.toml',
  '../liquid-bridge/Cargo.toml',
  '../liquid-bridge-library/Cargo.toml',
  '../liquid-bridge-library/rust-toolchain.toml',
  '../liquid-channel/Cargo.toml',
  '../liquid-core/Cargo.toml',
  '../liquid-storage/Cargo.toml',
  '../../meta-harness/meta-harness-core/Cargo.toml',
  '../../shared/plain-files/Cargo.toml',
  '../../shared/stored-words/Cargo.toml',
  '../../shared/visible-text/Cargo.toml',
];

void main(List<String> args) async {
  await build(args, (input, output) async {
    final mode = bridgeMode(input.config.json, Platform.environment['PATH']!);
    await FlutterRustBridgeNativeAssetsBuilder(
      cratePath: '../liquid-bridge-library',
      buildMode: mode,
      features: bridgeFeatures(mode),
      extraCargoBuildArgs: const ['--locked'],
      extraCargoEnvironmentVariables: {
        if (!input.config.linkingEnabled && mode == .release)
          'CARGO_PROFILE_RELEASE_LTO': 'false',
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

List<String> bridgeFeatures(FlutterRustBridgeBuildMode mode) => [
  if (mode == FlutterRustBridgeBuildMode.debug) 'test-harness',
];

FlutterRustBridgeBuildMode bridgeMode(
  Map<String, Object?> config,
  String path,
) {
  final code = switch (config) {
    {
      'linking_enabled': false,
      'extensions': {'code_assets': final Map<String, Object?> code},
    } =>
      code,
    _ => const <String, Object?>{},
  };
  final forTests = switch (code['target_os']) {
    'linux' => !code.containsKey('c_compiler'),
    'macos' => !path.contains('/Contents/Developer/'),
    _ => false,
  };
  return forTests ? .debug : .release;
}

Logger buildLog(StringSink sink) => .detached('liquid_bridge')
  ..level = .INFO
  ..onRecord.listen(sink.writeln);
