import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/calculation.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/calculation_block.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

const amount = 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa';

void main() {
  final kit = PageKit();

  BridgeLineSetup setup(
    String label,
    String formula, [
    BridgeLineStyle style = BridgeLineStyle.plain,
  ]) => BridgeLineSetup(label: label, formula: formula, style: style);

  String blockOf(int index) => kit.fake.views[kit.page]![index].block;
  List<BridgeLine> linesOf(int index) => kit.fake.calculations[blockOf(index)]!;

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
        selection: TextSelection.collapsed(offset: text.length),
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
    await key(tester, LogicalKeyboardKey.enter);

    expect(kit.fake.views[kit.page]!.map((view) => view.kind), [
      BridgeBlockKind.section,
      BridgeBlockKind.calculation,
      BridgeBlockKind.section,
    ]);
    await tester.tap(field('Label'));
    await tester.pump();
    await type(tester, 'Flights');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(linesOf(1).single.label, 'Flights');
    expectOne(value());
    await type(tester, '420');
    await key(tester, LogicalKeyboardKey.enter);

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
    kit.fake.gate = Completer<void>();
    kit.fake.gatedKinds = {BridgeMutationKind.addLine};
    await tap(tester, inBlock(find.text('Add a line')));
    await tap(tester, find.byKey(const ValueKey('value line 0')));
    kit.workspace.dropPendingPlacements();
    kit.fake.gate!.complete();
    await tester.pumpAndSettle();
    expect(linesOf(0).length, 2);
    final label = tester.widget<TextField>(field('Label').last);
    expect(label.focusNode!.hasFocus, isFalse);
    kit.fake.gate = null;
    kit.fake.gatedKinds = null;
  });

  testWidgets('a formula that cannot be read keeps its editor; the line menu '
      'restyles and removes a line', (tester) async {
    await kit.show(
      tester,
      before: () => kit.fake.computed['SUM(ABOVE)'] = '3650',
      [
        CalculationPart([
          setup('Income', '', BridgeLineStyle.heading),
          setup('Salary', '3200'),
          setup('Side project', '450'),
          setup('Total income', 'SUM(ABOVE)'),
        ], title: 'October budget'),
      ],
    );
    expectOne(inBlock(find.text('3650')));
    expectOne(find.text('October budget'));

    await tap(tester, find.byKey(const ValueKey('value line 2')));
    await type(tester, '=1 +');
    await key(tester, LogicalKeyboardKey.enter);
    expectOne(value());
    expect(linesOf(0)[2].formula, '450');
    await key(tester, LogicalKeyboardKey.escape);
    expectNone(value());

    final actions = inside(
      find.byKey(const ValueKey('line 3')),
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
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
    }

    kit.fake.gate = Completer<void>();
    await relabel('Food');
    await relabel('Rent');
    kit.fake.gate!.complete();
    kit.fake.gate = null;
    await tester.pumpAndSettle();
    expect(linesOf(0).single.label, 'Rent');
    expectOne(inBlock(find.text('Rent')));

    kit.fake.refuseNext = 1;
    await relabel('Food');
    expect(linesOf(0).single.label, 'Rent');
    expectOne(inBlock(find.text('Rent')));
  });
}
