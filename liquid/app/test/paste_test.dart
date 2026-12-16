import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/paste.dart';

import 'page_kit.dart';

void main() {
  final kit = PageKit();
  var clipboard = const Pasted();

  setUp(() => readClipboard = () async => clipboard);

  List<BridgeBlockKind> kinds() => [
    for (final view in kit.fake.views[kit.page]!) view.kind,
  ];

  Future<void> paste(WidgetTester tester, int index, int offset) async {
    await tester.tap(section(index));
    await tester.pump();
    await place(tester, index, (para: 0, offset: offset));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await key(tester, LogicalKeyboardKey.keyV);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pumpAndSettle();
  }

  group('the clipboard', () {
    test('files come first, then an image, then code an editor marked', () {
      final png = Uint8List.fromList([137, 80, 78, 71]);
      expect(
        pastedFrom({
          'files': ['/a.pdf'],
          'image': png,
          'text': 'a.pdf',
        }).files,
        ['/a.pdf'],
      );
      expect(pastedFrom({'image': png}).image, png);
      expect(
        pastedFrom({
          'text': 'https://a.dev',
          'html': '<meta charset="utf-8"><a href="https://a.dev">A &amp; B</a>',
        }).linkTitle,
        'A & B',
        reason: 'a browser copies a link with its text',
      );
      expect(
        pastedFrom({'text': 'https://a.dev', 'urlName': 'Safari title'})
            .linkTitle,
        'Safari title',
      );
      expect(
        pastedFrom({
          'text': 'https://a.dev',
          'html': '<a href="https://b.dev">B</a>',
        }).linkTitle,
        isNull,
      );
      expect(
        pastedFrom({'image': png, 'text': 'https://example.com/tram.png'})
            .image,
        png,
        reason: 'a browser copies an image with its address',
      );
      final cells = pastedFrom({
        'image': png,
        'html': '<table><tr><td>12</td></tr></table>',
        'text': '12\t30',
      });
      expect(
        (cells.image, cells.text),
        (null, '12\t30'),
        reason: 'Excel, Word and Keynote put a picture beside copied text',
      );

      final vscode = pastedFrom({
        'vscode': '{"version":1,"mode":"rust"}',
        'text': 'fn main() {}',
      });
      expect((vscode.code, vscode.language), ('fn main() {}', 'rust'));
      expect(
        pastedFrom({'vscode': '{"mode":"shellscript"}', 'text': 'ls'}).language,
        'bash',
      );
      expect(
        pastedFrom({'vscode': '{"mode":"cobol"}', 'text': 'x'}).language,
        '',
        reason: 'a language the picker does not know is plain text',
      );
    });
  });

  testWidgets('⌘V with an image adds it below a line with text', (
    tester,
  ) async {
    await kit.show(tester, [
      const TextPart('The castle:'),
      const TextPart('After'),
    ]);
    clipboard = Pasted(image: Uint8List.fromList([1, 2, 3]));
    await paste(tester, 0, 11);
    expect(kinds(), [
      BridgeBlockKind.section,
      BridgeBlockKind.media,
      BridgeBlockKind.section,
    ]);
    expect(kit.fake.textsOf(kit.page), ['The castle:', 'After']);
    final media = kit.fake.views[kit.page]![1].block;
    expect(kit.fake.media[media]!.name, 'Pasted image.png');
  });

  testWidgets('⌘V with code below a line with text adds a Code Block', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart('Shares round:')]);
    clipboard = const Pasted(code: 'share()');
    await paste(tester, 0, 13);
    expect(kinds(), [BridgeBlockKind.section, BridgeBlockKind.code]);
    expect(kit.fake.textsOf(kit.page), ['Shares round:']);
    expect(kit.fake.texts[kit.fake.views[kit.page]![1].block], 'share()');
  });

  testWidgets('a click during the clipboard read still pastes the code Block', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart('Shares round:')]);
    final read = Completer<Pasted>();
    readClipboard = () => read.future;
    await tester.tap(section(0));
    await tester.pump();
    await place(tester, 0, (para: 0, offset: 13));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await key(tester, LogicalKeyboardKey.keyV);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.tap(find.byKey(const Key('page-title')));
    await tester.pump();
    read.complete(const Pasted(code: 'share()'));
    await tester.pumpAndSettle();
    expect(kinds(), [BridgeBlockKind.section, BridgeBlockKind.code]);
    expect(kit.fake.textsOf(kit.page), ['Shares round:']);
  });
}
