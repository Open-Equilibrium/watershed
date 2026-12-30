import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/session_card_settings.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';

import 'fake_backend.dart';

const contextShown = SessionCardSettings(shown: {.context});

FakeSession sessionWith({
  ContextWindow? window = const ContextWindow(
    tokens: 68200,
    window: 200000,
    compactsAt: 180000,
  ),
}) => FakeSession()
  ..stats = const BridgeStatistics(
    turns: 12,
    input: 1833000,
    output: 18300,
    workingMs: 872000,
    failed: 1,
  )
  ..contextWindow = window;

void main() {
  late SessionState state;
  Future<void> show(
    WidgetTester tester,
    FakeSession session, {
    SessionCardSettings settings = const SessionCardSettings(),
  }) async {
    await tester.binding.setSurfaceSize(const Size(1600, 900));
    state = SessionState(FakeAgentHost(session: session));
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: AgentShell(
          state: state,
          cardSettings: SessionCardSettingsController(settings),
        ),
      ),
    );
    await state.openThread('thread-1', root: acmeRoot);
    await tester.pumpAndSettle();
  }

  Finder inCard(Finder finder) => find.descendant(
    of: find.byKey(const Key('session-card-frame')),
    matching: finder,
  );

  testWidgets('the card shows context and one Statistics row, whose tip opens '
      'with a tap or the keyboard', (tester) async {
    await show(tester, sessionWith(), settings: contextShown);

    expect(inCard(find.text('Context')), findsOneWidget);
    expect(inCard(find.text('68.2 k / 200 k')), findsOneWidget);
    expect(inCard(find.text('12 turns')), findsOneWidget);
    final tip = find.textContaining(
      '12 turns\n'
      '1.83 M tokens in · 18.3 k out\n'
      '14m 32s working time\n'
      '1 failed tool',
      findRichText: true,
    );
    expect(tip, findsNothing);

    await tester.tap(inCard(find.text('Statistics')));
    await tester.pumpAndSettle();
    expect(tip, findsOneWidget);
    await tester.pump(const Duration(seconds: 2));
    await tester.pumpAndSettle();
    expect(tip, findsNothing);

    Focus.of(tester.element(inCard(find.text('Statistics')))).requestFocus();
    await tester.pumpAndSettle();
    expect(tip, findsOneWidget);
  });

  testWidgets('tokens nobody reported are not told as zero', (tester) async {
    await show(tester, sessionWith()..stats = statisticsOf(turns: 1));
    await tester.tap(inCard(find.text('Statistics')));
    await tester.pumpAndSettle();
    expect(
      find.textContaining('1 turn\nNo tokens reported', findRichText: true),
      findsOneWidget,
    );
  });
}
