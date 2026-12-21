import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/api/timeline.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

BridgeTranscriptItem _agent(int id, String title, BridgeChatEventState state) =>
    chatItem(
      item(
        id,
        BridgeItemKind.event,
        event: BridgeChatEvent(
          kind: BridgeChatEventKind.subagent,
          state: state,
          title: title,
          from: const [],
        ),
      ),
      1,
      '',
    );

BridgeBackgroundTask _task(
  String id,
  BridgeBackgroundKind kind, {
  String? label,
  String? progress,
  bool awaited = false,
  bool needsYou = false,
}) => BridgeBackgroundTask(
  id: id,
  kind: kind,
  label: label,
  progress: progress,
  awaited: awaited,
  needsYou: needsYou,
);

extension on ChatBench {
  Future<void> setActivity(BridgeThreadActivity activity) async {
    session.emit(
      event(BridgeEventKind.activityChanged, 90, activity: activity),
    );
    await tester.pump();
    await tester.pump();
  }
}

void main() {
  setUp(readPlainMarkdown);

  testWidgets('the working row says what the thread waits on', (tester) async {
    final chat = await showChat(tester, transcript: [userMessage(1, 'Go')]);
    await chat.setActivity(
      const BridgeThreadActivity(
        phase: BridgeRunPhase.preparingWorktree,
        background: [],
      ),
    );
    expectOne(find.text('Setting up worktree…'));
    expectNone(find.text('Thinking'));

    await chat.setActivity(
      const BridgeThreadActivity(
        phase: BridgeRunPhase.compacting,
        background: [],
      ),
    );
    expectOne(find.text('Compacting…'));
    expectNone(find.text('Thinking'));

    await chat.setActivity(const BridgeThreadActivity(background: []));
    expectNone(find.text('Compacting…'));
  });

  testWidgets('a turn that only compacts shows its compaction and no working '
      'row', (tester) async {
    await showChat(
      tester,
      transcript: [
        userMessage(1, '/compact'),
        chatItem(
          item(
            20,
            BridgeItemKind.event,
            event: const BridgeChatEvent(
              kind: BridgeChatEventKind.compaction,
              state: BridgeChatEventState.running,
              from: [],
            ),
          ),
          1,
          '',
        ),
      ],
      turns: [turnOf(1, status: BridgeTurnStatus.running)],
    );
    expectOne(find.text('Compacting context', findRichText: true));
    expectNone(find.textContaining('Working'));
  });

  testWidgets('the working row folds the agents of its turn away and counts '
      'the active ones, but keeps those that failed or wait', (tester) async {
    await showChat(
      tester,
      transcript: [
        userMessage(1, 'Go'),
        _agent(20, 'Docs', BridgeChatEventState.running),
        _agent(21, 'Lint', BridgeChatEventState.failed),
        _agent(22, 'Tests', BridgeChatEventState.waiting),
      ],
      turns: [turnOf(1, status: BridgeTurnStatus.running)],
    );
    expectOne(find.text('Docs', findRichText: true));
    await tap(tester, find.text('Working...'));
    expectNone(find.text('Docs', findRichText: true));
    expectOne(find.text('Lint', findRichText: true));
    expectOne(find.text('Tests', findRichText: true));
    await tap(tester, find.text('Working... · 2 active agents'));
    expectOne(find.text('Docs', findRichText: true));
  });

  testWidgets('work left running after a turn is named and can be stopped', (
    tester,
  ) async {
    const command = BridgeBackgroundKind.command;
    final chat = await showChat(tester, transcript: [userMessage(1, 'Go')]);
    for (final (tasks, texts) in [
      (
        [_task('a', command, label: 'npm test', progress: '12 of 40')],
        ['Running · npm test', '12 of 40'],
      ),
      ([_task('a', command, awaited: true)], ['Waiting on a command']),
      (
        [
          _task('a', command, label: 'npm test'),
          _task('b', command, label: 'lint'),
          _task('c', BridgeBackgroundKind.subagent, label: 'Docs'),
        ],
        ['Running 1 subagent and 2 commands', 'Docs, npm test, lint'],
      ),
      (
        [
          _task('a', command, label: 'gh auth login', needsYou: true),
          _task('b', command, label: 'lint'),
        ],
        ['Waiting on you', 'gh auth login', 'Running · lint'],
      ),
    ]) {
      await chat.setActivity(BridgeThreadActivity(background: tasks));
      for (final text in texts) {
        expectOne(find.text(text));
      }
    }
    await tester.tap(find.text('Stop'));
    await tester.pump();
    expectOne(find.text('Stopping...'));
    expect(chat.actions, contains('stop'));
    await tester.pump(const Duration(seconds: 11));
    expectOne(find.text('Stop'));

    await chat.setActivity(const BridgeThreadActivity(background: []));
    expectNone(find.text('Waiting on you'));
  });
}
