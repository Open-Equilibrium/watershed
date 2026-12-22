import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/draft_rows.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/session/pasted_keys.dart';
import 'package:liquid/src/session/prompt_stash.dart';
import 'package:liquid/src/session/session_state.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'pasted_keys_kit.dart';

final _answer = find.byKey(const Key('answer'));
final _macOS = TargetPlatformVariant.only(TargetPlatform.macOS);

String _saved(int stored, [String name = 'GITHUB_TOKEN']) =>
    securedKeyReference(name, keyFile(stored));

const _secretRequest = BridgeRequest(
  id: 'secret',
  turn: 1,
  questions: [],
  secret: BridgeSecretRequest(
    label: 'GITHUB_TOKEN',
    reason: 'To push.',
    file: false,
    fields: [
      BridgeSecretField(
        name: 'GITHUB_TOKEN',
        label: 'GITHUB_TOKEN',
        secret: true,
        optional: false,
      ),
    ],
  ),
);

String _secretField(WidgetTester tester) => tester
    .widgetList<TextField>(find.byType(TextField))
    .where((field) => field.obscureText)
    .single
    .controller!
    .text;

void main() {
  setUp(readPlainMarkdown);

  final secure = find.text('Secure key');
  final elsewhere = find.text(
    'These keys are saved on another agent host. Remove them to send.',
  );
  const pause = Duration(seconds: 1);

  testWidgets('a pasted key waits beside the draft, and once secured the '
      'message carries only where it is kept', (tester) async {
    final chat = await showChat(tester);
    await chat.type('Push the branch');
    await chat.paste('${fakeKey()}\n');
    expect(chat.draft.text, 'Push the branch');
    expectOne(keyChip('GITHUB_TOKEN'));

    await tap(tester, secure);
    expect(chat.host.keysStored, [(thread: 'thread-1', value: fakeKey())]);
    expect(chat.draft.text, 'Push the branch ${_saved(1)} ');
    expectNone(keyChip('GITHUB_TOKEN'));

    expect(chat.composerFocused, isTrue);
    await key(tester, LogicalKeyboardKey.enter);
    expect(chat.actions, ['send Push the branch ${_saved(1)}']);
  }, variant: _macOS);

  testWidgets('the rest of a paste goes into the draft, and ⌘Z brings back no '
      'key', (tester) async {
    final chat = await showChat(tester);
    await chat.type('Deploy: ');
    await tester.pump(const Duration(seconds: 1));
    await chat.paste('use\n${fakeKey()}\nand go');
    expect(chat.draft.text, 'Deploy: use\nand go');
    await tester.pump(const Duration(seconds: 1));

    for (var step = 0; step < 4; step++) {
      await undo(tester);
      expect(chat.draft.text, isNot(contains('ghp')));
    }
    expect(chat.keys, hasLength(1));
  }, variant: _macOS);

  testWidgets('⇧⌘V pastes a key as plain text', (tester) async {
    final chat = await showChat(tester);
    await chat.paste(fakeKey(), plain: true);
    expect(chat.draft.text, fakeKey());
    expect(chat.keys, isEmpty);
    await chat.type('');
    await chat.paste(fakeKey());
    expect(chat.draft.text, isEmpty);
    expect(chat.keys, hasLength(1));
  }, variant: _macOS);

  testWidgets('undo and redo keep a key that was pasted as plain text', (
    tester,
  ) async {
    final chat = await showChat(
      tester,
      transcript: [command(1, 1, 'git push')],
      turns: [runningTurn(1)],
      requests: [_secretRequest],
    );
    await chat.type('');
    await tester.pump(pause);
    await chat.paste(fakeKey(), plain: true);
    await tester.pump(pause);
    await undo(tester);
    expect(chat.draft.text, isEmpty);
    await chat.press(LogicalKeyboardKey.keyZ, shift: true);
    expect(chat.draft.text, fakeKey());

    await tester.pump(pause);
    await chat.type('');
    await tester.pump(pause);
    await undo(tester);
    expect(chat.draft.text, fakeKey());
    expect(chat.keys, isEmpty);
    expect(_secretField(tester), isEmpty);
  }, variant: _macOS);

  testWidgets('a key pasted as plain text comes back as it was from the stash '
      'and from another thread', (tester) async {
    final chat = await showTwoThreads(tester);
    await chat.type('- Use this:\n- ');
    await chat.paste('or that:\n${fakeKey()}', plain: true);
    final prompt = chat.draft.text;
    expect(prompt, '- Use this:\n- or that:\n${fakeKey()}');
    await chat.press(LogicalKeyboardKey.keyS);
    expect(chat.draft.text, isEmpty);
    await chat.press(LogicalKeyboardKey.keyS);
    expect(chat.draft.text, prompt);
    await chat.open('thread-2');
    expect(chat.draft.text, isEmpty);
    await chat.open('thread-1');
    expect(chat.draft.text, prompt);
    expect(chat.keys, isEmpty);
  }, variant: _macOS);

  testWidgets('a key is cut out where it was inserted, wherever the caret is', (
    tester,
  ) async {
    final chat = await showChat(tester);
    await chat.type('');
    tester.testTextInput.updateEditingValue(
      TextEditingValue(
        text: 'use\n${fakeKey()}\nand go',
        selection: const TextSelection.collapsed(offset: 0),
      ),
    );
    await tester.pumpAndSettle();
    expect(chat.draft.text, 'use\nand go');
    expect(chat.keys, hasLength(1));
  });

  testWidgets('nothing is sent or stashed while a key waits', (tester) async {
    final chat = await showChat(tester);
    await chat.type(fakeKey());
    await chat.type('Push');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expectOne(find.text('Secure or remove pending keys before sending.'));
    await chat.press(LogicalKeyboardKey.enter);
    await chat.type('/side why?');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    await chat.press(LogicalKeyboardKey.keyS);
    expectOne(find.text('Secure or remove pending keys before stashing.'));

    expect(chat.draft.text, '/side why?');
    expect(chat.actions, isEmpty);
    expect(chat.state.stash.value, isEmpty);
    expect(chat.keys, hasLength(1));
  });

  testWidgets('a chip renames its key, removes it, or pastes it as it was '
      'after a second look', (tester) async {
    final chat = await showChat(tester);
    await chat.type('TOKEN=${fakeKey()}');
    await tap(tester, keyChip('TOKEN'));
    await key(tester, LogicalKeyboardKey.escape);
    expectNone(find.text('Remove'));
    await tap(tester, keyChip('TOKEN'));
    expectOne(find.text('•••• •••• ${fakeKey().substring(36)}'));
    expectNone(find.text('Rename'));

    final name = find.byKey(const Key('key name'));
    await typeInto(tester, name, 'not a name');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(chat.keys.single.name, 'TOKEN');
    await typeInto(tester, name, 'DEPLOY_TOKEN');
    await tap(tester, find.text('Rename'));
    expect(chat.keys.single.name, 'DEPLOY_TOKEN');

    await tap(tester, find.text('Paste as is'));
    expectOne(
      find.text(
        'The full key will appear in your draft and chat history if you '
        'send it.',
      ),
    );
    await tap(tester, find.text('Cancel'));
    expect(chat.draft.text, isEmpty);
    await tap(tester, find.text('Paste as is'));
    await tap(tester, find.text('Paste as is'));
    expect(chat.draft.text, 'TOKEN=${fakeKey()}');
    expect(chat.keys, isEmpty);

    await chat.type('');
    await chat.type(fakeKey());
    await tap(tester, keyChip('GITHUB_TOKEN'));
    await tap(tester, find.text('Remove'));
    expect(chat.keys, isEmpty);
    expect(chat.draft.text, isEmpty);
  });

  testWidgets('two keys of one name are settled before they are secured '
      'together', (tester) async {
    final chat = await showChat(tester);
    await chat.type(fakeKey('1'));
    await tap(tester, secure);
    await chat.type('${chat.draft.text}\n${fakeKey('2')}\n${fakeKey('3')}');
    final all = find.text('Secure all (2)');
    await tap(tester, all);
    expect(chat.host.keysStored, hasLength(1));
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expectOne(find.text('Resolve duplicate key names before sending.'));

    await tap(tester, keyChip('GITHUB_TOKEN').first);
    expectOne(find.text('Duplicate key name'));
    await tap(tester, find.text('Replace existing'));
    expect(chat.draft.text, isNot(contains(keyFile(1))));
    await key(tester, LogicalKeyboardKey.escape);
    await tap(tester, keyChip('GITHUB_TOKEN').last);
    await tap(tester, find.text('Replace existing'));
    expect(chat.keys.single.value, fakeKey('3'));
    await key(tester, LogicalKeyboardKey.escape);
    await tap(tester, secure);
    expect(chat.draft.text.trim(), _saved(2));
  });

  testWidgets('a key that could not be secured stays a chip, says nothing of '
      'the key, and can be tried again', (tester) async {
    final chat = await showChat(tester);
    await chat.type('A=${fakeKey('1')}\nB=${fakeKey('2')}');
    final gate = chat.host.gates['store key'] = Completer();
    await tap(tester, find.text('Secure all (2)'));
    chat.host.failures['store key'] = StateError('lost ${fakeKey('1')}');
    gate.complete();
    await tester.pumpAndSettle();

    expectOne(find.text('Could not secure all keys. Try again.'));
    expectNone(find.textContaining('ghp'));
    expect(chat.draft.text, isEmpty);
    expect(chat.keys, hasLength(2));

    await tap(tester, find.text('Secure all (2)'));
    expect(chat.draft.text, '${_saved(2, 'A')} ${_saved(3, 'B')} ');
  });

  testWidgets('a host that cannot keep keys leaves the chip and says so', (
    tester,
  ) async {
    final chat = await showChat(tester);
    chat.host.storesKeys = false;
    await chat.type(fakeKey());
    await tap(tester, secure);
    expectOne(find.textContaining('This agent host cannot store keys.'));
    expect(chat.keys, hasLength(1));
    expect(chat.draft.text, isEmpty);
  });

  testWidgets('a key belongs to its thread, also when another is opened while '
      'it is being secured', (tester) async {
    final chat = await showTwoThreads(tester);
    await chat.type('First');
    await chat.paste(fakeKey());
    final gate = chat.host.gates['store key'] = Completer();
    await tester.tap(secure);
    await tester.pump();
    await chat.open('thread-2');
    expect(chat.keys, isEmpty);
    expectNone(keyChip('GITHUB_TOKEN'));
    await chat.type('Second');
    gate.complete();
    await tester.pumpAndSettle();
    expect(chat.draft.text, 'Second');

    await chat.open('thread-1');
    expect(chat.draft.text, 'First ${_saved(1)} ');
    expect(chat.keys, isEmpty);
  }, variant: _macOS);

  testWidgets('an unsent draft with only a key is listed, and Discard takes '
      'the key along until undone', (tester) async {
    final chat = await showTwoThreads(tester);
    await chat.startDraft();
    await chat.type(fakeKey());
    final draft = chat.state.thread;
    await chat.open('thread-1');
    final row = find.descendant(
      of: find.byType(DraftRows),
      matching: find.text('API key'),
    );
    expectOne(row);

    chat.state.discardDraft(draft);
    await tester.pumpAndSettle();
    expectNone(row);
    await tap(tester, find.byKey(const Key('status undo')));
    expectOne(row);
    chat.state.openDraft(draft);
    await tester.pumpAndSettle();
    expect(chat.keys.single.value, fakeKey());
  });

  testWidgets('a key pasted into a queued message is secured into it before '
      'it is saved', (tester) async {
    final chat = await showChat(
      tester,
      turns: [runningTurn(1), queuedTurn(2, 'Later')],
    );
    await tap(tester, find.byTooltip('Edit in the composer'));
    await chat.paste(fakeKey());
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(chat.draft.text, 'Later');
    expect(chat.actions, isEmpty);
    await tap(tester, secure);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(chat.actions, ['edit 2 Later ${_saved(1)}']);
  }, variant: _macOS);

  testWidgets('a message that could not be sent comes back with its secured '
      'key', (tester) async {
    final chat = await showChat(tester);
    await chat.type(fakeKey());
    await tap(tester, secure);
    chat.session.failures['send'] = 'offline';
    await chat.submit();
    expect(chat.draft.text.trim(), _saved(1));
    expect(chat.host.keysStored, hasLength(1));
  });

  testWidgets('a single key fills the open secret request, and becomes a chip '
      'when its field is filled', (tester) async {
    final chat = await showChat(
      tester,
      transcript: [command(1, 1, 'git push')],
      turns: [runningTurn(1)],
      requests: [_secretRequest],
    );
    await chat.type(fakeKey());
    expect(chat.draft.text, isEmpty);
    expect(chat.keys, isEmpty);
    expect(_secretField(tester), fakeKey());
    await chat.type(fakeKey('2'));
    expect(chat.keys.single.value, fakeKey('2'));
  });

  testWidgets('screen readers and tooltips never carry the key, shown or not', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final chat = await showChat(tester);
    await chat.type(fakeKey());
    await tap(tester, keyChip('GITHUB_TOKEN'));
    await tap(tester, find.byTooltip('Show GITHUB_TOKEN'));
    expectOne(find.text(fakeKey()));
    expect(
      find.bySemanticsLabel(RegExp('ghp|${fakeKey().substring(36)}')),
      findsNothing,
    );
    expect(
      tester
          .widgetList<Tooltip>(find.byType(Tooltip))
          .map((tip) => tip.message ?? ''),
      everyElement(isNot(contains('ghp'))),
    );
    semantics.dispose();
  });

  testWidgets('a secured key shows as its name in the composer, the message, '
      'and is deleted as one', (tester) async {
    final chat = await showChat(
      tester,
      transcript: [
        chatItem(
          item(1, BridgeItemKind.userMessage, ended: true),
          1,
          'Push with ${_saved(1)} now',
        ),
      ],
    );
    expectOne(find.textContaining('GITHUB_TOKEN now', findRichText: true));
    expectNone(find.textContaining('secrets/files', findRichText: true));

    await chat.type(fakeKey());
    await tap(tester, secure);
    expectOne(chat.inComposer(find.text('GITHUB_TOKEN')));
    await chat.type(chat.draft.text.trimRight());
    await chat.type(chat.draft.text.substring(0, chat.draft.text.length - 1));
    expect(chat.draft.text, isEmpty);
  });

  testWidgets('a stashed prompt with a secured key comes back only on the '
      'host that keeps it', (tester) async {
    final chat = await showChat(tester);
    await chat.type(fakeKey());
    await tap(tester, secure);
    final prompt = chat.draft.text.trimRight();
    await chat.press(LogicalKeyboardKey.keyS);
    final stashed = chat.state.stash.value.single;
    expect(
      StashedPrompt.decode(stashed.encode())!.environment,
      chat.state.composerEnvironment!,
    );
    chat.state.stash.value = [
      StashedPrompt(stashedMs: 1, prompt: prompt, environment: 'elsewhere'),
    ];
    await chat.press(LogicalKeyboardKey.keyS);
    expect(chat.draft.text, isEmpty);
    expectOne(find.textContaining('saved on another agent host'));
    chat.state.stash.value = [stashed];
    await chat.press(LogicalKeyboardKey.keyS);
    expect(chat.draft.text, prompt);
  });

  testWidgets('a prompt stashed while its thread points at another host goes '
      'back only where its key is', (tester) async {
    final chat = await showChat(tester);
    await chat.startDraft();
    final home = chat.state.composerEnvironment;
    await chat.type(fakeKey());
    await tap(tester, secure);
    final prompt = chat.draft.text.trimRight();
    chat.state.thread.startEnvironment = 'elsewhere';
    await chat.press(LogicalKeyboardKey.keyS);
    expect(chat.state.stash.value.single.environment, home);
    await chat.press(LogicalKeyboardKey.keyS);
    expect(chat.draft.text, isEmpty);

    chat.state.thread.startEnvironment = home;
    await chat.press(LogicalKeyboardKey.keyS);
    expect(chat.draft.text, prompt);
    chat.state.stash.value = [
      StashedPrompt(stashedMs: 1, prompt: prompt, environment: 'elsewhere'),
    ];
    await chat.type('');
    chat.state.thread.startEnvironment = 'elsewhere';
    await chat.press(LogicalKeyboardKey.keyS);
    expect(chat.draft.text, prompt);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expectOne(elsewhere);
  });

  testWidgets('a prompt with keys on two hosts is not stashed, and a queued '
      'one keeps the host of its key', (tester) async {
    final chat = await showChat(
      tester,
      turns: [
        runningTurn(1),
        turnOf(
          2,
          status: BridgeTurnStatus.queued,
          prompt: 'Later',
          queued: const BridgeQueuedMessage(
            source: BridgeQueuedSource.user,
            files: [],
            hasContext: false,
          ),
        ),
      ],
    );
    chat.state.composerDrafts.keepsKeys(_saved(8), 'elsewhere');
    chat.state.composerDrafts.keepsKeys(
      _saved(9),
      chat.state.composerEnvironment,
    );
    final both = '${_saved(8)} ${_saved(9)}';
    await chat.type(both);
    await chat.press(LogicalKeyboardKey.keyS);
    expectOne(elsewhere);
    expect(chat.draft.text, both);
    await chat.type('');

    await tap(tester, find.byTooltip('Edit in the composer'));
    await chat.type(both);
    await chat.press(LogicalKeyboardKey.keyS);
    expect(chat.state.stash.value, isEmpty);
    expect(chat.actions, isEmpty);
    await chat.type(_saved(8));
    await chat.press(LogicalKeyboardKey.keyS);
    expect(chat.state.stash.value.single.environment, 'elsewhere');
  });

  testWidgets('a key secured on one host is not sent to an agent on another', (
    tester,
  ) async {
    final chat = await showChat(tester);
    await chat.startDraft();
    await chat.type(fakeKey());
    await tap(tester, secure);
    chat.state.thread.startEnvironment = 'elsewhere';
    await chat.type('${chat.draft.text}go');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expectOne(elsewhere);
    expect(chat.host.calls, isNot(contains(startsWith('start'))));
  });

  testWidgets('an answer takes a key like a message, and closing the question '
      'moves it to the draft', (tester) async {
    final chat = await showChat(
      tester,
      requests: [
        questionsOf('q1', [questionOf('token', 'Which token?')]),
      ],
    );
    await tester.pump(const Duration(milliseconds: 500));
    await typeInto(tester, _answer, 'This one');
    await tester.enterText(_answer, 'This one\n${fakeKey()}');
    await tester.pumpAndSettle();
    await tap(tester, find.text('Submit answer'));
    expect(chat.actions, isEmpty);
    await tester.ensureVisible(keyChip('GITHUB_TOKEN'));
    await tap(tester, secure);
    await tap(tester, find.text('Submit answer'));
    expect(chat.actions, ['answer q1 token=This one ${_saved(1)}']);

    await chat.emit(BridgeEventKind.requestResolved, requestId: 'q1');
    await chat.emit(
      BridgeEventKind.requestOpened,
      request: questionsOf('q2', [questionOf('token', 'Which token?')]),
    );
    await tester.pump(const Duration(milliseconds: 500));
    await typeInto(tester, _answer, fakeKey('2'));
    await tap(tester, find.byTooltip('Close'));
    await chat.emit(BridgeEventKind.requestResolved, requestId: 'q2');
    expect(chat.keys.single.value, fakeKey('2'));
    expectOne(keyChip('GITHUB_TOKEN'));
  });

  testWidgets('undo keeps a key pasted as plain text into an answer', (
    tester,
  ) async {
    final chat = await showChat(
      tester,
      requests: [
        questionsOf('q1', [questionOf('token', 'Which token?')]),
      ],
    );
    await tester.pump(pause);
    await chat.paste(fakeKey(), plain: true, into: _answer);
    await tester.pump(pause);
    await typeInto(tester, _answer, '');
    await tester.pump(pause);
    await undo(tester);
    expectNone(keyChip('GITHUB_TOKEN'));
    expect(tester.widget<TextField>(_answer).controller!.text, fakeKey());
  }, variant: _macOS);

  testWidgets('keys fit a narrow composer', (tester) async {
    final chat = await showChat(tester, size: const Size(700, 600));
    await chat.type(
      '${'A' * 60}=${fakeKey('1')}\nSECOND_TOKEN=${fakeKey('2')}',
    );
    await tap(tester, keyChip('SECOND_TOKEN'));
    expect(tester.takeException(), isNull);
    await key(tester, LogicalKeyboardKey.escape);
    await tester.ensureVisible(find.text('Secure all (2)'));
    await tap(tester, find.text('Secure all (2)'));
    expect(chat.keys, isEmpty);
  });
}
