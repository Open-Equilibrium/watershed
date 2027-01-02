import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/paste.dart';

import 'page_clipboard.dart';
import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  testWidgets(
    'window focus changes preserve a Linux copy but a new ID does not',
    (tester) async {
      Pasted read(int change, String id) =>
          pastedFrom({'change': change, 'text': 'Plan', 'copyId': id});
      final copy = read(1, 'a').pageCopy;
      expect(copy, isNotNull);
      expect(read(2, 'a').pageCopy, copy);
      expect(const Pasted(text: 'Plan', copyId: 'a').pageCopy, copy);
      expect(read(2, 'b').pageCopy, isNot(copy));
    },
    variant: TargetPlatformVariant.only(TargetPlatform.linux),
  );

  String? copied;

  List<BridgeView> views() => kit.views;

  Finder handle(BridgeView view) => find.byKey(Key('handle ${view.id}'));

  Future<void> blockAction(
    WidgetTester tester,
    BridgeView view,
    String action,
  ) async {
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(
      location: tester.getCenter(find.byKey(ValueKey(view.id))),
    );
    await tester.pumpAndSettle();
    await mouse.moveTo(tester.getCenter(handle(view)));
    await tester.pumpAndSettle();
    await tap(tester, handle(view));
    await tap(tester, inside(find.byType(Menu), find.text(action)));
    await mouse.removePointer();
  }

  Future<void> pasteIn(WidgetTester tester, int index) async {
    await tapAndPump(tester, section(index));
    await tester.sendKeyDownEvent(.metaLeft);
    await key(tester, .keyV);
    await tester.sendKeyUpEvent(.metaLeft);
    await tester.pumpAndSettle();
  }

  List<BridgeView> tables() => [
    for (final view in views())
      if (view.kind == .database) view,
  ];

  Future<void> viewAction(WidgetTester tester, String action) async {
    await tap(tester, find.byKey(const Key('view actions')));
    await tap(tester, find.text(action));
  }

  setUp(() {
    copied = null;
    pageClipboard((value) => copied = value.text);
  });

  testWidgets('⌘X leaves a Block range with a Table intact', (tester) async {
    await kit.show(tester, [
      const TextPart('Plan'),
      TablePart(expenses),
      const CodePart('x'),
      const TextPart('Later'),
    ]);
    final before = views().map((v) => v.id).toList();
    final range = kit.workspace.currentPage.value!.blockRange;
    await place(tester, 0, (para: 0, offset: 4));
    await chord(tester, .shiftLeft, .arrowDown);
    await chord(tester, .shiftLeft, .arrowDown);
    final selected = (anchor: before.first, extent: before[2]);
    expect(range.value, selected);
    await chord(tester, .meta, .keyX);
    expect(views().map((v) => v.id), before);
    expect(range.value, selected);
    expect(copied, isNull);
  });

  testWidgets('Copy in a Block menu gives other apps the day', (tester) async {
    await kit.show(tester, const [TextPart('Due ')]);
    await place(tester, 0, (para: 0, offset: 4));
    await typeIn(tester, '@2027-01-01');
    await key(tester, .enter);
    await blockAction(tester, views().first, 'Copy');
    expect(copied, 'Due 2027-01-01\n');
  });

  testWidgets('a Block copied and deleted since pastes from the clipboard', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart('Plan'), const CodePart('x')]);
    await blockAction(tester, views()[1], 'Copy');
    kit.change(mutation(.removeView, page: kit.page, view: views()[1].id));
    await pasteIn(tester, 0);
    expect(kit.texts, ['Plan']);
    expect(views().last.kind, BridgeBlockKind.code);
    expect(kit.codeText(views().last.block), 'x');
  });

  testWidgets('Duplicate puts a Block right below it and copies a Table', (
    tester,
  ) async {
    await kit.show(tester, [const CodePart('x'), TablePart(expenses)]);
    final code = views().first;
    final table = tables().single;
    await blockAction(tester, code, 'Duplicate');
    expect(kit.applied(.copyBlock).single.after, code.id);
    await viewAction(tester, 'Duplicate');
    expect(kit.applied(.duplicateTable).single.block, table.block);
  });

  testWidgets('Copy, then ⌘V pastes a copy; the chip offers Paste as View', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses), const TextPart('')]);
    final original = tables().single;
    await viewAction(tester, 'Copy');
    expect(copied, 'Expenses');
    await pasteIn(tester, 0);
    final pasted = kit.applied(.duplicateTable).single;
    expect(pasted.block, original.block);
    expectOne(find.text('Pasted as a copy'));
    final copy = tables().last.block;
    await tap(tester, find.text('Paste as View'));
    final added = kit.applied(.addTableView).single;
    expect((added.block, added.text), (original.block, original.title));
    expect(kit.applied(.deleteTable).single.block, copy);
    expect(tables().map((view) => view.block), [
      original.block,
      original.block,
    ]);
    expectNone(find.text('Pasted as a copy'));
  });

  testWidgets('a copy of a Table deleted since pastes as text', (tester) async {
    await kit.show(tester, [TablePart(expenses), const TextPart('')]);
    await viewAction(tester, 'Copy');
    kit.change(mutation(.deleteTable, block: tables().single.block));
    await pasteIn(tester, 0);
    expect(editorOf(tester, 0).model.paras.single.text, 'Expenses');
  });
}
