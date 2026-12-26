import 'dart:io';

import 'package:code_assets/code_assets.dart';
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

const testBuild = [
  'build',
  '--locked',
  '--workspace',
  '--all-features',
  '--lib',
  '--bin=liquid-app-worker',
];

void main(List<String> args) async {
  await build(args, (input, output) async {
    final root = input.packageRoot.resolve('../../');
    final target = input.packageRoot.resolve('../../target/');
    final log = buildLog(stdout);
    if (bridgeMode(input.config.json, Platform.environment['PATH']!) ==
        .debug) {
      await buildForTests(input, output, root, target, log);
    } else {
      await FlutterRustBridgeNativeAssetsBuilder(
        cratePath: '../liquid-bridge',
        extraCargoBuildArgs: const ['--locked'],
        extraCargoEnvironmentVariables: {
          'CARGO_TARGET_DIR': target.toFilePath(),
        },
      ).run(input: input, output: output, logger: log);
    }
    output.dependencies.addAll([
      for (final file in bridgeInputs) input.packageRoot.resolve(file),
    ]);
  });
}

Future<void> buildForTests(
  BuildInput input,
  BuildOutputBuilder output,
  Uri root,
  Uri target,
  Logger log,
) async {
  final pin = File.fromUri(root.resolve('rust-toolchain.toml'));
  final channel = RegExp(r'channel = "(.+)"')
      .firstMatch(pin.readAsStringSync())![1]!;
  log.info('Building the bridge and the App worker as the Rust tests do');
  final cargo = await Process.start(
    'rustup',
    ['run', channel, 'cargo', ...testBuild],
    workingDirectory: root.toFilePath(),
    environment: {'CARGO_TARGET_DIR': target.toFilePath()},
    mode: .inheritStdio,
  );
  if (await cargo.exitCode != 0) {
    throw BuildError(message: 'the bridge does not build');
  }
  final library = input.config.code.targetOS.dylibFileName('liquid_bridge');
  final folder = target.resolve('debug/');
  output.assets.code.add(
    CodeAsset(
      package: input.packageName,
      name: 'src/rust/frb_generated.io.dart',
      linkMode: DynamicLoadingBundled(),
      file: folder.resolve(library),
    ),
  );
  output.dependencies.addAll([
    for (final list in ['libliquid_bridge.d', 'liquid-app-worker.d'])
      ...sources(File.fromUri(folder.resolve(list)).readAsStringSync()),
  ]);
}

Iterable<Uri> sources(String list) =>
    RegExp(r'(?:\\ |\S)+')
        .allMatches(list.substring(list.indexOf(': ') + 2))
        .map((path) => .file(path[0]!.replaceAll(r'\ ', ' ')));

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
