import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/glass.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/media_block.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

final _ask = userMessage(1, 'Run the build');

final _comment = BridgeReviewComment(
  sectionId: 'section-1',
  sectionTitle: 'Browser',
  filePath: 'lib/src/browser/browser_tab_with_long_name.dart',
  startIndex: 0,
  endIndex: 3,
  rangeLabel: '120 to 180',
  text: 'Rename this.',
  diff: '',
  fenceLanguage: 'diff',
);

void _pickNotes() {
  final pickFiles = MediaPlatform.pickFiles;
  MediaPlatform.pickFiles = () async => [
    MediaSource.bytes('notes.txt', Uint8List(3)),
  ];
  addTearDown(() => MediaPlatform.pickFiles = pickFiles);
}

void main() {
  setUp(readPlainMarkdown);

  Future<(ChatBench, Completer<void>)> startAttaching(
    WidgetTester tester,
  ) async {
    final chat = await showChat(tester);
    await chat.startDraft();
    final attaching = Completer<void>();
    chat.host.session = FakeSession(id: 'thread-3')
      ..gates['subscribe'] = attaching;
    await chat.submit('Hello agent');
    return (chat, attaching);
  }

  Future<ChatBench> showApprovals(
    WidgetTester tester, {
    List<String> ids = const ['a1', 'a2'],
    FollowUp followUp = FollowUp.steer,
  }) => showChat(
    tester,
    chat: ChatSettingsController(ChatSettings(followUp: followUp)),
    transcript: [_ask],
    turns: [runningTurn(1)],
    requests: [for (final id in ids) approvalOf(id)],
  );

  testWidgets('a prompt that cannot be sent or started stays in the composer', (
    tester,
  ) async {
    final chat = await showChat(tester);
    await chat.startDraft();
    chat.state.thread.model.value = null;
    await chat.submit('Hello agent');
    expectOne(find.text('No model is available.'));
    expect(chat.draft.text, 'Hello agent');

    final host = FakeAgentHost();
    final answered = host.gates['environmentId'] = Completer<void>();
    final starting = ChatBench(tester, host, SessionState(host));
    await tester.pumpWidget(const SizedBox());
    await starting.show();
    starting.state.chooseStartRoot(acmeRoot);
    await starting.type('Hello agent');
    answered.complete();
    await tester.pumpAndSettle();
    host.openError = StateError('the host is busy');
    await starting.submit();
    expect(starting.draft.text, 'Hello agent');
  });

  testWidgets('while a new thread attaches Submit waits, so no second start '
      'begins, and what is typed becomes that thread’s draft', (tester) async {
    final (chat, attaching) = await startAttaching(tester);
    await chat.type('Follow up');
    expect(chat.submitButton.onPressed, isNull);
    expect(chat.submitButton.disabledReason, 'Sending when ready');
    expect(
      chat.host.calls.where((call) => call.startsWith('start ')),
      hasLength(1),
    );

    attaching.complete();
    await tester.pumpAndSettle();
    expect(chat.state.open.value.thread, chat.host.startThreads.single);
    expect(chat.draft.text, 'Follow up');
    await chat.submit();
    expect(chat.actions, ['send Follow up']);
  });

  testWidgets('an open thread’s Submit sends while a new thread attaches', (
    tester,
  ) async {
    final (chat, attaching) = await startAttaching(tester);
    await chat.open('thread-1');
    await chat.submit('Follow up');
    expect(chat.actions, ['send Follow up']);
    attaching.complete();
    await tester.pumpAndSettle();
  });

  testWidgets('Submit says why it waits while a thread loads and after that '
      'fails', (tester) async {
    final chat = await showChat(tester);
    final loading = Completer<void>();
    chat.host.session = FakeSession(id: 'thread-2')
      ..gates['subscribe'] = loading
      ..failures['subscribe'] = StateError('the host is busy');
    unawaited(chat.state.openThread('thread-2', root: acmeRoot));
    await tester.pump();
    expect(chat.submitButton.disabledReason, 'Loading the thread…');
    loading.complete();
    await tester.pumpAndSettle();
    expect(chat.submitButton.disabledReason, 'Could not open the thread');
  });

  testWidgets('an edited queued message says Saving until it is saved, and one '
      'that starts meanwhile is sent as a new message', (tester) async {
    final chat = await showChat(
      tester,
      transcript: [_ask],
      turns: [runningTurn(1), queuedTurn(2, 'Add a test')],
    );
    final saving = chat.session.gates['editQueued'] = Completer<void>();
    await tap(tester, find.byTooltip('Edit in the composer'));
    await chat.type('Add a fix');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    expectOne(find.text('Saving'));
    saving.complete();
    await tester.pumpAndSettle();
    expectNone(find.text('Saving'));

    await tap(tester, find.byTooltip('Edit in the composer'));
    chat.session.turnList = [runningTurn(1), runningTurn(2)];
    await chat.emit(BridgeEventKind.turnStarted, turn: 2);
    await chat.enter('Add a fix');
    expect(chat.actions.last, 'steer Add a fix');
  });

  testWidgets('Option-Up edits the last queued message, also after another '
      'thread was opened', (tester) async {
    FakeSession queued(String id, String prompt) {
      final turns = [
        runningTurn(1),
        queuedTurn(2, 'First'),
        queuedTurn(3, prompt),
      ];
      return FakeSession(id: id)
        ..current = snapshotOf(transcript: [_ask], turns: turns)
        ..turnList = turns;
    }

    final chat = await showChat(tester, open: null);
    for (final (id, prompt) in [
      ('thread-1', 'Add a test'),
      ('thread-2', 'Ship it'),
    ]) {
      await chat.open(id, queued(id, prompt));
      await tap(tester, chat.composer);
      await tester.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
      await tester.pumpAndSettle();
      expect(chat.draft.text, prompt);
      expectOne(find.text('Editing in the composer'));
    }
  });

  testWidgets('a long queue shows its first messages until asked for all, or '
      'until a hidden one is edited', (tester) async {
    Future<ChatBench> show(int count) => showChat(
      tester,
      transcript: [_ask],
      turns: [
        runningTurn(1),
        for (var at = 1; at <= count; at++) queuedTurn(at + 1, 'Follow-up $at'),
      ],
    );
    await show(3);
    expect(find.textContaining('Follow-up'), findsNWidgets(3));
    expectNone(find.textContaining('Show all'));

    final chat = await show(5);
    expect(find.textContaining('Follow-up'), findsNWidgets(2));
    expectOne(find.text('Queued message 2 of 5, not sent'));
    await tap(tester, find.text('Show all 5 queued'));
    expect(find.textContaining('Follow-up'), findsNWidgets(5));
    await tap(tester, find.text('Show fewer'));
    expect(find.textContaining('Follow-up'), findsNWidgets(2));

    await tap(tester, chat.composer);
    await chord(tester, LogicalKeyboardKey.altLeft, LogicalKeyboardKey.arrowUp);
    expectOne(find.text('Editing in the composer'));
    expectOne(find.text('Show fewer'));
  });

  testWidgets('Escape in the composer stops the running turn once and keeps '
      'the draft', (tester) async {
    final chat = await showChat(
      tester,
      transcript: [_ask],
      turns: [runningTurn(1)],
    );
    await chat.type('Use the other flag');
    for (var press = 0; press < 2; press++) {
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pump();
    }
    expect(chat.actions, ['stop']);
    expect(chat.draft.text, 'Use the other flag');
    chat.session.turnList = [turnOf(1)];
    await chat.emit(BridgeEventKind.turnCompleted, turn: 1);
  });

  testWidgets('a message sent while approvals wait declines each of them, then '
      'steers, or queues behind the turn with Command', (tester) async {
    var chat = await showApprovals(tester, followUp: FollowUp.queue);
    await chat.type('Use the other flag');
    expectOne(find.bySemanticsLabel('Steer message'));
    expectNone(find.bySemanticsLabel('Queue message'));
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(chat.actions, [
      'respond a1 decline',
      'respond a2 decline',
      'steer Use the other flag',
    ]);

    chat = await showApprovals(tester, ids: ['a1']);
    await chat.type('Use the other flag');
    await chat.press(LogicalKeyboardKey.enter);
    expect(chat.actions, ['respond a1 decline', 'send Use the other flag']);
  });

  testWidgets('a decline that fails stops the message: nothing is sent and the '
      'draft stays', (tester) async {
    final chat = await showApprovals(tester);
    chat.session.failures['respond a1'] = StateError('host refused');
    await chat.enter('Use the other flag');
    expect(chat.actions, ['respond a1 decline']);
    expect(chat.draft.text, 'Use the other flag');
    expectOne(find.textContaining('Could not answer'));
  });

  testWidgets('opening another thread before the declines finish cancels the '
      'message, which keeps its draft and files', (tester) async {
    _pickNotes();
    final chat = await showApprovals(tester);
    final origin = chat.session;
    final declined = origin.gates['respond a1'] = Completer<void>();
    await tap(tester, find.byTooltip('Attach files'));
    await chat.type('Use the other flag');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();

    final other = FakeSession(id: 'thread-2')
      ..current = snapshotOf(
        requests: [
          questionsOf('q1', [questionOf('scope', 'Which scope?')]),
        ],
      );
    await chat.open('thread-2', other);
    expectOne(find.text('Which scope?'));
    declined.complete();
    await tester.pumpAndSettle();
    expect(ChatBench.actionsOf(origin), ['respond a1 decline']);
    expect(ChatBench.actionsOf(other), isEmpty);

    await chat.open('thread-1');
    expect(chat.draft.text, 'Use the other flag');
    expectOne(find.text('notes.txt'));
  });

  testWidgets('a long draft scrolls inside a composer of at most 208 px that '
      'keeps Submit on screen', (tester) async {
    _pickNotes();
    for (final size in [
      const Size(900, 240),
      Size(WsMetrics.widthSide + 520, 900),
    ]) {
      final chat = await showChat(tester, transcript: [_ask], size: size);
      await chat.type(
        [for (var line = 0; line < 30; line++) 'line'].join('\n'),
      );
      await tap(tester, find.byTooltip('Attach files'));
      expectOne(find.text('notes.txt'));
      expect(tester.takeException(), isNull);
      expect(tester.getSize(chat.composer).height, lessThanOrEqualTo(208));
      final submit = tester.getRect(find.byType(SendButton));
      expect(
        tester.getBottomLeft(chat.composer).dy,
        lessThanOrEqualTo(submit.top),
      );
      expect(submit.bottom, lessThanOrEqualTo(size.height));
    }
  });

  testWidgets('a review comment chip names its remove button and shows its '
      'whole line range', (tester) async {
    final chat = await showChat(tester);
    chat.state.thread.diff.comments.value = [_comment];
    await tester.pumpAndSettle();
    expectOne(find.byTooltip('Remove review comment'));
    expect(
      tester
          .renderObject<RenderParagraph>(
            find.textContaining('120 to 180', findRichText: true),
          )
          .didExceedMaxLines,
      isFalse,
    );
  });

  testWidgets('a review comment is sent once, also when Send is clicked twice, '
      'and a refused message brings it back', (tester) async {
    final chat = await showChat(tester);
    final comments = chat.state.thread.diff.comments;
    comments.value = [_comment];
    await tester.pumpAndSettle();
    final sending = chat.session.gates['send'] = Completer<void>();
    await tester.tap(find.byType(SendButton));
    await tester.pump(const Duration(seconds: 1));
    await tester.tap(find.byType(SendButton), warnIfMissed: false);
    await tester.pump();
    sending.complete();
    await tester.pumpAndSettle();
    expect(chat.session.reviewComments, [_comment]);
    expect(comments.value, isEmpty);

    comments.value = [_comment];
    chat.session.sendError = 'the agent is busy';
    await tester.pumpAndSettle();
    await tap(tester, find.byType(SendButton));
    expect(comments.value, [_comment]);
  });

  testWidgets('an agent thread asks on neutral glass with T3’s placeholder, '
      'and a Tide thread on violet glass', (tester) async {
    for (final (builtIn, hint, rim) in [
      (false, 'Ask anything. @ files, \$ skills, / commands', GlassRim.neutral),
      (true, 'Ask Tide. @ mention, / commands', GlassRim.tide),
    ]) {
      final chat = await showChat(tester, builtIn: builtIn);
      expect(
        tester.widget<TextField>(chat.composer).decoration?.hintText,
        hint,
      );
      final glass = find
          .ancestor(of: chat.composer, matching: find.byType(Glass))
          .first;
      expect(tester.widget<Glass>(glass).rim, rim);
    }
  });
}
