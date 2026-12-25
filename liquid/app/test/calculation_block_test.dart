import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/calculation.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/calculation_block.dart';

import 'focus_kit.dart';
import 'core_kit.dart';

const amount = 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa';

void main() {
  final kit = CoreKit();

  BridgeLineSetup setup(
    String label,
    String formula, [
    BridgeLineStyle style = .plain,
  ]) => BridgeLineSetup(label: label, formula: formula, style: style);

  String blockOf(int index) => kit.views[index].block;
  List<BridgeLine> linesOf(int index) => kit.linesOf(blockOf(index));

  Finder inBlock(Finder matching) =>
      inside(find.byType(CalculationBlock), matching);
  Finder field(String hint) => inBlock(
    find.byWidgetPredicate(
      (widget) => widget is TextField && widget.decoration?.hintText == hint,
    ),
  );
  Finder value() => field('A value, or = and a formula');
  Future<void> type(WidgetTester tester, String text) async {
    tester.testTextInput.updateEditingValue(
      TextEditingValue(
        text: text,
        selection: .collapsed(offset: text.length),
      ),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('/calc adds a Calculation Block whose line takes a label and a '
      'value', (tester) async {
    await kit.show(tester, [const TextPart('Trip'), const TextPart('')]);
    await tester.tap(section(1));
    await tester.pump();
    await typeIn(tester, '/');
    await typeIn(tester, 'calc');
    expectOne(find.byKey(const ValueKey('choice Calculation')));
    await key(tester, .enter);

    expect(kit.views.map((view) => view.kind), [
      BridgeBlockKind.section,
      BridgeBlockKind.calculation,
      BridgeBlockKind.section,
    ]);
    await tester.tap(field('Label'));
    await tester.pump();
    await type(tester, 'Flights');
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    expect(linesOf(1).single.label, 'Flights');
    expectOne(value());
    await type(tester, '420');
    await key(tester, .enter);

    expect(linesOf(1).single.formula, '420');
    expectOne(inBlock(find.text('420')));
    expectNone(value());

    await tap(tester, inBlock(find.text('Add a line')));
    expect(linesOf(1).length, 2);
    final label = tester.widget<TextField>(field('Label').last);
    expect(label.focusNode!.hasFocus, isTrue, reason: 'the new line is ready');
  });

  testWidgets('a line added in flight takes no label focus after a later '
      'edit began', (tester) async {
    await kit.show(tester, [
      CalculationPart([setup('Salary', '3200')]),
    ]);
    kit.core.gate = Completer<void>();
    kit.core.gatedKinds = {.addLine};
    await tap(tester, inBlock(find.text('Add a line')));
    await tap(tester, find.byKey(ValueKey('value ${kit.id('line 0')}')));
    kit.workspace.dropPendingPlacements();
    kit.core.gate!.complete();
    await tester.pumpAndSettle();
    expect(linesOf(0).length, 2);
    final label = tester.widget<TextField>(field('Label').last);
    expect(label.focusNode!.hasFocus, isFalse);
    kit.core.gate = null;
    kit.core.gatedKinds = null;
  });

  testWidgets('a formula that cannot be read keeps its editor; the line menu '
      'restyles and removes a line', (tester) async {
    await kit.show(tester, [
      CalculationPart([
        setup('Income', '', .heading),
        setup('Salary', '3200'),
        setup('Side project', '450'),
        setup('Total income', 'SUM(ABOVE)'),
      ], title: 'October budget'),
    ]);
    expectOne(inBlock(find.text('3650')));
    expectOne(find.text('October budget'));

    await tap(tester, find.byKey(ValueKey('value ${kit.id('line 2')}')));
    await type(tester, '=1 +');
    await key(tester, .enter);
    expectOne(value());
    expect(linesOf(0)[2].formula, '450');
    await key(tester, .escape);
    expectNone(value());

    final actions = inside(
      find.byKey(ValueKey(kit.id('line 3'))),
      find.byKey(const Key('line actions')),
    );
    await tap(tester, actions);
    await tap(tester, find.text('Subtotal'));
    expect(linesOf(0)[3].style, BridgeLineStyle.subtotal);
    expect(linesOf(0)[3].formula, 'SUM(ABOVE)');

    await tap(tester, actions);
    await tap(tester, find.text('Delete line'));
    expect(linesOf(0).map((line) => line.label), [
      'Income',
      'Salary',
      'Side project',
    ]);
  });

  testWidgets('a label typed back while its save waits ends as it was', (
    tester,
  ) async {
    await kit.show(tester, [
      CalculationPart([setup('Rent', '900')]),
    ]);
    Future<void> relabel(String text) async {
      await tester.enterText(field('Label'), text);
      await tester.testTextInput.receiveAction(.done);
      await tester.pumpAndSettle();
    }

    kit.core.gate = Completer<void>();
    await relabel('Food');
    await relabel('Rent');
    kit.core.gate!.complete();
    kit.core.gate = null;
    await tester.pumpAndSettle();
    expect(linesOf(0).single.label, 'Rent');
    expectOne(inBlock(find.text('Rent')));

    kit.core.refuseNext = 1;
    await relabel('Food');
    expect(linesOf(0).single.label, 'Rent');
    expectOne(inBlock(find.text('Rent')));
  });

  testWidgets('a formula finds the fields of every Table and Source', (
    tester,
  ) async {
    await kit.show(tester, [
      CalculationPart([setup('Rent', '900')]),
    ]);
    for (var at = 1; at <= 51; at++) {
      kit.change(
        mutation(.createTable, area: kit.core.areas.first.id, text: 'Trip $at'),
      );
      kit.core.addSource('bank $at.csv', utf8.encode('Amount\n1\n'));
    }
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(ValueKey('value ${kit.id('line 0')}')));
    await type(tester, '=Trip 51');
    expect(find.textContaining('Trip 51.', findRichText: true), findsWidgets);
    await type(tester, '=bank 51');
    expect(
      find.textContaining('bank 51.csv.', findRichText: true),
      findsWidgets,
    );
  });
}
