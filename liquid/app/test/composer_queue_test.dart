import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/automations_dialog.dart';
import 'package:liquid/src/agent/composer_attachments.dart';
import 'package:liquid/src/agent/image_viewer.dart';
import 'package:liquid/src/rust/api/attachments.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/private_text.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/media_block.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'fake_private_text.dart';
import 'focus_kit.dart';
import 'scheduled_tasks_kit.dart';

final _png = FileAsset(
  mimeType: 'image/png',
  bytes: base64Decode(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==',
  ),
);

BridgeAttachment _file(String name) => BridgeAttachment(
  kind: name.endsWith('.png') ? .image : .file,
  id: 'host-$name',
  name: name,
  shown: name,
  mimeType: name.endsWith('.png') ? 'image/png' : 'text/plain',
  sizeBytes: name.endsWith('.png') ? _png.bytes.length : 68,
);

BridgeTurn _queued(
  int number,
  String prompt, {
  List<String> files = const [],
  BridgeQueuedSource source = .user,
  String? routine,
  String? thread,
  String? environment,
  String? title,
  bool hasContext = false,
}) => turnOf(
  number,
  status: .queued,
  prompt: prompt,
  queued: BridgeQueuedMessage(
    source: source,
    routine: routine,
    thread: thread,
    environment: environment,
    title: title,
    files: files.map(_file).toList(),
    hasContext: hasContext,
  ),
);

