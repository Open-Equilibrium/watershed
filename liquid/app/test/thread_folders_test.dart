import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/launch.dart';
import 'package:liquid/src/session/thread_folders.dart';

void main() {
  test('threads without a project get their folders in the data folder', () {
    for (final (platform, folder) in [
      (TargetPlatform.macOS, '/home/ann/Library/Application Support/Liquid'),
      (TargetPlatform.linux, '/home/ann/.local/share/liquid'),
    ]) {
      debugDefaultTargetPlatformOverride = platform;
      addTearDown(() => debugDefaultTargetPlatformOverride = null);
      final launch = launchFromEnvironment({
        'HOME': '/home/ann',
        'LIQUID_PROJECT': '/work/web',
      });
      expect(launch.state.folders?.root, '$folder/Threads');
    }
  });

  test('No project folders are recognized in each place they had', () {
    expect(
      ThreadFolders.isNoProjectFolder(
        '/Users/ann/Library/Application Support/Liquid/Threads/2026-12-13 1030',
      ),
      isTrue,
    );
    expect(
      ThreadFolders.isNoProjectFolder(
        '/Users/ann/Documents/Liquid/Threads/2026-12-13 1030',
      ),
      isTrue,
    );
    expect(
      ThreadFolders.isNoProjectFolder(
        '/home/ann/.local/share/liquid/Threads/2026-12-13 1030',
      ),
      isTrue,
    );
    expect(ThreadFolders.isNoProjectFolder('/Users/ann/work/web'), isFalse);
  });
}
