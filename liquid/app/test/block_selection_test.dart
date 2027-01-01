import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/page_views.dart';
import 'package:liquid/src/workspace/paste.dart';

import 'core_kit.dart';

void main() {
  final kit = CoreKit(statusBar: true);

  Future<PageViews> show(WidgetTester tester) async {
    await kit.show(tester, const [
      TextPart('Plan'),
      CodePart('let x = 1;'),
      TextPart('Later'),
    ]);
    return kit.workspace.currentPage.value!;
  }

  Future<void> shifted(WidgetTester tester, LogicalKeyboardKey key) async {
    await tester.sendKeyDownEvent(.shiftLeft);
    await tester.sendKeyEvent(key);
    await tester.sendKeyUpEvent(.shiftLeft);
    await tester.pump();
  }

  List<String> blocks() => [for (final view in kit.views) view.id];

  testWidgets('Shift+Tab leaves the Section below a Table', (tester) async {
    await kit.show(tester, [TablePart(expenses), const TextPart('Later')]);
    await place(tester, 0, (para: 0, offset: 0));
    await shifted(tester, .tab);
    await tester.pumpAndSettle();
    await shifted(tester, .tab);
    await tester.pumpAndSettle();
    expect(
      kit.inTable(find.byType(Focus)).evaluate(),
      contains(FocusManager.instance.primaryFocus!.context),
    );
  });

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

  testWidgets('⌘C copies the whole range as Markdown', (tester) async {
    await show(tester);
    final written = <String>[];
    writeClipboard = (text) async => written.add(text);
    await place(tester, 0, (para: 0, offset: 4));
    await shifted(tester, .arrowDown);
    await shifted(tester, .arrowDown);
    await tester.sendKeyDownEvent(.metaLeft);
    await tester.sendKeyEvent(.keyC);
    await tester.sendKeyUpEvent(.metaLeft);
    await tester.pump();
    expect(written, ['Plan\n\n```\nlet x = 1;\n```\n\nLater\n']);
  });
}
