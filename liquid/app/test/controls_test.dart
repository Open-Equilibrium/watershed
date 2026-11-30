import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';

import 'focus_kit.dart';

Future<void> openDialog(
  WidgetTester tester,
  Widget Function(BuildContext dialog) build,
) async {
  await pumpApp(
    tester,
    Builder(
      builder: (context) => TextButton(
        onPressed: () => showDialog<void>(context: context, builder: build),
        child: const Text('Open'),
      ),
    ),
  );
  await tap(tester, find.text('Open'));
}

Future<void> press(WidgetTester tester, LogicalKeyboardKey key) async {
  await tester.sendKeyEvent(key);
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('⏎ runs the main action of a dialog and esc cancels it', (
    tester,
  ) async {
    final chosen = <String>[];
    Widget dialog(BuildContext context) => ActionDialog(
      title: 'Delete View?',
      actions: [
        PrimaryButton(
          label: 'Delete View',
          onPressed: () {
            chosen.add('delete');
            Navigator.of(context).pop();
          },
        ),
        SecondaryButton(
          label: 'Keep',
          onPressed: () {
            chosen.add('keep');
            Navigator.of(context).pop();
          },
        ),
      ],
      children: const [],
    );
    await openDialog(tester, dialog);
    await press(tester, LogicalKeyboardKey.enter);
    expect(chosen, ['delete']);
    expectNone(find.byType(Dialog));

    await tap(tester, find.text('Open'));
    await press(tester, LogicalKeyboardKey.escape);
    expect(chosen, ['delete']);
    expectNone(find.byType(Dialog));
  });

  testWidgets('⏎ in a multi-line field of a dialog runs no action', (
    tester,
  ) async {
    final chosen = <String>[];
    await openDialog(
      tester,
      (dialog) => ActionDialog(
        title: 'Instructions',
        actions: [
          PrimaryButton(
            label: 'Save',
            onPressed: () {
              chosen.add('save');
              Navigator.of(dialog).pop();
            },
          ),
        ],
        children: const [TextField(key: Key('lines'), maxLines: 4)],
      ),
    );
    await tester.tap(find.byKey(const Key('lines')));
    await tester.pumpAndSettle();
    await press(tester, LogicalKeyboardKey.enter);
    expect(chosen, isEmpty);
    expectOne(find.byType(Dialog));
  });
}
