import 'dart:ui' show Size;

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';

import 'card_harness.dart';
import 'fake_backend.dart';
import 'steps_kit.dart';

LineageRow rowOf(
  String id, {
  String title = 'Thread',
  LineageRelation relation = .subagent,
  LineageGroup group = .active,
  String statusLabel = 'Running',
  bool failed = false,
  bool mergeTarget = false,
  String? stopSubagent,
}) => LineageRow(
  thread: id,
  relation: relation,
  group: group,
  title: title,
  statusLabel: statusLabel,
  failed: failed,
  mergeTarget: mergeTarget,
  stopSubagent: stopSubagent,
);

Lineage lineageWith(
  List<LineageRow> rows, {
  int running = 0,
  int sideChatsRunning = 0,
  bool canDisconnect = false,
  String? mergeTargetTitle,
  bool mergeReady = false,
  bool canMerge = false,
}) => Lineage(
  rows: rows,
  running: running,
  sideChatsRunning: sideChatsRunning,
  canDisconnect: canDisconnect,
  mergeTargetTitle: mergeTargetTitle,
  mergeReady: mergeReady,
  canMerge: canMerge,
  subagents: const [],
);

void main() {
  testWidgets('Lineage lists threads, chats and old agents', (tester) async {
    final session = FakeSession()
      ..family = lineageWith(
        [
          rowOf(
            'thread-2',
            title: 'Planner',
            relation: .parentThread,
            group: .related,
            statusLabel: 'Idle',
          ),
          rowOf('thread-3', title: 'Scout'),
          rowOf(
            'old-1',
            title: 'Old run',
            group: .previous,
            statusLabel: 'Failed',
            failed: true,
          ),
          rowOf(
            'old-2',
            title: 'Done run',
            group: .previous,
            statusLabel: 'Done',
          ),
          rowOf(
            'side-1',
            title: 'Aside',
            relation: .sideChat,
            group: .sideChats,
          ),
        ],
        running: 1,
        sideChatsRunning: 1,
      );
    await tester.binding.setSurfaceSize(const Size(800, 1000));
    final state = await pumpCard(tester, session: session, height: 900);
    expectTexts(['Lineage · 1 running', 'Side chats · 1 running', 'Planner']);
    expectTexts(['Scout', 'Aside', 'Previous agents', '1 failed']);
    expect(find.text('Old run'), findsNothing);
    await tester.tap(find.text('Previous agents'));
    await tester.pumpAndSettle();
    expect(find.text('Old run'), findsOneWidget);

    await tester.tap(find.text('Planner'));
    await tester.pumpAndSettle();
    expect((state.startHost as FakeAgentHost).calls, contains('open thread-2'));
  });
}
