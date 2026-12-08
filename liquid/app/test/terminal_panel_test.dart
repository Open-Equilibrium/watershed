import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/terminal/terminal_panel.dart';
import 'package:liquid/src/terminal/thread_terminals.dart';
import 'package:liquid/src/theme/theme.dart';

import 'fake_backend.dart';

Future<void> _pump(WidgetTester tester, ThreadTerminals terminals) async {
  await tester.pumpWidget(
    MaterialApp(
      theme: liquidTheme(Brightness.light),
      home: Scaffold(body: TerminalPanel(terminals: terminals)),
    ),
  );
  await tester.pump();
}

void main() {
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