void main() {
  setUp(() {
    readPlainMarkdown();
    imageCache.clear();
  });

  Future<ChatBench> show(
    WidgetTester tester,
    List<BridgeTurn> queued, {
    void Function(FakeAgentHost host)? prepare,
    PrivateText? texts,
  }) => showChat(
    tester,
    transcript: [userMessage(1, 'Run the build')],
    turns: [runningTurn(1), ...queued],
    threads: [
      threadOf('thread-1', title: 'Fix login'),
      threadOf('thread-2', title: 'Add tests'),
    ],
    prepare: prepare,
    privateText: texts,
  );

  Future<void> stash(ChatBench chat) => chat.press(.keyS);

  final edit = find.byTooltip('Edit in the composer');

  testWidgets('selecting another queued item preserves unsaved typing', (
    tester,
  ) async {
    final chat = await show(tester, [
      _queued(2, 'First'),
      _queued(3, 'Second'),
    ]);
    await chat.type('Afterwards');
    await tap(tester, edit.first);
    await chat.type('Revised first');
    await tap(tester, edit.last);
    expect(chat.draft.text, 'Second');
    await tap(tester, edit.first);
    expect(chat.draft.text, 'Revised first');
    await tap(tester, find.text('Cancel'));
    expect(chat.draft.text, 'Afterwards');
  });

  testWidgets('restart keeps each revision with its queued turn', (
    tester,
  ) async {
    final store = FakePrivateText();
    Future<ChatBench> start(String second) async {
      final texts = PrivateText(() async => store);
      final chat = await show(tester, [
        _queued(2, 'First'),
        _queued(3, second),
      ], texts: texts);
      await texts.load();
      await tester.pumpAndSettle();
      return chat;
    }

    final before = await start('Second');
    await before.type('Parent only');
    await tap(tester, edit.first);
    await before.type('/side Research');
    await tap(tester, edit.last);
    await before.type('Revised second');
    await before.state.dispose();
    final after = await start('Revised remotely');
    expect(after.draft.text, 'Parent only');
    await tap(tester, edit.first);
    expect(after.draft.text, '/side Research');
    await tap(tester, edit.last);
    expect(after.draft.text, 'Revised second');
    await keyAndPump(tester, .enter);
    expect(after.actions, isEmpty);
    await tap(tester, find.text('Cancel'));
    expect(after.draft.text, 'Parent only');
  });

  testWidgets('a known remote revision is not silently overwritten', (
    tester,
  ) async {
    final chat = await show(tester, [_queued(2, 'First')]);
    await tap(tester, edit);
    await chat.type('Local revision');
    await chat.setTurns([runningTurn(1), _queued(2, 'Remote revision')]);
    expect(chat.state.thread.queued.value.single.prompt, 'Remote revision');
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expect(chat.actions, isNot(contains('edit 2 Local revision')));
    expect(chat.draft.text, 'Local revision');
    expect(chat.state.notice.value, isNotNull);
  });

  testWidgets('a failed queue save keeps the edit open for retry', (
    tester,
  ) async {
    final chat = await show(tester, [_queued(2, 'Original')]);
    await tap(tester, edit);
    chat.session.failures['editQueued'] = 'offline';
    await chat.enter('Revision');
    expect(chat.draft.text, 'Revision');
    chat.session.failures.clear();
    await chat.enter('Retry');
    expect(chat.actions.last, 'edit 2 Retry');
  });

  testWidgets('a queue edit is saved while a file of the draft beside it '
      'failed to upload', (tester) async {
    final pickFiles = MediaPlatform.pickFiles;
    addTearDown(() => MediaPlatform.pickFiles = pickFiles);
    MediaPlatform.pickFiles = () async => [.bytes('notes.txt', Uint8List(3))];
    final chat = await show(tester, [_queued(2, 'Original')]);
    chat.host.failures['upload notes.txt'] = 'the host is busy';
    await chat.attachFiles();
    await tap(tester, edit);
    await chat.enter('Revision');
    expect(chat.actions.last, 'edit 2 Revision');
    expect(chat.state.composerDrafts.attachments.failed, isTrue);
  });

  testWidgets('a pending save cannot clear newer typing or send it twice', (
    tester,
  ) async {
    final chat = await show(tester, [_queued(2, 'Original')]);
    await chat.type('Next');
    await tap(tester, edit);
    final gate = chat.session.gates['editQueued'] = Completer<void>();
    await chat.enter('Revision');
    await chat.enter('Newer');
    await letArrive(tester, gate);
    expect(chat.actions, ['edit 2 Revision']);
    expect(chat.draft.text, 'Newer');
    await tap(tester, find.text('Cancel'));
    expect(chat.draft.text, 'Next');
  });

  testWidgets(
    'a queue edit still updates the same turn after switching threads',
    (tester) async {
      final chat = await show(tester, [_queued(2, 'Original')]);
      final session = chat.session;
      await tap(tester, edit);
      await chat.type('Revision');
      await chat.open('thread-2');
      await chat.open('thread-1', session);
      await tester.tap(chat.composer);
      await tester.sendKeyEvent(.enter);
      await tester.pumpAndSettle();
      expect(chat.actions.last, 'edit 2 Revision');
    },
  );

  testWidgets('cancelling and saving a queue edit restore the unsent draft', (
    tester,
  ) async {
    final chat = await show(tester, [_queued(2, 'Original')]);
    await chat.type('Next');
    await tap(tester, edit);
    await tap(tester, find.text('Cancel'));
    expect(chat.draft.text, 'Next');
    await tap(tester, edit);
    await chat.enter('Revision');
    expect(chat.draft.text, 'Next');
  });

  Future<ChatBench> rewindChat(WidgetTester tester) => showChat(
    tester,
    turns: [turnOf(1, prompt: 'Look')],
    transcript: [
      chatItem(
        item(1, .userMessage, files: [_file('a.png')], ended: true),
        1,
        'Look',
      ),
    ],
  );

  testWidgets(
    'rewind preserves the chat on a missing file and the draft on refusal',
    (tester) async {
      final chat = await rewindChat(tester);
      await chat.type('Next');
      Future<bool> rewind() => chat.state.thread.revert(1, restoreFiles: false);
      expect(await rewind(), isFalse);
      expect(chat.actions, isNot(contains('revert 1 files=false')));
      chat.session.media['host-a.png'] = _png;
      chat.session.failures['revert'] = 'refused';
      expect(await rewind(), isFalse);
      expect(chat.actions.last, 'revert 1 files=false');
      expect(chat.state.composerDrafts.attachments.idle, isTrue);
      expect(chat.draft.text, 'Next');
    },
  );

  for (final lost in [false, true]) {
    testWidgets(
      'rewind follows its thread with a ${lost ? "lost" : "late"} reply',
      (tester) async {
        final chat = await rewindChat(tester);
        final session = chat.session;
        session.media['host-a.png'] = _png;
        session.revertedPrompt = 'Look';
        if (lost) session.failures['revert'] = 'closed before it answered';
        final gate = session.gates['revert'] = Completer<void>();
        final result = chat.state.thread.revert(1, restoreFiles: false);
        await tester.pump();
        expect(session.gates, isNot(contains('revert')));
        await chat.type('Next');
        await chat.open('thread-2');
        gate.complete();
        expect(await result, !lost);
        expect(chat.draft.text, isEmpty);
        expect(chat.state.composerDrafts.attachments.idle, isTrue);
        await chat.open('thread-1', session);
        expect(chat.draft.text, 'Next');
        expect(chat.state.composerDrafts.attachments.idle, isTrue);
        await chat.submit();
        expect(chat.actions.last, 'send Next');
        await tap(tester, edit);
        expect(chat.draft.text, 'Look');
        final files = chat.state.composerDrafts.attachments;
        expect(files.ready.single.name, 'a.png');
        expect(files.imageOf(files.items.single), _png.bytes);
      },
    );
  }

  testWidgets('a queued message moved to the end goes before none', (
    tester,
  ) async {
    final chat = await show(tester, [
      for (var at = 2; at <= 4; at++) _queued(at, 'Step $at'),
    ]);
    await tap(tester, find.byTooltip('Move down').at(1));
    expect(chat.actions.last, 'move 3 before null');
  });

  testWidgets('a queued message shows its pictures, which open, and names its '
      'files; references read as their labels', (tester) async {
    final chat = await show(
      tester,
      [
        _queued(
          2,
          'Look at [Plan L3](t3-context://v1/review-comment/c1) first',
          files: ['a.png', 'b.png'],
        ),
        _queued(3, attachmentOnlyPrompt, files: ['notes.txt']),
      ],
      prepare: (host) =>
          host.session.media.addAll({'host-a.png': _png, 'host-b.png': _png}),
    );
    expectOne(find.text('Look at Plan L3 first'));
    expectOne(find.text('notes.txt'));
    expectNone(find.text(attachmentOnlyPrompt));
    expect(chat.actions, containsAll(['media host-a.png', 'media host-b.png']));
    await tap(tester, find.bySemanticsLabel('Preview b.png'));
    expectOne(find.byType(ImageViewer));
  });

  testWidgets(
    'a queued message says who sent it, opens the thread of the agent '
    'that did, and what T3 delivers by itself is not in the queue',
    (tester) async {
      final chat = await show(tester, [
        _queued(2, 'Done', source: .completion),
        _queued(3, 'Daily', source: .routine, routine: 'x'),
        _queued(4, 'Go on', source: .host),
      ]);
      expectNone(find.text('Done'));
      expectOne(find.text('Queued message 1 of 2, not sent'));
      expectOne(find.text('Automation'));
      expectOne(find.text('Sent by T3 Code'));
      expectNone(find.byTooltip('Open thread'));

      await chat.setTurns([
        runningTurn(1),
        _queued(2, 'From here', source: .agent, thread: 'thread-2'),
        _queued(
          3,
          'From afar',
          source: .agent,
          thread: 'thread-9',
          environment: 'other',
          title: 'Far away',
        ),
        _queued(4, 'Unnamed', source: .agent),
      ]);
      expectOne(find.text('Far away'));
      expectOne(find.text('Agent'));
      await tap(tester, find.byTooltip('Open thread').first);
      expect(chat.state.thread.key.thread, 'thread-2');
    },
  );

  testWidgets('the routine of a queued message opens in the list, also '
      'when it was deleted', (tester) async {
    final chat = await show(
      tester,
      [_queued(2, 'Daily', source: .routine, routine: 'x')],
      prepare: (host) => host.scheduledTaskList = [
        scheduledTaskOf('other', 'Digest'),
        scheduledTaskOf('x', 'Morning'),
      ],
    );
    await tap(tester, find.byTooltip('Open automation'));
    expectOne(find.text('Edit Automation'));
    expectOne(find.widgetWithText(TextField, 'Read the feeds of Morning.'));
    await tap(tester, find.text('Cancel'));
    expectNone(find.text('Edit Automation'));

    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    expectNone(find.byType(AutomationsDialog));
    chat.host.taskNews.add([scheduledTaskOf('other', 'Digest')]);
    await tap(tester, find.byTooltip('Open automation'));
    expectNone(find.text('Edit Automation'));
    expectOne(find.text('This Automation is unavailable in Liquid.'));
  });

  testWidgets(
    'an edited message of only files opens empty and can be saved so',
    (tester) async {
      final chat = await show(tester, [
        _queued(2, attachmentOnlyPrompt, files: ['notes.txt']),
      ]);
      await tap(tester, find.byTooltip('Edit in the composer'));
      expect(chat.draft.text, isEmpty);
      await tester.sendKeyEvent(.enter);
      await tester.pumpAndSettle();
      expect(chat.actions.last, 'edit 2 $attachmentOnlyPrompt');
    },
  );

  testWidgets('an edited message that starts meanwhile leaves an ordinary '
      'composer', (tester) async {
    final chat = await show(tester, [
      _queued(2, attachmentOnlyPrompt, files: ['notes.txt']),
      _queued(3, 'Add a test'),
    ]);
    final edit = find.byTooltip('Edit in the composer');
    await tap(tester, edit.first);
    await chat.setTurns([runningTurn(2), _queued(3, 'Add a test')]);
    final before = chat.actions.length;
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expect(
      chat.actions
          .skip(before)
          .where((call) => call.contains(attachmentOnlyPrompt)),
      isEmpty,
    );

    await tap(tester, edit.first);
    await chat.setTurns([runningTurn(3)]);
    await chat.type('');
    chat.state.thread.intent.threads.value = [
      const BridgeThreadReference(
        environment: fakeEnvironment,
        thread: 'thread-2',
        title: 'Add tests',
      ),
    ];
    await tester.pumpAndSettle();
    final sent = chat.actions.length;
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expect(chat.actions.length, greaterThan(sent));
  });

  testWidgets('a message whose move to the stash went unanswered stays in the '
      'stash with its files', (tester) async {
    final chat = await show(tester, [_queued(2, 'Add a test')]);
    chat.session.failures['cancelQueued'] =
        'T3 closed the connection before it answered; '
        'the call was not sent again';
    await tap(tester, find.byTooltip('Edit in the composer'));
    await stash(chat);
    expect(chat.state.stash.value.single.prompt, 'Add a test');
    expect(chat.draft.text, isEmpty);
    expectNone(find.text('Editing in the composer'));
    expectOne(
      find.text(
        'The connection broke before the host answered. '
        'This prompt is in the stash and may also still be queued.',
      ),
    );
  });

  testWidgets('⌘S while a queued message is edited moves it to the stash with '
      'its files, and leaves what waits in the composer', (tester) async {
    final chat = await show(
      tester,
      [
        _queued(2, 'Add a test', files: ['a.png', 'notes.txt']),
      ],
      prepare: (host) => host.session.media.addAll({
        'host-a.png': _png,
        'host-notes.txt': FileAsset(
          mimeType: 'text/plain',
          bytes: .fromList([1, 2]),
        ),
      }),
    );
    final edit = find.byTooltip('Edit in the composer');
    await tap(tester, edit);
    expect(chat.submitButton.label, 'Update queued message');
    await chat.type('Add two tests');
    await stash(chat);
    expect(chat.actions.last, 'cancel 2');
    expect(chat.draft.text, isEmpty);
    expectNone(find.text('Editing in the composer'));
    final entry = chat.state.stash.value.single;
    expect(entry.prompt, 'Add two tests');
    expect(entry.files.map((file) => (file.name, file.image)), [
      ('a.png', true),
      ('notes.txt', false),
    ]);
    expect(entry.files.last.bytes, [1, 2]);
  });

  testWidgets('a queued message the host keeps stays in the queue, not in the '
      'stash, and one with other context is not stashed', (tester) async {
    final chat = await show(tester, [
      _queued(2, 'Add a test'),
      _queued(3, 'Fix this', hasContext: true),
    ]);
    chat.session.failures['cancelQueued'] = StateError('It runs already.');
    await tap(tester, find.byTooltip('Edit in the composer').first);
    await stash(chat);
    expect(chat.state.stash.value, isEmpty);
    expect(chat.draft.text, 'Add a test');
    expectOne(find.text('Editing in the composer'));
    expectOne(
      find.text(
        'Could not move the queued message to the stash. '
        'The message is still queued.',
      ),
    );

    await tap(tester, find.text('Cancel'));
    await tap(tester, find.byTooltip('Edit in the composer').last);
    await stash(chat);
    expect(chat.state.stash.value, isEmpty);
    expect(chat.draft.text, 'Fix this');
  });
}
