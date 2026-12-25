import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/paste.dart';

import 'core_kit.dart';
import 'shared_state.dart';

void main() {
  final kit = CoreKit(statusBar: true);

  Future<void> shifted(WidgetTester tester, LogicalKeyboardKey key) async {
    await tester.sendKeyDownEvent(.shiftLeft);
    await tester.sendKeyEvent(key);
    await tester.sendKeyUpEvent(.shiftLeft);
    await tester.pump();
  }

  List<String> blocks() => [for (final view in kit.views) view.id];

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
      await place(tester, 0, (para: 0, offset: 4));
      await shifted(tester, .arrowDown);
      expect(views.blockRange.value, (anchor: ids[0], extent: ids[1]));
      await key(tester, .backspace);
      await tester.pumpAndSettle();
      expect(kit.core.sectionsOf(kit.page), [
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
    giveBackAfterTest();
    writeClipboard = (text) async => written.add(text);
    await place(tester, 0, (para: 0, offset: 4));
    await shifted(tester, .arrowDown);
    await shifted(tester, .arrowDown);
    await tester.sendKeyDownEvent(.metaLeft);
    await tester.sendKeyEvent(.keyC);
    await tester.sendKeyUpEvent(.metaLeft);
    await tester.pump();
    expect(written, ['Plan\n\n```\nlet x = 1;\n```\n\nLater\n']);
    await key(tester, .escape);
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
      final drag = await tester.startGesture(start, kind: .mouse);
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
