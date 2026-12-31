import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/condition_editor.dart';

import 'focus_kit.dart';

final _lines = find.byWidgetPredicate(
  (widget) => widget is Conditions && widget.look is ConditionLines,
);

Finder conditionsAt(int index) => _lines.at(index);

Finder get _shown =>
    _lines.evaluate().isEmpty ? find.byType(Conditions).first : _lines.first;

Finder inConditions(Finder found, [Finder? of]) =>
    find.descendant(of: of ?? _shown, matching: found);

Finder conditionPart(String part, int at, [Finder? of]) =>
    inConditions(find.byKey(Key('condition $part $at')), of);

Future<void> pressShown(WidgetTester tester, Finder found) async {
  await tester.ensureVisible(found);
  await tester.pumpAndSettle();
  await tap(tester, found);
}

Future<void> pickField(WidgetTester tester, String field) =>
    pressShown(tester, find.byKey(Key('condition field $field')));

Future<void> addCondition(
  WidgetTester tester,
  String field, [
  Finder? of,
]) async {
  await pressShown(
    tester,
    inConditions(find.byKey(const Key('add condition')), of),
  );
  await pickField(tester, field);
}

Future<void> pickTest(WidgetTester tester, String test) =>
    pressShown(tester, find.byKey(Key('condition test $test')));

Future<void> pickValue(WidgetTester tester, String value) => pressShown(
  tester,
  find
      .descendant(
        of: find.byKey(const Key('conditions')),
        matching: find.text(value),
      )
      .last,
);

Future<void> typeValue(
  WidgetTester tester,
  String text, {
  String box = 'value',
}) async {
  await tester.enterText(find.byKey(Key('condition $box')), text);
  await submitField(tester);
}

Future<void> removeCondition(WidgetTester tester, int at, [Finder? of]) =>
    pressShown(
      tester,
      inConditions(find.byKey(Key('remove condition $at')), of),
    );
