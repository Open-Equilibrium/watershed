import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/media_page.dart';
import 'package:liquid/src/agent/media_tile.dart';
import 'package:liquid/src/agent/sealed_page.dart';
import 'package:liquid/src/rust/api/attachments.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/files.dart';
import 'package:liquid/src/rust/api/markdown.dart';
import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:liquid/src/workspace/media_block.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

BridgeAttachment _file(String id, String name, String mimeType) =>
    BridgeAttachment(
      kind: BridgeAttachmentKind.file,
      id: id,
      name: name,
      shown: name,
      mimeType: mimeType,
      sizeBytes: 4,
    );

BridgeFileAsset _asset(String text) => BridgeFileAsset(
  mimeType: 'application/octet-stream',
  bytes: utf8.encode(text),
);

const _crafted =
    "video/x';</script><script nonce=page src=https://evil.example/a></script>";

void main() {
  late List<String> pages;

  setUp(() {
    readPlainMarkdown();
    pages = [];
    final view = SealedPage.view;
    SealedPage.view = (document, label, onFailure) {
      pages.add(document);
      return SizedBox.expand(child: Text('player of $label'));
    };
    addTearDown(() => SealedPage.view = view);
  });

  String source(String type, String text) =>
      'data:$type;base64,${base64Encode(utf8.encode(text))}';

  test('a media page takes only known types and names its own script by a '
      'word no file can know', () {
    String page(String type) => mediaPageDocument(
      type,
      utf8.encode('clip'),
      background: '#000',
      text: '#fff',
      dark: true,
    );
    expect(() => page(_crafted), throwsArgumentError);
    expect(playableType('crafted', _crafted), isNull);
    expect(playableType('recording', 'Video/MP4; codecs=avc1'), 'video/mp4');
    final nonces = {
      for (var time = 0; time < 2; time++)
        RegExp("script-src 'nonce-([^']{22,})'")
            .firstMatch(page('video/mp4'))![1]!,
    };
    expect(nonces, hasLength(2));
    final one = page('video/mp4');
    final nonce = RegExp("'nonce-([^']+)'").firstMatch(one)![1]!;
    expect('<script'.allMatches(one), hasLength(1));
    expect(one, contains('<script nonce="$nonce">'));
  });

  testWidgets('sound and video of a message load only when played: sound in '
      'its place, video in a dialog', (tester) async {
    final chat = await showChat(
      tester,
      transcript: [
        chatItem(
          item(
            1,
            BridgeItemKind.userMessage,
            ended: true,
            files: [
              _file('s', 'memo.mp3', 'audio/mpeg'),
              _file('v', 'recording', 'video/mp4'),
              _file('t', 'notes.txt', 'text/plain'),
              _file('x', 'crafted', _crafted),
            ],
          ),
          1,
          'Listen',
        ),
      ],
      prepare: (host) =>
          host.session.media.addAll({'s': _asset('tone'), 'v': _asset('clip')}),
    );
    expectOne(find.bySemanticsLabel('Preview notes.txt'));
    expectNone(find.bySemanticsLabel('Play crafted'));
    expect(chat.actions.where((call) => call.startsWith('media')), isEmpty);

    await tap(tester, find.bySemanticsLabel('Play memo.mp3'));
    expectNone(find.byType(Dialog));
    expectOne(find.text('player of memo.mp3'));
    expect(pages.last, contains(source('audio/mpeg', 'tone')));

    await tap(tester, find.bySemanticsLabel('Play recording'));
    expect(
      find.descendant(
        of: find.byType(Dialog),
        matching: find.text('player of recording'),
      ),
      findsOne,
    );
    expect(pages.last, contains(source('video/mp4', 'clip')));
    await tap(
      tester,
      find.descendant(
        of: find.byType(Dialog),
        matching: find.byTooltip('Download recording'),
      ),
    );
    expect(chat.actions.last, 'save attachment v');
  });

  testWidgets('sound and video in a reply play from the host; one elsewhere or '
      'that cannot be read says so', (tester) async {
    BridgePasted media(String source, String name) => BridgePasted(
      kind: BridgePastedKind.image,
      paragraph: plainMarkdown('x', true).first.paragraph,
      language: '',
      text: name,
      source: source,
    );
    ChatMarkdown.read = (_) => [
      media('out/demo.mp4', 'Demo'),
      media('out/tone.wav', ''),
      media('//server/far.webm', 'Far'),
    ];
    final chat = await showChat(
      tester,
      transcript: [
        chatItem(
          item(1, BridgeItemKind.assistantMessage, ended: true),
          1,
          'media',
        ),
      ],
      prepare: (host) => host.session.media['out/demo.mp4'] = _asset('clip'),
    );
    expectOne(find.text('Video unavailable · Far'));
    await tap(tester, find.bySemanticsLabel('Play Demo'));
    expect(pages.last, contains(source('video/mp4', 'clip')));
    await tap(tester, find.byTooltip('Close preview'));

    await tap(tester, find.bySemanticsLabel('Play tone.wav'));
    expectOne(find.text('Audio unavailable'));
    chat.session.media['out/tone.wav'] = _asset('tone');
    await tap(tester, find.text('Retry'));
    expect(pages.last, contains(source('audio/wav', 'tone')));
  });

  testWidgets('sound and video wait playable in the composer', (tester) async {
    final pickFiles = MediaPlatform.pickFiles;
    addTearDown(() => MediaPlatform.pickFiles = pickFiles);
    MediaPlatform.pickFiles = () async => [
      MediaSource.bytes('memo.mp3', Uint8List.fromList(utf8.encode('tone'))),
    ];
    final chat = await showChat(tester);
    await chat.attachFiles();
    await tap(tester, find.byTooltip('Play memo.mp3'));
    expect(pages.last, contains(source('audio/mpeg', 'tone')));
  });
}
