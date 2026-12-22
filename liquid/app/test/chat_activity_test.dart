import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart'
    show Int64List;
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

  testWidgets('work of an earlier turn shows no Stop while another turn runs, '
      'which that would stop instead', (tester) async {
    final chat = await showChat(
      tester,
      transcript: [userMessage(1, 'Go')],
      turns: [turnOf(1, status: BridgeTurnStatus.running)],
    );
    final activity = BridgeThreadActivity(
      background: [_task('a', BridgeBackgroundKind.command, label: 'npm test')],
    );
    await chat.setActivity(activity);
    expectOne(find.text('Running · npm test'));
    expectNone(find.text('Stop'));

    await chat.setTurns([turnOf(1)]);
    await tester.pump();
    expectOne(find.text('Stop'));
  });

  testWidgets('a usage limit names its reset, replaces the error it caused and '
      'resumes or snoozes the thread', (tester) async {
    final now = DateTime(2026, 12, 15, 9);
    BridgeThreadActivity limited({
      DateTime? reset,
      DateTime? resumes,
      bool snoozed = false,
    }) => BridgeThreadActivity(
      background: const [],
      limit: BridgeLimitPause(
        resetMs: reset?.millisecondsSinceEpoch,
        schedulable: reset != null,
        resumesMs: resumes?.millisecondsSinceEpoch,
        snoozed: snoozed,
        items: Int64List.fromList([20]),
      ),
    );
    final chat = await showChat(
      tester,
      clock: () => now,
      transcript: [
        userMessage(1, 'Go'),
        chatItem(item(20, BridgeItemKind.error, ended: true), 1, 'Limit hit'),
      ],
    );
    expectOne(find.text('Limit hit'));
    await chat.setActivity(limited());
    expectNone(find.text('Limit hit'));
    expectOne(find.text('Usage limit reached'));
    expectOne(find.text('Reset time unavailable; retry manually'));
    expectNone(find.text('Resume at reset'));

    final reset = DateTime(2026, 12, 15, 14, 5);
    await chat.setActivity(limited(reset: reset));
    expectOne(find.text('Resets 14:05'));
    await tester.tap(find.text('Resume at reset'));
    await tester.pump();
    await tester.tap(find.text('Snooze until reset'));
    await tester.pump();
    expect(chat.actions, [
      'recover resume=true snooze=null',
      'recover resume=null snooze=true',
    ]);

    await chat.setActivity(
      limited(reset: reset, resumes: reset, snoozed: true),
    );
    expectOne(find.text('Resumes 14:05'));
    expectOne(find.text('Cancel auto-resume'));
    expectOne(find.text('Wake now'));

    await chat.setActivity(limited(reset: DateTime(2026, 12, 15, 8)));
    expectOne(find.text('Reset 08:00'));
    chat.session.limitError = 'offline';
    await tester.tap(find.text('Resume now'));
    await tester.pump();
    expect(
      chat.state.notices.value.last.text,
      'Could not change auto-resume: offline',
    );
  });

  testWidgets('an activity of the same sequence counts when it is newer', (
    tester,
  ) async {
    final chat = await showChat(tester, transcript: [userMessage(1, 'Go')]);
    Future<void> compacting(int sequence, int revision) async {
      chat.session.emit(
        event(
          BridgeEventKind.activityChanged,
          sequence,
          activity: BridgeThreadActivity(
            phase: revision.isOdd ? BridgeRunPhase.compacting : null,
            background: const [],
            revision: revision,
          ),
        ),
      );
      await tester.pump();
      await tester.pump();
    }

    await compacting(0, 1);
    expectOne(find.text('Compacting…'));
    await compacting(0, 2);
    expectNone(find.text('Compacting…'));
    await compacting(0, 1);
    expectNone(find.text('Compacting…'));
  });
}
