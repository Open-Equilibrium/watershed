import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/session/thread_folders.dart';

void main() {
  late Directory home;

  setUp(() => home = Directory.systemTemp.createTempSync('liquid-threads'));

  tearDown(() => home.deleteSync(recursive: true));

  test(
    'threads started at the same moment each get a folder of their own',
    () async {
      final folders = ThreadFolders(
        '${home.path}/Documents/Liquid/Threads',
        clock: () => DateTime(2026, 11, 30, 9, 5),
      );

      final made = await Future.wait([
        for (var i = 0; i < 4; i++) folders.create(),
      ]);

      expect(made.toSet(), hasLength(4));
      for (final folder in made) {
        expect(Directory(folder).existsSync(), isTrue);
      }
      expect(made.first, endsWith('2026-11-30 0905'));
    },
  );
}
