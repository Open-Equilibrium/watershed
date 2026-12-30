import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();
  final menu = find.byKey(const Key('total menu'));
  Finder totalOf(String field) =>
      find.byKey(ValueKey('total ${kit.id(field)}'));
  Finder inMenu(Finder finder) => inside(menu, finder);

  testWidgets('None taken before the total it ends is shown leaves no total', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    final gate = kit.core.gate = Completer();
    for (final total in ['Sum', 'None']) {
      await tap(tester, totalOf('amount'));
      await tap(tester, inMenu(find.text(total)));
    }
    kit.core.gate = null;
    gate.complete();
    await tester.pumpAndSettle();
    expect(kit.applied(.setTab), hasLength(2));
    expect(kit.views.first.tabs.single.totals, isEmpty);
  });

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
    final set = kit.applied(.setTab).single.tabs.last.totals.single;
    expect((kit.nameOf(set.field), set.total), ('amount', BridgeTotal.sum));
    expectNone(kit.inTable(find.text('Sum ')));
    expectOne(kit.inTable(find.textContaining('180.2')));

    await tap(tester, totalOf('amount'));
    await tap(tester, inMenu(find.text('None')));
    expect(kit.applied(.setTab).last.tabs.last.totals, isEmpty);
    expectNone(kit.inTable(find.textContaining('180.2')));

    await tap(tester, totalOf('amount'));
    await tap(tester, inMenu(find.text('Formula')));
    const start = '=SUM(Am';
    tester.testTextInput.updateEditingValue(
      TextEditingValue(
        text: start,
        selection: .collapsed(offset: start.length),
      ),
    );
    await tester.pumpAndSettle();
    await key(tester, .tab);
    final footer = find.byKey(ValueKey('footer formula ${kit.id('amount')}'));
    final typed = tester.widget<EditableText>(
      inside(footer, find.byType(EditableText)),
    );
    final formula = '${typed.controller.text})';
    tester.testTextInput.updateEditingValue(
      TextEditingValue(
        text: formula,
        selection: .collapsed(offset: formula.length),
      ),
    );
    await tester.pumpAndSettle();
    await key(tester, .enter);
    final total = kit.applied(.setTab).last.tabs.last.totals.single;
    expect(total.formula, 'SUM({${kit.id('amount')}})');
  });
}
