import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/terminal/terminal_panel.dart';
import 'package:liquid/src/terminal/thread_terminals.dart';
import 'package:liquid/src/theme/theme.dart';

import 'fake_backend.dart';

Future<void> _pump(
  WidgetTester tester,
  ThreadTerminals terminals, {
  ChatSettings settings = const ChatSettings(),
}) async {
  final strategy = tester.binding.schedulingStrategy;
  tester.binding.schedulingStrategy =
      ({required priority, required scheduler}) => true;
  addTearDown(() => tester.binding.schedulingStrategy = strategy);
  await tester.pumpWidget(
    MaterialApp(
      theme: liquidTheme(Brightness.light),
      home: Scaffold(
        body: TerminalPanel(
          terminals: terminals,
          settings: ChatSettingsController(settings),
        ),
      ),
    ),
  );
  await tester.pump();
}

Future<void> _tap(WidgetTester tester, Finder finder) async {
  await tester.tap(finder);
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('Close Terminal asks first, then removes the terminal and closes '
      'its shell on the host', (tester) async {
    final session = FakeSession();
    final terminals = ThreadTerminals(session, onError: (_) {});
    await terminals.add();
    await _pump(tester, terminals);
    await _tap(tester, find.byTooltip('Close Terminal'));
    expect(find.text('Close terminal “Terminal 1”?'), findsOneWidget);
    expect(
      find.text('This stops the running process and clears its history.'),
      findsOneWidget,
    );
    expect(session.calls, isNot(contains('terminal close term-1')));
    await _tap(tester, find.text('Close terminal'));
    expect(find.text('Terminal 1'), findsNothing);
    expect(session.calls, contains('terminal close term-1'));
  });

  testWidgets('with the confirmation off, Close Terminal closes at once', (
    tester,
  ) async {
    final session = FakeSession();
    final terminals = ThreadTerminals(session, onError: (_) {});
    await terminals.add();
    await _pump(
      tester,
      terminals,
      settings: const ChatSettings(confirmTerminalClose: false),
    );
    await _tap(tester, find.byTooltip('Close Terminal'));
    expect(find.text('Terminal 1'), findsNothing);
    expect(session.calls, contains('terminal close term-1'));
  });
}
