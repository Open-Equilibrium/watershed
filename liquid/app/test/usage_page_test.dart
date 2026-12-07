import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/usage_page.dart';
import 'package:liquid/src/rust/api/usage.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

BridgeUsageProvider providerOf(
  String provider, {
  required double cost,
  required int tokens,
  List<BridgeUsageModel> models = const [],
}) => BridgeUsageProvider(
  provider: provider,
  costUsd: cost,
  totalTokens: tokens,
  models: models,
);

void main() {
  Future<FakeAgentHost> pumpPage(
    WidgetTester tester, {
    BridgeUsageReport? report,
  }) async {
    final host = FakeAgentHost();
    if (report != null) host.usageReport = report;
    final state = SessionState(host);
    addTearDown(state.dispose);
    await pumpApp(
      tester,
      Scaffold(
        body: UsagePage(state: state, onClose: () {}),
      ),
    );
    return host;
  }

  testWidgets(
    'the Usage page ranks each provider by cost over 30 days, with its '
    'share, and asks the agent host again for the window picked',
    (tester) async {
      final host = await pumpPage(
        tester,
        report: BridgeUsageReport(
          costUsd: 2,
          totalTokens: 142,
          providers: [
            providerOf(
              'codex',
              cost: 0,
              tokens: 7,
              models: [
                const BridgeUsageModel(
                  model: 'gpt',
                  costUsd: 0,
                  totalTokens: 7,
                  unpriced: true,
                ),
              ],
            ),
            providerOf('claude', cost: 2, tokens: 135),
          ],
          problems: const [],
        ),
      );
      expect(host.calls, ['usage 30']);
      expect(
        tester.getTopLeft(find.text('Claude Code')).dy,
        lessThan(tester.getTopLeft(find.text('Codex')).dy),
      );
      expect(find.text('\$2.00'), findsNWidgets(2));
      await tap(tester, find.text('7 days'));
      expect(host.calls.last, 'usage 7');
      await tap(tester, find.text('Tokens'));
      expectOne(find.text('142'));
      expectOne(find.text('135'));
      await tester.sendKeyEvent(LogicalKeyboardKey.keyC);
      await tester.pumpAndSettle();
      expect(find.text('\$2.00'), findsNWidgets(2));
    },
  );

  testWidgets('a window without usage says so, and a failed read says why', (
    tester,
  ) async {
    final host = await pumpPage(tester);
    expectOne(find.text('No activity in this window.'));
    host.failures['usage'] = StateError('the transcripts are locked');
    await tap(tester, find.text('90 days'));
    expect(host.calls.last, 'usage 90');
    expectOne(find.textContaining('Could not read usage.'));
  });
}
