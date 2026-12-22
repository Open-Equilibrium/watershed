import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/composer.dart';
import 'package:liquid/src/agent/composer_commands.dart';
import 'package:liquid/src/agent/model_picker.dart';
import 'package:liquid/src/agent/side_chat.dart';
import 'package:liquid/src/agent/tabs/sliding_tabs.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/assistant_citation.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:liquid/src/workspace/media_block.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'pasted_keys_kit.dart';

final _pane = find.byType(SideChatPane);
final _panel = find.byKey(const Key('right panel'));
final _composers = find.byKey(const Key('composer'));
final _sideComposer = inside(_pane, _composers);
final _mainComposer = find.byElementPredicate(
  (element) =>
      element.widget.key == const Key('composer') &&
      element.findAncestorWidgetOfExactType<SideChatPane>() == null,
);

String _text(WidgetTester tester, Finder composer) =>
    textIn(tester, composer).controller.text;

bool _focused(WidgetTester tester, Finder composer) =>
    textIn(tester, composer).focus.hasFocus;

String? _shownTab(WidgetTester tester) {
  if (_panel.evaluate().isEmpty) return null;
  final strip = tester.widget<SlidingTabs<String>>(
    inside(_panel, find.byType(SlidingTabs<String>)),
  );
  final selected = strip.selected;
  return selected == null ? null : strip.look(selected).title;
}

Future<void> _say(WidgetTester tester, Finder composer, String text) async {
  await typeInto(tester, composer, text);
  await key(tester, LogicalKeyboardKey.enter);
}

extension on ChatBench {
  String get side => session.sideChats.last;

  FakeSession get sideSession => host.sessions[side]!;

  Future<void> sideUsed() async {
    host.used.add(side);
    sideSession.turnList = [turnOf(1, prompt: 'Asked')];
    sideSession.emit(event(BridgeEventKind.turnsChanged, 1));
    await tester.pumpAndSettle();
  }
}

