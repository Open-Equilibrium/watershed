import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/composer_attachments.dart';
import 'package:liquid/src/agent/image_viewer.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/attachments.dart';
import 'package:liquid/src/rust/api/files.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/settings_page.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'scheduled_tasks_kit.dart';

final _png = BridgeFileAsset(
  mimeType: 'image/png',
  bytes: base64Decode(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==',
  ),
);

BridgeAttachment _file(String name) => BridgeAttachment(
  kind: name.endsWith('.png')
      ? BridgeAttachmentKind.image
      : BridgeAttachmentKind.file,
  id: 'host-$name',
  name: name,
  shown: name,
  mimeType: name.endsWith('.png') ? 'image/png' : 'text/plain',
  sizeBytes: 68,
);

BridgeTurn _queued(
  int number,
  String prompt, {
  List<String> files = const [],
  BridgeQueuedSource source = BridgeQueuedSource.user,
  String? routine,
  String? thread,
  String? environment,
  String? title,
  bool hasContext = false,
}) => turnOf(
  number,
  status: BridgeTurnStatus.queued,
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
  }) => showChat(
    tester,
    transcript: [userMessage(1, 'Run the build')],
    turns: [runningTurn(1), ...queued],
    threads: [
      threadOf('thread-1', title: 'Fix login'),
      threadOf('thread-2', title: 'Add tests'),
    ],
    prepare: prepare,
  );

  Future<void> stash(ChatBench chat) => chat.press(LogicalKeyboardKey.keyS);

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

  testWidgets('in a narrow composer a queued message keeps its text readable '
      'and still offers Send now', (tester) async {
    const text = 'Look at the plan first and then run every test again';
    final chat = await showChat(
      tester,
      turns: [
        runningTurn(1),
        _queued(2, text, files: ['notes.txt']),
        _queued(3, 'Then stop'),
      ],
    );
    expectOne(find.widgetWithText(GhostButton, 'Send now').first);
    await tester.binding.setSurfaceSize(const Size(740, 900));
    await tester.pumpAndSettle();
    expect(tester.getSize(find.text(text)).width, greaterThan(120));
    await tap(tester, find.byTooltip('Send now').first);
    expect(chat.actions.last, contains('send'));
  });

  testWidgets(
    'a queued message says who sent it, opens the thread of the agent '
    'that did, and what T3 delivers by itself is not in the queue',
    (tester) async {
      final chat = await show(tester, [
        _queued(2, 'Done', source: BridgeQueuedSource.completion),
        _queued(3, 'Daily', source: BridgeQueuedSource.routine, routine: 'x'),
        _queued(4, 'Go on', source: BridgeQueuedSource.host),
      ]);
      expectNone(find.text('Done'));
      expectOne(find.text('Queued message 1 of 2, not sent'));
      expectOne(find.text('Routine'));
      expectOne(find.text('Sent by T3 Code'));
      expectNone(find.byTooltip('Open thread'));

      await chat.setTurns([
        runningTurn(1),
        _queued(
          2,
          'From here',
          source: BridgeQueuedSource.agent,
          thread: 'thread-2',
        ),
        _queued(
          3,
          'From afar',
          source: BridgeQueuedSource.agent,
          thread: 'thread-9',
          environment: 'other',
          title: 'Far away',
        ),
        _queued(4, 'Unnamed', source: BridgeQueuedSource.agent),
      ]);
      expectOne(find.text('Far away'));
      expectOne(find.text('Agent'));
      await tap(tester, find.byTooltip('Open thread').first);
      expect(chat.state.thread.key.thread, 'thread-2');
    },
  );

  testWidgets('the routine of a queued message opens in its settings, also '
      'when it was deleted', (tester) async {
    final chat = await show(
      tester,
      [_queued(2, 'Daily', source: BridgeQueuedSource.routine, routine: 'x')],
      prepare: (host) => host.scheduledTaskList = [
        scheduledTaskOf('other', 'Digest'),
        scheduledTaskOf('x', 'Morning'),
      ],
    );
    await tap(tester, find.byTooltip('Open automation'));
    expectOne(find.text('Edit task'));
    expectOne(find.widgetWithText(TextField, 'Read the feeds of Morning.'));
    await tap(tester, find.text('Cancel'));
    expectNone(find.text('Edit task'));

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expectNone(find.byType(SettingsDialog));
    chat.host.scheduledTaskList = [scheduledTaskOf('other', 'Digest')];
    await tap(tester, find.byTooltip('Open automation'));
    expectNone(find.text('Edit task'));
    expectOne(find.text('Task unavailable. This task was deleted.'));
  });

  testWidgets('queued messages move one place, one move at a time', (
    tester,
  ) async {
    final chat = await show(tester, [
      for (var at = 2; at <= 5; at++) _queued(at, 'Step $at'),
    ]);
    VoidCallback? button(String label, int at) => tester
        .widgetList<InkWell>(
          find.descendant(
            of: find.byTooltip(label),
            matching: find.byType(InkWell),
          ),
        )
        .elementAt(at)
        .onTap;
    expect(button('Move up', 0), isNull);
    final moving = chat.session.gates['moveQueued'] = Completer<void>();
    await tap(tester, find.byTooltip('Move up').at(1));
    expect(chat.actions.last, 'move 3 before 2');
    expect(button('Move down', 0), isNull);
    moving.complete();
    await tester.pumpAndSettle();

    await tap(tester, find.byTooltip('Move down').at(1));
    expect(chat.actions.last, 'move 3 before 5');
    expectOne(find.text('Step 5'));
    expect(button('Move down', 3), isNull);
    await tester.ensureVisible(find.byTooltip('Move down').at(2));
    await tap(tester, find.byTooltip('Move down').at(2));
    expect(chat.actions.last, 'move 4 before null');

    await chat.setTurns([runningTurn(1), _queued(2, 'Alone')]);
    expectNone(find.byTooltip('Move up'));
  });

  testWidgets(
    'an edited message of only files opens empty and can be saved so',
    (tester) async {
      final chat = await show(tester, [
        _queued(2, attachmentOnlyPrompt, files: ['notes.txt']),
      ]);
      await tap(tester, find.byTooltip('Edit in the composer'));
      expect(chat.draft.text, isEmpty);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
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
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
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
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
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
        'host-notes.txt': BridgeFileAsset(
          mimeType: 'text/plain',
          bytes: Uint8List.fromList([1, 2]),
        ),
      }),
    );
    final edit = find.byTooltip('Edit in the composer');
    await tap(tester, edit);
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
