import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/agent/session_menus.dart';
import 'package:liquid/src/terminal/terminal_panel.dart';
import 'package:liquid/src/terminal/thread_terminals.dart';
import 'package:liquid/src/theme/theme.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

Future<void> _pump(
  WidgetTester tester,
  ThreadTerminals terminals, {
  ChatSettings settings = const ChatSettings(),
}) async {
  runIdleTasksDuringAnimations(tester);
  await tester.pumpWidget(
    MaterialApp(
      theme: liquidTheme(Brightness.light),
      home: Scaffold(
        body: TerminalPanel(
          terminals: terminals,
          confirmClose: (context, terminal) => confirmCloseTerminal(
            context,
            ChatSettingsController(settings),
            terminal,
          ),
        ),
      ),
    ),
  );
  await tester.pump();
}

void main() {
  testWidgets('Close Terminal asks first, then removes the terminal and closes '
      'its shell on the host', (tester) async {
    final session = FakeSession();
    final terminals = ThreadTerminals(session, onError: (_) {});
    await terminals.add();
    await _pump(tester, terminals);
    await tap(tester, find.byTooltip('Close Terminal'));
    expect(find.text('Close terminal “Terminal 1”?'), findsOneWidget);
    expect(
      find.text('This stops the running process and clears its history.'),
      findsOneWidget,
    );
    expect(session.calls, isNot(contains('terminal close term-1')));
    await tap(tester, find.text('Close terminal'));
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
    await tap(tester, find.byTooltip('Close Terminal'));
    expect(find.text('Terminal 1'), findsNothing);
    expect(session.calls, contains('terminal close term-1'));
  });
}
