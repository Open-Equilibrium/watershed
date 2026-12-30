import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/file_picker.dart';
import 'package:liquid/src/agent/project_search.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/theme/theme.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

Future<void> _pump(WidgetTester tester, Widget dialog) async {
  await tester.pumpWidget(
    MaterialApp(
      theme: liquidTheme(.light),
      home: Scaffold(body: dialog),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  testWidgets(
    'the file picker lists the files that match, and Enter opens the first',
    (tester) async {
      final git = FakeGit()
        ..pathList = const [
          FileEntry(path: 'README.md', directory: false, ignored: false),
          FileEntry(path: 'lib/main.dart', directory: false, ignored: false),
          FileEntry(path: 'lib/util.dart', directory: false, ignored: false),
        ];
      String? opened;
      await _pump(
        tester,
        FilePicker(git: git, onOpen: (path) => opened = path, onClose: () {}),
      );
      await tester.enterText(find.byKey(const Key('file picker')), 'main');
      await tester.pumpAndSettle();
      expectOne(find.text('main.dart'));
      expectNone(find.text('util.dart'));

      await tester.sendKeyEvent(.enter);
      await tester.pumpAndSettle();
      expect(opened, 'lib/main.dart');
    },
  );

  testWidgets(
    'project search groups matches by file, and a match opens its file at '
    'its line',
    (tester) async {
      final session = FakeSession()
        ..files.addAll({
          'a.txt': 'alpha\nbeta alpha\n',
          'b.txt': 'gamma\n',
          'c.txt': 'Alpha\nalphabet\n',
        });
      String? openedPath;
      int? openedLine;
      await _pump(
        tester,
        ProjectSearch(
          session: session,
          onOpen: (path, line) {
            openedPath = path;
            openedLine = line;
          },
          onClose: () {},
        ),
      );
      await tester.enterText(find.byType(TextField), 'alpha');
      await tester.pumpAndSettle();
      expectOne(find.text('a.txt'));
      expectNone(find.text('b.txt'));
      expectOne(find.text('beta alpha'));
      expectOne(find.text('Alpha'));
      expectOne(find.text('alphabet'));
      await tester.tap(find.byTooltip('Match case'));
      await tester.pumpAndSettle(const Duration(milliseconds: 200));
      expectNone(find.text('Alpha'));
      expectOne(find.text('alphabet'));
      await tester.tap(find.byTooltip('Match whole word'));
      await tester.pumpAndSettle(const Duration(milliseconds: 200));
      expectNone(find.text('alphabet'));
      expectOne(find.text('beta alpha'));

      await tester.tap(find.text('beta alpha'));
      await tester.pumpAndSettle();
      expect(openedPath, 'a.txt');
      expect(openedLine, 2);
    },
  );

  testWidgets('Enter right after an arrow key opens the row the arrow chose', (
    tester,
  ) async {
    final opened = <String>[];
    Future<void> downAndEnter() async {
      await tester.sendKeyEvent(.arrowDown);
      await tester.sendKeyEvent(.enter);
      await tester.pumpAndSettle();
    }

    final git = FakeGit()
      ..pathList = const [
        FileEntry(path: 'a.txt', directory: false, ignored: false),
        FileEntry(path: 'b.txt', directory: false, ignored: false),
      ];
    await _pump(
      tester,
      FilePicker(git: git, onOpen: opened.add, onClose: () {}),
    );
    await downAndEnter();
    expect(opened, ['b.txt']);

    final session = FakeSession()..files['a.txt'] = 'alpha\nbeta alpha\n';
    await _pump(
      tester,
      ProjectSearch(
        session: session,
        onOpen: (path, line) => opened.add('$path:$line'),
        onClose: () {},
      ),
    );
    await tester.enterText(find.byType(TextField), 'alpha');
    await tester.pumpAndSettle(const Duration(milliseconds: 200));
    await downAndEnter();
    expect(opened.last, 'a.txt:2');
  });

  testWidgets('an invalid regular expression says so', (tester) async {
    final session = FakeSession()..files['a.txt'] = 'alpha\n';
    await _pump(
      tester,
      ProjectSearch(session: session, onOpen: (_, _) {}, onClose: () {}),
    );
    await tester.tap(find.byTooltip('Use regular expression'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), '(');
    await tester.pumpAndSettle();
    expectOne(find.text('Invalid regular expression'));
  });
}
