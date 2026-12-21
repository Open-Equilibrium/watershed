import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit();

  final menu = find.byKey(const Key('field menu'));
  Finder inMenu(Finder finder) => find.descendant(of: menu, matching: finder);
  Finder header(String name) => kit.inTable(find.text(name));
  final dialog = find.byType(Dialog);

  Finder chevron(String name) => find
      .descendant(
        of: find.ancestor(of: header(name), matching: find.byType(Row)).first,
        matching: find.byKey(const Key('column menu')),
      )
      .first;

  Future<void> open(WidgetTester tester, String name) =>
      tap(tester, chevron(name));

  Future<void> type(WidgetTester tester, String name) async {
    await tester.enterText(inMenu(find.byType(TextField)), name);
    await tester.pumpAndSettle();
  }

  List<(String?, String?)> renamed() => [
    for (final rename in kit.applied(BridgeMutationKind.renameField))
      (rename.field, rename.text),
  ];

  testWidgets('an option is renamed and recoloured from the column menu', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    await open(tester, 'Category');
    await tap(tester, inMenu(find.text('Options')));
    await tap(tester, inMenu(find.text('Home')));
    await tester.enterText(
      inMenu(find.byKey(const Key('option name'))),
      'House',
    );
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    await tap(tester, inMenu(find.byKey(const Key('option color 3'))));
    expect(
      find.descendant(
        of: find.byKey(const Key('option home')),
        matching: find.text('House'),
      ),
      findsOneWidget,
    );
    final written = kit.applied(BridgeMutationKind.setOption).last;
    expect(
      (written.field, written.option, written.text, written.color),
      ('category', 'home', 'House', 3),
    );
  });

  testWidgets(
    'Remove option clears the option from the column once confirmed',
    (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      Future<void> ask() async {
        await open(tester, 'Category');
        await tap(tester, inMenu(find.text('Options')));
        await tap(tester, inMenu(find.text('Home')));
        await tap(tester, inMenu(find.byKey(const Key('option remove home'))));
        expect(find.text('Remove the option “Home”?'), findsOneWidget);
      }

      await ask();
      await tap(tester, find.text('Cancel'));
      expect(kit.applied(BridgeMutationKind.removeOption), isEmpty);
      if (menu.evaluate().isNotEmpty) {
        await key(tester, LogicalKeyboardKey.escape);
      }
      await ask();
      await key(tester, LogicalKeyboardKey.enter);
      final removed = kit.applied(BridgeMutationKind.removeOption).single;
      expect((removed.field, removed.option), ('category', 'home'));
      expect(find.byKey(const Key('option home')), findsNothing);
    },
  );

  testWidgets('a column changes its type from the column menu', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await open(tester, 'Name');
    await tap(tester, inMenu(find.byKey(const Key('field kind'))));
    await tap(tester, inMenu(find.byKey(const Key('kind number'))));
    final change = kit.applied(BridgeMutationKind.setFieldKind).last;
    expect((change.field, change.fieldKind), ('name', BridgeFieldKind.number));
  });

  testWidgets('a number column takes a format from its menu', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await open(tester, 'Amount');
    await tap(tester, inMenu(find.byKey(const Key('field format'))));
    await tap(tester, inMenu(find.byKey(const Key('format percent'))));
    await tap(tester, inMenu(find.byKey(const Key('format decimals'))));
    await tap(tester, inMenu(find.byKey(const Key('format decimals'))));
    await tap(tester, inMenu(find.byKey(const Key('format thousands'))));
    final format = kit.applied(BridgeMutationKind.setFieldFormat).last.format!;
    expect(
      (format.style, format.decimals, format.thousands),
      (BridgeNumberStyle.percent, 1, false),
    );
  });

  testWidgets('Delete field asks first; ⏎ deletes the field', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await open(tester, 'Category');
    await tap(tester, inMenu(find.text('Delete field…')));
    expect(menu, findsNothing);
    expect(find.text('Delete the field “Category”?'), findsOneWidget);
    expect(find.text('Its values in all 2 rows go with it.'), findsOneWidget);
    await tap(tester, find.text('Cancel'));
    expect(kit.applied(BridgeMutationKind.removeField), isEmpty);
    await open(tester, 'Category');
    await tap(tester, inMenu(find.text('Delete field…')));
    await key(tester, LogicalKeyboardKey.enter);
    expect(dialog, findsNothing);
    final removed = kit.applied(BridgeMutationKind.removeField).single;
    expect(removed.field, 'category');
    expect(header('Category'), findsNothing);
  });

  testWidgets('⏎ renames, even with the pointer on Delete', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await open(tester, 'Category');
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(
      location: tester.getCenter(inMenu(find.text('Delete field…'))),
    );
    addTearDown(mouse.removePointer);
    await tester.pumpAndSettle();
    await type(tester, 'Kind');
    await key(tester, LogicalKeyboardKey.enter);
    expect(dialog, findsNothing);
    expect(renamed(), [('category', 'Kind')]);
  });
}
