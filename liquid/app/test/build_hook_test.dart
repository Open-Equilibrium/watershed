import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import '../hook/build.dart';

const _rustup = r"""#!/bin/sh
[ "$1" = run ] || exit 0
echo "$*" >> "$(dirname "$0")/asked"
folder=debug
while [ $# -gt 0 ]; do
  case "$1" in --release) folder=release ;; --target) triple="$2/" ;; esac
  shift
done
out="$CARGO_TARGET_DIR/$triple$folder"
mkdir -p "$out"
for name in libliquid_bridge.dylib libliquid_bridge.so liquid-app-worker; do echo > "$out/$name"; done
for name in libliquid_bridge liquid-app-worker; do echo "$out/$name: $0" > "$out/$name.d"; done
""";

Future<({String asked, String library})> _built({
  required bool linking,
  required bool compiler,
  String path = '',
}) async {
  final root = Directory(
    Directory.systemTemp.createTempSync().resolveSymbolicLinksSync(),
  );
  addTearDown(() => root.deleteSync(recursive: true));
  final app = Directory('${root.path}/liquid/app')..createSync(recursive: true);
  for (final file in [
    'rust-toolchain.toml',
    'liquid/liquid-bridge/Cargo.toml',
    'liquid/liquid-bridge/rust-toolchain.toml',
  ]) {
    File('${root.path}/$file').parent.createSync(recursive: true);
    File('../../$file').copySync('${root.path}/$file');
  }
  final bin = Directory('${root.path}/bin')..createSync();
  final rustup = File('${bin.path}/rustup')..writeAsStringSync(_rustup);
  await Process.run('chmod', ['+x', rustup.path]);
  final input = File('${root.path}/input.json')
    ..writeAsStringSync(
      jsonEncode({
        'assets': <String, Object?>{},
        'config': {
          'build_asset_types': ['code_assets/code'],
          'extensions': {
            'code_assets': {
              if (compiler)
                'c_compiler': {
                  'ar': '/usr/bin/ar',
                  'cc': '/usr/bin/cc',
                  'ld': '/usr/bin/ld',
                },
              'link_mode_preference': 'dynamic',
              if (Platform.isMacOS) 'macos': {'target_version': 13},
              'target_architecture': Platform.isMacOS ? 'arm64' : 'x64',
              'target_os': Platform.operatingSystem,
            },
          },
          'linking_enabled': linking,
        },
        'out_dir_shared': '${root.path}/shared/',
        'out_file': '${root.path}/output.json',
        'package_name': 'liquid',
        'package_root': '${app.path}/',
        'user_defines': <String, Object?>{},
      }),
    );
  Directory('${root.path}/shared').createSync();
  final sdk = '${Platform.environment['FLUTTER_ROOT']}/bin/cache/dart-sdk';
  final ran = await Process.run(
    '$sdk/bin/dart',
    ['hook/build.dart', '--config=${input.path}'],
    environment: {'PATH': '${bin.path}:/usr/bin:/bin$path'},
  );
  expect(ran.exitCode, 0, reason: '${ran.stdout}${ran.stderr}');
  final output = File('${root.path}/output.json').readAsStringSync();
  return (
    asked: File('${bin.path}/asked').readAsStringSync(),
    library: RegExp(r'"[^"]*/target/([^"]*)"').firstMatch(output)![1]!,
  );
}

void main() {
  test('the build log leaves out the environment the Rust builder lists', () {
    final log = StringBuffer();
    buildLog(log)
      ..config({'GH_TOKEN': 'not-for-logs'})
      ..info('Running cargo build');

    expect(log.toString(), contains('Running cargo build'));
    expect(log.toString(), isNot(contains('not-for-logs')));
  });

  test('the sources of a build are read with their spaces', () {
    expect(
      sources('/t/lib.dylib: /a/lib.rs /a/two\\ words.rs\n')
          .map((file) => file.path),
      ['/a/lib.rs', '/a/two%20words.rs'],
    );
  });

  test('no app build asks for or ships what the tests build', () async {
    final forTests = await _built(linking: false, compiler: Platform.isMacOS);
    expect(forTests.asked, contains('--all-features'));
    expect(forTests.library, startsWith('debug/'));

    for (final app in [
      await _built(
        linking: false,
        compiler: true,
        path: ':/Applications/Xcode.app/Contents/Developer/usr/bin',
      ),
      await _built(linking: true, compiler: Platform.isMacOS),
    ]) {
      expect(app.asked, contains('--release'));
      expect(app.asked, isNot(contains('features')));
      expect(app.asked, isNot(contains('--workspace')));
      expect(app.library, contains('/release/'));
    }
  });

  test('only flutter test compiles the bridge without optimization', () {
    const shell = '/usr/bin:/bin';
    const xcode = '/Applications/Xcode.app/Contents/Developer/usr/bin:/usr/bin';
    const compiler = {'cc': '/usr/bin/clang'};
    String mode(
      String os, {
      Object? compiler,
      String path = shell,
      bool linking = false,
    }) => bridgeMode({
      'linking_enabled': linking,
      'extensions': {
        'code_assets': {'target_os': os, 'c_compiler': ?compiler},
      },
    }, path).name;

    expect(mode('linux'), 'debug');
    expect(mode('macos', compiler: compiler), 'debug');

    expect(mode('linux', compiler: compiler), 'release');
    expect(mode('macos', compiler: compiler, path: xcode), 'release');
    for (final os in ['linux', 'macos', 'windows', 'ios', 'android']) {
      expect(mode(os, linking: true), 'release', reason: os);
    }
    for (final os in ['windows', 'ios', 'android']) {
      expect(mode(os), 'release', reason: os);
    }
  });
}
