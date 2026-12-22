import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/agent/citation_text.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/events.dart';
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
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
    await tester.pumpAndSettle();
    expect(chat.draft.selection.baseOffset, 11);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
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
      draft.selection = TextSelection.collapsed(offset: at);
      draft.value = TextEditingValue(
        text: draft.text.replaceRange(at, at, inserted),
        selection: TextSelection.collapsed(offset: at + inserted.length),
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

  testWidgets('the pencil opens the comment editor, and the saved comment '
      'rewrites the chip and the sent link, with focus back after the chip', (
    tester,
  ) async {
    final chat = await cite(tester, comment: true);
    await save(tester, 'Why not a channel?');
    expectOne(chat.inComposer(find.text('Why not a channel?')));
    expect(chat.composerFocused, isTrue);
    expect(chat.draft.selection.baseOffset, chat.draft.text.length);
    await chat.submit();
    expect(chat.actions, [
      'send Why slow?  ${assistantCitationLink(_quote.withComment('Why not a channel?'))}',
    ]);
  });

  for (final rich in [true, false]) {
    testWidgets(
      'undo and redo of a comment keep the ${rich ? 'rich' : 'plain'} '
      'chip',
      (tester) async {
        final settings = ChatSettingsController(
          ChatSettings(richTextComposer: rich),
        );
        final chat = await cite(tester, comment: true, settings: settings);
        const pause = Duration(seconds: 1);
        final quoted = chat.draft.text;
        await tester.pump(pause);
        await save(tester, 'Why not a channel?');
        await tester.pump(pause);
        final commented = chat.draft.text;
        expect(commented, isNot(quoted));
        await undo(tester);
        expect(chat.draft.text, quoted);
        await chat.press(LogicalKeyboardKey.keyZ, shift: true);
        expect(chat.draft.text, commented);
        await tester.pump(pause);
      },
      variant: TargetPlatformVariant.only(TargetPlatform.macOS),
    );
  }

  testWidgets('a comment longer than T3 Code accepts in UTF-16 units cannot be '
      'saved, and one at the limit can', (tester) async {
    final chat = await cite(tester, comment: true);
    await save(tester, '😀' * 4001);
    expectOne(_comment);
    expectOne(find.text('Comments are limited to 8,000 characters.'));
    await save(tester, '😀' * 4000);
    expectNone(_comment);
    expect(
      assistantCitationsIn(chat.draft.text).single.citation.comment,
      '😀' * 4000,
    );
  });

  testWidgets('a comment saved after its chip left the draft is dropped, and '
      'one saved after a failed send restored the draft lands on its chip', (
    tester,
  ) async {
    var chat = await cite(tester, comment: true);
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
  });

  testWidgets('opening a queued message writes its prompt exactly, even when '
      'its citation differs from the draft only inside the link', (
    tester,
  ) async {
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

  testWidgets('Tab from a chip reaches its pencil, which Enter opens, and Tab '
      'from the pencil returns to the text after the chip', (tester) async {
    final chat = await cite(tester);
    void focusChip() =>
        Focus.of(tester.element(chat.inComposer(find.text('Use the cache'))))
            .requestFocus();
    focusChip();
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.pumpAndSettle();
    expect(chat.composerFocused, isTrue);
    expect(chat.draft.selection.baseOffset, chat.draft.text.length);
    focusChip();
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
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

  testWidgets('a whole reply is cited once by the message id T3 Code knows it '
      'by, across paragraphs and list markers, and not without that id', (
    tester,
  ) async {
    for (final (id, text, cited) in [
      ('msg-42', 'Use the cache.\n\nThen retry.', 'Use the cache.Then retry.'),
      (
        'msg-7',
        '- Use the cache\n- Add an index',
        '•Use the cache•Add an index',
      ),
      (null, 'Use the cache first.', null),
    ]) {
      final chat = await showChat(
        tester,
        transcript: [
          _ask,
          chatItem(
            item(
              12,
              BridgeItemKind.assistantMessage,
              ended: true,
              messageId: id,
            ),
            1,
            text,
          ),
        ],
        turns: [turnOf(1)],
      );
      tester
          .state<SelectableRegionState>(
            find.descendant(
              of: find.byType(MarkdownView).last,
              matching: find.byType(SelectableRegion),
            ),
          )
          .selectAll(SelectionChangedCause.keyboard);
      await tester.pumpAndSettle();
      await tap(tester, find.widgetWithText(GhostButton, 'Cite'));
      expect(
        [
          for (final cite in assistantCitationsIn(chat.draft.text))
            (cite.citation.messageId, cite.citation.text),
        ],
        [if (cited != null) (id, cited)],
      );
      expect(
        find.text('That selection cannot be cited.').evaluate().isEmpty,
        cited != null,
      );
    }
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
          item(
            12,
            BridgeItemKind.assistantMessage,
            ended: true,
            messageId: 'msg-42',
          ),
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
}

final _pencil = find.byIcon(LucideIcons.pencil);
