import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/composer_attachments.dart';
import 'package:liquid/src/agent/image_fit.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/rust/api/attachments.dart';
import 'package:liquid/src/session/composer_drafts.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/media_block.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'shared_state.dart';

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
      shown: name,
      mimeType: mimeType,
      sizeBytes: bytes.length,
    );
  }

  Future<void> discard(String? address, String id) async =>
      discards.add('$address $id');

  ComposerAttachments attachments({
    ImageFit fit = fitImage,
    bool resizeImages = true,
  }) => ComposerAttachments(
    upload: upload,
    discard: discard,
    fit: fit,
    resizeImages: () => resizeImages,
  );

  MediaSource file(String name, int size) => .bytes(name, Uint8List(size));

  group('composer attachments', () {
    test('an image is fitted before it is uploaded, as the setting says, and '
        'takes the name of its new format', () async {
      final asked = <String>[];
      Future<FittedImage?> fit(
        Uint8List bytes, {
        required bool resize,
        required int maxBytes,
      }) async {
        asked.add('${bytes.length} resize=$resize');
        return (bytes: Uint8List(5), jpeg: bytes.length > 20);
      }

      for (final resize in [true, false]) {
        final model = attachments(fit: fit, resizeImages: resize);
        final refused = await model.add(
          Future.value([
            file('shot.png', 20),
            file('large.png', 11 * 1024 * 1024),
            file('photo.HEIC', 30),
            file('notes.txt', 3),
          ]),
          'host-a',
        );
        await pumpEventQueue();
        expect(refused, isEmpty);
        expect(uploads, [
          'host-a image shot.png image/png 5',
          'host-a image large.jpg image/jpeg 5',
          'host-a image photo.jpg image/jpeg 5',
          'host-a file notes.txt text/plain 3',
        ]);
        expect(asked, [
          '20 resize=$resize',
          '${11 * 1024 * 1024} resize=$resize',
          '30 resize=$resize',
        ]);
        uploads.clear();
        asked.clear();
      }
    });

    test('an image that cannot be read or made small enough is refused by '
        'name', () async {
      for (final (reason, text) in [
        (ImageRefusal.unreadable, "'a.heic' is empty or could not be read."),
        (ImageRefusal.tooLarge, "'a.heic' exceeds the 10 MB attachment limit."),
      ]) {
        final model = attachments(
          fit: (_, {required resize, required maxBytes}) async =>
              throw ImageRefused(reason),
        );
        expect(await model.add(Future.value([file('a.heic', 20)]), null), [
          text,
        ]);
        expect(model.items, isEmpty);
      }
      expect(uploads, isEmpty);
    });

    test(
      'nothing is sent while an image is still being made smaller',
      () async {
        final fitting = Completer<FittedImage?>();
        final model = attachments(
          fit: (_, {required resize, required maxBytes}) => fitting.future,
        );
        final seen = <bool>[];
        model.addListener(() => seen.add(model.canSend));
        final adding = model.add(Future.value([file('shot.png', 3)]), 'host-a');
        expect(model.canSend, isFalse);
        expect(model.uploading, isTrue);
        expect(seen, [false]);
        fitting.complete(null);
        await adding;
        await pumpEventQueue();
        expect(model.ready, hasLength(1));
        expect(model.canSend, isTrue);
        expect(seen.last, isTrue);
      },
    );

    test('removing a ready file discards its upload', () async {
      final model = attachments();
      await model.add(Future.value([file('notes.txt', 3)]), 'host-a');
      await pumpEventQueue();
      await model.remove(model.items.single.key);
      expect(discards, ['host-a att-1']);
      expect(model.items, isEmpty);
    });

    test('a file removed while its message is sent keeps its upload until the '
        'send fails', () async {
      for (final delivered in [true, false]) {
        discards.clear();
        final model = attachments();
        await model.add(Future.value([file('notes.txt', 3)]), 'host-a');
        await pumpEventQueue();
        final sent = model.ready;
        model.hold(sent);
        await model.remove(model.items.single.key);
        expect(model.items, isEmpty);
        expect(discards, isEmpty);
        model.release(sent, delivered: delivered);
        expect(discards, delivered ? isEmpty : ['host-a ${sent.single.id}']);
      }
    });

    test('an image drawn on while its message is sent keeps both uploads until '
        'the send ends', () async {
      final model = attachments();
      await model.add(Future.value([file('shot.png', 3)]), 'host-a');
      await pumpEventQueue();
      final sent = model.ready;
      model.hold(sent);
      await model.redraw(model.items.single.key, 'shot.png', Uint8List(4));
      expect(discards, isEmpty);
      model.release(sent, delivered: true);
      expect(discards, isEmpty);
      expect(model.items.single.id, 'att-2');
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
        Future.value([.file('notes.txt', path, 3)]),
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
    final pickFiles = MediaPlatform.pickFiles;

    setUp(() {
      giveBackAfterTest();
      MediaPlatform.pickFiles = () async => [file('notes.txt', 3)];
    });

    tearDown(() {
      MediaPlatform.pickFiles = pickFiles;
    });

    final notes = find.text('notes.txt');

    testWidgets('a file attached without a project goes to This Mac, the '
        'agent host shown for the thread', (tester) async {
      final here = FakeAgentHost();
      final studio = FakeAgentHost()..environment = 'env-studio';
      final state = SessionState(here);
      addTearDown(state.dispose);
      await state.addHost('studio', studio);
      await state.startOn('studio');
      state.chooseStartRoot(acmeRoot);
      await pumpApp(tester, AgentShell(state: state));
      final studioName = find.text('Run on ${state.hostNameOf('studio')}');
      expectOne(studioName);
      await tap(tester, find.byKey(const Key('start project')));
      await tap(tester, find.byKey(const Key('project no project')));
      expectNone(studioName);
      expectOne(find.text('Run on ${state.hostNameOf(null)}'));
      await ChatBench.attachFilesIn(tester);
      expect(studio.calls.where((call) => call.startsWith('upload ')), isEmpty);
      expect(here.calls.where((call) => call.startsWith('upload ')), [
        contains('notes.txt'),
      ]);
    });

    Iterable<String> sends(ChatBench chat) =>
        chat.actions.where((call) => call.startsWith('send '));

    Future<ChatBench> showAttached(WidgetTester tester) async {
      final chat = await showChat(tester);
      await ChatBench.attachFilesIn(tester);
      return chat;
    }

    Future<void> open(ChatBench chat, String thread) async {
      await chat.state.openThread(thread, root: acmeRoot);
      await chat.tester.pumpAndSettle();
    }

    testWidgets('a message waits for the image that is being made smaller', (
      tester,
    ) async {
      final chat = await showAttached(tester);
      final reading = Completer<List<MediaSource>>();
      unawaited(
        chat.state.composerDrafts.attachments.add(reading.future, null),
      );
      await chat.enter('Look at this');
      expect(
        chat.session.calls.where((call) => call.startsWith('send')),
        isEmpty,
      );
      expect(find.byTooltip('Wait for the uploads to finish'), findsOneWidget);
      reading.complete([]);
      await tester.pumpAndSettle();
      await chat.submit();
      expect(
        chat.session.calls.where((call) => call.startsWith('send')),
        hasLength(1),
      );
    });

    testWidgets('a message with only files sends T3’s prompt for files alone', (
      tester,
    ) async {
      final chat = await showAttached(tester);
      await chat.submit();
      expect(
        chat.session.calls,
        contains(
          'send [User attached one or more files without additional text. '
          'Respond using the conversation context and the attached files.] '
          'attachments=att-1',
        ),
      );
    });

    testWidgets('a send removes only the files it sent, keeping a file added '
        'while it was pending', (tester) async {
      final chat = await showAttached(tester);
      final sending = Completer<void>();
      chat.session.gates['send'] = sending;
      await chat.submit();
      giveBackAfterTest();
      MediaPlatform.pickFiles = () async => [file('later.txt', 3)];
      await ChatBench.attachFilesIn(tester);
      sending.complete();
      await tester.pumpAndSettle();
      expect(chat.session.calls.last, endsWith('attachments=att-1'));
      expectOne(find.text('later.txt'));
    });

    testWidgets('files attached to one thread stay with it when the composer '
        'moves to another', (tester) async {
      final chat = await showAttached(tester);
      expectOne(notes);

      await open(chat, 'thread-2');
      expectNone(notes);
      await chat.submit('Hello');
      expect(chat.session.calls, contains('send Hello'));

      await open(chat, 'thread-1');
      expectOne(notes);
    });

    testWidgets('a send that fails after the composer moved returns its text '
        'and files to the thread it was sent from', (tester) async {
      final chat = await showAttached(tester);
      await chat.type('Hello');
      final sending = Completer<void>();
      chat.session
        ..gates['send'] = sending
        ..sendError = StateError('offline');
      await chat.submit();

      await open(chat, 'thread-2');
      sending.complete();
      await tester.pumpAndSettle();
      expectNone(notes);
      expect(chat.draft.text, isEmpty);

      await open(chat, 'thread-1');
      expectOne(notes);
      expect(chat.draft.text, 'Hello');
    });

    testWidgets('files picked for a thread stay with it when the picker '
        'returns after the composer moved', (tester) async {
      final chat = await showChat(tester);
      final picked = Completer<List<MediaSource>>();
      giveBackAfterTest();
      MediaPlatform.pickFiles = () => picked.future;
      await ChatBench.attachFilesIn(tester);

      await open(chat, 'thread-2');
      picked.complete([file('notes.txt', 3)]);
      await tester.pumpAndSettle();
      expectNone(notes);

      await open(chat, 'thread-1');
      expectOne(notes);
    });

    testWidgets('a send, also one into a new thread, through a composer that a '
        'thread switch has replaced does nothing', (tester) async {
      for (final elsewhere in [false, true]) {
        final chat = await showChat(tester);
        await open(chat, 'thread-2');
        await chat.type('Second draft');
        await open(chat, 'thread-1');
        await chat.type('Plan notes.');

        await chat.state.openThread('thread-2', root: acmeRoot);
        if (elsewhere) {
          await chat.press(.enter, option: true);
        } else {
          await tester.idle();
          await tester.tap(find.byTooltip('Submit message'));
        }
        expect(sends(chat), isEmpty);
        await tester.pumpAndSettle();
        expect(chat.state.open.value.thread, 'thread-2');
        expect(chat.draft.text, 'Second draft');
        expect(sends(chat), isEmpty);
      }
    });

    for (final opened in [null, 'thread-1']) {
      testWidgets('files and text of ${opened ?? 'a new thread'} never reach '
          'another agent host at its address, and the text waits for a new '
          'choice', (tester) async {
        final chat = await showChat(tester, open: opened);
        final shown = chat.state.thread;
        final other = FakeAgentHost()..environment = 'other-env';
        Iterable<String> received() =>
            other.calls.where((c) => c.startsWith(RegExp('upload |start ')));
        await chat.state.addHost(null, other);
        await tester.pumpAndSettle();
        expect(chat.state.thread, same(shown));

        await ChatBench.attachFilesIn(tester);
        expectOne(notes);
        await tap(tester, find.byTooltip('Remove notes.txt'));
        expectNone(notes);
        await chat.type('For A only');
        if (opened == null) await chat.submit();
        expect(received(), isEmpty);
        expect(chat.draft.text, 'For A only');
        if (opened != null) return;

        chat.state.chooseStartRoot(acmeRoot);
        await tester.pumpAndSettle();
        await ChatBench.attachFilesIn(tester);
        await chat.submit('For B');
        expect(received(), hasLength(2));
      });
    }

    testWidgets('files added while a new thread’s send waits stay in that '
        'thread’s draft, and only the sent file leaves it', (tester) async {
      final chat = await showChat(tester);
      chat.state.newSession();
      await tester.pumpAndSettle();
      chat.state.chooseStartRoot(acmeRoot);
      await ChatBench.attachFilesIn(tester);
      final attaching = Completer<void>();
      chat.host.session = FakeSession(id: 'thread-3')
        ..gates['subscribe'] = attaching;
      await chat.submit();

      giveBackAfterTest();
      MediaPlatform.pickFiles = () async => [file('extra.txt', 3)];
      await ChatBench.attachFilesIn(tester);
      expectOne(find.text('extra.txt'));
      attaching.complete();
      await tester.pumpAndSettle();

      final start = chat.host.calls.singleWhere(
        (call) => call.startsWith('start '),
      );
      expect(start, endsWith('attachments=att-1'));
      final id = chat.state.open.value.thread;
      chat.state.newSession();
      await tester.pumpAndSettle();
      expectNone(find.text('extra.txt'));
      await chat.state.openThread(id, root: acmeRoot);
      await tester.pumpAndSettle();
      expectOne(find.text('extra.txt'));
      expectNone(notes);
    });
  });
}
