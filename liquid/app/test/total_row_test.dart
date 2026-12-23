import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';

import 'focus_kit.dart';
import 'core_kit.dart';

void main() {
  final kit = CoreKit();
  final menu = find.byKey(const Key('total menu'));
  Finder totalOf(String field) =>
      find.byKey(ValueKey('total ${kit.id(field)}'));
  Finder inMenu(Finder finder) => inside(menu, finder);

  Future<void> type(WidgetTester tester, String text) async {
    tester.testTextInput.updateEditingValue(
      TextEditingValue(
        text: text,
        selection: .collapsed(offset: text.length),
      ),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('a field\'s footer cell picks a total that the View counts', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    expectOne(kit.inTable(find.text('2 rows')));

    await tap(tester, totalOf('date'));
    expectOne(inMenu(find.text('Count')));
    expect(inMenu(find.text('Sum')), findsNothing, reason: 'a date has no sum');
    await tap(tester, totalOf('date'));

    await tap(tester, totalOf('amount'));
    await tap(tester, inMenu(find.text('Sum')));
    final set = kit.applied(.setTabTotal).single;
    expect((kit.nameOf(set.field), set.total), ('amount', BridgeTotal.sum));
    expectNone(kit.inTable(find.text('Sum ')));
    expectOne(kit.inTable(find.textContaining('180.2')));

    await tap(tester, totalOf('amount'));
    await tap(tester, inMenu(find.text('None')));
    expect(kit.applied(.setTabTotal).last.total, isNull);
    expectNone(kit.inTable(find.textContaining('180.2')));
  });

  testWidgets(
    'a footer cell takes a formula over its column, which the View counts',
    (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      final amount = '{${kit.id('amount')}}';
      await tap(tester, totalOf('amount'));
      await tap(tester, inMenu(find.text('Formula')));
      String typed() => (tester.widget<EditableText>(
        inside(
          find.byKey(ValueKey('footer formula ${kit.id('amount')}')),
          find.byType(EditableText),
        ),
      )).controller.text;
      await type(tester, '=SUM(Am');
      await key(tester, .tab);
      await type(tester, '${typed()}) / COUNT(Am');
      await key(tester, .tab);
      await type(tester, '${typed()})');
      await key(tester, .enter);

      final set = kit.applied(.setTabTotal).single;
      expect(
        (kit.nameOf(set.field), set.total, set.text),
        ('amount', BridgeTotal.formula, 'SUM($amount) / COUNT($amount)'),
      );
      expectOne(kit.inTable(find.textContaining('Formula 90.1')));
    },
  );
}
