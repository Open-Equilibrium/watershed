import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit();
  final menu = find.byKey(const Key('total menu'));
  final dateTotal = find.byKey(const ValueKey('total date'));
  final amountTotal = find.byKey(const ValueKey('total amount'));
  Finder inMenu(Finder finder) => find.descendant(of: menu, matching: finder);

  Future<void> type(WidgetTester tester, String text) async {
    tester.testTextInput.updateEditingValue(
      TextEditingValue(
        text: text,
        selection: TextSelection.collapsed(offset: text.length),
      ),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('a field\'s footer cell picks a total that the View counts', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    expect(kit.inTable(find.text('2 rows')), findsOneWidget);

    await tap(tester, dateTotal);
    expect(inMenu(find.text('Count')), findsOneWidget);
    expect(inMenu(find.text('Sum')), findsNothing, reason: 'a date has no sum');
    await tap(tester, dateTotal);

    await tap(tester, amountTotal);
    await tap(tester, inMenu(find.text('Sum')));
    final set = kit.applied(BridgeMutationKind.setTabTotal).single;
    expect((set.field, set.total), ('amount', BridgeTotal.sum));
    expect(kit.inTable(find.text('Sum ')), findsNothing);
    expect(kit.inTable(find.textContaining('180.2')), findsOneWidget);

    await tap(tester, amountTotal);
    await tap(tester, inMenu(find.text('None')));
    expect(kit.applied(BridgeMutationKind.setTabTotal).last.total, isNull);
    expect(kit.inTable(find.textContaining('180.2')), findsNothing);
  });

  testWidgets(
    'a footer cell takes a formula over its column, which the View counts',
    (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      const formula = 'SUM({amount}) / COUNT({amount})';
      kit.fake.computed[formula] = '180.2';
      await tap(tester, amountTotal);
      await tap(tester, inMenu(find.text('Formula')));
      String typed() => (tester.widget<EditableText>(
        find.descendant(
          of: find.byKey(const ValueKey('footer formula amount')),
          matching: find.byType(EditableText),
        ),
      )).controller.text;
      await type(tester, '=SUM(Am');
      await key(tester, LogicalKeyboardKey.tab);
      await type(tester, '${typed()}) / COUNT(Am');
      await key(tester, LogicalKeyboardKey.tab);
      await type(tester, '${typed()})');
      await key(tester, LogicalKeyboardKey.enter);

      final set = kit.applied(BridgeMutationKind.setTabTotal).single;
      expect(
        (set.field, set.total, set.text),
        ('amount', BridgeTotal.formula, formula),
      );
      expect(kit.inTable(find.textContaining('Formula 180.2')), findsOneWidget);
    },
  );
}
