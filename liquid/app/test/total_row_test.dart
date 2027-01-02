import 'dart:async';

import 'package:liquid/src/workspace/table_tabs.dart' show copiedTab;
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

  testWidgets('a narrow sum shows a marker and exposes the full value', (
    tester,
  ) async {
    await kit.show(tester, [
      TablePart([
        rowWith('r1', {'amount': cell(.number, number: 49942639612345)}),
      ]),
    ]);
    await tap(tester, totalOf('amount'));
    await tap(tester, inMenu(find.text('Sum')));
    expectOne(inside(totalOf('amount'), find.text('###')));
    expectOne(find.byTooltip('Sum 49,942,639,612,345'));
    expect(
      tester.getSemantics(totalOf('amount')).label,
      contains('Sum 49,942,639,612,345'),
    );
    expectOne(kit.inTable(find.text('49,942,639,612,345')));
  });

  testWidgets('review saves formula respects a newer Sum', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, totalOf('amount'));
    await tap(tester, inMenu(find.text('Formula')));
    tester.testTextInput.enterText('=2+3');
    await tester.pump();
    final gate = kit.core.gate = Completer<void>();
    await key(tester, .enter);
    kit.retab(
      (tab) => copiedTab(
        tab,
        totals: [BridgeFieldTotal(field: kit.id('amount'), total: .sum)],
      ),
    );
    expect(kit.views.single.tabs.single.totals.single.total, BridgeTotal.sum);
    await letArrive(tester, gate);
    expect(kit.views.single.tabs.single.totals.single.total, BridgeTotal.sum);
  });

  testWidgets('Sum preserves a newer footer formula', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, totalOf('amount'));
    final gate = kit.core.gate = Completer<void>();
    await tap(tester, inMenu(find.text('Sum')));
    kit.retab(
      (tab) => copiedTab(
        tab,
        totals: [
          BridgeFieldTotal(
            field: kit.id('amount'),
            total: .formula,
            formula: '6*7',
          ),
        ],
      ),
    );
    await letArrive(tester, gate);
    expect(kit.views.single.tabs.single.totals.single.formula, '6*7');
  });

  testWidgets('review saves retains refused footer on close', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    void set(String formula) => kit.retab(
      (tab) => copiedTab(
        tab,
        totals: [
          BridgeFieldTotal(
            field: kit.id('amount'),
            total: .formula,
            formula: formula,
          ),
        ],
      ),
    );
    set('1+2');
    await tester.pumpAndSettle();
    await tap(tester, totalOf('amount'));
    await tap(tester, inMenu(find.text('Formula')));
    tester.testTextInput.enterText('=2+3');
    await tester.pump();
    final gate = kit.core.gate = Completer<void>();
    await key(tester, .enter);
    set('6*7');
    await letArrive(tester, gate);
    expect(kit.views.single.tabs.single.totals.single.formula, '6*7');
    expect(await kit.workspace.mayClose(() {}), isFalse);
    set('8*9');
    await tester.pumpAndSettle();
    await key(tester, .enter);
    expect(kit.views.single.tabs.single.totals.single.formula, '8*9');
    expect(await kit.workspace.mayClose(() {}), isFalse);
    await key(tester, .escape);
    expect(kit.views.single.tabs.single.totals.single.formula, '8*9');
    expect(await kit.workspace.mayClose(() {}), isTrue);
  });

  testWidgets('quit saves the focused footer formula', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, totalOf('amount'));
    await tap(tester, inMenu(find.text('Formula')));
    tester.testTextInput.enterText('=1+2');
    await tester.pump();
    await kit.workspace.drain();
    expect(kit.applied(.setTab).last.tabs.last.totals.single.formula, '1+2');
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
