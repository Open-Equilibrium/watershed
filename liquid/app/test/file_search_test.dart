import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/file_picker.dart';
import 'package:liquid/src/agent/project_search.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/theme/theme.dart';

import 'fake_backend.dart';

Future<void> _pump(WidgetTester tester, Widget dialog) async {
  await tester.pumpWidget(
    MaterialApp(
      theme: liquidTheme(Brightness.light),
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
      expect(find.text('main.dart'), findsOneWidget);
      expect(find.text('util.dart'), findsNothing);

      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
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
      expect(find.text('a.txt'), findsOneWidget);
      expect(find.text('b.txt'), findsNothing);
      expect(find.text('beta alpha'), findsOneWidget);

      await tester.tap(find.text('beta alpha'));
      await tester.pumpAndSettle();
      expect(openedPath, 'a.txt');
      expect(openedLine, 2);
    },
  );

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
    expect(find.text('Invalid regular expression'), findsOneWidget);
  });
}
