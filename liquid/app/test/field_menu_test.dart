import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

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

  testWidgets('the chevron or right-click opens a column menu', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tester.tap(header('Category'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    expect(menu, findsOneWidget);
    await key(tester, LogicalKeyboardKey.escape);
    expect(menu, findsNothing);
    await open(tester, 'Category');
    expect(menu, findsOneWidget);
    expect(
      tester.widget<TextField>(inMenu(find.byType(TextField))).controller!.text,
      'Category',
    );
    expect(inMenu(find.text('Select')), findsOneWidget);
    expect(inMenu(find.text('Delete field…')), findsOneWidget);
  });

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

  testWidgets('Remove option asks first; esc keeps the option', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await open(tester, 'Category');
    await tap(tester, inMenu(find.text('Options')));
    await tap(tester, inMenu(find.text('Home')));
    await tap(tester, inMenu(find.byKey(const Key('option remove home'))));
    expect(find.text('Remove the option “Home”?'), findsOneWidget);
    await key(tester, LogicalKeyboardKey.escape);
    expect(dialog, findsNothing);
    expect(kit.applied(BridgeMutationKind.removeOption), isEmpty);
  });

  testWidgets(
    'Remove option clears the option from the column once confirmed',
    (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      await open(tester, 'Category');
      await tap(tester, inMenu(find.text('Options')));
      await tap(tester, inMenu(find.text('Home')));
      await tap(tester, inMenu(find.byKey(const Key('option remove home'))));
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

  testWidgets('hovering a header shows every chevron at the right edge, with '
      'the name running up to it', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(location: Offset.zero);
    await mouse.moveTo(tester.getCenter(header('Category')));
    await tester.pumpAndSettle();
    for (final name in ['Name', 'Date', 'Category', 'Amount']) {
      expect(
        tester.getTopRight(header(name)).dx,
        closeTo(tester.getTopLeft(chevron(name)).dx, 0.5),
        reason: '$name leaves a gap before its chevron',
      );
      final icon = tester.widget<Icon>(
        find.descendant(of: chevron(name), matching: find.byType(Icon)),
      );
      expect(icon.color!.a, greaterThan(0), reason: '$name has no chevron');
    }
  });

  testWidgets('⏎ renames; an empty or same name keeps it', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await open(tester, 'Category');
    await type(tester, '  ');
    await key(tester, LogicalKeyboardKey.enter);
    await open(tester, 'Category');
    await key(tester, LogicalKeyboardKey.enter);
    expect(renamed(), isEmpty);
    expect(header('Category'), findsOneWidget);

    await open(tester, 'Category');
    await type(tester, 'Kind');
    await key(tester, LogicalKeyboardKey.enter);
    expect(menu, findsNothing);
    expect(renamed(), [('category', 'Kind')]);
    expect(header('Kind'), findsOneWidget);
  });

  testWidgets('esc drops a name; a click outside keeps it', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await open(tester, 'Category');
    await type(tester, 'Kind');
    await key(tester, LogicalKeyboardKey.escape);
    expect(menu, findsNothing);
    expect(renamed(), isEmpty);
    await open(tester, 'Category');
    await type(tester, 'Kind');
    await tester.tapAt(const Offset(1300, 850));
    await tester.pumpAndSettle();
    expect(menu, findsNothing);
    await open(tester, 'Amount');
    await type(tester, 'Sum');
    await open(tester, 'Amount');
    expect(menu, findsNothing);
    expect(renamed(), [('category', 'Kind'), ('amount', 'Sum')]);
  });

  testWidgets('Delete field asks first; ⏎ deletes the field', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await open(tester, 'Category');
    await tap(tester, inMenu(find.text('Delete field…')));
    expect(menu, findsNothing);
    expect(find.text('Delete the field “Category”?'), findsOneWidget);
    expect(find.text('Its values in all 2 rows go with it.'), findsOneWidget);
    await key(tester, LogicalKeyboardKey.enter);
    expect(dialog, findsNothing);
    final removed = kit.applied(BridgeMutationKind.removeField).single;
    expect(removed.field, 'category');
    expect(header('Category'), findsNothing);
  });

  testWidgets('esc in the question keeps the field', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await open(tester, 'Category');
    await tap(tester, inMenu(find.text('Delete field…')));
    await key(tester, LogicalKeyboardKey.escape);
    expect(dialog, findsNothing);
    expect(kit.applied(BridgeMutationKind.removeField), isEmpty);
    expect(header('Category'), findsOneWidget);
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

  testWidgets('a field removed elsewhere closes its menu', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    final table = kit.fake.views[kit.page]!.single.block;
    await open(tester, 'Category');
    await type(tester, 'Kind');
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.removeField,
        page: kit.page,
        block: table,
        field: 'category',
      ),
    );
    await tester.pumpAndSettle();
    expect(menu, findsNothing);
    expect(renamed(), isEmpty);
  });

  testWidgets('an untouched menu keeps a rename elsewhere', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    final table = kit.fake.views[kit.page]!.single.block;
    await open(tester, 'Category');
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.renameField,
        page: kit.page,
        block: table,
        field: 'category',
        text: 'Type',
      ),
    );
    await tester.pumpAndSettle();
    await tester.tapAt(const Offset(1300, 850));
    await tester.pumpAndSettle();
    expect(renamed(), [('category', 'Type')]);
    expect(header('Type'), findsOneWidget);
  });

  testWidgets('a typed name is kept on close or quit', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await open(tester, 'Category');
    await type(tester, 'Kind');
    await kit.workspace.drain();
    await tester.pumpAndSettle();
    expect(renamed(), [('category', 'Kind')]);

    await open(tester, 'Amount');
    await type(tester, 'Sum');
    await kit.workspace.newPage(kit.workspace.open.value!.area);
    await tester.pumpAndSettle();
    expect(renamed().last, ('amount', 'Sum'));
  });
}
