import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/workflows_page.dart';
import 'package:liquid/src/rust/api/workflows.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

BridgeWorkflowRun runOf(String id, String status) => BridgeWorkflowRun(
  runId: id,
  workflow: 'triage',
  title: 'Triage $id',
  status: status,
  detail: null,
  started: '2026-12-06T09:00:00.000Z',
  updated: '2026-12-06T09:30:00.000Z',
  ended: status == 'completed' ? '2026-12-06T10:00:00.000Z' : null,
);

void main() {
  Future<FakeAgentHost> pumpPage(
    WidgetTester tester, {
    List<BridgeWorkflowRun> runs = const [],
  }) async {
    final host = FakeAgentHost()..workflowList = runs;
    final state = SessionState(host);
    addTearDown(state.dispose);
    await pumpApp(
      tester,
      Scaffold(
        body: WorkflowsPage(state: state, onClose: () {}),
      ),
    );
    return host;
  }

  testWidgets(
    'the Workflows page lists the runs, filters them to the active or ended '
    'ones, and opens a run to its steps',
    (tester) async {
      final host = await pumpPage(
        tester,
        runs: [runOf('run-1', 'running'), runOf('run-2', 'completed')],
      );
      expect(host.calls, ['workflows']);
      expectOne(find.text('Triage run-1'));
      await tap(tester, find.text('Ended'));
      expectNone(find.text('Triage run-1'));
      expectOne(find.text('Triage run-2'));
      host.workflowDetail = BridgeWorkflowDetail(
        run: runOf('run-2', 'completed'),
        steps: const [
          BridgeWorkflowStep(
            name: 'review',
            kind: 'ask',
            status: 'completed',
            attempts: 2,
            detail: 'Looks fine',
          ),
        ],
      );
      await tap(tester, find.text('Triage run-2'));
      expect(host.calls.last, 'workflow run-2');
      expectOne(find.text('review'));
      expectOne(find.text('Looks fine'));
      await tap(tester, find.byTooltip('Back to the list'));
      expectOne(find.text('Triage run-2'));
    },
  );

  testWidgets('a project without workflow runs says so', (tester) async {
    await pumpPage(tester);
    expectOne(find.text('No workflow runs yet'));
  });

  testWidgets('a filter without hits says so', (tester) async {
    await pumpPage(tester, runs: [runOf('run-1', 'running')]);
    await tap(tester, find.text('Ended'));
    expectOne(find.text('No run matches the filter.'));
  });
}
