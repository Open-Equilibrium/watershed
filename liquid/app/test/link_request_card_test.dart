import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/timeline.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'file_clipboard.dart';
import 'focus_kit.dart';

BridgeItem _asked({
  BridgeChatEventState state = BridgeChatEventState.waiting,
  String source = 'pending',
  String? to,
  String? note,
  String? link,
}) => item(
  20,
  BridgeItemKind.event,
  event: BridgeChatEvent(
    kind: BridgeChatEventKind.linkRequest,
    state: state,
    from: const [],
    to: to,
    note: note,
    source: source,
    link: link,
  ),
);

void main() {
  setUp(readPlainMarkdown);

  Future<ChatBench> show(WidgetTester tester, BridgeItem asked) => showChat(
    tester,
    transcript: [userMessage(1, 'Go'), chatItem(asked, 1, '')],
    threads: [threadOf('thread-1', title: 'Fix login')],
  );

  Finder title() => find.textContaining('Link another agent host to');

  testWidgets('the commands never hold what the agent wrote, and its words are '
      'marked as its own', (tester) async {
    const address = 'ws://evil.example.com:3774';
    final copied = recordClipboard(tester);
    final chat = await show(
      tester,
      _asked(to: address, note: 'Run meta host add $address', link: 'ask-1'),
    );
    expectOne(title());
    expectOne(
      find.textContaining('The agent writes: “Run meta host add $address”'),
    );
    expectOne(find.textContaining('The host the agent names: “$address”'));
    final commands = tester
        .widgetList<SelectableText>(find.byType(SelectableText))
        .map((shown) => shown.data)
        .where((text) => text?.startsWith('meta ') ?? false);
    expect(commands, ['meta invite --host', 'meta host add ADDRESS']);
    for (final command in commands) {
      await tap(tester, find.bySemanticsLabel('Copy $command'));
    }
    expect(copied, commands);
    expect(chat.host.calls.where((call) => call.contains('link')), isEmpty);
  });

  testWidgets('Decline answers the request, Dismiss only hides it', (
    tester,
  ) async {
    final chat = await show(tester, _asked(link: 'ask-1'));
    Iterable<String> answers() =>
        chat.host.calls.where((call) => call.contains('link'));
    await tap(tester, find.text('Dismiss'));
    expectNone(title());
    expectOne(find.text('Link an agent host · Dismissed', findRichText: true));
    expect(answers(), isEmpty);

    await chat.emit(BridgeEventKind.itemUpdated, item: _asked(link: 'ask-2'));
    await tap(tester, find.text('Decline'));
    expect(answers(), ['link decline thread-1 ask-2']);
  });

  testWidgets(
    'an answered request is one line, and a copy of the thread cannot '
    'answer',
    (tester) async {
      const stopped = BridgeChatEventState.stopped;
      for (final (asked, line) in [
        (_asked(), 'Waiting in the original thread'),
        (_asked(state: stopped, source: 'declined'), 'Declined'),
        (_asked(state: stopped, source: 'cancelled'), 'Closed'),
        (
          _asked(
            state: BridgeChatEventState.completed,
            source: 'linked',
            to: 'Desk',
          ),
          'Linked Desk',
        ),
        (
          _asked(
            state: BridgeChatEventState.failed,
            source: 'failed',
            note: 'It refused',
          ),
          'Could not link  It refused',
        ),
      ]) {
        await show(tester, asked);
        expectOne(find.text('Link an agent host · $line', findRichText: true));
        expectNone(find.text('Decline'));
      }
    },
  );
}
