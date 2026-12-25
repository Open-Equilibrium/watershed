import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/host_picture.dart';
import 'package:liquid/src/agent/image_viewer.dart';
import 'package:liquid/src/rust/api/attachments.dart';
import 'package:liquid/src/rust/api/files.dart';
import 'package:liquid/src/rust/api/markdown.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/api/timeline.dart';
import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:liquid/src/workspace/section/section_links.dart';

import 'chat_kit.dart';
import 'core_library.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

final _png = BridgeFileAsset(
  mimeType: 'image/png',
  bytes: base64Decode(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==',
  ),
);

BridgeAttachment _file(
  String id,
  String name, {
  BridgeAttachmentKind kind = .file,
  String mimeType = 'text/plain',
}) => BridgeAttachment(
  kind: kind,
  id: id,
  name: name,
  shown: name.replaceAll('\u202E', '<U+202E>'),
  mimeType: mimeType,
  sizeBytes: 2048,
);

BridgeTranscriptItem _sent(String text, List<BridgeAttachment> files) =>
    chatItem(item(1, .userMessage, ended: true, files: files), 1, text);

Future<void> _shows(WidgetTester tester, Finder shown) async {
  await answer(tester, '$shown', () => shown.evaluate().isNotEmpty);
  await tester.pumpAndSettle();
  expectOne(shown);
}

Finder _drawnIn(Finder within) => find.descendant(
  of: within,
  matching: find.byWidgetPredicate(
    (widget) => widget is RawImage && widget.image != null,
  ),
);

