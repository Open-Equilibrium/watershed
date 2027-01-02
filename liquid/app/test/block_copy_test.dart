import 'dart:async';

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

  for (final between in [false, true]) {
    testWidgets('Delete checks the selected run, insertion inside $between', (
      t,
    ) async {
      await kit.show(t, const [
        TextPart('Plan'),
        CodePart('x'),
        TextPart('End'),
      ]);
      final ids = views().map((v) => v.id).toList();
      await place(t, 0, (para: 0, offset: 4));
      await chord(t, .shiftLeft, .arrowDown);
      expect(kit.workspace.currentPage.value!.blockRange.value, (
        anchor: ids.first,
        extent: ids[1],
      ));
      final gate = kit.core.gate = Completer<void>();
      kit.core.gatedKinds = {.removeViews};
      await key(t, .backspace);
      expect(kit.workspace.currentPage.value!.blockRange.value, isNull);
      final added = kit.change(
        mutation(
          .addSection,
          page: kit.page,
          after: between ? ids.first : ids.last,
          text: 'New work',
        ),
      );
      expect(views().map((v) => v.id), contains(added.view));
      await letArrive(t, gate);
      expect(
        kit.texts,
        between ? ['Plan', 'New work', 'End'] : ['End', 'New work'],
      );
    });
  }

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

  testWidgets('Copy uses the chosen Table View', (tester) async {
    await kit.show(tester, [
      TablePart([expenseRow('r1', 'Lunch', '2026-11-01', 'food', 5, true)]),
      TablePart([
        expenseRow('r2', 'Dinner', '2026-11-02', 'food', 8, true),
      ], name: 'Evening'),
    ]);
    final ids = [for (final view in tables()) view.block];
    await kit.workspace.apply(
      mutation(.addTableView, page: kit.page, block: ids.first, text: 'Both'),
    );
    final pair = tables().where((v) => v.block == ids.first).toList();
    expect(pair, hasLength(2));
    await kit.workspace.apply(
      mutation(.setViewTables, page: kit.page, view: pair.last.id, tables: ids),
    );
    await tester.pumpAndSettle();
    final page = kit.workspace.currentPage.value!;
    await page.copyBlock(tables().firstWhere((v) => v.id == pair.first.id));
    expect(copied, contains('Lunch'));
    expect(copied, isNot(contains('Dinner')));
    final joined = tables().firstWhere((v) => v.id == pair.last.id);
    expect(joined.tables, ids);
    copied = null;
    await page.copyBlock(joined);
    expect(copied, contains('Lunch'));
    expect(copied, contains('Dinner'));
  });

  testWidgets('Copy in a Block menu gives other apps the day', (tester) async {
    await kit.show(tester, const [TextPart('Due ')]);
    await place(tester, 0, (para: 0, offset: 4));
    await typeIn(tester, '@2027-01-01');
    await key(tester, .enter);
    await blockAction(tester, views().first, 'Copy');
    expect(copied, 'Due 2027-01-01\n');
  });

  testWidgets('Copy preserves Code across a later edit', (tester) async {
    await kit.show(tester, const [TextPart('Plan'), CodePart('old')]);
    final source = views().last;
    await blockAction(tester, source, 'Copy');
    expect(copied, contains('old'));
    kit.change(
      mutation(
        .editText,
        page: kit.page,
        block: source.block,
        at: 0,
        delete: 3,
        text: 'new',
      ),
    );
    await tester.pumpAndSettle();
    expect(kit.codeText(source.block), 'new');
    await pasteIn(tester, 0);
    expect(views(), hasLength(3));
    expect(views()[1].block, isNot(source.block));
    expect(kit.codeText(views()[1].block), 'old');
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

  testWidgets('deleting Code leaves neighboring columns independent', (
    t,
  ) async {
    const code = CodePart('sample');
    await kit.show(t, [const TextPart('Left'), code, const TextPart('Right')]);
    final parts = views();
    final left = parts.first.id;
    final right = parts[2].id;
    await tap(t, find.byKey(const Key('arrange')));
    final step = (t.getSize(find.byKey(Key('select $left'))).width + 16) / 2;
    for (final id in [left, right, parts[1].id]) {
      await t.drag(find.byKey(Key('resize $id')), Offset(-step, 0));
      await t.pumpAndSettle();
    }
    await t.drag(find.byKey(Key('move $right')), Offset(step, 0));
    await t.pumpAndSettle();
    await tap(t, find.byKey(const Key('arrange done')));
    expect(views().singleWhere((v) => v.id == right).tile?.column, 6);
    await tap(t, find.byKey(const Key('code')));
    await chord(t, .shiftLeft, .f10);
    await tap(t, inside(find.byType(Menu), find.text('Delete')));
    await t.pumpAndSettle();
    expect(views().map((v) => v.id), [left, right]);
    expect(views().last.tile?.column, 6);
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
