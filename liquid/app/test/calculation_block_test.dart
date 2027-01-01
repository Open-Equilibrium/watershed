import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/calculation.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/workspace/calculation_block.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  LineSetup setup(String label, String formula, [LineStyle style = .plain]) =>
      LineSetup(label: label, formula: formula, style: style);

  String blockOf(int index) => kit.views[index].block;
  List<BridgeLine> linesOf(int index) => kit.linesOf(blockOf(index));

  Finder inBlock(Finder matching) =>
      inside(find.byType(CalculationBlock), matching);
  for (final call in ['TODAY()', 'NOW()']) {
    testWidgets('a visible Calculation refreshes $call without edits', (
      tester,
    ) async {
      await kit.show(tester, [
        CalculationPart([setup('When', call)]),
      ]);
      final before = linesOf(0).single.value;
      expectOne(inBlock(find.text(before)));
      final now = DateTime.now();
      final wait = call == 'NOW()'
          ? const Duration(minutes: 1)
          : DateTime(now.year, now.month, now.day + 1).difference(now) +
                const Duration(minutes: 1);
      kit.core.pass(wait);
      await tester.pump(wait);
      await tester.pumpAndSettle();
      expectNone(inBlock(find.text(before)));
      expectOne(inBlock(find.text(linesOf(0).single.value)));
    });
  }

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

  Future<void> focusValue(WidgetTester tester) async {
    await tap(tester, field('Label'));
    await key(tester, .tab);
  }

  Future<void> price(WidgetTester tester) async {
    await kit.show(tester, [
      CalculationPart([setup('Price', '45')]),
    ]);
    await focusValue(tester);
  }

  testWidgets('typing after Tab starts the Calculation value', (tester) async {
    await price(tester);
    await tester.sendKeyEvent(.digit7, character: '7');
    await tester.sendKeyEvent(.digit8, character: '8');
    await tester.pumpAndSettle();
    expect(
      textIn(tester, value()).controller.selection,
      const TextSelection.collapsed(offset: 2),
    );
    await key(tester, .enter);
    expect(linesOf(0).single.formula, '78');
    if (defaultTargetPlatform == .linux) {
      await focusValue(tester);
      final system = tester.testTextInput;
      system.updateEditingValue(
        const TextEditingValue(
          text: '´',
          selection: .collapsed(offset: 1),
          composing: TextRange(start: 0, end: 1),
        ),
      );
      await tester.sendKeyEvent(.keyE);
      system.updateEditingValue(
        const TextEditingValue(text: 'é', selection: .collapsed(offset: 1)),
      );
      await key(tester, .keyT);
      await key(tester, .enter);
      expect(linesOf(0).single.formula, '"ét"');
    }
  }, variant: const TargetPlatformVariant({.linux, .macOS}));

  testWidgets('Enter submits before the first Calculation frame', (
    tester,
  ) async {
    await price(tester);
    await tester.sendKeyEvent(.digit7, character: '7');
    await key(tester, .enter);
    expect(linesOf(0).single.formula, '7');
    expectNone(value());
  });

  testWidgets('Space opens the stored Calculation value', (tester) async {
    await price(tester);
    await tester.sendKeyEvent(.space, character: ' ');
    await tester.pumpAndSettle();
    expect(textIn(tester, value()).controller.text, '45');
    await key(tester, .enter);
    expect(linesOf(0).single.formula, '45');
  });

  testWidgets('composition survives opening a Calculation and Escape', (
    tester,
  ) async {
    await price(tester);
    await tester.sendKeyEvent(.digit7, character: '7');
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: 'ni',
        selection: .collapsed(offset: 2),
        composing: TextRange(start: 0, end: 2),
      ),
    );
    await tester.pumpAndSettle();
    final input = textIn(tester, value()).controller;
    expect(input.text, '7ni');
    expect(input.value.composing, const TextRange(start: 1, end: 3));
    await key(tester, .escape);
    expectOne(value());
    expect(linesOf(0).single.formula, '45');
  }, variant: TargetPlatformVariant.only(.linux));

  testWidgets('/calc adds a Calculation Block whose line takes a label and a '
      'value', (tester) async {
    await kit.show(tester, [const TextPart('Trip'), const TextPart('')]);
    await tapAndPump(tester, section(1));
    await typeIn(tester, '/');
    await typeIn(tester, 'calc');
    expectOne(find.byKey(const ValueKey('choice Calculation')));
    expectOne(find.byKey(const ValueKey('choice Inline calculation')));
    await key(tester, .enter);

    expect(kit.views.map((view) => view.kind), [
      BridgeBlockKind.section,
      BridgeBlockKind.calculation,
      BridgeBlockKind.section,
    ]);
    await tapAndPump(tester, field('Label'));
    await type(tester, 'Flights');
    await pressDone(tester);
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

    kit.core.gate = Completer<void>();
    kit.core.gatedKinds = {.addLine};
    await tap(tester, inBlock(find.text('Add a line')));
    kit.workspace.dropPendingPlacements();
    await letArrive(tester, kit.core.gate!);
    final late = tester.widget<TextField>(field('Label').last);
    expect(late.focusNode!.hasFocus, isFalse);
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
    final total = inBlock(find.text('3650'));
    expectOne(total);
    final at = tester.getCenter(total);
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: at);
    addTearDown(mouse.removePointer);
    await tester.pumpAndSettle();
    expect(tester.getCenter(total), at);
    expectOne(find.text('October budget'));

    kit.core.refuseQueries = 'the disk is gone';
    await tap(tester, find.byKey(ValueKey('value ${kit.id('line 1')}')));
    kit.core.refuseQueries = null;
    expect(kit.workspace.problem.value, contains('the disk is gone'));
    await key(tester, .escape);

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
    expect(linesOf(0)[3].style, LineStyle.subtotal);
    expect(linesOf(0)[3].formula, 'SUM(ABOVE)');

    await tap(tester, actions);
    await tap(tester, find.text('Delete line'));
    expect(linesOf(0).map((line) => line.label), [
      'Income',
      'Salary',
      'Side project',
    ]);
  });
}
