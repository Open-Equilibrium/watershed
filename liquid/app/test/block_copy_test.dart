import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/paste.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit();
  String? copied;
  var change = 0;

  setUp(() {
    copied = null;
    writeClipboard = (text) async {
      copied = text;
      change++;
    };
    readClipboard = () async => Pasted(text: copied, change: change);
  });

  List<BridgeView> views() => kit.fake.views[kit.page]!;

  Finder handle(BridgeView view) => find.byKey(Key('handle ${view.id}'));

  Future<void> blockAction(
    WidgetTester tester,
    BridgeView view,
    String action,
  ) async {
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(
      location: tester.getCenter(find.byKey(ValueKey(view.id))),
    );
    await tester.pumpAndSettle();
    await mouse.moveTo(tester.getCenter(handle(view)));
    await tester.pumpAndSettle();
    await tap(tester, handle(view));
    await tap(
      tester,
      find.descendant(of: find.byType(Menu), matching: find.text(action)),
    );
    await mouse.removePointer();
  }

  Future<void> pasteIn(WidgetTester tester, int index) async {
    await tester.tap(section(index));
    await tester.pump();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await key(tester, LogicalKeyboardKey.keyV);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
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
    final duplicated = kit.applied(BridgeMutationKind.copyBlock).single;
    expect(
      (duplicated.after, duplicated.source, duplicated.view),
      (code.id, kit.page, code.id),
    );
    final copy = views()[2];
    expect(copy.kind, BridgeBlockKind.code);
    expect(copy.block, isNot(code.block));
    expect(kit.fake.texts[copy.block], 'x');
    expect(views(), hasLength(4));
  });

  testWidgets('a Block copied and deleted since pastes as text', (
    tester,
  ) async {
    await kit.show(tester, [
      const TextPart('Plan'),
      const CodePart('x'),
      const TextPart('Ideas'),
    ]);
    await blockAction(tester, views()[1], 'Copy');
    kit.fake.views[kit.page]!.removeAt(1);
    await pasteIn(tester, 0);
    expect(editorOf(tester, 0).model.paras.single.text, 'Planx');
  });

  List<BridgeView> tables() => [
    for (final view in views())
      if (view.kind == BridgeBlockKind.database) view,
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
    final duplicated = kit.applied(BridgeMutationKind.duplicateTable).single;
    expect(
      (duplicated.after, duplicated.block, duplicated.text),
      (original.id, original.block, 'Expenses copy'),
    );
    expect(tables(), hasLength(2));
    expect(kit.fake.views[kit.page]![1].block, isNot(original.block));
    expect(kit.fake.tables.map((table) => table.name), [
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
    final pasted = kit.applied(BridgeMutationKind.duplicateTable).single;
    expect(pasted.block, original.block);
    expect(find.text('Pasted as a copy'), findsOneWidget);
    final copy = tables().last.block;
    await tap(tester, find.text('Paste as View'));
    final added = kit.applied(BridgeMutationKind.addTableView).single;
    expect((added.block, added.text), (original.block, original.title));
    expect(kit.applied(BridgeMutationKind.deleteTable).single.block, copy);
    expect(tables().map((view) => view.block), [
      original.block,
      original.block,
    ]);
    expect(find.text('Pasted as a copy'), findsNothing);
  });

  testWidgets('a copy of a Table deleted since pastes as text', (tester) async {
    await kit.show(tester, [TablePart(expenses), const TextPart('')]);
    await viewAction(tester, 'Copy');
    kit.fake.dropTable(tables().single.block);
    await pasteIn(tester, 0);
    expect(editorOf(tester, 0).model.paras.single.text, 'Expenses');
  });
}
