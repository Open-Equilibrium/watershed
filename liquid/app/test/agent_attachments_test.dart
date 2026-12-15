import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/composer_attachments.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/diff/diff_model.dart';
import 'package:liquid/src/rust/api/attachments.dart';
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

  ComposerAttachments attachments() => ComposerAttachments(
    upload: (address, kind, name, mimeType, bytes) async {
      uploads.add('$address ${kind.name} $name $mimeType ${bytes.length}');
      if (uploadError case final error?) throw error;
      return BridgeAttachment(
        kind: kind,
        id: 'att-${uploads.length}',
        name: name,
        mimeType: mimeType,
        sizeBytes: bytes.length,
      );
    },
    discard: (address, id) async => discards.add('$address $id'),
  );

  MediaSource file(String name, int size) =>
      MediaSource.bytes(name, Uint8List(size));

  group('composer attachments', () {
    test('removing a ready file discards its upload', () async {
      final model = attachments();
      await model.add([file('notes.txt', 3)], 'host-a');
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
        await model.add([file('notes.txt', 3)], 'host-a');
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
      await state.open('thread-1', root: acmeRoot);
      await pumpApp(tester, AgentShell(state: state, parseDiff: parsePatch));
    }

    testWidgets('a message with only files sends T3’s prompt for files alone', (
      tester,
    ) async {
      await show(tester);
      await tap(tester, find.byTooltip('Attach files'));
      await tester.pumpAndSettle();
      await tap(tester, find.text('Submit message'));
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
      await tap(tester, find.text('Submit message'));
      MediaPlatform.pickFiles = () async => [file('later.txt', 3)];
      await tap(tester, find.byTooltip('Attach files'));
      await tester.pumpAndSettle();
      sending.complete();
      await tester.pumpAndSettle();
      expect(project.session.calls.last, endsWith('attachments=att-1'));
      expect(find.text('later.txt'), findsOneWidget);
      expect(find.text('notes.txt'), findsNothing);
    });
  });
}
