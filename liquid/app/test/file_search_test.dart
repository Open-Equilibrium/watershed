import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/file_picker.dart';
import 'package:liquid/src/agent/project_search.dart';
import 'package:liquid/src/rust/api/git.dart';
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
          BridgePathEntry(path: 'README.md', directory: false, ignored: false),
          BridgePathEntry(
            path: 'lib/main.dart',
            directory: false,
            ignored: false,
          ),
          BridgePathEntry(
            path: 'lib/util.dart',
            directory: false,
            ignored: false,
          ),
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
        ..files.addAll({'a.txt': 'alpha\nbeta alpha\n', 'b.txt': 'gamma\n'});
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

      await tester.tap(find.text('beta alpha'));
      await tester.pumpAndSettle();
      expect(openedPath, 'a.txt');
      expect(openedLine, 2);
    },
  );

  testWidgets('a search that fails says so instead of finding nothing', (
    tester,
  ) async {
    final git = FakeGit()..failures['searchEntries'] = StateError('offline');
    await _pump(tester, FilePicker(git: git, onOpen: (_) {}, onClose: () {}));
    expectOne(find.text('The files could not be searched.'));
    await tester.enterText(find.byKey(const Key('file picker')), 'main');
    await tester.pumpAndSettle();
    expectOne(find.text('No matching files.'));

    final session = FakeSession()
      ..files['a.txt'] = 'alpha\n'
      ..failures['searchContents'] = StateError('offline');
    await _pump(
      tester,
      ProjectSearch(session: session, onOpen: (_, _) {}, onClose: () {}),
    );
    await tester.enterText(find.byType(TextField), 'beta');
    await tester.pumpAndSettle();
    expectOne(find.text('The project could not be searched.'));
    await tester.enterText(find.byType(TextField), 'alpha');
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expectOne(find.text('1 results in 1 file'));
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
