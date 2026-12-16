import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/launch.dart';
import 'package:liquid/src/session/thread_folders.dart';

void main() {
  test('threads without a project get their folders in Application Support, not Documents', () {
    final launch = launchFromEnvironment({
      'HOME': '/Users/ann',
      'LIQUID_PROJECT': '/work/web',
    });

    expect(
      launch.state.folders?.root,
      '/Users/ann/Library/Application Support/Liquid/Threads',
    );
  });

  test('No project folders are recognized in the old Documents and the new location', () {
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
    expect(ThreadFolders.isNoProjectFolder('/Users/ann/work/web'), isFalse);
  });
}
