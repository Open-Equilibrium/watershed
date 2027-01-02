import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/file_mode.dart';
import 'package:liquid/src/save_location.dart';

final class _OtherWriter(final File first, final String next)
    extends IOOverrides {
  @override
  Future<FileSystemEntityType> fseGetType(String path, bool followLinks) async {
    if (path == next && await first.readAsString() == '*') {
      await first.writeAsString('another edit');
      await File(next).writeAsString('another edit');
    }
    return super.fseGetType(path, followLinks);
  }
}

void main() {
  Future<Directory> folder() async {
    final root = await Directory.systemTemp.createTemp();
    addTearDown(() => root.delete(recursive: true));
    return root;
  }

  Uint8List next() => Uint8List.fromList([42]);

  bool noLinks(String from, String to) => false;

  test('a single new file saves without links', () async {
    final root = await folder();
    final file = File('${root.path}/new');
    await saveFiles({file.path: next}, folder: root, link: noLinks);
    expect(await file.readAsBytes(), next());
  });

  test(
    'without links a mixed export completes or rolls back on a late collision',
    () async {
      final root = await folder();
      final old = await File('${root.path}/old').writeAsString('original');
      final added = File('${root.path}/added');
      final late = File('${root.path}/late');
      final files = {old.path: next, added.path: next};
      var installed = false;
      await expectLater(
        saveFiles(
          {...files, late.path: next},
          folder: root,
          link: (from, to) {
            if (to == late.path) {
              installed =
                  old.readAsStringSync() == '*' &&
                  added.readAsStringSync() == '*';
              late.writeAsStringSync('other');
            }
            return false;
          },
        ),
        throwsA(isA<FileSystemException>()),
      );
      expect(installed, isTrue);
      expect(await old.readAsString(), 'original');
      expect(await added.exists(), isFalse);
      expect(await late.readAsString(), 'other');
      await saveFiles(files, folder: root, link: noLinks);
      for (final file in [old, added]) {
        expect(await file.readAsBytes(), next());
      }
    },
  );

  test('a failed copy removes its new file without links', () async {
    final root = await folder();
    final file = File('${root.path}/new');
    await expectLater(
      saveFiles(
        {file.path: next},
        folder: root,
        link: (from, to) {
          File(from).deleteSync();
          return false;
        },
      ),
      throwsA(isA<FileSystemException>()),
    );
    expect(await root.list().isEmpty, isTrue);
  });

  test('a read-only destination stays intact', () async {
    final root = await folder();
    final file = await File('${root.path}/A.md').writeAsString('old');
    expect((await Process.run('/bin/chmod', ['444', file.path])).exitCode, 0);
    await expectLater(
      file.open(mode: FileMode.append),
      throwsA(isA<FileSystemException>()),
    );
    await expectLater(
      saveBytes(file.path, next()),
      throwsA(isA<FileSystemException>()),
    );
    expect(await file.readAsString(), 'old');
  });

  test('a single save fails when the chosen folder disappears', () async {
    final root = await folder();
    final selected = Directory('${root.path}/share');
    await expectLater(
      saveBytes('${selected.path}/A.md', next()),
      throwsA(isA<FileSystemException>()),
    );
  });

  test('a subpage stays inside the selected folder', () async {
    final root = await folder();
    final chosen = await Directory('${root.path}/export').create();
    final outside = await Directory('${root.path}/other').create();
    await Link('${chosen.path}/Report').create(outside.path);
    await expectLater(
      saveFiles(
        {'${chosen.path}/Report/Day.md': next},
        folder: chosen,
        replace: () async => true,
      ),
      throwsA(isA<FileSystemException>()),
    );
    expect(await File('${outside.path}/Day.md').exists(), isFalse);
  });

  test('failed staging removes only empty folders it created', () async {
    final root = await folder();
    final clash = await File('${root.path}/clash').writeAsString('keep');
    await expectLater(
      saveFiles({
        '${root.path}/new/A.md': next,
        '${clash.path}/B.md': next,
      }, folder: root),
      throwsA(isA<FileSystemException>()),
    );
    expect(await root.list().map((entry) => entry.path).toList(), [clash.path]);
  });

  test('rollback keeps a file created while confirming replacement', () async {
    final root = await folder();
    final first = File('${root.path}/A.md');
    final last = await File('${root.path}/B.md').writeAsString('old');
    await expectLater(
      saveFiles(
        {first.path: next, last.path: next, '${root.path}/C.md': next},
        folder: root,
        replace: () async {
          await first.writeAsString('other work');
          await Directory('${root.path}/C.md').create();
          return true;
        },
      ),
      throwsA(isA<FileSystemException>()),
    );
    expect(await first.readAsString(), 'other work');
  });

  test('a change during confirmation cancels replacement', () async {
    final root = await folder();
    final file = await File('${root.path}/A.md').writeAsString('old');
    await expectLater(
      saveFiles(
        {file.path: next},
        folder: root,
        replace: () async {
          await file.writeAsString('edited');
          return true;
        },
      ),
      throwsA(isA<FileSystemException>()),
    );
    expect(await file.readAsString(), 'edited');
  });

  for (final links in [true, false]) {
    test(
      'rollback keeps later edits and reports the previous copy (links $links)',
      () async {
        final root = await folder();
        final first = await File('${root.path}/A.md').writeAsString('old');
        final last = await File('${root.path}/B.md').writeAsString('old');
        await expectLater(
          IOOverrides.runWithIOOverrides(
            () => saveFiles(
              {first.path: next, last.path: next},
              folder: root,
              link: links ? hardLink : noLinks,
            ),
            _OtherWriter(first, last.path),
          ),
          throwsA(
            isA<IncompleteExport>().having(
              (e) => e.changed[first.path],
              'backup',
              isNotNull,
            ),
          ),
        );
        expect(await first.readAsString(), 'another edit');
        final backup = await root
            .list(recursive: true)
            .where((file) => file.path.endsWith('/old'))
            .single;
        expect(await File(backup.path).readAsString(), 'old');
      },
    );
  }
}
