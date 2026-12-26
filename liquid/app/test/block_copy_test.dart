import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/paste.dart';

import 'focus_kit.dart';
import 'core_kit.dart';
import 'shared_state.dart';

void main() {
  final kit = CoreKit();
  String? copied;
  var change = 0;

  setUp(() {
    copied = null;
    giveBackAfterTest();
    writeClipboard = (text) async {
      copied = text;
      change++;
    };
    readClipboard = () async => Pasted(text: copied, change: change);
  });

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
    await tester.tap(section(index));
    await tester.pump();
    await tester.sendKeyDownEvent(.metaLeft);
    await key(tester, .keyV);
    await tester.sendKeyUpEvent(.metaLeft);
    await tester.pumpAndSettle();
  }

  testWidgets('Duplicate puts a copy of a Block right below it', (
    tester,
  ) async {
    await kit.show(tester, [
      const TextPart('Plan'),
      const CodePart('x'),
      const TextPart('Ideas'),
    ]);
    final code = views()[1];
    await blockAction(tester, code, 'Duplicate');
    final duplicated = kit.applied(.copyBlock).single;
    expect(
      (duplicated.after, duplicated.source, duplicated.view),
      (code.id, kit.page, code.id),
    );
    final copy = views()[2];
    expect(copy.kind, BridgeBlockKind.code);
    expect(copy.block, isNot(code.block));
    expect(kit.codeText(copy.block), 'x');
    expect(views(), hasLength(4));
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

  List<BridgeView> tables() => [
    for (final view in views())
      if (view.kind == .database) view,
  ];

  Future<void> viewAction(WidgetTester tester, String action) async {
    await tap(tester, find.byKey(const Key('view actions')));
    await tap(tester, find.text(action));
  }

  testWidgets('Duplicate puts a new Table with the same tabs right below', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses), const TextPart('Below')]);
    final original = tables().single;
    await viewAction(tester, 'Duplicate');
    final duplicated = kit.applied(.duplicateTable).single;
    expect(
      (duplicated.after, duplicated.block, duplicated.text),
      (original.id, original.block, 'Expenses copy'),
    );
    expect(tables(), hasLength(2));
    expect(kit.views[1].block, isNot(original.block));
    expect(kit.core.tables.map((table) => table.name), [
      'Expenses',
      'Expenses copy',
    ]);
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
