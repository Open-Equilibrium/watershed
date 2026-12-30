import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/agent/chat_view.dart';
import 'package:liquid/src/agent/held_list.dart';
import 'package:liquid/src/agent/turn_rows.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/document_find.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

const _turns = 60;
const _page = 10;

final _marks = find.byKey(const Key('minimap mark'));
final _field = find.byKey(const Key('document find field'));

Finder _row(String text) => find.descendant(
  of: find.byType(HeldList),
  matching: find.text(text, findRichText: true),
);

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

  void expectSeen(WidgetTester tester, String text) => expect(
    tester
        .getRect(find.byType(ChatView))
        .contains(tester.getCenter(_row(text))),
    isTrue,
    reason: text,
  );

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
    gate.complete();
    await tester.pumpAndSettle();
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

  testWidgets('a window that shows nothing reads on until something does', (
    tester,
  ) async {
    final chat = await showLong(tester, window: const []);
    expectOne(_row('Answer ${_turns - _page}'));
    expectNone(find.text('Load earlier turns'));
    expect(isWhole(chat), isFalse);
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

  testWidgets('Next past the last match of the thread wraps to the first', (
    tester,
  ) async {
    final chat = await showChat(
      tester,
      transcript: [userMessage(1, 'needle'), reply(1, 'needle')],
      turns: [turnOf(1)],
    );
    await search(chat, 'needle');
    await tester.pumpAndSettle();
    expect(label(tester), '1/2');
    await tap(tester, find.byTooltip('Next match'));
    await tap(tester, find.byTooltip('Next match'));
    expect(label(tester), '1/2');
  });

  testWidgets('turns that could not be read offer to load again', (
    tester,
  ) async {
    final chat = await showLong(tester);
    chat.session.failures['earlier'] = StateError('Not now.');
    await chat.wheel(-20000);
    expectOne(find.text('Load earlier turns'));
  });

  testWidgets('scrolling back over a reply that grew unseen moves the rows by '
      'what the wheel turns', (tester) async {
    final streamed = item(900, .assistantMessage);
    final chat = await showChat(
      tester,
      transcript: [
        for (var n = 1; n <= 40; n++) userMessage(n, 'Message $n'),
        chatItem(streamed, 40, 'Working on it.'),
      ],
      turns: [runningTurn(40)],
    );
    await chat.wheel(-200);
    final held = find.text('Message 36');
    final heldAt = tester.getTopLeft(held).dy;
    const more = '\n\nMore\n\ntext\n\nfollows.';
    await chat.emit(.contentDelta, item: streamed, text: more);
    final added = item(901, .assistantMessage);
    await chat.emit(.itemStarted, turn: 40, item: added, text: '');
    await chat.setTurns([turnOf(40, status: .aborted)]);
    await chat.setTurns([runningTurn(40)]);
    expect(tester.getTopLeft(held).dy, moreOrLessEquals(heldAt, epsilon: 0.5));
    await chat.wheel(-1000);
    for (var times = 0; times < 6; times++) {
      await chat.emit(
        .contentDelta,
        item: streamed,
        text: '\n\nMore\n\ntext\n\nfollows.',
      );
    }
    for (var turned = 0; turned < 11; turned++) {
      final read = [
        for (var n = 40; n > 0; n--)
          if (find.text('Message $n').hitTestable() case final found
              when found.evaluate().isNotEmpty &&
                  tester.getTopLeft(found).dy > 200)
            found,
      ].last;
      final top = tester.getTopLeft(read).dy;
      await chat.wheel(100);
      expect(
        tester.getTopLeft(read).dy,
        moreOrLessEquals(top - 100, epsilon: 0.5),
      );
    }
    await search(chat, 'Message 5');
    await tester.pumpAndSettle();
    expectOne(_row('Message 5'));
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
    next.complete();
    await tester.pumpAndSettle();
  });

  testWidgets('the view follows the newest text at its end, and above it keeps '
      'the line being read', (tester) async {
    final streamed = item(900, .assistantMessage);
    final chat = await showChat(
      tester,
      transcript: [
        for (var n = 1; n <= 40; n++) userMessage(n, 'Message $n'),
        chatItem(streamed, 40, 'Working on it.'),
      ],
      turns: [runningTurn(40)],
    );
    Future<void> more([String text = '\n\nMore\n\ntext']) =>
        chat.emit(.contentDelta, item: streamed, text: text);
    double top(Finder read) => tester.getTopLeft(read).dy;
    final working = find.byType(WorkingRow);
    var was = top(working);
    await more();
    expect(top(working), moreOrLessEquals(was, epsilon: 0.5));
    await more([for (var n = 0; n < 80; n++) '\n\nLine $n.'].join());
    await chat.wheel(-400);
    final line = find.text('Line 60.', findRichText: true);
    was = top(line);
    await more();
    expect(top(line), moreOrLessEquals(was, epsilon: 0.5));
  });

  testWidgets('find goes to the nearest match above when what was read has '
      'none', (tester) async {
    final chat = await showLong(
      tester,
      say: (turn) => turn < 30 && turn.isEven ? 'needle $turn' : 'Answer $turn',
    );
    await search(chat, 'needle');
    expect(label(tester), '0/0+');
    await tester.pumpAndSettle();
    await turnPage(tester);
    await tester.pumpAndSettle();
    expect(label(tester), '14/14');
    expectSeen(tester, 'needle 28');
  });

  testWidgets('find closed stops within a page, and back at the end the far '
      'pages are dropped', (tester) async {
    final chat = await showLong(tester);
    final first = chat.session.gates['earlier'] = Completer<void>();
    await search(chat, 'Answer');
    first.complete();
    chat.session.gates.remove('earlier');
    final second = chat.session.gates['earlier'] = Completer<void>();
    await turnPage(tester);
    expect(reads(chat), 2);
    await tap(tester, find.byTooltip('Close find'));
    second.complete();
    await tester.pumpAndSettle();
    expect(reads(chat), 2);
    expect(chat.session.calls, isNot(contains('drop earlier')));
    await chat.wheel(20000);
    expect(chat.session.calls, contains('drop earlier'));
    expect(chat.state.thread.items.value.first.turn, _turns - _page + 1);
  });

  testWidgets('leaving the thread ends what find reads', (tester) async {
    final chat = await showLong(tester);
    final left = chat.session;
    final gate = left.gates['earlier'] = Completer<void>();
    await search(chat, 'Answer');
    await chat.open('thread-2');
    gate.complete();
    await tester.pumpAndSettle();
    expect(left.calls.where((call) => call.startsWith('earlier')).length, 1);
  });

  testWidgets('a match found by what stands around it is shown when the page '
      'that holds it is read', (tester) async {
    final chat = await showLong(tester, say: (turn) => 'the $turn needle');
    chat.state.findAsked.value = (
      thread: chat.state.thread.key,
      text: 'needle',
      near: (before: 'the 33 ', after: '', fromPerson: false),
    );
    await turnPage(tester);
    await tester.pumpAndSettle();
    await turnPage(tester);
    expect(label(tester), '33/60');
    expectSeen(tester, 'the 33 needle');
  });

  testWidgets('a prompt from before the window is on the minimap, shown by a '
      'link and stepped to', (tester) async {
    await showLong(tester);
    expect(_marks.evaluate().length, greaterThan(_page));
    await tap(tester, _marks.first);
    await tap(tester, inside(find.byType(Menu), find.text('Message 1')));
    expectOne(_row('Message 1'));

    final again = await showLong(tester);
    again.state.messageAsked.value = (
      thread: again.state.thread.key,
      message: 'm25',
    );
    await tester.pumpAndSettle();
    expectSeen(tester, 'Message 25');
    expect(reads(again), lessThan(_turns ~/ _page - 1));

    again.state.messageAsked.value = (
      thread: again.state.thread.key,
      message: 'gone',
    );
    await tester.pumpAndSettle();
    expectOne(find.text('The message this link names is not in this thread.'));
    expect(isWhole(again), isTrue);
    await tester.pumpAndSettle(const Duration(seconds: 10));

    final stepped = await showLong(tester);
    for (var step = 0; step < _page + 5; step++) {
      stepped.state.stepChat.value = -1;
      await tester.pumpAndSettle();
    }
    expect(stepped.state.thread.items.value.first.turn, lessThan(50));
  });

  testWidgets('the arrow keys bring back prompts from before the window', (
    tester,
  ) async {
    final chat = await showLong(tester);
    await tap(tester, chat.composer);
    for (var press = 0; press < _page + 3; press++) {
      await key(tester, .arrowUp);
      await tester.pumpAndSettle();
    }
    expect(chat.draft.text, 'Message ${_turns - _page - 2}');
  });

  testWidgets('a newest turn longer than the window opens at its message when '
      'the Chat opens there', (tester) async {
    await showLong(
      tester,
      chat: ChatSettingsController(const ChatSettings(openAtLastMessage: true)),
      window: [
        for (var n = 0; n < 30; n++)
          chatItem(
            item(9000 + n, .assistantMessage, ended: true),
            51,
            'Step $n',
          ),
      ],
    );
    await tester.pumpAndSettle();
    expectSeen(tester, 'Message 50');
  });
}
