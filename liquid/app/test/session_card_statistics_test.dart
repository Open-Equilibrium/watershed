import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/session_card_settings.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';
import 'steps_kit.dart';
import 'focus_kit.dart';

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
    await showAlone(
      tester,
      AgentShell(
        state: state,
        cardSettings: SessionCardSettingsController(settings),
      ),
    );
    await state.openThread('thread-1', root: acmeRoot);
    await tester.pumpAndSettle();
  }

  Finder inCard(Finder finder) => inside(keyed('session-card-frame'), finder);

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
