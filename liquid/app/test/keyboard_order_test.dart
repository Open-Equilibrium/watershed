import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();
  const lead = LogicalKeyboardKey.metaLeft;

  testWidgets(
    'Delete follows the caret past a Table after extending the range',
    (tester) async {
      await kit.show(tester, [
        const TextPart('Plan'),
        TablePart(expenses),
        const TextPart('Later'),
      ]);
      await place(tester, 0, (para: 0, offset: 4));
      await chord(tester, .shiftLeft, .arrowDown);
      expect(kit.workspace.currentPage.value!.blockRange.value, isNotNull);
      await key(tester, .arrowRight);
      expect(editorOf(tester, 1).focus.hasFocus, isTrue);
      await key(tester, .delete);
      expect([kit.views.length, ...kit.texts], [3, 'Plan', 'ater']);
    },
  );

  for (final shortcut in [LogicalKeyboardKey.keyF, LogicalKeyboardKey.keyK]) {
    testWidgets('${shortcut.keyLabel} protects Page text', (tester) async {
      await kit.show(tester, const [TextPart('Plan')]);
      await place(tester, 0, (para: 0, offset: 4));
      await tester.sendKeyDownEvent(lead);
      await tester.sendKeyEvent(shortcut);
      await tester.sendKeyUpEvent(lead);
      await key(tester, .backspace);
      expect(
        find.byKey(
          Key(
            shortcut == LogicalKeyboardKey.keyF
                ? 'document find field'
                : 'command center',
          ),
        ),
        findsOneWidget,
      );
      expect(kit.texts, ['Plan']);
    }, variant: TargetPlatformVariant.only(.macOS));
  }

  testWidgets('Command Center chooses Page history', (tester) async {
    await kit.show(tester, const [TextPart('Plan')]);
    await place(tester, 0, (para: 0, offset: 4));
    await chord(tester, lead, .keyK);
    tester.testTextInput.enterText('>history');
    await tester.pumpAndSettle();
    expect(find.text('Page history'), findsOneWidget);
    await tester.sendKeyEvent(.arrowDown);
    await key(tester, .enter);
    expect(kit.workspace.history.value, isNotNull);
    expect(kit.workspace.history.value!.page, kit.page);
  }, variant: TargetPlatformVariant.only(.macOS));

  testWidgets('Trash restores the newly selected Page', (tester) async {
    final pages = CoreKit(statusBar: true);
    await pages.show(tester, const [], fresh: true);
    final state = pages.workspace;
    final area = pages.core.areas.single.id;
    for (final name in ['Trip', 'Budget']) {
      final id = newId();
      await state.apply(mutation(.createPage, area: area, id: id, text: name));
      await state.apply(mutation(.deletePage, page: id));
    }
    await tester.pumpAndSettle();
    final rows = await state.workspace.trash();
    expect(rows, hasLength(2));
    await tap(tester, find.byTooltip('Trash'));
    await tabTo(tester, find.bySemanticsLabel('Restore'));
    await key(tester, .arrowUp);
    await tester.sendKeyEvent(.arrowDown);
    await key(tester, .enter);
    expect((await state.workspace.trash()).single.item.id, rows.first.item.id);
  });

  testWidgets('Select respects Down as it opens', (tester) async {
    await kit.show(tester, [
      TablePart([
        rowWith('r1', {'name': cell(.text, text: 'Trip')}),
      ]),
    ]);
    await tap(
      tester,
      find.byKey(ValueKey('cell ${kit.id('r1')} ${kit.id('category')}')),
    );
    await tester.sendKeyEvent(.enter);
    await tester.sendKeyEvent(.arrowDown);
    await tester.sendKeyEvent(.escape);
    await tester.sendKeyEvent(.enter);
    await key(tester, .arrowDown);
    expect(find.byKey(const Key('select picker')), findsOneWidget);
    await key(tester, .enter);
    expect(kit.nameOf(kit.applied(.setCell).last.cell!.text!), 'home');
  });
}
