import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/terminal/terminal_panel.dart';
import 'package:liquid/src/terminal/thread_terminals.dart';
import 'package:liquid/src/theme/theme.dart';

import 'fake_backend.dart';

// A terminal's cursor blinks forever, so these tests pump single frames instead of settling.
Future<void> _pump(WidgetTester tester, ThreadTerminals terminals) async {
  await tester.pumpWidget(
    MaterialApp(
      theme: liquidTheme(Brightness.light),
      home: Scaffold(body: TerminalPanel(terminals: terminals)),
    ),
  );
  await tester.pump();
}

Future<void> _tap(WidgetTester tester, Finder finder) async {
  await tester.tap(finder);
  await tester.pump();
}

void main() {
  testWidgets('New Terminal adds the next one after Terminal 1, and a fifth is '
      'refused', (tester) async {
    final terminals = ThreadTerminals(FakeSession(), onError: (_) {});
    await terminals.add();
    await _pump(tester, terminals);
    expect(find.text('Terminal 1'), findsOneWidget);
    for (var n = 2; n <= 4; n++) {
      await _tap(tester, find.byKey(const Key('new terminal')));
      expect(find.text('Terminal $n'), findsOneWidget);
    }
    final add = tester.widget<IconButton>(
      find.descendant(
        of: find.byKey(const Key('new terminal')),
        matching: find.byType(IconButton),
      ),
    );
    expect(add.onPressed, isNull);
    expect(find.byTooltip('New Terminal (max 4 per group)'), findsOneWidget);
  });

  testWidgets('Close Terminal removes the terminal and closes its shell on the '
      'host', (tester) async {
    final session = FakeSession();
    final terminals = ThreadTerminals(session, onError: (_) {});
    await terminals.add();
    await _pump(tester, terminals);
    await tester.tap(find.byTooltip('Close Terminal'));
    await tester.pumpAndSettle();
    expect(find.text('Terminal 1'), findsNothing);
    expect(session.calls, contains('terminal close term-1'));
  });
}
