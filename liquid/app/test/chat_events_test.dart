import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/api/timeline.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

BridgeChatEvent _event(
  ChatEventKind kind, {
  ChatEventState state = .completed,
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
    chatItem(item(id, .event, ended: true, event: event), 1, '');

void main() {
  setUp(readPlainMarkdown);

  testWidgets('a subagent row follows its state, and a finished turn folds '
      'the done ones but keeps a failed one and a fork', (tester) async {
    BridgeItem agent(int id, String title, ChatEventState state) => item(
      id,
      .event,
      event: _event(.subagent, title: title, state: state),
    );
    final chat = await showChat(
      tester,
      transcript: [
        userMessage(1, 'Go'),
        chatItem(agent(20, 'Docs', .running), 1, ''),
        chatItem(agent(21, 'Lint', .failed), 1, ''),
        _row(22, _event(.fork, thread: 'thread-9')),
        reply(1, 'Done'),
      ],
      turns: [runningTurn(1)],
    );
    expectOne(find.text('Running'));
    await chat.emit(.itemUpdated, item: agent(20, 'Docs', .completed));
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
        chatItem(item(20, .event, event: event), 1, ''),
      ],
      turns: [runningTurn(1)],
    );
    const running = ChatEventState.running;
    await show(_event(.subagent, state: running));
    expectOne(find.text('Waiting on a subagent'));
    await show(_event(.compaction, state: running));
    expectOne(find.text('Compacting context', findRichText: true));
    expectNone(find.text('Thinking'));
  });

  testWidgets('a reply that was withdrawn leaves no empty row', (tester) async {
    await showChat(
      tester,
      transcript: [
        userMessage(1, 'Go'),
        chatItem(item(13, .assistantMessage, ended: true), 1, ''),
        reply(1, 'Done'),
      ],
    );
    expect(find.byTooltip('Fork from this response'), findsOneWidget);
  });
}
