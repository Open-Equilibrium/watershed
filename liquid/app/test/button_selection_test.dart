import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'chat_kit.dart' show showChat;
import 'core_kit.dart';
import 'focus_kit.dart';

bool _holdsFocus(WidgetTester tester, Finder button) =>
    tester.element(button) == FocusManager.instance.primaryFocus?.context;

void main() {
  final kit = CoreKit();
  const some = TextSelection(baseOffset: 1, extentOffset: 4);

  testWidgets('a click on a button leaves the chosen cell and the selected '
      'Page text alone', (tester) async {
    await kit.show(tester, [
      const TextPart('October'),
      TablePart(expenseRows, fields: expenseFields),
    ]);
    await tap(tester, find.text('Rent'));
    final cells = FocusManager.instance.primaryFocus;
    await tap(tester, keyed('add tab'));
    await key(tester, .escape);
    expect(FocusManager.instance.primaryFocus, cells);
    await tester.sendKeyEvent(.keyX, character: 'x');
    await tester.pumpAndSettle();
    expectOne(keyed('cell editor'));
    await key(tester, .escape);

    final text = editorOf(tester, 0)
      ..select((para: 0, offset: 1), (para: 0, offset: 4));
    await tester.pumpAndSettle();
    final chosen = text.selection;
    await tap(tester, keyed('add tab'));
    await key(tester, .escape);
    expect(text.selection, chosen);
    expect(_holdsFocus(tester, keyed('add tab')), isFalse);
  });

  testWidgets('a click on a button of the composer keeps its selection', (
    tester,
  ) async {
    final chat = await showChat(tester);
    await typeInto(tester, chat.composer, 'Review this');
    chat.draft.selection = some;
    await tester.pump();
    await tap(tester, find.byTooltip('Model').first);
    await key(tester, .escape);
    expect(chat.composerFocused, isTrue);
    expect(chat.draft.selection, some);
  });
}
