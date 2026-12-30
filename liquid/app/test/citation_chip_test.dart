import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/agent/citation_text.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/session/assistant_citation.dart';
import 'package:liquid/src/theme/icons.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

AssistantCitation _citedIn(String thread, {String text = 'Use the cache'}) =>
    AssistantCitation(
      environmentId: fakeEnvironment,
      threadId: thread,
      messageId: '1',
      text: text,
      start: 0,
      end: text.length,
      prefix: '',
      suffix: '',
    );

final _quote = _citedIn('thread-1');
final _comment = find.byKey(const Key('citation-comment'));
final _ask = userMessage(1, 'Why slow?');

void main() {
  setUp(readPlainMarkdown);

  Future<ChatBench> cite(
    WidgetTester tester, {
    bool comment = false,
    ChatSettingsController? settings,
  }) async {
    final chat = await showChat(tester, transcript: [_ask], chat: settings);
    await chat.type('Why slow?  ');
    chat.state.addCitation(_quote);
    await tester.pumpAndSettle();
    if (comment) await tap(tester, chat.inComposer(_pencil));
    return chat;
  }

  Future<void> save(WidgetTester tester, String comment) async {
    await tester.enterText(_comment, comment);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Save'));
  }

  testWidgets('a cited quote is one chip in the composer: the caret skips it, '
      'Backspace removes it whole, and it is sent as its link', (tester) async {
    final chat = await cite(tester);
    expectOne(find.text('Use the cache'));
    expectOne(chat.inComposer(find.byIcon(LucideIcons.quote)));
    expectNone(
      chat.inComposer(find.textContaining('t3-citation', findRichText: true)),
    );
    await tester.sendKeyEvent(.arrowLeft);
    await tester.pumpAndSettle();
    expect(chat.draft.selection.baseOffset, 11);
    await tester.sendKeyEvent(.arrowRight);
    await tester.sendKeyEvent(.backspace);
    await tester.pumpAndSettle();
    expect(chat.draft.text, 'Why slow?  ');
    expectNone(find.text('Use the cache'));

    final sent = await cite(tester);
    await sent.submit();
    expect(sent.actions, ['send Why slow?  ${assistantCitationLink(_quote)}']);
  });

  testWidgets('typing [ , inserting a citation or composing text next to a '
      'cited quote leaves its chip intact', (tester) async {
    final chat = await cite(tester);
    final draft = chat.draft;
    Future<void> insertBeforeChip(String inserted) async {
      final at = draft.text.indexOf('[');
      draft.selection = .collapsed(offset: at);
      draft.value = TextEditingValue(
        text: draft.text.replaceRange(at, at, inserted),
        selection: .collapsed(offset: at + inserted.length),
      );
      await tester.pumpAndSettle();
      expectOne(chat.inComposer(find.text('Use the cache')));
    }

    draft.value = draft.value.copyWith(
      composing: const TextRange(start: 0, end: 3),
    );
    await tester.pump();
    expectOne(chat.inComposer(find.text('Use the cache')));
    await insertBeforeChip('[');
    expect(draft.text, 'Why slow?  [${assistantCitationLink(_quote)}');
    await insertBeforeChip(
      assistantCitationLink(_citedIn('thread-1', text: 'Second quote')),
    );
    expectOne(find.text('Second quote'));
  });

  testWidgets('a comment saved after its chip left the draft is dropped, and '
      'one saved after a failed send restored the draft lands on its chip', (
    tester,
  ) async {
    var chat = await cite(tester, comment: true);
    await save(tester, '😀' * 4001);
    expectOne(_comment);
    chat.draft.text = 'Why slow?';
    await tester.pumpAndSettle();
    await save(tester, 'Why not a channel?');
    expectNone(_comment);
    expect(chat.draft.text, 'Why slow?');

    chat = await showChat(tester, transcript: [_ask]);
    final sending = chat.session.gates['send'] = Completer<void>();
    chat.session.sendError = StateError('offline');
    await chat.submit('Why slow?  ');
    chat.state.addCitation(_quote);
    await tester.pumpAndSettle();
    await tap(tester, chat.inComposer(_pencil));
    sending.complete();
    await tester.pumpAndSettle();
    await save(tester, 'Why not a channel?');
    expect(
      chat.draft.text,
      'Why slow?  \n\n'
      '${assistantCitationLink(_quote.withComment('Why not a channel?'))}',
    );

    final commented = chat.draft.text;
    chat.session.sendError = null;
    await chat.submit();
    expect(chat.actions.last, 'send $commented');
  });

  testWidgets('Tab from a chip reaches its pencil, which Enter opens, and Tab '
      'from the pencil returns to the text after the chip', (tester) async {
    final chat = await cite(tester);
    void focusChip() =>
        Focus.of(tester.element(chat.inComposer(find.text('Use the cache'))))
            .requestFocus();
    focusChip();
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(.tab);
    await tester.sendKeyEvent(.tab);
    await tester.pumpAndSettle();
    expect(chat.composerFocused, isTrue);
    expect(chat.draft.selection.baseOffset, chat.draft.text.length);
    focusChip();
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(.tab);
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expectOne(_comment);
  });

  testWidgets('the label of a chip opens its source thread, in the composer '
      'and in a sent message, whose chip has no pencil', (tester) async {
    var chat = await showTwoThreads(tester);
    chat.state.addCitation(_citedIn('thread-2'));
    await tester.pumpAndSettle();
    await tap(tester, chat.inComposer(find.text('Use the cache')));
    expect(chat.host.calls, contains('open thread-2'));
    expectNone(_comment);

    chat = await showTwoThreads(
      tester,
      transcript: [
        userMessage(
          1,
          'Why slow? ${assistantCitationLink(_citedIn('thread-2'))}',
        ),
      ],
    );
    expectOne(find.text('Why slow?'));
    expectNone(find.textContaining('t3-citation'));
    expectNone(
      find.descendant(of: find.byType(CitationChip), matching: _pencil),
    );
    await tap(tester, find.text('Use the cache'));
    expect(chat.host.calls, contains('open thread-2'));
  });

  testWidgets('a reply to a response shows above the composer, keeps the '
      'draft, goes with the message and comes back when sending fails', (
    tester,
  ) async {
    final chat = await showTwoThreads(
      tester,
      transcript: [
        _ask,
        chatItem(
          item(12, .assistantMessage, ended: true, messageId: 'msg-42'),
          1,
          'Use the cache.\n\nThen retry.',
        ),
      ],
    );
    Future<void> reply() =>
        tap(tester, find.byTooltip('Reply to this response'));
    await chat.type('Why?');
    await chat.hover(find.text('Then retry.', findRichText: true));
    await reply();
    expectOne(find.text('Replying to'));
    expectOne(find.text('Use the cache.Then retry.'));
    expect((chat.draft.text, chat.composerFocused), ('Why?', true));
    await tap(tester, find.byTooltip('Cancel reply'));
    expectNone(find.text('Replying to'));

    await reply();
    final first = chat.session;
    await chat.open('thread-2');
    expectNone(find.text('Replying to'));
    await chat.open('thread-1', first);
    expectOne(find.text('Replying to'));

    chat.session.sendError = 'offline';
    await chat.submit();
    expectOne(find.text('Replying to'));
    expect(chat.draft.text, 'Why?');
    chat.session.sendError = null;
    await chat.submit();
    expectNone(find.text('Replying to'));
    final sent = splitAssistantCitations(
      chat.actions.last.replaceFirst('send ', ''),
    );
    expect((sent.body, sent.citations.single.messageId), ('Why?', 'msg-42'));
  });

  testWidgets('a reply waits for the next message while a queued one is '
      'edited', (tester) async {
    final chat = await showChat(
      tester,
      transcript: [_ask],
      turns: [runningTurn(1), queuedTurn(2, 'Later')],
    );
    chat.state.composerDrafts.replyTo(_quote);
    await tap(tester, find.byTooltip('Edit in the composer'));
    await chat.enter('Sooner');
    expect(chat.actions.last, contains('Sooner'));
    expect(chat.actions.last, isNot(contains('t3-citation')));
    expectOne(find.text('Replying to'));
  });

  testWidgets('undo after a comment gives the uncommented chip back', (
    tester,
  ) async {
    final chat = await cite(tester, comment: true);
    final quoted = chat.draft.text;
    await tester.pump(const Duration(seconds: 1));
    await save(tester, 'Why not a channel?');
    await chord(tester, .metaLeft, .keyZ);
    expect(chat.draft.text, quoted);
  }, variant: TargetPlatformVariant.only(.macOS));

  testWidgets('opening a queued message writes its citation over one that '
      'differs only inside the link', (tester) async {
    final queued =
        'Compare ${assistantCitationLink(_quote.withComment('two'))}';
    final chat = await showChat(
      tester,
      transcript: [_ask],
      turns: [runningTurn(1), queuedTurn(2, queued)],
    );
    await chat.type('Compare ');
    chat.state.addCitation(_quote.withComment('one'));
    await tester.pumpAndSettle();
    await tap(tester, find.byTooltip('Edit in the composer'));
    expect(chat.draft.text, queued);
  });

  testWidgets('a reply without a T3 Code message id is not cited', (
    tester,
  ) async {
    final chat = await showChat(
      tester,
      transcript: [
        _ask,
        chatItem(item(12, .assistantMessage, ended: true), 1, 'Use it.'),
      ],
      turns: [turnOf(1)],
    );
    tester
        .state<SelectableRegionState>(
          inside(find.byType(MarkdownView).last, find.byType(SelectableRegion)),
        )
        .selectAll(.keyboard);
    await tester.pumpAndSettle();
    await tap(tester, find.widgetWithText(GhostButton, 'Cite'));
    expect(assistantCitationsIn(chat.draft.text), isEmpty);
  });
}

final _pencil = find.byIcon(LucideIcons.pencil);
