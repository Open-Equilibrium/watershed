import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/agent/held_list.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/document_find.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

const _turns = 60;
const _page = 10;

final _field = find.byKey(const Key('document find field'));

Finder _row(String text) =>
    inside(find.byType(HeldList), find.text(text, findRichText: true));

List<BridgeTranscriptItem> _items(int from, int to, String Function(int) say) =>
    [
      for (var turn = from; turn <= to; turn++) ...[
        chatItem(
          item(turn * 10 + 1, .userMessage, ended: true, messageId: 'm$turn'),
          turn,
          'Message $turn',
        ),
        reply(turn, say(turn)),
      ],
    ];

void main() {
  setUp(readPlainMarkdown);

  Future<ChatBench> showLong(
    WidgetTester tester, {
    String Function(int turn)? say,
    ChatSettingsController? chat,
    List<BridgeTranscriptItem>? window,
  }) => showChat(
    tester,
    size: const Size(1600, 600),
    chat: chat,
    turns: [for (var n = 1; n <= _turns; n++) turnOf(n, prompt: 'Message $n')],
    prepare: (host) {
      final text = say ?? (turn) => 'Answer $turn';
      final session = host.session;
      session.current = snapshotOf(
        turns: session.turnList,
        transcript: window ?? _items(_turns - _page + 1, _turns, text),
        earlier: '${_turns - _page}',
      );
      for (var to = _turns - _page; to > 0; to -= _page) {
        session.earlierItems['$to'] = BridgeEarlierItems(
          transcript: _items(to - _page + 1, to, text),
          earlier: to == _page ? null : '${to - _page}',
          sequence: 0,
        );
      }
    },
  );

  int reads(ChatBench chat) =>
      chat.session.calls.where((call) => call.startsWith('earlier')).length;

  bool isWhole(ChatBench chat) => chat.state.thread.isWhole;

  String label(WidgetTester tester) =>
      tester.widget<DocumentFind>(find.byType(DocumentFind)).label;

  Future<void> search(ChatBench chat, String query) async {
    if (_field.evaluate().isEmpty) await chat.press(.keyF);
    await chat.tester.enterText(_field, query);
    await chat.tester.pump();
  }

  Future<void> turnPage(WidgetTester tester) async {
    for (var frame = 0; frame < 4; frame++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  testWidgets('a long thread opens at its newest turns and reads on while one '
      'scrolls up, without moving what is read', (tester) async {
    final chat = await showLong(tester);
    expect(reads(chat), 0);
    expectOne(_row('Answer $_turns'));
    final gate = chat.session.gates['earlier'] = Completer<void>();
    for (var turn = 0; reads(chat) == 0; turn++) {
      expect(turn, lessThan(50));
      await chat.wheel(-200);
    }
    final read = _row('Answer ${_turns - _page + 2}');
    final top = tester.getTopLeft(read);
    await letArrive(tester, gate);
    expect(tester.getTopLeft(read), top);
    expect(isWhole(chat), isFalse);
    expect(reads(chat), 1);
    for (var turn = 0; !isWhole(chat); turn++) {
      expect(turn, lessThan(200));
      await chat.wheel(-400);
    }
    await chat.wheel(-4000);
    expectOne(_row('Message 1'));
    expect(reads(chat), _turns ~/ _page - 1);
    expect(
      [
        for (final item in chat.state.thread.items.value)
          if (item.kind == .userMessage) item.text.value,
      ],
      [for (var turn = 1; turn <= _turns; turn++) 'Message $turn'],
    );
  });

  testWidgets('find counts what is read, says that more may come and reads the '
      'rest while one goes on typing', (tester) async {
    final chat = await showLong(
      tester,
      say: (turn) => turn.isEven ? 'needle $turn' : 'Answer $turn',
    );
    final gate = chat.session.gates['earlier'] = Completer<void>();
    await search(chat, 'needl');
    await turnPage(tester);
    expect(label(tester), endsWith('/5+'));
    final shown = label(tester).split('/').first;
    final read = _row('Answer ${_turns - 1}');
    final top = tester.getTopLeft(read);
    gate.complete();
    await turnPage(tester);
    expect(label(tester), isNot(startsWith('$shown/')));
    await search(chat, 'needle');
    await tester.pumpAndSettle();
    expect(label(tester), endsWith('/30'));
    expect(textIn(tester, _field).focus.hasFocus, isTrue);
    expect(tester.getTopLeft(read), top);
    expect(reads(chat), _turns ~/ _page - 1);
  });

  testWidgets('a link waits only for the page that holds its message while '
      'find reads on', (tester) async {
    final chat = await showLong(tester);
    final first = chat.session.gates['earlier'] = Completer<void>();
    await search(chat, 'Answer');
    const message = _turns - _page - 5;
    final thread = chat.state.thread.key;
    chat.state.messageAsked.value = (thread: thread, message: 'm$message');
    await tester.pump();
    final next = chat.session.gates['earlier'] = Completer<void>();
    first.complete();
    await tester.pump();
    await turnPage(tester);
    expectOne(_row('Message $message'));
    await letArrive(tester, next);
  });

  testWidgets('leaving the thread ends what find reads', (tester) async {
    final chat = await showLong(tester);
    final left = chat.session;
    final gate = left.gates['earlier'] = Completer<void>();
    await search(chat, 'Answer');
    await chat.open('thread-2');
    await letArrive(tester, gate);
    expect(left.calls.where((call) => call.startsWith('earlier')).length, 1);
  });

  testWidgets('a message link crosses a tall reply', (tester) async {
    final chat = await showChat(
      tester,
      size: const Size(1600, 600),
      turns: [for (var n = 1; n <= _turns; n++) turnOf(n)],
      transcript: _items(
        1,
        _turns,
        (n) => n == 52 ? 'Line of output\n' * 200 : 'Answer $n',
      ),
    );
    chat.state.messageAsked.value = (
      thread: chat.state.thread.key,
      message: 'm35',
    );
    await tester.pumpAndSettle();
    expectOne(_row('Message 35').hitTestable());
  });
}
