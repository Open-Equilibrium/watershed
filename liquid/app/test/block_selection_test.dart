import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/paste.dart';

import 'page_kit.dart';

void main() {
  final kit = PageKit(statusBar: true);

  Future<void> shifted(WidgetTester tester, LogicalKeyboardKey key) async {
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyEvent(key);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.pump();
  }

  List<String> blocks() => [
    for (final view in kit.fake.views[kit.page]!) view.id,
  ];

  testWidgets(
    '⇧↓ past a Section’s end takes the next Blocks whole, and ⌫ removes them as one Action',
    (tester) async {
      await kit.show(tester, const [
        TextPart('Plan'),
        CodePart('let x = 1;'),
        TextPart('Later'),
      ]);
      final views = kit.workspace.currentPage.value!;
      final ids = blocks();
      editorOf(tester, 0).place((para: 0, offset: 4));
      await tester.pump();
      await shifted(tester, LogicalKeyboardKey.arrowDown);
      expect(views.blockRange.value, (anchor: ids[0], extent: ids[1]));
      await key(tester, LogicalKeyboardKey.backspace);
      await tester.pumpAndSettle();
      expect(kit.fake.sectionsOf(kit.page), [
        ['Later'],
      ]);
      expect(views.blockRange.value, isNull);
    },
  );

  testWidgets('⌘C copies the range as Markdown, and Escape clears it', (
    tester,
  ) async {
    await kit.show(tester, const [
      TextPart('Plan'),
      CodePart('let x = 1;'),
      TextPart('Later'),
    ]);
    final views = kit.workspace.currentPage.value!;
    final ids = blocks();
    final written = <String>[];
    writeClipboard = (text) async => written.add(text);
    editorOf(tester, 0).place((para: 0, offset: 4));
    await tester.pump();
    await shifted(tester, LogicalKeyboardKey.arrowDown);
    await shifted(tester, LogicalKeyboardKey.arrowDown);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyC);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pump();
    expect(written, ['Plan\n\nLater']);
    await key(tester, LogicalKeyboardKey.escape);
    expect(views.blockRange.value, isNull);
    expect(ids.length, 3);
  });

  testWidgets(
    'dragging out of a Section over a Block selects the Blocks between',
    (tester) async {
      await kit.show(tester, const [
        TextPart('Plan'),
        CodePart('let x = 1;'),
        TextPart('Later'),
      ]);
      final views = kit.workspace.currentPage.value!;
      final ids = blocks();
      final start = tester.getCenter(find.text('Plan', findRichText: true));
      final drag = await tester.startGesture(start);
      await drag.moveBy(const Offset(0, 4));
      await tester.pump();
      await drag.moveTo(
        tester.getCenter(find.text('let x = 1;', findRichText: true)),
      );
      await tester.pump();
      expect(views.blockRange.value, (anchor: ids[0], extent: ids[1]));
      await drag.up();
    },
  );
}