void main() {
  setUpAll(() => CoreLibrary.instance);

  setUp(() {
    readPlainMarkdown();
    imageCache.clear();
  });

  testWidgets('the pictures and files of a message show with it, open and '
      'download', (tester) async {
    final chat = await showChat(
      tester,
      transcript: [
        _sent('', [
          _file('shot', 'Shot.png', kind: .image),
          _file('gone', 'Go\u202Ene.png', kind: .image),
          for (final name in ['a.txt', 'b.txt', 'c.txt', 'd.txt', 'e.txt'])
            _file(name, name),
        ]),
      ],
      prepare: (host) {
        host.session.media['shot'] = _png;
        host.session.media['a.txt'] = BridgeFileAsset(
          mimeType: 'text/plain',
          bytes: utf8.encode('First line'),
        );
      },
    );
    await _shows(tester, find.text('Image unavailable · Go<U+202E>ne.png'));
    await tap(tester, find.bySemanticsLabel('Preview Shot.png'));
    final viewer = find.byType(ImageViewer);
    Finder inViewer(Finder finder) =>
        find.descendant(of: viewer, matching: finder);
    expectOne(inViewer(find.text('Shot.png (1/2)')));
    await _shows(tester, _drawnIn(viewer));
    expectNone(inViewer(find.byTooltip('Draw on image')));
    await tap(tester, find.byTooltip('Download Shot.png'));
    expect(chat.session.calls, contains('save attachment shot'));
    await tap(tester, find.byTooltip('Next media'));
    expectOne(inViewer(find.text('Go<U+202E>ne.png (2/2)')));
    await _shows(
      tester,
      find.text('Image unavailable. The file may have been moved or deleted.'),
    );
    await tap(tester, find.byTooltip('Close image preview'));
    expectNone(viewer);
    await tabTo(tester, find.byType(PictureView).first);
    await key(tester, .enter);
    expectOne(viewer);
    await key(tester, .escape);
    expectNone(viewer);

    expectOne(find.text('c.txt'));
    expectNone(find.text('d.txt'));
    await tap(tester, find.text('Show 2 more'));
    expectOne(find.text('e.txt'));
    expect(find.textContaining('TXT · 2'), findsNWidgets(5));

    await tap(tester, find.bySemanticsLabel('Preview a.txt'));
    expectOne(find.text('First line'));
    await tap(tester, find.byTooltip('Close preview'));
    await tap(tester, find.byTooltip('Download a.txt'));
    expect(chat.session.calls, contains('save attachment a.txt'));
    expect(chat.state.notices.value.last.text, 'Saved to /Downloads/a.txt');
  });

  testWidgets('a long text file previews its start and says how much there '
      'is', (tester) async {
    final chat = await showChat(
      tester,
      transcript: [
        _sent('', [_file('log', 'run.log')]),
      ],
      prepare: (host) => host.session.media['log'] = BridgeFileAsset(
        mimeType: 'text/plain',
        bytes: utf8.encode('First line\n${'é' * (3 * 1024 * 1024)}'),
      ),
    );
    await tap(tester, find.bySemanticsLabel('Preview run.log'));
    expectOne(
      find.text('The first 128 KB of 6.00 MB. Download the file for the rest.'),
    );
    final shown = tester
        .widget<SelectableText>(find.byType(SelectableText))
        .data!;
    expect(shown, startsWith('First line'));
    expect(utf8.encode(shown).length, inInclusiveRange(131069, 131072));
    expect(shown, isNot(contains('\uFFFD')));
    await tap(
      tester,
      find.descendant(
        of: find.byType(PreviewDialog),
        matching: find.byTooltip('Download run.log'),
      ),
    );
    expect(chat.session.calls, contains('save attachment log'));
  });

  testWidgets('a picture in a reply loads from the host in the room it needs, '
      'and one from the web waits for a click', (tester) async {
    BridgePasted picture(String source, String name) => BridgePasted(
      kind: .image,
      paragraph: plainMarkdown('x', true).first.paragraph,
      language: '',
      text: name,
      source: source,
    );
    ChatMarkdown.read = (text) => text == 'Done'
        ? [
            picture('//server/hidden.png', 'Hidden'),
            picture('out/plan.png', 'Plan'),
            picture('https://example.com/web.png', 'Web'),
            picture('//server/share.png', 'Share'),
            picture('out/next.png', 'Next'),
          ]
        : plainMarkdown(text, true);
    final browsed = <String>[];
    Links.browse = (url) async => browsed.add(url);
    final chat = await showChat(
      tester,
      transcript: [
        userMessage(1, 'Go'),
        chatItem(
          item(
            2,
            .assistantMessage,
            ended: true,
            sizes: const [
              BridgeMediaSize(source: 'out/plan.png', width: 960, height: 480),
            ],
          ),
          1,
          'Done',
        ),
      ],
      prepare: (host) => host.session.media.addAll({
        'out/plan.png': _png,
        'out/next.png': _png,
      }),
    );
    final plan = find.byType(PictureView).at(1);
    expect(tester.getSize(plan), const Size(480, 240));
    await _shows(tester, _drawnIn(plan));
    expect(tester.getSize(plan), const Size(480, 240));
    expectOne(find.text('Image unavailable · Share'));
    expect(chat.session.calls.where((call) => call.startsWith('media')), [
      'media out/plan.png',
      'media out/next.png',
    ]);
    await tap(tester, find.bySemanticsLabel('Preview Plan'));
    expectOne(find.text('Plan (1/2)'));
    await tap(tester, find.byTooltip('Download Plan'));
    expect(chat.session.calls, contains('save media out/plan.png'));
    expect(chat.state.notices.value.last.text, 'Saved to /Downloads/plan.png');
    await key(tester, .arrowRight);
    expectOne(find.text('Next (2/2)'));
    await key(tester, .escape);
    expectNone(find.byType(ImageViewer));
    await tester.tapOnText(find.textRange.ofSubstring('Web'));
    expect(browsed, ['https://example.com/web.png']);
  });

  test('only a path of the host names a picture to load', () {
    for (final (source, path) in [
      ('out/a%20b.png', 'out/a b.png'),
      ('/tmp/a.png', '/tmp/a.png'),
      (r'C:\tmp\a.png', r'C:\tmp\a.png'),
      ('file:///tmp/a.png', '/tmp/a.png'),
      ('file:///C:/tmp/a.png', 'C:/tmp/a.png'),
      ('100%.png', '100%.png'),
      ('caf%E9.png', 'caf%E9.png'),
      ('file://server/a.png', null),
      ('file:////server/a.png', null),
      ('//server/a.png', null),
      ('%5C%5Cserver%5Ca.png', null),
      ('https://example.com/a.png', null),
      ('data:image/png;base64,AA', null),
      ('', null),
    ]) {
      expect(hostPath(source), path, reason: source);
    }
  });
}
