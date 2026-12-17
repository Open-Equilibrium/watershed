import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/composer_attachments.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/diff/diff_model.dart';
import 'package:liquid/src/rust/api/attachments.dart';
import 'package:liquid/src/session/composer_drafts.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/media_block.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  late List<String> uploads;
  late List<String> discards;
  Object? uploadError;

  setUp(() {
    uploads = [];
    discards = [];
    uploadError = null;
  });

  Future<BridgeAttachment> upload(
    String? address,
    BridgeAttachmentKind kind,
    String name,
    String mimeType,
    Uint8List bytes,
  ) async {
    uploads.add('$address ${kind.name} $name $mimeType ${bytes.length}');
    if (uploadError case final error?) throw error;
    return BridgeAttachment(
      kind: kind,
      id: 'att-${uploads.length}',
      name: name,
      mimeType: mimeType,
      sizeBytes: bytes.length,
    );
  }

  Future<void> discard(String? address, String id) async =>
      discards.add('$address $id');

  ComposerAttachments attachments() =>
      ComposerAttachments(upload: upload, discard: discard);

  MediaSource file(String name, int size) =>
      MediaSource.bytes(name, Uint8List(size));

  group('composer attachments', () {
    test('removing a ready file discards its upload', () async {
      final model = attachments();
      await model.add(Future.value([file('notes.txt', 3)]), 'host-a');
      await pumpEventQueue();
      await model.remove(model.items.single.key);
      expect(discards, ['host-a att-1']);
      expect(model.items, isEmpty);
    });

    test(
      'a failed upload blocks the send until it is retried or removed',
      () async {
        final model = attachments();
        uploadError = StateError('offline');
        await model.add(Future.value([file('notes.txt', 3)]), 'host-a');
        await pumpEventQueue();
        expect(model.failed, isTrue);
        expect(model.ready, isEmpty);

        uploadError = null;
        await model.retry(model.items.single.key);
        await pumpEventQueue();
        expect(model.failed, isFalse);
        expect(model.ready.map((attachment) => attachment.id), ['att-2']);
      },
    );

    test('a file read still pending when the composer moves keeps its draft '
        'and lands there', () async {
      final drafts = ComposerDrafts(upload: upload, discard: discard);
      const thread1 = (environment: 'env', thread: 'thread-1', newAgent: false);
      const thread2 = (environment: 'env', thread: 'thread-2', newAgent: false);
      final dir = Directory.systemTemp.createTempSync('composer-drafts');
      addTearDown(() => dir.deleteSync(recursive: true));
      final path = '${dir.path}/notes.txt';
      await File(path).writeAsBytes(Uint8List(3));

      drafts.moveTo(thread1);
      final reading = drafts.attachments.add(
        Future.value([MediaSource.file('notes.txt', path, 3)]),
        'host-a',
      );
      drafts.moveTo(thread2);
      await reading;
      await pumpEventQueue();
      expect(drafts.attachments.items, isEmpty);

      drafts.moveTo(thread1);
      expect(drafts.attachments.ready.map((attachment) => attachment.id), [
        'att-1',
      ]);
    });
  });

  group('composer', () {
    late FakeAgentHost project;
    late SessionState state;
    final pickFiles = MediaPlatform.pickFiles;

    setUp(() {
      MediaPlatform.pickFiles = () async => [file('notes.txt', 3)];
    });

    tearDown(() {
      MediaPlatform.pickFiles = pickFiles;
    });

    Future<void> show(WidgetTester tester) async {
      await tester.binding.setSurfaceSize(const Size(1600, 900));
      project = FakeAgentHost();
      project.session
        ..current = snapshotOf()
        ..chosen = choiceOf('claude-opus-5-5');
      state = SessionState(project);
      await tester.pump();
      await state.openThread('thread-1', root: acmeRoot);
      await pumpApp(tester, AgentShell(state: state, parseDiff: parsePatch));
    }

    testWidgets('a message with only files sends T3’s prompt for files alone', (
      tester,
    ) async {
      await show(tester);
      await tap(tester, find.byTooltip('Attach files'));
      await tester.pumpAndSettle();
      await tap(tester, find.byTooltip('Submit message'));
      expect(
        project.session.calls,
        contains(
          'send [User attached one or more files without additional text. '
          'Respond using the conversation context and the attached files.] '
          'attachments=att-1',
        ),
      );
    });

    testWidgets('a send removes only the files it sent, keeping a file added '
        'while it was pending', (tester) async {
      await show(tester);
      await tap(tester, find.byTooltip('Attach files'));
      await tester.pumpAndSettle();
      final sending = Completer<void>();
      project.session.gates['send'] = sending;
      await tap(tester, find.byTooltip('Submit message'));
      MediaPlatform.pickFiles = () async => [file('later.txt', 3)];
      await tap(tester, find.byTooltip('Attach files'));
      await tester.pumpAndSettle();
      sending.complete();
      await tester.pumpAndSettle();
      expect(project.session.calls.last, endsWith('attachments=att-1'));
      expect(find.text('later.txt'), findsOneWidget);
    });

    testWidgets('files attached to one thread stay with it when the composer '
        'moves to another', (tester) async {
      await show(tester);
      await tap(tester, find.byTooltip('Attach files'));
      await tester.pumpAndSettle();
      expect(find.text('notes.txt'), findsOneWidget);

      await state.openThread('thread-2', root: acmeRoot);
      await tester.pumpAndSettle();
      expect(find.text('notes.txt'), findsNothing);
      await tester.enterText(find.byKey(const Key('composer')), 'Hello');
      await tester.pumpAndSettle();
      await tap(tester, find.byTooltip('Submit message'));
      expect(project.session.calls, contains('send Hello'));

      await state.openThread('thread-1', root: acmeRoot);
      await tester.pumpAndSettle();
      expect(find.text('notes.txt'), findsOneWidget);
    });

    testWidgets('a send that fails after the composer moved returns its text '
        'and files to the thread it was sent from', (tester) async {
      await show(tester);
      await tap(tester, find.byTooltip('Attach files'));
      await tester.pumpAndSettle();
      await tester.enterText(find.byKey(const Key('composer')), 'Hello');
      await tester.pumpAndSettle();
      final sending = Completer<void>();
      project.session
        ..gates['send'] = sending
        ..sendError = StateError('offline');
      await tap(tester, find.byTooltip('Submit message'));

      await state.openThread('thread-2', root: acmeRoot);
      await tester.pumpAndSettle();
      sending.complete();
      await tester.pumpAndSettle();
      expect(find.text('notes.txt'), findsNothing);
      expect(state.composerDrafts.composer.text, isEmpty);

      await state.openThread('thread-1', root: acmeRoot);
      await tester.pumpAndSettle();
      expect(find.text('notes.txt'), findsOneWidget);
      expect(state.composerDrafts.composer.text, 'Hello');
    });

    testWidgets('files picked for a thread stay with it when the picker '
        'returns after the composer moved', (tester) async {
      await show(tester);
      final picked = Completer<List<MediaSource>>();
      MediaPlatform.pickFiles = () => picked.future;
      await tap(tester, find.byTooltip('Attach files'));

      await state.openThread('thread-2', root: acmeRoot);
      await tester.pumpAndSettle();
      picked.complete([file('notes.txt', 3)]);
      await tester.pumpAndSettle();
      expect(find.text('notes.txt'), findsNothing);

      await state.openThread('thread-1', root: acmeRoot);
      await tester.pumpAndSettle();
      expect(find.text('notes.txt'), findsOneWidget);
    });

    testWidgets('a send through a composer that a thread switch has replaced '
        'does nothing and leaves the new thread’s draft', (tester) async {
      await show(tester);
      await state.openThread('thread-2', root: acmeRoot);
      await tester.pumpAndSettle();
      await tester.enterText(find.byKey(const Key('composer')), 'Second draft');
      await tester.pumpAndSettle();
      await state.openThread('thread-1', root: acmeRoot);
      await tester.pumpAndSettle();
      await tester.enterText(find.byKey(const Key('composer')), 'Plan notes.');
      await tester.pumpAndSettle();

      await state.openThread('thread-2', root: acmeRoot);
      await tester.runAsync(() => Future<void>.delayed(Duration.zero));
      await tester.tap(find.byTooltip('Submit message'));
      expect(
        project.session.calls.where((call) => call.startsWith('send ')),
        isEmpty,
      );

      await tester.pumpAndSettle();
      expect(state.composerDrafts.composer.text, 'Second draft');
    });

    testWidgets('a send in a new thread through a composer that a thread '
        'switch has replaced does nothing', (tester) async {
      await show(tester);
      await state.openThread('thread-2', root: acmeRoot);
      await tester.pumpAndSettle();
      await tester.enterText(find.byKey(const Key('composer')), 'Second draft');
      await tester.pumpAndSettle();
      await state.openThread('thread-1', root: acmeRoot);
      await tester.pumpAndSettle();
      await tester.enterText(find.byKey(const Key('composer')), 'Plan notes.');
      await tester.pumpAndSettle();

      await state.openThread('thread-2', root: acmeRoot);
      await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
      await tester.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
      await tester.pumpAndSettle();

      expect(state.open.value.thread, 'thread-2');
      expect(state.composerDrafts.composer.text, 'Second draft');
      expect(
        project.session.calls.where((call) => call.startsWith('send ')),
        isEmpty,
      );
    });

    testWidgets('files added while a new thread’s send waits stay in that '
        'thread’s draft, and only the sent file leaves it', (tester) async {
      await show(tester);
      state.newSession();
      await tester.pumpAndSettle();
      state.chooseStartRoot(acmeRoot);
      await tap(tester, find.byTooltip('Attach files'));
      final attaching = Completer<void>();
      project.session = FakeSession(id: 'thread-3')
        ..gates['subscribe'] = attaching;
      await tap(tester, find.byTooltip('Submit message'));

      MediaPlatform.pickFiles = () async => [file('extra.txt', 3)];
      await tap(tester, find.byTooltip('Attach files'));
      expect(find.text('extra.txt'), findsOneWidget);
      attaching.complete();
      await tester.pumpAndSettle();

      final start = project.calls.singleWhere(
        (call) => call.startsWith('start '),
      );
      expect(start, endsWith('attachments=att-1'));
      final id = state.open.value.thread;
      state.newSession();
      await tester.pumpAndSettle();
      expect(find.text('extra.txt'), findsNothing);
      await state.openThread(id, root: acmeRoot);
      await tester.pumpAndSettle();
      expect(find.text('extra.txt'), findsOneWidget);
      expect(find.text('notes.txt'), findsNothing);
    });
  });
}