void main() {
  setUp(readPlainMarkdown);

  Future<ChatBench> chatIn(WidgetTester tester) async {
    final chat = await showTwoThreads(
      tester,
      transcript: [
        chatItem(
          item(1, BridgeItemKind.userMessage, ended: true),
          1,
          'How to speed up?',
        ),
        chatItem(
          item(
            2,
            BridgeItemKind.assistantMessage,
            ended: true,
            messageId: 'msg-42',
          ),
          1,
          'Use the cache first.',
        ),
      ],
    );
    return chat;
  }

  test('/side and /btw take the rest of the message as the question', () {
    for (final (typed, prompt) in [
      ('/side why the cache?', 'why the cache?'),
      ('  /BTW why?\nand how?', 'why?\nand how?'),
      ('/side', ''),
      ('/side\nwhy?', 'why?'),
      ('/sidebar', null),
      ('ask /side', null),
      ('', null),
    ]) {
      expect(asidePrompt(typed), prompt, reason: typed);
    }
  });

  testWidgets('/side asks its question in a second thread beside the chat, '
      'which has its own session and draft', (tester) async {
    final chat = await chatIn(tester);
    await _say(tester, _mainComposer, '/side why the cache?');

    expect(chat.actions, isNot(contains(startsWith('send'))));
    expect(chat.session.calls, contains('side chat'));
    expect(chat.sideSession.calls, contains('send why the cache?'));
    expect(_shownTab(tester), 'Side chat');
    expect(_text(tester, _mainComposer), '');
    expect(_focused(tester, _sideComposer), isTrue);

    await typeInto(tester, _sideComposer, 'and here?');
    await typeInto(tester, _mainComposer, 'go on');
    expect(_text(tester, _sideComposer), 'and here?');
    await _say(tester, _sideComposer, 'and here?');
    expect(chat.sideSession.calls, contains('send and here?'));
    expect(chat.session.calls, isNot(contains('send and here?')));
    expect(_text(tester, _mainComposer), 'go on');
    await _say(tester, _mainComposer, 'go on');
    expect(chat.session.calls, contains('send go on'));
    expect(chat.state.thread.key.thread, 'thread-1');
  });

  testWidgets('the side chat of another thread is not shown, and its thread '
      'is let go of until its chat is back with the draft', (tester) async {
    final chat = await chatIn(tester);
    final main = chat.session;
    await _say(tester, _mainComposer, '/btw ');
    expect(chat.sideSession.calls, isNot(contains(startsWith('send'))));
    await typeInto(tester, _sideComposer, 'kept');
    final side = chat.sideSession;

    await chat.pick('Add tests', FakeSession(id: 'thread-2'));
    expectNone(_pane);
    expect(side.closed, isTrue);

    await chat.pick('Fix login', main);
    expect(_shownTab(tester), 'Side chat');
    expect(_text(tester, _sideComposer), 'kept');
    expect(side.closed, isFalse);
    expect(chat.host.calls, isNot(contains('delete unused ${chat.side}')));
  });

  testWidgets('closing a side chat deletes only one nothing was asked in', (
    tester,
  ) async {
    final chat = await chatIn(tester);
    await chat.openPanel('Side chat');
    final unused = chat.side;
    await tap(tester, find.byTooltip('Close side chat'));
    expectNone(_pane);
    expect(chat.host.calls, contains('delete unused $unused'));
    expect(
      chat.host.threadList.map((thread) => thread.id),
      isNot(contains(unused)),
    );

    await _say(tester, _mainComposer, '/side why?');
    await chat.sideUsed();
    final used = chat.side;
    await tap(tester, find.byTooltip('Close side chat'));
    expectNone(_pane);
    expect(chat.host.threadList.map((thread) => thread.id), contains(used));

    await chat.state.openThread(used, root: acmeRoot, host: chat.host);
    await tester.pumpAndSettle();
    expect(chat.state.thread.key.thread, 'thread-1');
    expect(_shownTab(tester), 'Side chat');
    expectOne(_pane);
  });

  testWidgets('a key pasted into a side chat stays there, and keeps an unused '
      'side chat while another thread is open', (tester) async {
    final chat = await chatIn(tester);
    final main = chat.session;
    await _say(tester, _mainComposer, '/btw ');
    await typeInto(tester, _sideComposer, fakeKey());
    final secure = find.text('Secure key');
    expectOne(inside(_pane, keyChip('GITHUB_TOKEN')));
    expectOne(keyChip('GITHUB_TOKEN'));

    await chat.pick('Add tests', FakeSession(id: 'thread-2'));
    expectNone(secure);
    await chat.pick('Fix login', main);
    await tap(tester, inside(_pane, secure));
    expect(chat.host.keysStored.single.thread, chat.side);
    expect(_text(tester, _sideComposer), contains(keyFile(1)));
    expect(_text(tester, _mainComposer), '');
  });

  testWidgets('/side leaves a waiting approval alone', (tester) async {
    final chat = await chatIn(tester);
    await chat.emit(
      BridgeEventKind.requestOpened,
      turn: 1,
      request: approvalOf('r-1'),
    );
    await _say(tester, _mainComposer, '/side why?');
    expect(chat.sideSession.calls, contains('send why?'));
    expect(chat.session.calls, isNot(contains(startsWith('respond'))));
  });

  testWidgets('a side chat that does not start gives the question back', (
    tester,
  ) async {
    final chat = await chatIn(tester);
    chat.session.failures['sideChat'] = 'no room';
    await _say(tester, _mainComposer, '/side why?');
    expectNone(_pane);
    expect(_text(tester, _mainComposer), '/side why?');
    expectOne(find.textContaining('Could not start a side chat: no room'));

    chat.session.asideError = 'offline';
    await key(tester, LogicalKeyboardKey.enter);
    expectNone(_pane);
    expect(_text(tester, _mainComposer), '/side why?');
    expectOne(
      find.textContaining('Could not send the side chat message: offline'),
    );
    expect(chat.host.calls, contains('delete unused ${chat.side}'));
  });

  testWidgets('/side does not start where there is no thread yet and keeps '
      'the text', (tester) async {
    final chat = await showChat(tester, open: null);
    await _say(tester, _mainComposer, '/side why?');
    expect(_text(tester, _mainComposer), '/side why?');
    expectOne(find.textContaining('Side chats start after the first message.'));
    expect(chat.host.startThreads, isEmpty);
  });

  testWidgets('a side chat starts none of its own', (tester) async {
    final chat = await chatIn(tester);
    await _say(tester, _mainComposer, '/side ');
    await typeInto(tester, _sideComposer, '/');
    expectNone(find.text('/side'));
    await _say(tester, _sideComposer, '/side again?');
    expect(chat.session.sideChats, hasLength(1));
    expectOne(find.textContaining('Side chats cannot start side chats.'));
    expect(_text(tester, _sideComposer), '/side again?');
  });

  testWidgets('a side chat takes one model, also as a draft', (tester) async {
    final chat = await chatIn(tester);
    final beside = SessionState.beside(chat.state);
    expect(beside.thread.draft, isTrue);
    expect(beside.thread.takesSeveralModels, isFalse);
    await beside.dispose();

    chat.host.providerList = [
      providerOf(
        models: [
          modelOf('claude-opus-5-5', 'Claude Opus 5.5'),
          modelOf('claude-sonnet-5-5', 'Claude Sonnet 5.5'),
        ],
      ),
    ];
    await _say(tester, _mainComposer, '/side ');
    await tap(tester, inside(_pane, find.byType(ModelMenu)));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tap(
      tester,
      find.byKey(const Key('model claudeAgent claude-sonnet-5-5')),
    );
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.pumpAndSettle();
    expect(chat.sideSession.chosen?.model, 'claude-sonnet-5-5');
    expect(chat.state.thread.models.value, isNull);
    expect(chat.host.calls, isNot(contains(startsWith('start '))));
  });

  testWidgets('a queued message being edited stays in its thread', (
    tester,
  ) async {
    final chat = await chatIn(tester);
    await chat.setTurns([runningTurn(1), queuedTurn(2, 'Later')]);
    await tap(tester, find.byTooltip('Edit in the composer'));
    await _say(tester, _mainComposer, '/side later');
    expectOne(find.text(queuedStaysHere));
    expect(chat.session.sideChats, isEmpty);
    expect(_text(tester, _mainComposer), '/side later');
  });

  testWidgets('the menu offers /side and /btw', (tester) async {
    final chat = await chatIn(tester);
    await typeInto(tester, _mainComposer, '/');
    expectOne(find.text('Ask a side question in a new side chat'));
    await tap(tester, find.text('Same as /side'));
    expect(_text(tester, _mainComposer), '/btw ');
    expect(chat.session.sideChats, isEmpty);
  });

  testWidgets('selected reply text is asked about in a side chat, which waits '
      'for the question', (tester) async {
    final chat = await chatIn(tester);
    tester
        .state<SelectableRegionState>(
          inside(find.byType(MarkdownView).last, find.byType(SelectableRegion)),
        )
        .selectAll(SelectionChangedCause.keyboard);
    await tester.pumpAndSettle();
    await tap(tester, find.widgetWithText(GhostButton, 'Ask in side chat'));
    expect(chat.sideSession.calls, isNot(contains(startsWith('send'))));
    expect(_text(tester, _mainComposer), '');
    expect(
      [
        for (final cite in assistantCitationsIn(_text(tester, _sideComposer)))
          cite.citation.text,
      ],
      ['Use the cache first.'],
    );
  });

  testWidgets('a used side chat goes along with the next message of the main '
      'chat', (tester) async {
    final chat = await chatIn(tester);
    await _say(tester, _mainComposer, '/side why?');
    final add = find.widgetWithText(GhostButton, 'Add to chat');
    await tap(tester, add);
    expectNone(find.byTooltip('Remove side chat'));

    await chat.sideUsed();
    await tap(tester, add);
    await tap(tester, add);
    expectOne(find.byTooltip('Remove side chat'));
    chat.session.sendError = 'offline';
    await _say(tester, _mainComposer, 'use that');
    expectOne(find.byTooltip('Remove side chat'));
    chat.session.sendError = null;
    await key(tester, LogicalKeyboardKey.enter);
    expect(chat.session.threads.single.thread, chat.side);
    expectNone(find.byTooltip('Remove side chat'));
  });

  testWidgets('deleting a side chat asks first and closes its tab', (
    tester,
  ) async {
    final chat = await chatIn(tester);
    await _say(tester, _mainComposer, '/side why?');
    final side = chat.side;
    await tap(tester, find.byTooltip('Delete side chat'));
    expectOne(find.text('Delete side chat "Side chat"?'));
    expectOne(find.text('This permanently clears its conversation history.'));
    await tap(tester, find.text('Delete'));
    expect(chat.host.calls, contains('delete $side worktree=false'));
    expectNone(_pane);
  });

  testWidgets('the tab opens its thread in the main view, where it is open '
      'only once', (tester) async {
    final chat = await chatIn(tester);
    await _say(tester, _mainComposer, '/side why?');
    await tap(tester, chat.tab('Side chat'), buttons: kSecondaryButton);
    await tap(tester, find.text('Open in main view'));
    expect(chat.state.thread.key.thread, chat.side);
    expectNone(_pane);
    expectOne(_composers);
  });

  testWidgets('its tab says when the side chat works or waits', (tester) async {
    final chat = await chatIn(tester);
    await _say(tester, _mainComposer, '/side why?');
    Future<void> told(BridgeThreadState? state, {bool running = false}) async {
      chat.host.threadList = [
        for (final thread in chat.host.threadList)
          thread.id == chat.side
              ? threadOf(
                  chat.side,
                  title: 'Why the cache',
                  running: running,
                  state: state,
                  signals: thread.signals,
                )
              : thread,
      ];
      await chat.state.loadThreads();
      await tester.pumpAndSettle();
    }

    Finder said(String text) =>
        inside(_panel, find.bySemanticsLabel(RegExp(text)));
    await told(null, running: true);
    expect(_shownTab(tester), 'Why the cache');
    expect(said('running'), findsWidgets);
    await told(BridgeThreadState.pendingApproval);
    expect(said('needs approval'), findsWidgets);
    await told(BridgeThreadState.awaitingInput);
    expect(said('needs input'), findsWidgets);
    await told(null);
    expectNone(said('needs input'));
  });

  testWidgets('a side chat closed while it still starts is deleted', (
    tester,
  ) async {
    final chat = await chatIn(tester);
    final starting = chat.session.gates['sideChat'] = Completer();
    await chat.openPanel('Side chat');
    await tester.pump(const Duration(milliseconds: 500));
    await tester.tap(find.byTooltip('Close side chat'));
    await tester.pump(const Duration(milliseconds: 500));
    expectNone(_pane);
    expect(chat.host.calls, isNot(contains(startsWith('delete unused'))));
    starting.complete();
    await tester.pumpAndSettle();
    expect(chat.host.calls, contains('delete unused ${chat.side}'));
  });

  testWidgets('a side chat that does not load can be tried again', (
    tester,
  ) async {
    final chat = await chatIn(tester);
    await _say(tester, _mainComposer, '/side why?');
    await chat.sideUsed();
    await tap(tester, find.byTooltip('Close side chat'));
    chat.host.openError = 'the host is busy';
    await chat.state.openThread(chat.side, root: acmeRoot, host: chat.host);
    await tester.pumpAndSettle();
    expectOne(inside(_pane, find.text('Could not load this thread')));
    chat.host.openError = null;
    await tap(tester, inside(_pane, find.text('Try again')));
    expectOne(_sideComposer);
  });

  for (final hidden in [false, true]) {
    testWidgets('closing a side chat keeps it with the text in its composer'
        '${hidden ? ', also behind another tab' : ''}', (tester) async {
      final chat = await chatIn(tester);
      await chat.openPanel('Side chat');
      await typeInto(tester, _sideComposer, 'a long question');
      if (hidden) await chat.openPanel('Files');
      await tap(tester, chat.tab('Side chat'), buttons: kSecondaryButton);
      await tap(tester, find.text('Close'));
      expectNone(chat.tab('Side chat'));
      expect(chat.host.calls, isNot(contains(startsWith('delete unused'))));

      await chat.state.openThread(chat.side, root: acmeRoot, host: chat.host);
      await tester.pumpAndSettle();
      expect(_text(tester, _sideComposer), 'a long question');
      expect(_focused(tester, _sideComposer), isTrue);
    });
  }

  testWidgets('closing a side chat keeps it with the files in its composer', (
    tester,
  ) async {
    final chat = await chatIn(tester);
    final pickFiles = MediaPlatform.pickFiles;
    MediaPlatform.pickFiles = () async => [
      MediaSource.bytes('notes.txt', Uint8List(3)),
    ];
    addTearDown(() => MediaPlatform.pickFiles = pickFiles);
    await chat.openPanel('Side chat');
    await tap(tester, inside(_pane, ChatBench.attach));
    await tap(tester, find.text('Files…'));
    await tap(tester, find.byTooltip('Close side chat'));
    expect(chat.host.calls, isNot(contains(startsWith('delete unused'))));
  });

  testWidgets('a quote taken aside stays when its tab closes while the side '
      'chat still starts', (tester) async {
    final chat = await chatIn(tester);
    final starting = chat.session.gates['sideChat'] = Completer();
    unawaited(chat.state.thread.startSideChat(draft: 'About this: '));
    await tester.pumpAndSettle();
    await tap(tester, find.byTooltip('Close side chat'));
    starting.complete();
    await tester.pumpAndSettle();
    expect(chat.session.sideChats, hasLength(1));
    expect(chat.host.calls, isNot(contains(startsWith('delete unused'))));
  });

  testWidgets('a question that fails while its side chat still loads takes the '
      'side chat along', (tester) async {
    final chat = await chatIn(tester);
    final starting = chat.session.gates['sideChat'] = Completer();
    chat.session.asideError = 'The provider refused.';
    await typeInto(tester, _mainComposer, '/side why?');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    starting.complete();
    await tester.pumpAndSettle();
    expectNone(chat.tab('Side chat'));
    expect(chat.host.calls, contains(startsWith('delete unused')));
    expect(_text(tester, _mainComposer), '/side why?');
  });

  testWidgets('a side chat that loads leaves the focus where the person took '
      'it', (tester) async {
    final chat = await chatIn(tester);
    final starting = chat.session.gates['sideChat'] = Completer();
    await typeInto(tester, _mainComposer, '/side why?');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    await tester.tap(_mainComposer);
    await tester.pump();
    expect(_focused(tester, _mainComposer), isTrue);
    starting.complete();
    await tester.pumpAndSettle();
    expectOne(_sideComposer);
    expect(_focused(tester, _mainComposer), isTrue);

    await chat.togglePanel();
    await chat.togglePanel();
    expect(_focused(tester, _sideComposer), isTrue);
  });
}
