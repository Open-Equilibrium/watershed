import 'package:flutter_test/flutter_test.dart';

import '../hook/build.dart';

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
