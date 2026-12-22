import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/side_chat.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/api/timeline.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

BridgeChatEvent _event(
  BridgeChatEventKind kind, {
  BridgeChatEventState state = BridgeChatEventState.completed,
  String? title,
  String? note,
  String? thread,
  int? before,
  int? after,
  List<String> from = const [],
  String? to,
}) => BridgeChatEvent(
  kind: kind,
  state: state,
  title: title,
  note: note,
  thread: thread,
  tokensBefore: before,
  tokensAfter: after,
  from: from,
  to: to,
);

BridgeTranscriptItem _row(int id, BridgeChatEvent event) =>
    chatItem(item(id, BridgeItemKind.event, ended: true, event: event), 1, '');

void main() {
  setUp(readPlainMarkdown);

  testWidgets('what happened between the messages reads as T3 Code says it', (
    tester,
  ) async {
    const compaction = BridgeChatEventKind.compaction;
    const running = BridgeChatEventState.running;
    const failed = BridgeChatEventState.failed;
    for (final (event, text) in [
      (_event(compaction, state: running), 'Compacting context'),
      (
        _event(compaction, before: 142000, after: 9500),
        'Context compacted 142 k → 9.50 k tokens',
      ),
      (
        _event(compaction, state: failed, note: 'No room'),
        'Context compaction failed  No room',
      ),
      (
        _event(BridgeChatEventKind.interrupted, note: 'Host restarted'),
        'Run interrupted  Host restarted',
      ),
      (
        _event(BridgeChatEventKind.handoff, from: ['opus'], to: 'sonnet'),
        'Context handoff  opus → sonnet',
      ),
      (
        _event(BridgeChatEventKind.questions, note: 'Yes'),
        'Answered questions  Yes',
      ),
      (_event(BridgeChatEventKind.other, title: 'new kind'), 'new kind'),
    ]) {
      await showChat(
        tester,
        transcript: [userMessage(1, 'Go'), _row(20, event)],
      );
      expectOne(find.text(text, findRichText: true));
    }
  });

  testWidgets('a fork and a created thread open in the Chat, a subagent beside '
      'it', (tester) async {
    for (final (kind, label, button) in [
      (BridgeChatEventKind.fork, 'Conversation fork', 'Open fork'),
      (
        BridgeChatEventKind.forkedFrom,
        'Forked from conversation',
        'Open source conversation',
      ),
      (
        BridgeChatEventKind.threadCreated,
        'Created thread · Write docs',
        'Open chat',
      ),
      (BridgeChatEventKind.subagent, 'Write docs', 'Open subagent'),
    ]) {
      final chat = await showChat(
        tester,
        transcript: [
          userMessage(1, 'Go'),
          _row(20, _event(kind, title: 'Write docs', thread: 'thread-9')),
        ],
      );
      expectOne(find.text(label, findRichText: true));
      await tap(tester, find.text(button));
      final beside = kind == BridgeChatEventKind.subagent;
      expect(chat.state.open.value.thread, beside ? 'thread-1' : 'thread-9');
      expect(find.byType(SideChatPane), beside ? findsOneWidget : findsNothing);
    }
  });

  testWidgets('a subagent row follows its state, and a finished turn folds '
      'the done ones but keeps a failed one and a fork', (tester) async {
    BridgeItem agent(int id, String title, BridgeChatEventState state) => item(
      id,
      BridgeItemKind.event,
      event: _event(BridgeChatEventKind.subagent, title: title, state: state),
    );
    final chat = await showChat(
      tester,
      transcript: [
        userMessage(1, 'Go'),
        chatItem(agent(20, 'Docs', BridgeChatEventState.running), 1, ''),
        chatItem(agent(21, 'Lint', BridgeChatEventState.failed), 1, ''),
        _row(22, _event(BridgeChatEventKind.fork, thread: 'thread-9')),
        reply(1, 'Done'),
      ],
      turns: [runningTurn(1)],
    );
    expectOne(find.text('Running'));
    await chat.emit(
      BridgeEventKind.itemUpdated,
      item: agent(20, 'Docs', BridgeChatEventState.completed),
    );
    expectOne(find.text('Completed'));
    await chat.setTurns([turnOf(1, startedMs: 1000, endedMs: 13000)]);
    expectNone(find.text('Completed'));
    expectOne(find.text('Failed'));
    expectOne(find.text('Open fork'));
    await tap(tester, find.text('Worked for 12s'));
    expectOne(find.text('Completed'));
  });

  testWidgets('a running turn says what it waits on: its subagents, or the '
      'compaction it shows', (tester) async {
    Future<void> show(BridgeChatEvent event) => showChat(
      tester,
      transcript: [
        userMessage(1, 'Go'),
        chatItem(item(20, BridgeItemKind.event, event: event), 1, ''),
      ],
      turns: [runningTurn(1)],
    );
    const running = BridgeChatEventState.running;
    await show(_event(BridgeChatEventKind.subagent, state: running));
    expectOne(find.text('Waiting on a subagent'));
    await show(_event(BridgeChatEventKind.compaction, state: running));
    expectOne(find.text('Compacting context', findRichText: true));
    expectNone(find.text('Thinking'));
  });

  testWidgets('a reply that was withdrawn leaves no empty row', (tester) async {
    await showChat(
      tester,
      transcript: [
        userMessage(1, 'Go'),
        chatItem(item(13, BridgeItemKind.assistantMessage, ended: true), 1, ''),
        reply(1, 'Done'),
      ],
    );
    expect(find.byTooltip('Fork from this response'), findsOneWidget);
  });
}
